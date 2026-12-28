mod input;
mod listing;
mod plan;
pub use listing::Page;
pub use plan::Plan;
pub mod retention;
mod runs;
use super::*;
use crate::Result;
use discovery::Discovery;
use input::{Context, Cursor};
use records::clock::recurrence::{Calendar, Schedule};
use remorse_runtime::{
    catalog::{CatalogPin, ExecutionProfile},
    procedures::Procedure,
};
use runs::{Attempt, Outcome, Stage};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub project: ProjectId,
    pub execution: ExecutionProfile,
    pub timeout_ms: NonZeroU32,
    pub request_bytes: NonZeroU32,
    pub max_tokens: NonZeroU32,
    pub reader: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    procedure: ProcedureId,
    expected: Revision,
    pin: CatalogPin,
    instruction: String,
    schedule: Schedule,
    accounts: Vec<AccountId>,
    memory: Vec<source::Pin>,
    budget: Budget,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    runs: NonZeroU32,
    timeout_ms: NonZeroU32,
    request_bytes: NonZeroU32,
    max_tokens: NonZeroU32,
    pages: u32,
    page_items: NonZeroU32,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Read {},
    Run {
        number: NonZeroU32,
    },
    Retention {
        command: retention::Command,
    },
    Preview {
        revision: u64,
        assignment: Box<Assignment>,
    },
    Approve {
        revision: u64,
        proof: String,
    },
    Pause {
        revision: u64,
    },
    Revoke {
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
    Check {
        attempt: SessionId,
    },
    FeedCatalog(Discovery),
    FeedPage {
        attempt: SessionId,
        sweep: Box<Cursor>,
        status: u16,
        body: String,
    },
    Dispatch {
        attempt: SessionId,
        bytes: NonZeroU32,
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
#[serde(rename_all = "snake_case")]
enum Warning {
    HighFrequency,
    Frequent,
}

fn warning([first, second, _]: [i64; 3]) -> Option<Warning> {
    const HOUR: i64 = 3_600_000;
    match second - first {
        ms if ms < 4 * HOUR => Some(Warning::HighFrequency),
        ms if ms < 24 * HOUR => Some(Warning::Frequent),
        _ => None,
    }
}

#[derive(Serialize, Deserialize)]
struct Review {
    assignment: Box<Assignment>,
    execution: ExecutionProfile,
    route: String,
    dates: [i64; 3],
    local: [String; 3],
    warning: Option<Warning>,
    proof: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Phase {
    #[default]
    Empty,
    Preview {
        review: Box<Review>,
    },
    Scheduled {
        grant: Box<Grant>,
        due_ms: i64,
    },
    Running {
        grant: Box<Grant>,
        active: Box<Attempt>,
    },
    Paused {
        review: Box<Review>,
    },
    Blocked {
        review: Box<Review>,
    },
    Exhausted {
        review: Box<Review>,
    },
    Revoked,
}

#[derive(Serialize, Deserialize)]
struct Grant {
    review: Box<Review>,
    remaining: u32,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<SessionId>,
    revision: u64,
    runs: u32,
    last_due_ms: Option<i64>,
    last: Option<listing::Last>,
    phase: Phase,
}

impl State {
    fn expect(&self, revision: u64) -> Result<()> {
        if self.revision != revision || matches!(self.phase, Phase::Revoked) {
            return Err(Error::RevisionConflict.into());
        }
        Ok(())
    }
    fn visible(&self) -> Value {
        let alarm = match &self.phase {
            Phase::Scheduled { due_ms, .. } => Some(*due_ms),
            Phase::Running { active, .. } => Some(active.deadline_ms),
            _ => None,
        };
        let mut view = json!(self.phase);
        view["revision"] = json!(self.revision);
        view["runs"] = json!(self.runs);
        view["last"] = json!(self.last);
        view["alarm_ms"] = json!(alarm);
        view
    }
    fn dates(&self, calendar: &Calendar, now: i64) -> Result<[i64; 3]> {
        let mut dates = calendar.preview(now)?;
        if let Some(last) = self.last_due_ms
            && dates[0] <= last
        {
            dates[0] = calendar.after(last)?;
            dates[1] = calendar.after(dates[0])?;
            dates[2] = calendar.after(dates[1])?;
        }
        Ok(dates)
    }
}

impl Team {
    pub async fn standing(
        &self,
        principal: &PrincipalId,
        id: TaskId,
        now: i64,
        host: Host,
        command: Command,
    ) -> Result<Value> {
        self.standing_from(principal, id, now, host, command, None)
            .await
    }

    async fn standing_from(
        &self,
        principal: &PrincipalId,
        id: TaskId,
        now: i64,
        host: Host,
        command: Command,
        origin: Option<&SessionId>,
    ) -> Result<Value> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        if !matches!(self.admission, Admission::Hosted)
            || scope.project() != &host.project
            || now < 0
        {
            return Err(Error::AccessDenied.into());
        }
        let key = ("standing", &scope, &id);
        let mut state: State = source::load(self, &key).await?;
        let mut work = None;
        let mut writes = source::Writes::default();
        let context = Context {
            team: self,
            scope: &scope,
            host: &host,
            member_revision: (principal != &org.owner).then_some(org.revision),
        };
        let mut closed = None;
        let mut update = |active: Box<Attempt>, grant: Box<Grant>, result: Outcome| {
            closed = Some(active.receipt(&id, &grant.review, now, result));
            grant.review
        };
        match command {
            Command::Control { control } => match control {
                Control::Read {} => return Ok(state.visible()),
                Control::Retention { command } => {
                    return Box::pin(retention::handle(
                        self,
                        &scope,
                        &id,
                        &state,
                        org.revision,
                        command,
                    ))
                    .await;
                }
                Control::Run { number } => {
                    if number.get() > state.runs {
                        return Err(Error::NotFound.into());
                    }
                    if let Phase::Running { active, .. } = &state.phase
                        && number.get() == state.runs
                    {
                        return Ok(json!({"status":"running","active":active}));
                    }
                    let result: Value =
                        source::load(self, &("occurrence", &scope, &id, number)).await?;
                    if result.is_null() {
                        return Err(Error::NotFound.into());
                    }
                    return Ok(result);
                }
                Control::Preview {
                    revision,
                    assignment,
                } => {
                    state.expect(revision)?;
                    if matches!(state.phase, Phase::Scheduled { .. } | Phase::Running { .. }) {
                        return Err(Error::RevisionConflict.into());
                    }
                    let input = context.inspect(&assignment).await?;
                    let dates = state.dates(&input.calendar, now)?;
                    input.prompt(&assignment, dates[0], &[])?;
                    let [first, second, third] = dates;
                    let local = [
                        input.calendar.local(first)?,
                        input.calendar.local(second)?,
                        input.calendar.local(third)?,
                    ];
                    let route = input.route;
                    let proof = source::digest(&(&key, revision, &assignment, &route, dates))?;
                    let review = Box::new(Review {
                        assignment,
                        route,
                        dates,
                        local,
                        warning: warning(dates),
                        proof,
                        execution: host.execution.clone(),
                    });
                    state.origin = origin.cloned();
                    state.phase = Phase::Preview { review };
                }
                Control::Approve { revision, proof } => {
                    state.expect(revision)?;
                    let Phase::Preview { review } = &state.phase else {
                        return Err(Error::RevisionConflict.into());
                    };
                    let input = context.validate(review).await?;
                    if review.proof != proof || review.dates != state.dates(&input.calendar, now)? {
                        return Err(Error::RevisionConflict.into());
                    }
                    let Phase::Preview { review } = state.phase else {
                        return Err(Error::InvalidRecord.into());
                    };
                    let due_ms = review.dates[0];
                    let remaining = review.assignment.budget.runs.get();
                    state.phase = Phase::Scheduled {
                        grant: Box::new(Grant { review, remaining }),
                        due_ms,
                    };
                }
                Control::Pause { revision } => {
                    state.expect(revision)?;
                    let review = match state.phase {
                        Phase::Scheduled { grant, .. } => grant.review,
                        Phase::Running { active, grant } => update(active, grant, Outcome::Stopped),
                        _ => return Err(Error::RevisionConflict.into()),
                    };
                    state.phase = Phase::Paused { review };
                }
                Control::Revoke { revision } => {
                    state.expect(revision)?;
                    if let Phase::Running { active, grant } = state.phase {
                        update(active, grant, Outcome::Stopped);
                    }
                    state.phase = Phase::Revoked;
                }
            },
            Command::Poll => match state.phase {
                Phase::Running { active, grant } if now >= active.deadline_ms => {
                    let review = update(active, grant, Outcome::Interrupted);
                    state.phase = Phase::Blocked { review };
                }
                Phase::Scheduled { mut grant, due_ms } if now >= due_ms => {
                    match context.validate(&grant.review).await {
                        Err(_) => {
                            state.phase = Phase::Blocked {
                                review: grant.review,
                            }
                        }
                        Ok(input) => {
                            let scheduled_ms = input.calendar.latest(now)?;
                            if scheduled_ms < due_ms
                                || state.last_due_ms.is_some_and(|t| t >= scheduled_ms)
                            {
                                return Err(Error::RevisionConflict.into());
                            }
                            grant.remaining =
                                grant.remaining.checked_sub(1).ok_or(Error::InvalidRecord)?;
                            state.runs = state.runs.checked_add(1).ok_or(Error::InvalidRecord)?;
                            let mut active = Box::new(Attempt::new(
                                &grant.review,
                                now,
                                scheduled_ms,
                                due_ms,
                                state.runs,
                            )?);
                            state.last_due_ms = Some(scheduled_ms);
                            let first = if input.accounts.is_empty() {
                                input.work(&grant.review.assignment, &mut active, Cursor::default())
                            } else {
                                active.stage = Stage::Discovering;
                                Ok(Discovery::request(
                                    &scope,
                                    &active.attempt,
                                    active.deadline_ms,
                                    false,
                                ))
                            };
                            match first {
                                Ok(next) => {
                                    work = Some(next);
                                    state.phase = Phase::Running { grant, active };
                                }
                                Err(_) => {
                                    let review = update(active, grant, Outcome::Interrupted);
                                    state.phase = Phase::Blocked { review };
                                }
                            }
                        }
                    }
                }
                _ => return Ok(state.visible()),
            },
            command => {
                let Phase::Running { mut active, grant } = state.phase else {
                    return Err(Error::RevisionConflict.into());
                };
                let request = match &command {
                    Command::FeedCatalog(discovery) => &discovery.attempt,
                    Command::Check { attempt }
                    | Command::FeedPage { attempt, .. }
                    | Command::Dispatch { attempt, .. }
                    | Command::Finish { attempt, .. }
                    | Command::Fail { attempt } => attempt,
                    _ => return Err(Error::InvalidRecord.into()),
                };
                if request != &active.attempt {
                    return Err(Error::RevisionConflict.into());
                }
                if matches!(command, Command::Fail { .. }) {
                    let review = update(active, grant, Outcome::Interrupted);
                    state.phase = Phase::Blocked { review };
                } else {
                    if now >= active.deadline_ms {
                        return Err(Error::AccessDenied.into());
                    }
                    let input = context.validate(&grant.review).await?;
                    let assignment = &grant.review.assignment;
                    match command {
                        Command::Check { .. } => return Ok(json!({"authorized":true})),
                        Command::FeedCatalog(discovery)
                            if !discovery.recheck && matches!(active.stage, Stage::Discovering) =>
                        {
                            match discovery.verify(
                                &scope,
                                &host.execution,
                                &input.accounts,
                                self.policy.request_bytes.get(),
                            ) {
                                Err(catalog) => {
                                    let review =
                                        update(active, grant, Outcome::Declined { catalog });
                                    state.phase = Phase::Blocked { review };
                                }
                                Ok(()) => {
                                    work = Some(input.work(
                                        assignment,
                                        &mut active,
                                        Cursor::default(),
                                    )?);
                                    state.phase = Phase::Running { grant, active };
                                }
                            }
                        }
                        Command::FeedPage {
                            sweep,
                            status,
                            body,
                            ..
                        } => {
                            let Stage::Reading { cursor } = &active.stage else {
                                return Err(Error::RevisionConflict.into());
                            };
                            if cursor != &source::digest(&sweep)? || status != 200 {
                                return Err(Error::InvalidRecord.into());
                            }
                            let next = sweep.accept(&input, assignment, &body, now)?;
                            work = Some(input.work(assignment, &mut active, next)?);
                            state.phase = Phase::Running { grant, active };
                        }
                        Command::Dispatch { bytes, .. } => {
                            if !matches!(active.stage, Stage::Prepared { .. })
                                || bytes > assignment.budget.request_bytes
                            {
                                return Err(Error::AccessDenied.into());
                            }
                            active.stage = Stage::Dispatched { bytes };
                            state.phase = Phase::Running { grant, active };
                        }
                        Command::Finish { report, .. } => {
                            let mut outcome = active.outcome(report)?;
                            outcome.overlap(&input.calendar, active.scheduled_ms(), now)?;
                            let due_ms = input.calendar.after(now)?;
                            if grant.remaining == 0 {
                                let review = update(active, grant, outcome);
                                state.phase = Phase::Exhausted { review };
                            } else {
                                closed = Some(active.receipt(&id, &grant.review, now, outcome));
                                state.phase = Phase::Scheduled { grant, due_ms };
                            }
                        }
                        _ => return Err(Error::InvalidRecord.into()),
                    }
                }
            }
        }
        let allowed = self.policy.request_bytes.get();
        state.revision = state.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        let mut outgoing = None;
        if let Some(work) = work {
            let mut reply = state.visible();
            reply
                .as_object_mut()
                .ok_or(Error::InvalidRecord)?
                .remove("grant");
            reply["work"] = work;
            if serde_json::to_vec(&reply)?.len() > allowed {
                let Phase::Running { active, grant } = state.phase else {
                    return Err(Error::InvalidRecord.into());
                };
                closed = Some(active.receipt(&id, &grant.review, now, Outcome::Interrupted));
                let review = grant.review;
                state.phase = Phase::Blocked { review };
            } else {
                outgoing = Some(reply);
            }
        }
        let publication = match &state.phase {
            Phase::Scheduled { grant, .. } | Phase::Running { grant, .. } => Some(&grant.review),
            Phase::Exhausted { review } => Some(review),
            _ => None,
        };
        if let Some(review) = publication {
            for pin in &review.assignment.memory {
                pin.guard(&MemoryScope::organization(&scope), &mut writes)?;
            }
        }
        if let Some(receipt) = closed {
            state.last = Some(listing::Last::from_receipt(&receipt, now)?);
            writes.append = Some((
                serde_json::to_string(&("occurrence", &scope, &id, state.runs))?,
                serde_json::to_string(&receipt)?,
            ));
        }
        let reply = outgoing.unwrap_or_else(|| state.visible());
        let required = serde_json::to_vec(&reply)?.len();
        if required > allowed {
            return Err(Error::BudgetExceeded { required, allowed }.into());
        }
        source::save_review(self, &key, state.revision, &state, &writes, None).await?;
        Ok(reply)
    }
}
