mod briefing;
mod context;
mod history;
use history::Occupied;
mod inbox;
mod judgment;
mod preparation;
mod priority;
pub mod recent;
mod sources;
mod sweep;
use super::*;
use discovery::Discovery;
use records::clock::recurrence::{Calendar, Schedule};
use remorse_runtime::{
    catalog::{CatalogPin, CatalogRecord},
    evidence::{
        CompactRecord,
        github::{Source, Sweep},
    },
    tasks::TaskDetails,
};
use serde::{Deserialize, Serialize};
pub use sources::FeedCursor;
use sources::{Cursor, Progress};
use std::num::NonZeroU32;

pub use super::source::Host;
use super::source::{self, Pin, digest};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "supplied"
    )]
    interval_ms: Option<NonZeroU32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "supplied"
    )]
    schedule: Option<Box<Schedule>>,
    attempts: NonZeroU32,
    timeout_ms: NonZeroU32,
    pages: NonZeroU32,
    page_items: NonZeroU32,
    request_bytes: NonZeroU32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_sessions: Vec<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    feeds: Option<sources::Selection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_sessions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    priorities: Option<Box<priority::Priorities>>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Read,
    Enable {
        revision: u64,
        pin: CatalogPin,
        policy: Policy,
    },
    Mute {
        revision: u64,
        id: String,
    },
    Adopt {
        revision: u64,
        id: TaskId,
        task_revision: u64,
    },
    DismissFinding {
        revision: u64,
        id: String,
    },
    DismissFindings {
        revision: u64,
        ids: Vec<String>,
    },
    Restore {
        revision: u64,
        id: String,
    },
    Pause {
        revision: u64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Control {
        control: Control,
    },
    Poll,
    PollDefault,
    Check {
        attempt: SessionId,
        target: Option<recent::Target>,
    },
    Page {
        attempt: SessionId,
        sweep: Sweep,
        status: u16,
        body: String,
    },
    FeedCatalog(Discovery),
    FeedPage {
        attempt: SessionId,
        sweep: FeedCursor,
        status: u16,
        body: String,
    },
    Unchanged {
        attempt: SessionId,
        recent: Vec<recent::Receipt>,
    },
    Dispatch {
        attempt: SessionId,
        bytes: NonZeroU32,
        #[serde(default)]
        recent: Vec<recent::Receipt>,
    },
    Recheck {
        attempt: SessionId,
    },
    Finish {
        attempt: SessionId,
        report: Value,
    },
    Fail {
        attempt: SessionId,
    },
}

#[derive(Serialize, Deserialize)]
struct Timing {
    earliest_due_ms: i64,
    scheduled_ms: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct Grant {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    renewable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timing: Option<Timing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_of: Option<SessionId>,
    pin: CatalogPin,
    route: String,
    epoch: u64,
    remaining: u32,
    policy: Policy,
}

#[derive(Serialize, Deserialize, Default)]
enum Phase {
    #[default]
    Paused,
    Waiting {
        grant: Grant,
        due: i64,
    },
    Running {
        grant: Grant,
        attempt: SessionId,
        deadline: i64,
        stage: Stage,
    },
    Incomplete,
    Exhausted,
}

#[derive(Serialize, Deserialize)]
enum Stage {
    Discovering {
        recheck: Option<Box<Pending>>,
    },
    Reading {
        digest: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recheck: Option<Box<Pending>>,
    },
    Verified(Pending),
    Ready(Pending),
    Sent(Pending),
}

#[derive(Serialize, Deserialize)]
struct Pending {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    task_groups: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observed_ms: Option<i64>,
    #[serde(default)]
    private_records: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    targets: Vec<recent::Target>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent: Vec<recent::Receipt>,
    context: String,
    candidates: BTreeMap<String, Candidate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    references: Vec<judgment::Evidence>,
}

#[derive(Serialize, Deserialize)]
struct Candidate {
    #[serde(default)]
    inactive: bool,
    task: TaskId,
    url: String,
    updated: String,
    fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linked: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply: Option<sources::Reply>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    observations: Vec<sources::Pointer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    linked_observations: Vec<sources::Pointer>,
}

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    at_ms: i64,
    pages: usize,
    records: usize,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    combined: Option<Value>,
}

#[derive(Serialize, Deserialize)]
struct Deferred {
    fingerprint: String,
    task: TaskId,
    revision: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    revision: u64,
    phase: Phase,
    attempts: u64,
    requests: u64,
    route: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    priority: Option<Box<Value>>,
    coverage: Option<Checkpoint>,
    reviewed: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prior: BTreeMap<String, judgment::Prior>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    covered: BTreeMap<String, judgment::Evidence>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    revisit: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    deferred: BTreeMap<String, Deferred>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    suggestions: BTreeMap<String, sweep::Suggestion>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    drafts: BTreeMap<String, SessionId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    draft_checks: BTreeMap<String, judgment::DraftCheck>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    preparation: BTreeMap<String, preparation::Proof>,
    #[serde(default)]
    inbox: inbox::Inbox,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    findings: BTreeMap<String, judgment::Finding>,
    #[serde(default)]
    last_completed_ms: Option<i64>,
    #[serde(default)]
    completed_digest: Option<String>,
    last: Option<Value>,
    handoff: Option<Value>,
}

impl State {
    fn occurrence(&self) -> Option<Value> {
        let Phase::Running {
            attempt,
            stage,
            grant,
            ..
        } = &self.phase
        else {
            return None;
        };
        let stage = match stage {
            Stage::Discovering { recheck: None } => "discovering",
            Stage::Discovering { recheck: Some(_) } => "rediscovering",
            Stage::Reading { recheck: None, .. } => "reading",
            Stage::Reading {
                recheck: Some(_), ..
            } => "rechecking",
            Stage::Verified(_) => "sources_verified",
            Stage::Ready(_) => "ready",
            Stage::Sent(_) => "request_reserved",
        };
        let mut occurrence = json!({"attempt":attempt,"number":self.attempts,"stage":stage});
        if let Some(timing) = &grant.timing {
            occurrence["timing"] = json!(timing);
        }
        Some(occurrence)
    }

    fn follow_ups(&self) -> impl Iterator<Item = i64> + '_ {
        self.revisit.values().copied().chain(
            self.suggestions
                .values()
                .filter(|s| self.route.as_ref() == Some(&s.route))
                .flat_map(sweep::Suggestion::times),
        )
    }

    fn status(&self) -> Value {
        let (status, alarm, grant) = match &self.phase {
            Phase::Paused => ("paused", None, None),
            Phase::Incomplete => ("incomplete", None, None),
            Phase::Exhausted => ("exhausted", None, None),
            Phase::Waiting { due, grant } => ("scheduled", Some(*due), Some(grant)),
            Phase::Running {
                deadline, grant, ..
            } => ("running", Some(*deadline), Some(grant)),
        };
        json!({
            "status":status, "revision":self.revision, "alarm_ms":alarm, "grant":grant,
            "attempts":self.attempts, "requests":self.requests, "current":self.occurrence(),
            "follow_ups":{"waiting":self.follow_ups().count(),"earliest_ms":self.follow_ups().min()},
            "suggestions":self.suggestions,
            "findings":self.findings, "inbox":self.inbox.active, "muted":self.inbox.muted, "last_completed_ms":self.last_completed_ms,
            "coverage":self.coverage, "last":self.last, "handoff":self.handoff
        })
    }

    fn dismiss_findings(&mut self, revision: u64, ids: &[String]) -> Result<()> {
        const MAX_REVIEW_ITEMS: usize = 200;
        if revision != self.revision || matches!(self.phase, Phase::Running { .. }) {
            return Err(Error::RevisionConflict.into());
        }
        if ids.is_empty() || ids.len() > MAX_REVIEW_ITEMS {
            return Err(Error::InvalidInput("select one to 200 findings".into()).into());
        }
        for id in ids {
            self.findings.remove(id).ok_or(Error::NotFound)?;
        }
        Ok(())
    }

    fn stop(&mut self, now: i64, reason: &str) {
        self.last = Some(json!({"at_ms":now,"outcome":"incomplete","reason":reason}));
        self.phase = Phase::Incomplete;
    }

    fn unavailable(
        &mut self,
        now: i64,
        cadence: &Cadence,
        mut grant: Grant,
        attempt: SessionId,
    ) -> Result<()> {
        self.stop(now, "reader_unavailable");
        if grant.renewable {
            grant.retry_of = None;
            grant.timing = None;
            if grant.remaining == 0 {
                grant.remaining = grant.policy.attempts.get();
            }
            self.phase = Phase::Waiting {
                due: cadence.after(now)?,
                grant,
            };
        } else if grant.remaining > 0
            && grant.retry_of.is_none()
            && grant
                .policy
                .feeds
                .as_ref()
                .is_some_and(|f| f.retry_unavailable == Some(true))
        {
            grant.retry_of = Some(attempt);
            grant.timing = None;
            self.phase = Phase::Waiting {
                due: cadence.after(now)?,
                grant,
            };
        }
        Ok(())
    }

    fn complete(
        &mut self,
        grant: Grant,
        now: i64,
        cadence: &Cadence,
        outcome: &str,
        task: Option<&TaskId>,
    ) -> Result<()> {
        let mut grant = grant;
        grant.retry_of = None;
        grant.timing = None;
        self.last_completed_ms = Some(now);
        self.completed_digest = self.coverage.as_ref().map(|c| c.digest.clone());
        self.last = Some(json!({"at_ms":now,"outcome":outcome,"task":task}));
        if grant.renewable && grant.remaining == 0 {
            grant.remaining = grant.policy.attempts.get();
        }
        self.phase = if grant.remaining == 0 {
            Phase::Exhausted
        } else {
            Phase::Waiting {
                due: cadence.after(now)?,
                grant,
            }
        };
        Ok(())
    }
}

fn supplied<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

enum Cadence {
    Interval(NonZeroU32),
    Local(Box<Calendar>),
}

impl Cadence {
    fn after(&self, now: i64) -> Result<i64> {
        Ok(match self {
            Self::Interval(interval) => now
                .checked_add(i64::from(interval.get()))
                .ok_or(Error::InvalidRecord)?,
            Self::Local(calendar) => calendar.after(now)?,
        })
    }
}

struct Authority<'a> {
    cadence: Cadence,
    priority: Option<priority::Selected>,
    source: Option<&'a Source>,
    origins: Option<String>,
    record: CatalogRecord,
    captures_pending: bool,
    endorsed: std::collections::BTreeSet<String>,
    timeout_ms: NonZeroU32,
    epoch: u64,
    route: String,
}

impl Authority<'_> {
    fn check(&self, grant: &Grant) -> Result<()> {
        if grant.route != self.route
            || grant.policy.timeout_ms > self.timeout_ms
            || grant.epoch != self.epoch
            || grant.pin != self.record.pin()?
        {
            return Err(Error::AccessDenied.into());
        }

        Ok(())
    }
}

impl Team {
    async fn attention_authority<'a>(
        &self,
        scope: &Scope,
        host: &'a Host,
        policy: &Policy,
    ) -> Result<Authority<'a>> {
        let (record, records) = self.reviewed_catalog(scope, host).await?;
        let (source, route, origins) = if let Some(selection) = &policy.feeds {
            let reader = host
                .reader
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or(Error::AccessDenied)?;
            let (route, origins) = selection.route(&record, reader, policy.pages)?;
            (None, route, Some(origins))
        } else {
            let source = host.source.as_ref().ok_or(Error::AccessDenied)?;
            source.reviewed(&record)?;
            (Some(source), digest(source)?, None)
        };
        if !records.attention_enabled {
            return Err(Error::AccessDenied.into());
        }
        let cadence = match (policy.interval_ms, &policy.schedule) {
            (Some(interval), None) => Cadence::Interval(interval),
            (None, Some(schedule)) => {
                Cadence::Local(Box::new(schedule.confirmed(&*self.sql, scope).await?))
            }
            _ => {
                return Err(Error::InvalidInput(
                    "Supply either interval_ms or a confirmed schedule".into(),
                )
                .into());
            }
        };
        Ok(Authority {
            cadence,
            priority: policy.priority(self, scope).await?,
            origins,
            source,
            record,
            route,
            timeout_ms: host.timeout_ms,
            epoch: records.attention_epoch,
            captures_pending: records.pending_captures() != 0,
            endorsed: records.endorsements.into_keys().collect(),
        })
    }

    pub async fn attention(
        &self,
        principal: &PrincipalId,
        now: i64,
        host: Host,
        command: Command,
    ) -> Result<Value> {
        let scope = self.scheduler_scope(principal).await?;
        let mut raw: Value = source::load(self, &scope).await?;
        let mut state: State = if raw.is_null() {
            State::default()
        } else {
            if ["Running", "Waiting"].iter().any(|phase| {
                raw["phase"][phase]["grant"]["policy"]
                    .get("linear")
                    .is_some()
            }) {
                raw["phase"] = json!("Incomplete");
                raw["last"] = json!({"outcome":"incomplete","reason":"retired_source_grant"});
            }
            serde_json::from_value(raw)?
        };
        let occurrence = state.occurrence();
        let mut work = None;
        let mut writes = source::Writes::default();
        match command {
            Command::Control {
                control: Control::Read,
            } => {
                self.refresh_suggestions(&scope, &mut state).await?;
                let mut reply = state.visible(self, &scope, now).await;
                if let Some(task) = reply["handoff"]["task"].as_str() {
                    let current = self.attention_context(&scope, now).await?;
                    let tasks = current["tasks"].as_array().ok_or(Error::InvalidRecord)?;
                    let actions = current["actions"].as_array().ok_or(Error::InvalidRecord)?;
                    let ids = reply["handoff"]["tasks"].as_array();
                    let included =
                        |id: &Value| id == task || ids.is_some_and(|list| list.contains(id));
                    reply["execution"] = json!({
                        "tasks":tasks.iter().filter(|t|included(&t["id"])).collect::<Vec<_>>(),
                        "task":tasks.iter().find(|t| t["id"] == task),
                        "actions":actions.iter().filter(|a| included(&a["task"])).collect::<Vec<_>>()
                    });
                }
                let handoff = &reply["handoff"];
                if !handoff["action"].is_null() {
                    let store = actions::ActionStore::open(self.sql.clone())
                        .await?
                        .scoped(scope.clone());
                    let ids = match handoff.get("actions") {
                        Some(ids) => serde_json::from_value::<Vec<ActionId>>(ids.clone())?,
                        None => vec![serde_json::from_value(handoff["action"].clone())?],
                    };
                    let mut rows = vec![];
                    for id in ids {
                        let action = store.read(&id).await?;
                        rows.push(json!({"id":id,"revision":action.revision,"status":action.state.label()}));
                    }
                    reply["execution"] = json!({"task":null,"actions":rows});
                }
                return Ok(reply);
            }
            Command::Control {
                control: op @ (Control::Mute { .. } | Control::Restore { .. }),
            } => {
                let (revision, id, mute) = match op {
                    Control::Mute { revision, id } => (revision, id, true),
                    Control::Restore { revision, id } => (revision, id, false),
                    _ => return Err(Error::InvalidRecord.into()),
                };
                if revision != state.revision || matches!(state.phase, Phase::Running { .. }) {
                    return Err(Error::RevisionConflict.into());
                }
                if mute {
                    state.inbox.active.remove(&id).ok_or(Error::NotFound)?;
                    state.inbox.muted.insert(id);
                } else {
                    if !state.inbox.muted.remove(&id) {
                        return Err(Error::NotFound.into());
                    }
                    state.inbox.restore(&id);
                    state.reviewed.remove(&id);
                }
            }
            Command::Control {
                control:
                    Control::Adopt {
                        revision,
                        id,
                        task_revision,
                    },
            } => {
                if revision != state.revision || matches!(state.phase, Phase::Running { .. }) {
                    return Err(Error::RevisionConflict.into());
                }
                let key = state
                    .suggestions
                    .iter()
                    .find(|(_, s)| s.id == id && s.revision == task_revision)
                    .map(|(k, _)| k.clone())
                    .ok_or(Error::RevisionConflict)?;
                writes.tasks.push(
                    crate::task::stage_adoption(
                        &self.policy,
                        self.sql.clone(),
                        &scope,
                        &id,
                        task_revision,
                    )
                    .await?,
                );
                state.suggestions.remove(&key);
                state.revisit.remove(&key);
            }
            Command::Control {
                control: Control::DismissFinding { revision, id },
            } => state.dismiss_findings(revision, &[id])?,
            Command::Control {
                control: Control::DismissFindings { revision, ids },
            } => state.dismiss_findings(revision, &ids)?,
            Command::Control {
                control: Control::Pause { revision },
            } => {
                if revision != state.revision {
                    return Err(Error::RevisionConflict.into());
                }
                if matches!(state.phase, Phase::Running { .. }) {
                    state.stop(now, "paused_during_attempt")
                }
                state.phase = Phase::Paused;
            }
            Command::Control {
                control:
                    Control::Enable {
                        revision,
                        pin,
                        policy,
                    },
            } => {
                if revision != state.revision
                    || matches!(state.phase, Phase::Running { .. } | Phase::Waiting { .. })
                {
                    return Err(Error::RevisionConflict.into());
                }
                let authority = self.attention_authority(&scope, &host, &policy).await?;
                if pin != authority.record.pin()?
                    || policy.timeout_ms > host.timeout_ms
                    || policy.timeout_ms.get() > i32::MAX as u32
                    || (policy.review_sessions == Some(true)
                        && (policy.feeds.is_none() || policy.recent_sessions.is_empty()))
                    || ((policy.task_mode().is_some() || policy.preparation().is_some())
                        && !policy.recent_sessions.is_empty())
                    || (policy.feeds.is_none() && policy.page_items.get() > 100)
                    || policy.request_bytes.get() as usize > self.policy.request_bytes.get()
                {
                    return Err(Error::InvalidInput(
                        "Check attention limits and reviewed catalog pin".into(),
                    )
                    .into());
                }

                self.attention_targets(&scope, &pin, &policy).await?;
                if let Some(settings) = policy.preparation() {
                    settings.authorize(self, &scope).await?;
                }
                let reset = state.route.as_ref() != Some(&authority.route);
                let priority = authority.priority.map(|rule| Box::new(rule.receipt));
                let reconsider = reset || state.priority != priority;
                state.inbox.select(&policy, reconsider);
                if reconsider {
                    state.priority = priority;
                    state.reviewed.clear();
                    state.prior.clear();
                }
                if reset {
                    state.last_completed_ms = None;
                    state.completed_digest = None;
                    state.coverage = None;
                    state.findings.clear();
                    state.preparation.clear();
                    state.covered.clear();
                    state.revisit.clear();
                    state.deferred.clear();

                    state.last = None;
                    state.handoff = None;
                    state.route = Some(authority.route.clone());
                }
                state.phase = Phase::Waiting {
                    grant: Grant {
                        renewable: false,
                        timing: None,
                        retry_of: None,
                        pin,
                        route: authority.route,
                        epoch: authority.epoch,
                        remaining: policy.attempts.get(),
                        policy,
                    },
                    due: now,
                };
            }
            Command::Poll | Command::PollDefault => match std::mem::take(&mut state.phase) {
                Phase::Waiting { mut grant, due } if now >= due => {
                    if let Ok(authority) =
                        self.attention_authority(&scope, &host, &grant.policy).await
                        && authority.check(&grant).is_ok()
                    {
                        if authority.captures_pending {
                            let store = records::RecordStore::open(
                                self.sql.clone(),
                                scope.clone(),
                                authority.record.account.clone(),
                                self.policy.state_bytes,
                            )
                            .await?;
                            Box::pin(store.sweep_captures(now)).await?;
                        }
                        if let Cadence::Local(calendar) = &authority.cadence {
                            let latest = calendar.latest(now)?;
                            grant.timing = Some(Timing {
                                earliest_due_ms: due,
                                scheduled_ms: (latest >= due).then_some(latest),
                            });
                        }
                        let attempt = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
                        let deadline = now
                            .checked_add(i64::from(grant.policy.timeout_ms.get()))
                            .ok_or(Error::InvalidRecord)?;
                        let sweep = Cursor::start(&grant.policy);
                        grant.renewable = matches!(command, Command::PollDefault);
                        grant.remaining =
                            grant.remaining.checked_sub(1).ok_or(Error::InvalidRecord)?;
                        state.attempts =
                            state.attempts.checked_add(1).ok_or(Error::InvalidRecord)?;
                        let stage = if grant.policy.feeds.is_some() {
                            work = Some(Discovery::request(&scope, &attempt, deadline, false));
                            Stage::Discovering { recheck: None }
                        } else {
                            work = Some(sweep.work(&authority, &grant, &attempt, deadline)?);
                            Stage::Reading {
                                digest: digest(&sweep)?,
                                recheck: None,
                            }
                        };
                        state.phase = Phase::Running {
                            grant,
                            attempt,
                            deadline,
                            stage,
                        };
                    } else {
                        state.stop(now, "authority_changed")
                    }
                }
                Phase::Running { deadline, .. } if now >= deadline => {
                    state.stop(now, "expired_without_confirmation")
                }
                other => {
                    state.phase = other;
                    return Ok(state.visible(self, &scope, now).await);
                }
            },
            other => {
                let Phase::Running {
                    grant,
                    attempt,
                    deadline,
                    stage,
                } = std::mem::take(&mut state.phase)
                else {
                    return Err(Error::RevisionConflict.into());
                };
                let id = match &other {
                    Command::FeedCatalog(discovery) => &discovery.attempt,
                    Command::Check { attempt, .. }
                    | Command::Page { attempt, .. }
                    | Command::FeedPage { attempt, .. }
                    | Command::Unchanged { attempt, .. }
                    | Command::Dispatch { attempt, .. }
                    | Command::Recheck { attempt }
                    | Command::Finish { attempt, .. }
                    | Command::Fail { attempt } => attempt,
                    _ => return Err(Error::AccessDenied.into()),
                };
                if &attempt != id {
                    return Err(Error::RevisionConflict.into());
                }
                if matches!(other, Command::Fail { .. }) || now >= deadline {
                    state.stop(now, "unconfirmed_attempt");
                } else {
                    let authority = self
                        .attention_authority(&scope, &host, &grant.policy)
                        .await?;
                    authority.check(&grant)?;
                    if !matches!(
                        &stage,
                        Stage::Reading { recheck: None, .. } | Stage::Discovering { recheck: None }
                    ) {
                        state.verify_preparation(self, &scope, now).await?;
                    }
                    match (other, stage) {
                        (Command::Check { target, .. }, stage) => {
                            if let Some(target) = target
                                && !matches!(&stage, Stage::Ready(pending) | Stage::Sent(pending) | Stage::Verified(pending) if pending.targets.contains(&target))
                            {
                                return Err(Error::AccessDenied.into());
                            }
                            if let Stage::Ready(pending)
                            | Stage::Sent(pending)
                            | Stage::Verified(pending) = stage
                                && digest(&self.attention_context(&scope, now).await?)?
                                    != pending.context
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            return Ok(json!({"authorized":true}));
                        }
                        (Command::Recheck { .. }, Stage::Sent(pending))
                            if grant.policy.feeds.is_some() =>
                        {
                            if digest(&self.attention_context(&scope, now).await?)?
                                != pending.context
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            work = Some(Discovery::request(&scope, &attempt, deadline, true));
                            state.phase = Phase::Running {
                                grant,
                                attempt,
                                deadline,
                                stage: Stage::Discovering {
                                    recheck: Some(Box::new(pending)),
                                },
                            };
                        }
                        (Command::FeedCatalog(discovery), Stage::Discovering { recheck })
                            if discovery.recheck == recheck.is_some() =>
                        {
                            let feeds = grant.policy.feeds.as_ref().ok_or(Error::AccessDenied)?;
                            let selected = authority
                                .record
                                .catalog
                                .accounts
                                .iter()
                                .filter(|a| feeds.includes(&a.id));
                            match discovery.verify(
                                &scope,
                                &host.execution,
                                selected,
                                self.policy.request_bytes.get(),
                            ) {
                                Err(reason) => {
                                    state.stop(now, "catalog_declined");
                                    state.last.as_mut().ok_or(Error::InvalidRecord)?["catalog"] =
                                        json!(reason);
                                }
                                Ok(()) => {
                                    let sweep = Cursor::start(&grant.policy);
                                    work =
                                        Some(sweep.work(&authority, &grant, &attempt, deadline)?);
                                    state.phase = Phase::Running {
                                        grant,
                                        attempt,
                                        deadline,
                                        stage: Stage::Reading {
                                            digest: digest(&sweep)?,
                                            recheck,
                                        },
                                    };
                                }
                            }
                        }
                        (
                            page,
                            Stage::Reading {
                                digest: expected,
                                recheck,
                            },
                        ) => {
                            let (sweep, status, body) = match page {
                                Command::Page {
                                    sweep,
                                    status,
                                    body,
                                    ..
                                } => (Cursor::Github(sweep), status, body),
                                Command::FeedPage {
                                    sweep,
                                    status,
                                    body,
                                    ..
                                } => (Cursor::Feeds(sweep), status, body),
                                _ => return Err(Error::AccessDenied.into()),
                            };
                            if digest(&sweep)? != expected
                                || body.len() > self.policy.request_bytes.get()
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            let pass = Pass {
                                scope: &scope,
                                authority: &authority,
                                attempt: &attempt,
                                now,
                                deadline,
                            };
                            match sweep.accept(&pass, &grant.policy, status, &body) {
                                Err(_)
                                    if recheck.is_none()
                                        && matches!(status, 502..=504)
                                        && grant.policy.feeds.is_some() =>
                                {
                                    state.unavailable(now, &authority.cadence, grant, attempt)?
                                }
                                Err(_) => state.stop(now, "unavailable_or_inconsistent_source"),
                                Ok(Progress::Incomplete(reason)) => state.stop(now, reason),
                                Ok(Progress::More(next)) => {
                                    work = Some(next.work(&authority, &grant, &attempt, deadline)?);
                                    state.phase = Phase::Running {
                                        grant,
                                        attempt,
                                        deadline,
                                        stage: Stage::Reading {
                                            digest: digest(&next)?,
                                            recheck,
                                        },
                                    };
                                }
                                Ok(Progress::Complete(snapshot)) => {
                                    if let Some(pending) = recheck {
                                        let previous =
                                            state.coverage.as_ref().ok_or(Error::InvalidRecord)?;
                                        if snapshot.coverage.digest != previous.digest {
                                            state.stop(now, "source_changed_during_review");
                                        } else {
                                            state.coverage = Some(snapshot.coverage);
                                            state.phase = Phase::Running {
                                                grant,
                                                attempt,
                                                deadline,
                                                stage: Stage::Verified(*pending),
                                            };
                                        }
                                    } else if let Some((pending, dispatch)) = self
                                        .prepare_attention(&mut state, &pass, &grant, *snapshot)
                                        .await?
                                    {
                                        work = Some(dispatch);
                                        state.phase = Phase::Running {
                                            grant,
                                            attempt,
                                            deadline,
                                            stage: Stage::Ready(pending),
                                        };
                                    } else {
                                        state.complete(
                                            grant,
                                            now,
                                            &authority.cadence,
                                            "quiet",
                                            None,
                                        )?;
                                    }
                                }
                            }
                        }
                        (Command::Unchanged { recent, .. }, Stage::Ready(mut pending))
                            if grant.policy.review_sessions == Some(true)
                                && pending.candidates.is_empty() =>
                        {
                            recent::check_receipts(&pending.targets, &recent)?;
                            pending.recent = recent;
                            if !pending.session_changes(&state, &grant.policy).is_empty()
                                || digest(&self.attention_context(&scope, now).await?)?
                                    != pending.context
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            state.complete(grant, now, &authority.cadence, "quiet", None)?;
                        }
                        (Command::Dispatch { bytes, recent, .. }, Stage::Ready(mut pending))
                            if bytes <= grant.policy.request_bytes =>
                        {
                            if digest(&self.attention_context(&scope, now).await?)?
                                != pending.context
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            recent::check_receipts(&pending.targets, &recent)?;
                            pending.recent = recent;
                            if pending.candidates.is_empty()
                                && pending.session_changes(&state, &grant.policy).is_empty()
                            {
                                return Err(Error::InvalidRecord.into());
                            }
                            state.requests =
                                state.requests.checked_add(1).ok_or(Error::InvalidRecord)?;
                            state.phase = Phase::Running {
                                grant,
                                attempt,
                                deadline,
                                stage: Stage::Sent(pending),
                            };
                        }
                        (Command::Finish { report, .. }, stage) => {
                            let pending = match stage {
                                Stage::Sent(pending) if grant.policy.feeds.is_none() => pending,
                                Stage::Verified(pending) if grant.policy.feeds.is_some() => pending,
                                _ => return Err(Error::AccessDenied.into()),
                            };
                            let pass = Pass {
                                scope: &scope,
                                authority: &authority,
                                attempt: &attempt,
                                now,
                                deadline,
                            };
                            let recent =
                                (!pending.recent.is_empty()).then(|| json!(&pending.recent));
                            writes = self
                                .finish_attention(&mut state, &pass, grant, pending, report)
                                .await?;
                            if let Some(priority) = &authority.priority {
                                priority.guard(&mut writes)?;
                                state.last.as_mut().ok_or(Error::InvalidRecord)?["priority"] =
                                    priority.receipt.clone();
                            }
                            if let Some(recent) = recent {
                                state.last.as_mut().ok_or(Error::InvalidRecord)?["recent_sessions"] =
                                    recent;
                            }
                        }
                        _ => return Err(Error::AccessDenied.into()),
                    }
                }
            }
        }
        let mut result = None;
        state.revision = state.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        if let Some(occurrence) = occurrence
            && !matches!(state.phase, Phase::Running { .. })
        {
            let waiting = state.follow_ups().count();
            let last = state.last.as_mut().ok_or(Error::InvalidRecord)?;
            last["occurrence"] = occurrence;
            result = Some(AttentionResult {
                revision: state.revision,
                at_ms: now,
                outcome: serde_json::from_value(last["outcome"].clone())?,
                drafts: last["actions"].as_array().map_or(0, Vec::len),
                waiting,
            });
            if !last["task"].is_null() || !last["action"].is_null() {
                state.handoff = Some(last.clone());
            }
        }
        source::save_review(self, &scope, state.revision, &state, &writes, result).await?;
        let mut reply = state.visible(self, &scope, now).await;
        reply["work"] = json!(work);
        Ok(reply)
    }
}

struct Pass<'a> {
    scope: &'a Scope,
    authority: &'a Authority<'a>,
    attempt: &'a SessionId,
    now: i64,
    deadline: i64,
}
