use super::{advance_due, next_runnable};
use crate::Result;
use nanocode_turnlog::{WakeIndex, WakeRider, WakeSummary};
use org_harness_runtime::{Error, PrincipalId, RequestId, Scope, SessionBinding, tasks::*};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

type Database = dyn nanocode_durability_core::Sql + Send + Sync;

#[derive(Serialize)]
pub(crate) struct Handoff {
    pub(crate) binding: SessionBinding,
    event: TaskEvent,
    pub(crate) attempt: TaskAttempt,
    pub(crate) request: RequestId,
    prompt: String,
    /// The member the turn runs as: who started the task, or the member of a private task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sender: Option<PrincipalId>,
}

impl Handoff {
    fn new(task: &Task, event: TaskEvent, attempt: TaskAttempt) -> Result<Self> {
        let (request, prompt) = task_event_turn(task.binding().context().scope(), &event)?;
        Ok(Self {
            binding: task.binding().clone(),
            event,
            attempt,
            request,
            prompt,
            sender: None,
        })
    }
}

async fn reserve(
    tasks: &ScopedTasks,
    attempts: &TaskAttempts,
    task: &Task,
    now: i64,
) -> Result<Option<Handoff>> {
    let event = tasks.event_at(task.binding(), task.revision()).await?;
    let attempt = match attempts.reserve(tasks, task, now).await {
        Ok(Some(attempt)) => attempt,
        Ok(None) | Err(Error::RevisionConflict) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    for pending in tasks.pending_events(task.binding()).await? {
        if pending.revision <= event.revision {
            tasks.acknowledge_event(task.binding(), &pending).await?;
        }
    }
    Ok(Some(Handoff::new(task, event, attempt)?))
}

fn followups(tasks: &[Task]) -> impl Iterator<Item = (&str, i64)> {
    tasks.iter().filter_map(|task| {
        task.state()
            .next_due_ms()
            .map(|at| (task.binding().session().as_str(), at))
    })
}

pub(crate) async fn admit(
    sql: Arc<Database>,
    scope: Scope,
    bytes: NonZeroUsize,
    now: i64,
) -> Result<Value> {
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let attempts = TaskAttempts::open(sql, scope, bytes).await?;
    advance_due(&tasks, now).await?;
    let listed = tasks.list().await?;
    let next = followups(&listed).map(|(_, at)| at).min();
    let task = match next_runnable(&listed, &attempts.list().await?) {
        Some(task) => reserve(&tasks, &attempts, task, now).await?,
        None => None,
    };
    Ok(json!({"task":task,"next_due_ms":next}))
}

pub(crate) fn reservation(attempts: &[TaskAttempt]) -> Option<(&TaskAttempt, i64)> {
    reservations(attempts).next()
}

fn reservations(attempts: &[TaskAttempt]) -> impl Iterator<Item = (&TaskAttempt, i64)> {
    attempts.iter().filter_map(|attempt| match attempt.state {
        AttemptState::Reserved { started_at_ms } => Some((attempt, started_at_ms)),
        _ => None,
    })
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Pass {
    Idle { next_due_ms: Option<u64> },
    Waiting { next_due_ms: u64 },
    Start { task: Handoff, next_due_ms: u64 },
    Settle { task: Handoff },
}

/// What bounds a scheduling pass: the shared quota, record size, how long a reserved
/// turn may run before it is settled, and how many turns may run at once.
pub(crate) struct Limits<'a> {
    pub(crate) quota_scope: &'a Scope,
    pub(crate) bytes: NonZeroUsize,
    pub(crate) stale_ms: NonZeroU32,
    pub(crate) quota: Option<&'a str>,
    pub(crate) parallel: NonZeroU32,
}

/// One pass over every scope the host runs tasks for, in order. Up to `parallel` task
/// turns run at once, each in its own task's session and at most one per task, and they
/// share one wake index and one quota. A stale reservation settles before anything starts.
pub(crate) async fn schedule(
    sql: Arc<Database>,
    scopes: &[Scope],
    limits: &Limits<'_>,
    now: i64,
) -> Result<Pass> {
    let Limits {
        quota_scope,
        bytes,
        stale_ms,
        quota,
        parallel,
    } = *limits;
    let mut stores = Vec::with_capacity(scopes.len());
    for scope in scopes {
        let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
        let attempts = TaskAttempts::open(sql.clone(), scope.clone(), bytes).await?;
        let previous = attempts.list().await?;
        stores.push((tasks, attempts, previous));
    }
    let migrated = WakeIndex::migrate(&*sql).await?;
    let wakes = WakeIndex::new(sql.clone(), &migrated);
    let wake_key = |id: &str| format!("org-task/{id}");
    let deadline = |start: i64| -> Result<u64> {
        Ok(start
            .checked_add(i64::from(stale_ms.get()))
            .ok_or(Error::InvalidRecord)?
            .try_into()?)
    };
    let mut listed = Vec::with_capacity(stores.len());
    for (tasks, _, _) in &stores {
        advance_due(tasks, now).await?;
        listed.push(tasks.list().await?);
    }
    let total = listed.iter().map(Vec::len).sum::<usize>();
    let saved: BTreeMap<String, u64> = wakes
        .due(i64::MAX as u64, total * 2 + 1)
        .await?
        .into_iter()
        .collect();
    let mut scheduled = BTreeMap::new();
    let mut running = Vec::new();
    for (tasks, _, previous) in &stores {
        for (attempt, start) in reservations(previous) {
            let task = tasks.read(&attempt.task).await?;
            if task.binding().session() != &attempt.session {
                return Err(Error::WrongSession.into());
            }
            let event = tasks.event_at(task.binding(), attempt.revision).await?;
            let handoff = Handoff::new(&task, event, attempt.clone())?;
            let key = wake_key(handoff.request.as_str());
            let due = match saved.get(&key) {
                Some(saved) => *saved,
                None => deadline(start)?,
            };
            if u64::try_from(now)? >= due {
                return Ok(Pass::Settle { task: handoff });
            }
            scheduled.insert(key, due);
            running.push(attempt.task.clone());
        }
    }
    let free = u32::try_from(running.len()).is_ok_and(|busy| busy < parallel.get());
    let runnable = stores.iter().zip(&listed).filter(|_| free).find_map(
        |((tasks, attempts, previous), listed)| {
            listed
                .iter()
                .find(|task| {
                    !running.contains(task.binding().context().task())
                        && next_runnable(std::slice::from_ref(*task), previous).is_some()
                })
                .map(|task| (tasks, attempts, task))
        },
    );
    let reset = if runnable.is_some() {
        super::quota::charge(&*sql, quota_scope, quota, now, super::quota::Charge::Turn).await?
    } else {
        None
    };
    let admitted = if let Some(at) = reset {
        scheduled.insert(wake_key("quota"), at);
        None
    } else if let Some((tasks, attempts, task)) = runnable {
        let handoff = reserve(tasks, attempts, task, now)
            .await?
            .ok_or(Error::RevisionConflict)?;
        scheduled.insert(wake_key(handoff.request.as_str()), deadline(now)?);
        Some(handoff)
    } else {
        for (session, at) in listed.iter().flat_map(|listed| followups(listed)) {
            scheduled.insert(wake_key(session), u64::try_from(at)?);
        }
        None
    };
    for (key, due) in saved {
        if !key.starts_with("org-task/") {
            return Err(Error::InvalidInput(
                "Hosted task scheduling requires a dedicated wake index".into(),
            )
            .into());
        }
        match scheduled.get(&key) {
            Some(next) if *next == due => {
                scheduled.remove(&key);
            }
            Some(_) => {}
            None => wakes.write(&key, &WakeSummary::default()).await?,
        }
    }
    for (key, due) in scheduled {
        wakes
            .write(
                &key,
                &WakeSummary {
                    next_due: Some(due),
                    ..Default::default()
                },
            )
            .await?;
    }
    let next = wakes.next_due().await?;
    Ok(match admitted {
        Some(task) => Pass::Start {
            task,
            next_due_ms: next.ok_or(Error::InvalidRecord)?,
        },
        None if reset.is_some() || !running.is_empty() => Pass::Waiting {
            next_due_ms: next.ok_or(Error::InvalidRecord)?,
        },
        None => Pass::Idle { next_due_ms: next },
    })
}
