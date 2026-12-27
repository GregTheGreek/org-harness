use super::*;
use org_harness_runtime::{
    catalog::{Account, Health},
    evidence::{
        Detail,
        feeds::{self, Event, Key, Status},
    },
};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub briefing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<sweep::Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_unavailable: Option<bool>,
    accounts: Vec<Read>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft_limit: Option<NonZeroU32>,
    #[serde(default)]
    links: Vec<Link>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    account: AccountId,
    #[serde(default)]
    drafts: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    primary: Key,
    other: Key,
}

impl Read {
    fn reviewed<'a>(&self, record: &'a CatalogRecord) -> Result<&'a Account> {
        Ok(record
            .catalog
            .accounts
            .iter()
            .find(|a| a.id == self.account && a.health == Health::Available)
            .ok_or(Error::AccessDenied)?)
    }
}

impl Selection {
    pub(super) fn draft_limit(&self) -> usize {
        self.draft_limit.unwrap_or(NonZeroU32::MIN).get() as usize
    }

    pub(super) fn includes(&self, id: &AccountId) -> bool {
        self.accounts.iter().any(|a| &a.account == id)
    }
    pub(super) fn allows_drafts(&self, id: &AccountId) -> bool {
        self.accounts
            .iter()
            .any(|read| &read.account == id && read.drafts)
    }

    pub(super) fn route(
        &self,
        record: &CatalogRecord,
        reader: &str,
        pages: NonZeroU32,
    ) -> Result<(String, String)> {
        if self.accounts.is_empty() || self.accounts.len() > pages.get() as usize {
            return Err(Error::InvalidInput(
                "Budget at least one page per selected account".into(),
            )
            .into());
        }
        let mut accounts = BTreeMap::new();
        for read in &self.accounts {
            if accounts
                .insert(&read.account, (read.reviewed(record)?, read.drafts))
                .is_some()
            {
                return Err(Error::RequestConflict.into());
            }
        }
        if let Some(settings) = self.preparation() {
            if self.briefing == Some(false)
                || self.draft_limit.is_some()
                || !self.links.is_empty()
                || self.accounts.iter().any(|a| a.drafts)
            {
                return Err(Error::InvalidInput(
                    "Preparation requires read-only accounts and no other links".into(),
                )
                .into());
            }
            settings.validate(&accounts)?;
        }
        let mut keys = BTreeSet::new();
        for pair in &self.links {
            for key in [&pair.primary, &pair.other] {
                if !accounts.contains_key(&key.account)
                    || key.id.trim().is_empty()
                    || key.thread.as_ref().is_some_and(|s| s.trim().is_empty())
                    || !keys.insert(key)
                {
                    return Err(Error::InvalidInput(
                        "Link distinct records on selected accounts by exact ID".into(),
                    )
                    .into());
                }
            }
        }
        let mut route = digest(&(reader, &record.scope, &accounts, &self.links))?;
        if self.briefing == Some(true) && !matches!(self.mode, Some(sweep::Mode::Tasks(_))) {
            route = digest(&("briefing", route))?;
        }
        if let Some(mode) = &self.mode {
            if let sweep::Mode::Tasks(settings) = mode {
                if self.draft_limit.is_some()
                    || self.accounts.iter().any(|r| r.drafts)
                    || self.briefing == Some(false)
                {
                    return Err(Error::InvalidInput(
                        "Task sweeps require read-only accounts and an owner briefing".into(),
                    )
                    .into());
                }
                route = digest(&("tasks", route, settings.label_ids()?))?;
            } else {
                route = digest(&(mode, route))?;
            }
        }
        let origins = accounts
            .values()
            .map(|(a, _)| (&a.id, &a.service, &a.configuration, &a.self_identity))
            .collect::<Vec<_>>();
        Ok((route, digest(&(reader, &record.scope, origins))?))
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Cursor {
    Github(Sweep),
    Feeds(FeedCursor),
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct FeedCursor {
    current: feeds::Sweep,
    done: Vec<Listing>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    pages: usize,
    items: Vec<feeds::Entry>,
}

pub(super) enum Progress {
    More(Cursor),
    Complete(Box<Snapshot>),
    Incomplete(&'static str),
}

impl FeedCursor {
    fn account<'a>(&self, record: &'a CatalogRecord, policy: &Policy) -> Result<&'a Account> {
        policy
            .feeds
            .as_ref()
            .and_then(|s| s.accounts.get(self.done.len()))
            .ok_or(Error::AccessDenied)?
            .reviewed(record)
    }
}

impl Cursor {
    pub(super) fn start(policy: &Policy) -> Self {
        if policy.feeds.is_some() {
            Self::Feeds(FeedCursor::default())
        } else {
            Self::Github(Sweep::default())
        }
    }
    pub(super) fn work(
        &self,
        authority: &Authority<'_>,
        grant: &Grant,
        attempt: &SessionId,
        deadline: i64,
    ) -> Result<Value> {
        let mut work = json!({"kind":"read","attempt":attempt,"deadline_ms":deadline,"sweep":self});
        let size = grant.policy.page_items;
        work["query"] = match self {
            Self::Github(sweep) => sweep.query(
                authority.source.ok_or(Error::AccessDenied)?,
                &authority.record,
                attempt.clone(),
                size,
            )?,
            Self::Feeds(sweep) => {
                work["provider"] = json!("feed");
                sweep.current.query(
                    &authority.record.scope,
                    sweep.account(&authority.record, &grant.policy)?,
                    size,
                )?
            }
        };
        Ok(work)
    }
    pub(super) fn accept(
        self,
        pass: &Pass<'_>,
        policy: &Policy,
        status: u16,
        body: &str,
    ) -> Result<Progress> {
        let authority = pass.authority;
        let snapshot = match self {
            Self::Github(mut sweep) => {
                let read = sweep.read(
                    authority.source.ok_or(Error::AccessDenied)?,
                    &authority.record,
                    pass.attempt.clone(),
                    policy.page_items,
                )?;
                let Some(records) = sweep.accept(&read, status, body, pass.now)? else {
                    return Ok(if sweep.pages() >= policy.pages.get() as usize {
                        Progress::Incomplete("incomplete_page_budget")
                    } else {
                        Progress::More(Self::Github(sweep))
                    });
                };
                let open = records
                    .iter()
                    .filter(|r| sweep.is_open(&r.id))
                    .map(|r| r.id.clone())
                    .collect();
                Snapshot::new(records, open, sweep.pages(), pass.now)?
            }
            Self::Feeds(mut sweep) => {
                if status != 200 {
                    return Err(Error::InvalidRecord.into());
                }
                let selected = policy.feeds.as_ref().ok_or(Error::AccessDenied)?;
                let account = sweep.account(&authority.record, policy)?;
                if let Some(items) =
                    sweep
                        .current
                        .accept(pass.scope, account, policy.page_items, body, pass.now)?
                {
                    sweep.done.push(Listing {
                        pages: sweep.current.pages(),
                        items,
                    });
                    sweep.current = feeds::Sweep::default();
                }
                let pages =
                    sweep.current.pages() + sweep.done.iter().map(|s| s.pages).sum::<usize>();
                if sweep.done.len() != selected.accounts.len() {
                    return Ok(if pages >= policy.pages.get() as usize {
                        Progress::Incomplete("incomplete_page_budget")
                    } else {
                        Progress::More(Self::Feeds(sweep))
                    });
                }
                Snapshot::combined(selected, sweep.done, pages, pass)?
            }
        };
        Ok(Progress::Complete(Box::new(snapshot)))
    }
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Intent {
    Answer,
    FollowUp,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Reply {
    pub account: AccountId,
    pub conversation: String,
    pub parent_message: String,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<Box<actions::ReplyEnvelope>>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Pointer {
    pub source_id: String,
    pub account: AccountId,
    pub reference: String,
    pub revision: String,
    pub at_ms: i64,
}

pub(super) struct Snapshot {
    pub preparation: BTreeMap<String, preparation::Proof>,
    pub observations: BTreeMap<String, Vec<Pointer>>,
    pub coverage: Checkpoint,
    pub records: Vec<CompactRecord>,
    pub open: BTreeSet<String>,
    pub linked: BTreeMap<String, CompactRecord>,
    pub inactive: Vec<Value>,
    pub replies: BTreeMap<String, Reply>,
    pub handled: BTreeSet<String>,
    pub evidence: BTreeMap<String, Value>,
}

impl Snapshot {
    pub(super) fn new(
        records: Vec<CompactRecord>,
        open: BTreeSet<String>,
        pages: usize,
        now: i64,
    ) -> Result<Self> {
        let mut fingerprints = BTreeMap::new();
        for item in &records {
            fingerprints.insert(&item.id, digest(item)?);
        }
        let coverage = Checkpoint {
            at_ms: now,
            pages,
            records: records.len(),
            digest: digest(&fingerprints)?,
            combined: None,
        };
        Ok(Self {
            coverage,
            preparation: BTreeMap::new(),
            observations: BTreeMap::new(),
            records,
            open,
            linked: BTreeMap::new(),
            inactive: vec![],
            replies: BTreeMap::new(),
            handled: BTreeSet::new(),
            evidence: BTreeMap::new(),
        })
    }
    fn combined(
        selected: &Selection,
        done: Vec<Listing>,
        pages: usize,
        pass: &Pass<'_>,
    ) -> Result<Self> {
        let mut all = BTreeMap::new();
        let mut by_account = Vec::new();
        for (read, listing) in selected.accounts.iter().zip(done) {
            let account = read.reviewed(&pass.authority.record)?;
            let mut hashes = BTreeMap::new();
            for item in listing.items {
                let key = item.key(&read.account);
                hashes.insert(digest(&key)?, digest(&item)?);
                if all.insert(key, (account, read.drafts, item)).is_some() {
                    return Err(Error::InvalidRecord.into());
                }
            }
            by_account.push(json!({"account":read.account,"pages":listing.pages,"records":hashes.len(),"digest":digest(&hashes)?}));
        }
        let identity = |key: &Key| -> Result<String> {
            let (account, _, _) = all.get(key).ok_or(Error::NotFound)?;
            digest(&(
                &account.service,
                &account.configuration,
                &account.self_identity,
                key,
            ))
        };
        if let Some(settings) = selected.preparation() {
            return settings.project(&all, identity, pass.now, pages);
        }
        let mut observations = BTreeMap::<String, Vec<Pointer>>::new();
        let mut handled = BTreeMap::new();
        let mut records = BTreeMap::new();
        let mut replies = BTreeMap::new();
        let mut summaries = BTreeMap::new();
        for (key, (account, drafts, item)) in &all {
            let id = identity(key)?;
            let mut evidence = json!({"account":key.account,"event":item.event,"at_ms":item.at_ms,"summary":item.summary});
            match &item.event {
                Event::Observation { .. } => continue,
                Event::Work {
                    status: Status::Resolved | Status::Cancelled,
                } => {
                    handled.insert(id.clone(), "inactive");
                }
                Event::Work {
                    status: Status::Open,
                } => {}
                Event::Message {
                    thread,
                    author,
                    in_reply_to,
                } => {
                    let own = author == &account.self_identity;
                    let intent = if own {
                        Intent::FollowUp
                    } else {
                        Intent::Answer
                    };
                    evidence["direction"] = json!(if own { "outbound" } else { "inbound" });
                    if let Some(omitted) = item.omitted {
                        evidence["omitted_quote_boundary"] = json!(omitted);
                    }
                    let mut envelope = None;
                    if *drafts {
                        evidence["draft"] = json!(intent);
                        if let Some(participants) = &item.participants {
                            let resolved = participants.envelope(
                                account,
                                author,
                                &item.revision,
                                item.omitted,
                            )?;
                            evidence["reply_revision"] = json!(digest(&resolved)?);
                            envelope = Some(Box::new(resolved));
                        }
                    }
                    replies.insert(
                        id.clone(),
                        Reply {
                            account: key.account.clone(),
                            conversation: thread.clone(),
                            parent_message: key.id.clone(),
                            intent,
                            envelope,
                        },
                    );
                    if let Some(parent) = in_reply_to {
                        let target = Key {
                            id: parent.clone(),
                            ..key.clone()
                        };
                        if let Some((_, _, prior)) = all.get(&target)
                            && item.at_ms > prior.at_ms
                            && let Event::Message {
                                author: previous, ..
                            } = &prior.event
                            && own != (previous == &account.self_identity)
                        {
                            handled.insert(
                                identity(&target)?,
                                if own {
                                    "answered_by_owner"
                                } else {
                                    "reply_received"
                                },
                            );
                        }
                    }
                }
            }
            evidence["source_id"] = json!(key.id);
            summaries.insert(id.clone(), evidence);
            records.insert(
                id.clone(),
                CompactRecord {
                    id,
                    summary: item.summary.clone(),
                    provenance: vec![item.reference.clone(), item.revision.clone()],
                    omissions: vec!["source body".into()],
                    detail: Detail::Unavailable {
                        reason: "summary only".into(),
                    },
                },
            );
        }
        for (key, (_, _, entry)) in &all {
            let Event::Observation { subject } = &entry.event else {
                continue;
            };
            let parent = identity(subject)?;
            if !replies.contains_key(&parent) {
                return Err(Error::InvalidRecord.into());
            }
            let list = observations.entry(parent.clone()).or_default();
            let pointer = Pointer {
                source_id: key.id.clone(),
                account: key.account.clone(),
                reference: entry.reference.clone(),
                revision: entry.revision.clone(),
                at_ms: entry.at_ms,
            };
            let mut details = json!(&pointer);
            list.push(pointer);
            details["index"] = json!(list.len());
            details["summary"] = json!(entry.summary);
            let summary = summaries.get_mut(&parent).ok_or(Error::InvalidRecord)?;
            if summary.get("observations").is_none() {
                summary["observations"] = json!([]);
            }
            summary["observations"]
                .as_array_mut()
                .ok_or(Error::InvalidRecord)?
                .push(details);
        }
        let mut linked = BTreeMap::new();
        let total = all.len();
        let fingerprint = digest(&(&records, &summaries))?;
        for link in &selected.links {
            let primary = identity(&link.primary)?;
            let other = identity(&link.other)?;
            if !records.contains_key(&primary) {
                return Err(Error::NotFound.into());
            }
            let peer = records.remove(&other).ok_or(Error::NotFound)?;
            if handled.contains_key(&primary) || handled.contains_key(&other) {
                handled
                    .entry(primary.clone())
                    .or_insert("handled_elsewhere");
                handled.entry(other).or_insert("handled_elsewhere");
            }
            linked.insert(primary, peer);
        }
        let open = records
            .keys()
            .filter(|k| !handled.contains_key(*k))
            .cloned()
            .collect();
        let mut snapshot = Self::new(records.into_values().collect(), open, pages, pass.now)?;
        for item in &snapshot.records {
            if let Some(reason) = handled.get(&item.id) {
                snapshot.inactive.push(
                    json!({"id":item.id,"summary":summaries[&item.id],"reason":reason,"linked":linked.get(&item.id).map(|p|&summaries[&p.id])}),
                );
            }
        }
        snapshot.observations = observations;
        snapshot.coverage.records = total;
        snapshot.coverage.digest = fingerprint;
        snapshot.coverage.combined = Some(json!({"accounts":by_account,"withheld":handled}));
        snapshot.evidence = summaries;
        snapshot.linked = linked;
        snapshot.replies = replies;
        snapshot.handled = handled.into_keys().collect();
        Ok(snapshot)
    }
}
