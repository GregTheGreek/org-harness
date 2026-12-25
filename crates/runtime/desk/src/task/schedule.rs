use super::{advance_due, next_runnable};
use crate::Result;
use nanocode_turnlog::{WakeIndex, WakeRider, WakeSummary};
use org_harness_runtime::{Error, RequestId, Scope, SessionBinding, tasks::*};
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
    binding: SessionBinding,
    event: TaskEvent,
    attempt: TaskAttempt,
    request: RequestId,
    prompt: String,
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
        tasks.acknowledge_event(task.binding(), &pending).await?;
    }
    Ok(Some(Handoff::new(task, event, attempt)?))
}

fn followups(tasks: &[Task]) -> impl Iterator<Item = (&str, i64)> {
    tasks.iter().filter_map(|task| match task.state() {
        TaskState::WaitingForFollowup { run_at_ms, .. } => {
            Some((task.binding().session().as_str(), *run_at_ms))
        }
        _ => None,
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
    attempts.iter().find_map(|attempt| match attempt.state {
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

pub(crate) async fn schedule(
    sql: Arc<Database>,
    scope: Scope,
    bytes: NonZeroUsize,
    now: i64,
    stale_ms: NonZeroU32,
) -> Result<Pass> {
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let attempts = TaskAttempts::open(sql.clone(), scope, bytes).await?;
    let previous = attempts.list().await?;
    let migrated = WakeIndex::migrate(&*sql).await?;
    let wakes = WakeIndex::new(sql, &migrated);
    let wake_key = |id: &str| format!("org-task/{id}");
    let deadline = |start: i64| -> Result<u64> {
        Ok(start
            .checked_add(i64::from(stale_ms.get()))
            .ok_or(Error::InvalidRecord)?
            .try_into()?)
    };
    if let Some((attempt, start)) = reservation(&previous) {
        let task = tasks.read(&attempt.task).await?;
        if task.binding().session() != &attempt.session {
            return Err(Error::WrongSession.into());
        }
        let event = tasks.event_at(task.binding(), attempt.revision).await?;
        let handoff = Handoff::new(&task, event, attempt.clone())?;
        let due = match wakes.due(i64::MAX as u64, 1).await?.first() {
            Some((key, saved)) if *key == wake_key(handoff.request.as_str()) => *saved,
            _ => deadline(start)?,
        };
        if u64::try_from(now)? < due {
            return Ok(Pass::Waiting { next_due_ms: due });
        }
        return Ok(Pass::Settle { task: handoff });
    }
    advance_due(&tasks, now).await?;
    let listed = tasks.list().await?;
    let mut scheduled = BTreeMap::new();
    let admitted = if let Some(task) = next_runnable(&listed, &previous) {
        let handoff = reserve(&tasks, &attempts, task, now)
            .await?
            .ok_or(Error::RevisionConflict)?;
        scheduled.insert(wake_key(handoff.request.as_str()), deadline(now)?);
        Some(handoff)
    } else {
        for (session, at) in followups(&listed) {
            scheduled.insert(wake_key(session), u64::try_from(at)?);
        }
        None
    };
    for (key, due) in wakes.due(i64::MAX as u64, listed.len()).await? {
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
        None => Pass::Idle { next_due_ms: next },
    })
}
