use super::{AccountId, Error, RequestId, Revision, Scope};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::num::{NonZeroU32, NonZeroU64};

pub const COVERAGE: &str = "Observed visible message metadata only. The reader filters banned messages and cannot attest unfiltered day or account completeness. No message bodies, semantic summaries, replies owed, silence or Calendar coverage. Historical memory is not current authority.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: String,
    pub peer: Peer,
    pub entity_id: String,
    pub company: Revision,
    pub folder: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Peer {
    User,
    Chat,
    Supergroup,
    Channel,
}
impl Target {
    pub fn chat(&self) -> Result<String, Error> {
        if self.id.trim().is_empty()
            || self.folder.trim().is_empty()
            || self
                .entity_id
                .parse::<u64>()
                .ok()
                .filter(|id| *id > 0)
                .is_none()
            || self.entity_id.starts_with('0')
            || !self.entity_id.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(Error::InvalidInput(
                "source target requires an exact numeric peer and reviewed folder/company mapping"
                    .into(),
            ));
        }
        Ok(match self.peer {
            Peer::User => self.entity_id.clone(),
            Peer::Chat => format!("-{}", self.entity_id),
            Peer::Supergroup | Peer::Channel => format!("-100{}", self.entity_id),
        })
    }
    pub fn in_folder(&self, value: &Value) -> Result<(), Error> {
        self.chat()?;
        let peers = value.as_array().ok_or(Error::InvalidRecord)?;
        let kind = serde_json::to_value(&self.peer)?;
        if peers
            .iter()
            .filter(|peer| peer["id"] == self.entity_id && peer["type"] == kind)
            .count()
            != 1
        {
            return Err(Error::InvalidInput("selected peer was not observed exactly once in its reviewed folder; no discovery or fallback was attempted".into()));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub account: AccountId,
    pub connection_revision: Revision,
    pub targets: Vec<Target>,
    pub page_items: NonZeroU32,
    pub max_pages: NonZeroU32,
    pub max_age_ms: NonZeroU64,
}
impl Policy {
    pub fn validate(&self) -> Result<(), Error> {
        if self.targets.is_empty() {
            return Err(Error::InvalidInput(
                "source targets must be explicitly selected by the host".into(),
            ));
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut peers = std::collections::BTreeSet::new();
        for target in &self.targets {
            if !ids.insert(&target.id) || !peers.insert(target.chat()?) {
                return Err(Error::InvalidInput("duplicate source mapping".into()));
            }
        }
        Ok(())
    }
    pub fn target(&self, id: &str) -> Result<&Target, Error> {
        self.validate()?;
        self.targets
            .iter()
            .find(|target| target.id == id)
            .ok_or(Error::AccessDenied)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: RequestId,
    pub target: String,
    pub since: i64,
    pub until: i64,
    pub context_digest: String,
}
impl Request {
    pub fn validate(&self, now_ms: i64) -> Result<(), Error> {
        let day = 24 * 60 * 60;
        if self.context_digest.is_empty()
            || self.since < 0
            || self.until <= self.since
            || self.since % day != 0
            || self.until % day != 0
            || self.until > now_ms / 1000 / day * day
        {
            return Err(Error::InvalidInput("source collection requires completed UTC days: inclusive since/exclusive until in Unix seconds, and the current CRM context digest".into()));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub id: u32,
    pub date: i64,
    pub out: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Progress {
    Reading {
        offset_id: u32,
        last_date: Option<i64>,
    },
    HistoryExhausted {
        offset_id: u32,
        last_date: Option<i64>,
    },
    BoundaryReached {
        id: u32,
        date: i64,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scan {
    pub request: Request,
    pub pages: u32,
    pub messages: Vec<Message>,
    pub progress: Progress,
}
impl Scan {
    pub fn new(request: Request, now_ms: i64) -> Result<Self, Error> {
        request.validate(now_ms)?;
        Ok(Self {
            request,
            pages: 0,
            messages: Vec::new(),
            progress: Progress::Reading {
                offset_id: 0,
                last_date: None,
            },
        })
    }
    pub fn args(&self, policy: &Policy) -> Result<Vec<String>, Error> {
        let Progress::Reading { offset_id, .. } = self.progress else {
            return Err(Error::RevisionConflict);
        };
        if self.pages >= policy.max_pages.get() {
            return Err(Error::InvalidInput(
                "source page budget exhausted before the UTC boundary; no source was saved".into(),
            ));
        }
        Ok(vec![
            "msg".into(),
            "read".into(),
            policy.target(&self.request.target)?.chat()?,
            "--limit".into(),
            policy.page_items.to_string(),
            "--offset-id".into(),
            offset_id.to_string(),
        ])
    }
    pub fn page(&mut self, policy: &Policy, response: Value) -> Result<(), Error> {
        self.args(policy)?;
        let Progress::Reading {
            offset_id,
            last_date,
        } = self.progress
        else {
            return Err(Error::RevisionConflict);
        };
        let rows = response["messages"]
            .as_array()
            .ok_or(Error::InvalidRecord)?;
        if rows.is_empty() || rows.len() > policy.page_items.get() as usize {
            return Err(Error::InvalidInput(
                "empty, missing or oversized source page is not proof of complete coverage".into(),
            ));
        }
        let mut last_id = offset_id;
        let mut date = last_date;
        let mut selected = Vec::new();
        let mut boundary = None;
        for row in rows {
            let message = Message {
                id: row["id"]
                    .as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .filter(|id| *id > 0)
                    .ok_or(Error::InvalidRecord)?,
                date: row["date"]
                    .as_i64()
                    .filter(|date| *date > 0)
                    .ok_or(Error::InvalidRecord)?,
                out: row["out"].as_bool().ok_or(Error::InvalidRecord)?,
            };
            if (last_id != 0 && message.id >= last_id)
                || date.is_some_and(|date| message.date > date)
            {
                return Err(Error::InvalidInput(
                    "source pagination repeated, reversed or changed ordering".into(),
                ));
            }
            last_id = message.id;
            date = Some(message.date);
            if message.date < self.request.since {
                boundary = Some((message.id, message.date));
            } else if message.date < self.request.until {
                selected.push(message);
            }
        }
        self.messages.extend(selected);
        self.pages = self.pages.checked_add(1).ok_or(Error::InvalidRecord)?;
        self.progress = match boundary {
            Some((id, date)) => Progress::BoundaryReached { id, date },
            None => Progress::Reading {
                offset_id: last_id,
                last_date: date,
            },
        };
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub format: u32,
    pub scope: Scope,
    pub policy: Policy,
    pub scan: Scan,
    pub collected_at_ms: i64,
}
impl Receipt {
    pub fn validate(
        &self,
        scope: &Scope,
        policy: &Policy,
        context: &str,
        now: i64,
    ) -> Result<(), Error> {
        if self.format != 1
            || &self.scope != scope
            || &self.policy != policy
            || self.scan.request.context_digest != context
        {
            return Err(Error::BindingConflict);
        }
        self.scan.request.validate(self.collected_at_ms)?;
        policy.target(&self.scan.request.target)?;
        let (boundary_id, boundary_date) = match self.scan.progress {
            Progress::BoundaryReached { id, date }
                if id > 0 && date > 0 && date < self.scan.request.since =>
            {
                (id, Some(date))
            }
            Progress::HistoryExhausted {
                offset_id,
                last_date,
            } if (offset_id == 0) == last_date.is_none()
                && last_date.is_none_or(|date| date > 0) =>
            {
                (offset_id, None)
            }
            _ => return Err(Error::InvalidRecord),
        };
        if self.scan.pages == 0
            || self.scan.pages > policy.max_pages.get()
            || self.scan.messages.len() as u64
                > u64::from(self.scan.pages) * u64::from(policy.page_items.get())
        {
            return Err(Error::InvalidRecord);
        }
        let mut previous: Option<&Message> = None;
        for message in &self.scan.messages {
            if message.id == 0
                || message.id < boundary_id
                || (boundary_date.is_some() && message.id == boundary_id)
                || message.date < self.scan.request.since
                || message.date >= self.scan.request.until
                || previous.is_some_and(|last| last.id <= message.id || last.date < message.date)
            {
                return Err(Error::InvalidRecord);
            }
            previous = Some(message);
        }
        if now < self.collected_at_ms
            || (now - self.collected_at_ms) as u64 >= policy.max_age_ms.get()
        {
            return Err(Error::InvalidInput(
                "source receipt is incomplete or stale; collect again under a new request ID"
                    .into(),
            ));
        }
        Ok(())
    }
    pub fn source(&self) -> Result<Value, Error> {
        Ok(
            serde_json::json!({"id":format!("live:{}",self.scan.request.id.as_str()),"revision":1,"content":serde_json::to_string_pretty(&serde_json::json!({"receipt":self,"coverage":COVERAGE}))?,"coverage":COVERAGE}),
        )
    }
}
