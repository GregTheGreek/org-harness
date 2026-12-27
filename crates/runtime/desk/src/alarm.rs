use nanocode_durability_core::Sql;
use nanocode_turnlog::{WakeIndex, WakeRider, WakeSummary};
use org_harness_runtime::Error;
use serde::{Deserialize, Serialize};
use std::{num::NonZeroU32, sync::Arc};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    TaskReady,
    TaskDrained,
    Watch {
        due_ms: Option<u64>,
    },
    Review {
        due_ms: Option<u64>,
        task_pending: Option<bool>,
    },
    Poll {
        task_pending: bool,
        retry_ms: NonZeroU32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Task,
    Review,
    Watch,
}

impl Source {
    fn key(self) -> &'static str {
        match self {
            Self::Task => "private/task",
            Self::Review => "private/review",
            Self::Watch => "private/watch",
        }
    }
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Alarm {
    pub dispatch: Option<Source>,
    pub next_due_ms: Option<u64>,
}

pub async fn execute(
    sql: Arc<dyn Sql + Send + Sync>,
    now: u64,
    command: Command,
) -> Result<Alarm, Error> {
    let migrated = WakeIndex::migrate(&*sql).await?;
    let index = WakeIndex::new(sql, &migrated);
    let write = async |source: Source, next_due: Option<u64>| -> Result<(), Error> {
        if next_due.is_some_and(|at| at > i64::MAX as u64) {
            return Err(Error::InvalidRecord);
        }
        index
            .write(
                source.key(),
                &WakeSummary {
                    next_due,
                    ..Default::default()
                },
            )
            .await?;
        Ok(())
    };
    let sources = [Source::Task, Source::Review, Source::Watch];
    let pending = match &command {
        Command::Poll { task_pending, .. } => Some(*task_pending),
        Command::Review { task_pending, .. } => *task_pending,
        Command::TaskReady | Command::TaskDrained | Command::Watch { .. } => None,
    };
    if let Some(pending) = pending {
        let indexed = index.due(i64::MAX as u64, sources.len()).await?;
        let has_task = indexed.iter().any(|(key, _)| key == Source::Task.key());
        if pending != has_task {
            write(Source::Task, pending.then_some(now)).await?;
        }
    }
    let mut dispatch = None;
    match command {
        Command::TaskReady => write(Source::Task, Some(now)).await?,
        Command::TaskDrained => write(Source::Task, None).await?,
        Command::Review { due_ms, .. } => write(Source::Review, due_ms).await?,
        Command::Watch { due_ms } => write(Source::Watch, due_ms).await?,
        Command::Poll { retry_ms, .. } => {
            if let Some((key, _)) = index.due(now, 1).await?.first() {
                let source = sources
                    .into_iter()
                    .find(|source| source.key() == key)
                    .ok_or(Error::InvalidRecord)?;
                let retry = now
                    .checked_add(u64::from(retry_ms.get()))
                    .ok_or(Error::InvalidRecord)?;
                write(source, Some(retry)).await?;
                dispatch = Some(source);
            }
        }
    }
    Ok(Alarm {
        dispatch,
        next_due_ms: index.next_due().await?,
    })
}
