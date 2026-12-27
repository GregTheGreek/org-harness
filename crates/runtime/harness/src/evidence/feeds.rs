use super::{PageResult, SourcePage, SourceReader};
use crate::{
    AccountId, Error, Scope,
    catalog::{Account, Catalog, ExecutionProfile, Health},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::num::NonZeroU32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    scope: Scope,
    accounts: Vec<Account>,
}

impl Registry {
    pub fn catalog(mut self, scope: &Scope, execution: ExecutionProfile) -> Result<Catalog, Error> {
        if self.scope != *scope {
            return Err(Error::AccessDenied);
        }
        self.accounts.sort_by(|a, b| a.id.cmp(&b.id));
        let catalog = Catalog {
            execution,
            accounts: self.accounts,
            capabilities: vec![],
            procedures: vec![],
            selected: vec![],
            writing: None,
        };
        catalog.validate()?;
        Ok(catalog)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub account: AccountId,
    pub thread: Option<String>,
    pub id: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub revision: String,
    pub at_ms: i64,
    pub reference: String,
    pub summary: String,
    pub event: Event,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participants: Option<crate::actions::ReplyParticipants>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted: Option<crate::actions::QuoteBoundary>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Message {
        thread: String,
        author: String,
        in_reply_to: Option<String>,
    },
    Observation {
        subject: Key,
    },
    Work {
        status: Status,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Resolved,
    Cancelled,
}

impl Entry {
    pub fn key(&self, account: &AccountId) -> Key {
        let thread = match &self.event {
            Event::Message { thread, .. } => Some(thread.clone()),
            Event::Work { .. } | Event::Observation { .. } => None,
        };
        Key {
            account: account.clone(),
            thread,
            id: self.id.clone(),
        }
    }
    fn validate(&self, now: i64) -> Result<(), Error> {
        if self.at_ms < 0
            || self.at_ms > now
            || [&self.id, &self.revision, &self.reference, &self.summary]
                .iter()
                .any(|s| s.trim().is_empty())
        {
            return Err(Error::InvalidRecord);
        }
        if let Event::Observation { subject } = &self.event
            && (subject.id.trim().is_empty()
                || subject.thread.as_ref().is_none_or(|v| v.trim().is_empty()))
        {
            return Err(Error::InvalidRecord);
        }
        if let Event::Message {
            thread,
            author,
            in_reply_to,
        } = &self.event
            && (thread.trim().is_empty()
                || author.trim().is_empty()
                || in_reply_to
                    .as_ref()
                    .is_some_and(|p| p.trim().is_empty() || *p == self.id))
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    scope: Scope,
    account: Account,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    after: Option<String>,
    snapshot: String,
    total: usize,
    items: Vec<Entry>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    next: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    snapshot: Option<String>,
    total: Option<usize>,
    pages: Vec<SourcePage<Entry>>,
}

impl Sweep {
    pub fn pages(&self) -> usize {
        self.pages.len()
    }
    pub fn query(
        &self,
        scope: &Scope,
        account: &Account,
        limit: NonZeroU32,
    ) -> Result<Value, Error> {
        let after = match self.pages.last().map(|p| &p.result) {
            None => None,
            Some(PageResult::Available {
                next: Some(cursor), ..
            }) => Some(cursor),
            _ => return Err(Error::InvalidRecord),
        };
        Ok(
            json!({"scope":scope,"account":account,"after":after,"limit":limit,"snapshot":self.snapshot}),
        )
    }
    pub fn accept(
        &mut self,
        scope: &Scope,
        account: &Account,
        limit: NonZeroU32,
        body: &str,
        now: i64,
    ) -> Result<Option<Vec<Entry>>, Error> {
        let mut response: Response = serde_json::from_str(body)?;
        if response.scope != *scope
            || response.account != *account
            || account.health != Health::Available
            || response.snapshot.trim().is_empty()
            || self
                .snapshot
                .as_ref()
                .is_some_and(|s| s != &response.snapshot)
            || self.total.is_some_and(|n| n != response.total)
            || response.items.len() > limit.get() as usize
            || response.next.as_ref().is_some_and(|s| s.trim().is_empty())
        {
            return Err(Error::InvalidRecord);
        }
        for item in &mut response.items {
            if item.omitted.is_some() {
                return Err(Error::InvalidRecord);
            }
            if item.participants.is_some() {
                if !matches!(item.event, Event::Message { .. }) {
                    return Err(Error::InvalidRecord);
                }
                let (authored, omitted) = crate::actions::authored_text(&item.summary);
                item.summary = authored.to_owned();
                item.omitted = omitted;
            }
            item.validate(now)?;
        }
        let complete = response.next.is_none();
        self.snapshot = Some(response.snapshot);
        self.total = Some(response.total);
        self.pages.push(SourcePage {
            account: account.id.clone(),
            binding_revision: account.configuration.clone(),
            requested_cursor: response.after,
            observed_at_ms: now,
            result: PageResult::Available {
                records: response.items,
                next: response.next,
            },
        });
        let mut reader = SourceReader::new(account.id.clone(), account.configuration.clone());
        for page in &self.pages {
            reader.accept(page.clone())?;
        }
        if !complete {
            return Ok(None);
        }
        let records = reader.completed()?.0;
        if records.len() != response.total {
            return Err(Error::InvalidRecord);
        }
        Ok(Some(records.to_vec()))
    }
}

impl Sweep {
    pub fn sample(
        scope: &Scope,
        account: &Account,
        limit: NonZeroU32,
        body: &str,
        now: i64,
    ) -> Result<(Vec<Entry>, usize), Error> {
        let mut sweep = Self::default();
        let complete = sweep.accept(scope, account, limit, body, now)?;
        let total = sweep.total.ok_or(Error::InvalidRecord)?;
        if let Some(records) = complete {
            return Ok((records, total));
        }
        match sweep.pages.pop().ok_or(Error::InvalidRecord)?.result {
            PageResult::Available {
                records,
                next: Some(_),
            } if !records.is_empty() && records.len() < total => Ok((records, total)),
            _ => Err(Error::InvalidRecord),
        }
    }
}
