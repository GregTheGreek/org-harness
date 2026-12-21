use super::{ScopedTasks, TaskChange, TaskEvent, TaskState, relay_task_event};
use crate::{Error, SessionBinding};
use nanocode_agent::{SessionLog, TurnState};
use serde_json::json;
use std::{num::NonZeroUsize, sync::Arc};

pub async fn advance_due_tasks(tasks: &ScopedTasks, now: i64) -> Result<(), Error> {
    for task in tasks.list().await? {
        if matches!(task.state(), TaskState::WaitingForFollowup { run_at_ms, .. } if *run_at_ms <= now)
        {
            match tasks
                .change(task.binding(), task.revision(), TaskChange::Due {}, now)
                .await
            {
                Ok(_) | Err(Error::RevisionConflict) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

pub async fn prepare_task_inbox(
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    tasks: &ScopedTasks,
    binding: &SessionBinding,
    max_bytes: NonZeroUsize,
) -> Result<Arc<SessionLog<dyn nanocode_durability_core::Sql + Send + Sync>>, Error> {
    let task = tasks.read(binding.context().task()).await?;
    task.authorize(binding)?;
    let migrated = SessionLog::migrate(&*sql).await?;
    let log = Arc::new(
        SessionLog::new(sql, binding.session().as_str(), &migrated).logical_limit(max_bytes.get()),
    );
    for pending in log.pending().await? {
        if pending.state == TurnState::Running {
            return Err(Error::InvalidInput("task has a previously dispatched continuation with an uncertain outcome; inspect native history and canonical task/action state before explicit recovery. It will not replay automatically".into()));
        }
        let event: TaskEvent = serde_json::from_str(pending.metadata.get())?;
        let task = tasks.check_event(binding, &event).await?;
        if !matches!(task.state(), TaskState::Running { .. }) || event.revision != task.revision() {
            let fields = serde_json::from_value(
                json!({"note":"superseded task event; cancelled before dispatch"}),
            )?;
            log.cancel(&pending.request_id, &fields).await?;
        }
    }
    for event in tasks.pending_events(binding).await? {
        relay_task_event(tasks, binding, &event, &log).await?;
    }
    log.flush().await?;
    Ok(log)
}
