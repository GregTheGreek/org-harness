use super::*;
#[path = "action.rs"]
mod action;
#[path = "delegation.rs"]
mod delegation;
#[path = "groups.rs"]
mod groups;
pub use groups::{GroupCommand, GroupRef, ProposalGroup, TaskGroup};
#[path = "input.rs"]
mod input;
pub(crate) use input::task_event_message;
pub use input::{ModelInput, task_event_said, task_event_turn};
#[path = "lineage.rs"]
mod lineage;
#[path = "proposal.rs"]
mod proposal;
pub use proposal::StagedProposal;
#[path = "reply_store.rs"]
mod reply_store;
#[path = "search.rs"]
mod search;
use crate::{Scope, TaskId};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
pub use search::{TaskSearch, TaskSearchPage};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_tasks (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))";
const OUTBOX: &str = "CREATE TABLE IF NOT EXISTS org_task_outbox (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,event TEXT NOT NULL,delivered TEXT NOT NULL,PRIMARY KEY(scope,id,revision))";
const SAVE: &str = "INSERT INTO org_tasks (scope,id,revision,record) SELECT $1,$2,$3,$4 WHERE $5 = '0' OR EXISTS (SELECT 1 FROM org_tasks WHERE scope = $1 AND id = $2 AND revision = $5) ON CONFLICT(scope,id) DO UPDATE SET revision = excluded.revision,record = excluded.record WHERE org_tasks.revision = $5 RETURNING record";
const PROPOSE: &str = "INSERT INTO org_tasks (scope,id,revision,record) SELECT $1,$2,$3,$4 WHERE EXISTS (SELECT 1 FROM org_scope_records WHERE scope=$1 AND revision=$5) ON CONFLICT(scope,id) DO NOTHING RETURNING record";
const EVENT: &str = "INSERT INTO org_task_outbox (scope,id,revision,event,delivered) SELECT $1,$2,$3,$4,'no' WHERE EXISTS (SELECT 1 FROM org_tasks WHERE scope = $1 AND id = $2 AND revision = $3 AND record = $5) ON CONFLICT(scope,id,revision) DO NOTHING";
const ARCHIVED: &str = "CREATE TABLE IF NOT EXISTS org_archived_tasks (scope TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(scope,id))";
const READ: &str = "SELECT record FROM org_tasks WHERE scope = $1 AND id = $2";
const LIST: &str = "SELECT record FROM org_tasks WHERE scope = $1 ORDER BY id";
const PENDING: &str = "SELECT event FROM org_task_outbox WHERE scope = $1 AND id = $2 AND delivered = 'no' ORDER BY LENGTH(revision),revision";
const EVENT_READ: &str =
    "SELECT event,delivered FROM org_task_outbox WHERE scope = $1 AND id = $2 AND revision = $3";
const ACK: &str = "UPDATE org_task_outbox SET delivered = 'yes' WHERE scope = $1 AND id = $2 AND revision = $3 AND event = $4 RETURNING event";

enum Guard {
    Task(u64),
    Records(u64),
}

#[derive(Clone)]
pub struct ScopedTasks {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    max_bytes: NonZeroUsize,
}
impl ScopedTasks {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "tasks.schema",
            &[
                SqlStatement {
                    sql: SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: OUTBOX,
                    params: vec![],
                },
                SqlStatement {
                    sql: ARCHIVED,
                    params: vec![],
                },
                SqlStatement {
                    sql: input::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: delegation::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: groups::GROUPS,
                    params: vec![],
                },
                SqlStatement {
                    sql: groups::LINKS,
                    params: vec![],
                },
                SqlStatement {
                    sql: proposal::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: lineage::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: lineage::BY_SESSION,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self {
            sql,
            scope,
            max_bytes,
        })
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub async fn create(
        &self,
        binding: SessionBinding,
        details: TaskDetails,
    ) -> Result<Task, Error> {
        binding.authorize(&self.scope)?;
        self.save(Guard::Task(0), Task::recorded(binding, details), None, None)
            .await
    }
    pub async fn read(&self, id: &TaskId) -> Result<Task, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let task = self.decode(first(&rows).ok_or(Error::NotFound)?)?;
        if task.binding.context().task() != id {
            return Err(Error::InvalidRecord);
        }
        self.budget(&task)?;
        Ok(task)
    }
    pub async fn list(&self) -> Result<Vec<Task>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.list",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![&scope],
                }],
            )
            .await?;
        let tasks = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| self.decode(cell(row)?))
            .collect::<Result<Vec<_>, Error>>()?;
        self.budget(&tasks)?;
        Ok(tasks)
    }
    /// IDs of the scope's archived tasks. Archiving only moves a task out of the
    /// lists people see; it keeps the task, its lifecycle and its runs as they are.
    pub async fn archived(&self) -> Result<std::collections::BTreeSet<TaskId>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.archived",
                &[SqlStatement {
                    sql: "SELECT id FROM org_archived_tasks WHERE scope = $1 ORDER BY id",
                    params: vec![&scope],
                }],
            )
            .await?;
        rows.first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| TaskId::new(cell(row)?))
            .collect()
    }
    pub async fn set_archived(&self, id: &TaskId, archived: bool) -> Result<(), Error> {
        self.read(id).await?;
        let scope = serde_json::to_string(&self.scope)?;
        let sql = if archived {
            "INSERT INTO org_archived_tasks (scope,id) VALUES ($1,$2) ON CONFLICT(scope,id) DO NOTHING"
        } else {
            "DELETE FROM org_archived_tasks WHERE scope = $1 AND id = $2"
        };
        self.sql
            .transaction(
                "tasks.archive",
                &[SqlStatement {
                    sql,
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        Ok(())
    }
    pub async fn page(&self, after: Option<&TaskId>, limit: NonZeroU32) -> Result<TaskPage, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let count = (u64::from(limit.get()) + 1).to_string();
        let rows = self.sql.run(SqlAccess::Read, "tasks.page", &[SqlStatement {
            sql: "SELECT record FROM org_tasks WHERE scope = $1 AND id > $2 ORDER BY id LIMIT $3",
            params: vec![&scope, after.map_or("", TaskId::as_str), &count],
        }]).await?;
        let mut entries = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| Ok(self.decode(cell(row)?)?.summary()))
            .collect::<Result<Vec<_>, Error>>()?;
        let next = if entries.len() > limit.get() as usize {
            entries.pop();
            Some(entries.last().ok_or(Error::InvalidRecord)?.id.clone())
        } else {
            None
        };
        let page = TaskPage { entries, next };
        self.budget(&page)?;
        Ok(page)
    }
    pub async fn change(
        &self,
        binding: &SessionBinding,
        expected: u64,
        change: TaskChange,
        now_ms: i64,
    ) -> Result<Task, Error> {
        self.change_by(binding, expected, change, None, now_ms)
            .await
    }
    pub async fn route_followup(
        &self,
        binding: &SessionBinding,
        expected: u64,
        change: TaskChange,
        by: PrincipalId,
        now_ms: i64,
    ) -> Result<Task, Error> {
        if !matches!(change, TaskChange::Followup { .. }) {
            return Err(Error::AccessDenied);
        }
        binding.authorize(&self.scope)?;
        let task = self.read(binding.context().task()).await?;
        task.authorize(binding)?;
        let mut next = task.preview_by(expected, change, Some(by), now_ms)?;
        next.member_input_ms = None;
        next.question_context.clone_from(&task.question_context);
        self.commit_transition(expected, next, true).await
    }
    /// Changes a task on behalf of `by`, which starts, answers and acceptances record.
    pub async fn change_by(
        &self,
        binding: &SessionBinding,
        expected: u64,
        change: TaskChange,
        by: Option<PrincipalId>,
        now_ms: i64,
    ) -> Result<Task, Error> {
        binding.authorize(&self.scope)?;
        let task = self.read(binding.context().task()).await?;
        task.authorize(binding)?;
        if task.revision != expected {
            return Err(Error::RevisionConflict);
        }
        let resumes = matches!(
            change,
            TaskChange::Start {}
                | TaskChange::Notify { .. }
                | TaskChange::Followup { .. }
                | TaskChange::DeleteInput { .. }
                | TaskChange::DeleteBrowserAction { .. }
                | TaskChange::CancelFollowup { .. }
                | TaskChange::Answer { .. }
                | TaskChange::Due {}
        );
        let task = task.preview_by(expected, change, by, now_ms)?;
        self.commit_transition(expected, task, resumes).await
    }
    /// Only the scheduler can resume a settled limit. A newer instruction or a
    /// durable stop condition wins, even if the original wake arrives twice.
    pub async fn continue_after_limit(
        &self,
        binding: &SessionBinding,
        revision: u64,
        limit: TurnLimit,
    ) -> Result<bool, Error> {
        binding.authorize(&self.scope)?;
        let mut task = self.read(binding.context().task()).await?;
        task.authorize(binding)?;
        let TaskState::Running { cause } = &task.state else {
            return Ok(false);
        };
        if task.revision != revision || self.archived().await?.contains(binding.context().task()) {
            return Ok(false);
        }
        let number = match cause {
            ResumeCause::HostContinuation { number, .. } if *number >= 6 => return Ok(false),
            ResumeCause::HostContinuation { number, .. } => number + 1,
            _ => 1,
        };
        let attempts =
            TaskAttempts::open(self.sql.clone(), self.scope.clone(), self.max_bytes).await?;
        if !matches!(attempts.at(binding, revision).await?, Some(TaskAttempt {
            state: AttemptState::Failed { reason, .. }, ..
        }) if reason == limit.reason())
        {
            return Ok(false);
        }
        let event = self.event_at(binding, revision).await?;
        let (previous, _) = task_event_turn(&self.scope, &event)?;
        task.member_input_ms = None;
        task.state = TaskState::Running {
            cause: ResumeCause::HostContinuation {
                previous,
                limit,
                number,
            },
        };
        self.commit_transition(revision, task.advance()?, true)
            .await?;
        Ok(true)
    }
    async fn commit_transition(
        &self,
        expected: u64,
        task: Task,
        resumes: bool,
    ) -> Result<Task, Error> {
        let binding = task.binding();
        let event = match &task.state {
            TaskState::Running { cause } if resumes => Some(TaskEvent {
                task: binding.context().task().clone(),
                session: binding.session().clone(),
                revision: task.revision,
                cause: cause.clone(),
            }),
            _ => None,
        };
        self.save(Guard::Task(expected), task, event, None).await
    }
    async fn save(
        &self,
        guard: Guard,
        task: Task,
        event: Option<TaskEvent>,
        origin: Option<&SessionId>,
    ) -> Result<Task, Error> {
        task.validate()?;
        task.binding.authorize(&self.scope)?;
        self.budget(&task)?;
        let scope = serde_json::to_string(&self.scope)?;
        let revision = task.revision.to_string();
        let (sql, base) = match guard {
            Guard::Task(expected) => (SAVE, expected.to_string()),
            Guard::Records(expected) => {
                crate::migration::apply(self.sql.as_ref()).await?;
                (PROPOSE, expected.to_string())
            }
        };
        let encoded = serde_json::to_string(&task)?;
        let encoded_event = event
            .map(|event| serde_json::to_string(&event))
            .transpose()?;
        if let Some(value) = &encoded_event {
            self.budget(value)?;
        }
        let id = task.binding.context().task().as_str();
        let mut statements = vec![SqlStatement {
            sql,
            params: vec![&scope, id, &revision, &encoded, &base],
        }];
        if let Some(value) = &encoded_event {
            statements.push(SqlStatement {
                sql: EVENT,
                params: vec![&scope, id, &revision, value, &encoded],
            });
        }
        if let Some(origin) = origin {
            statements.push(SqlStatement {
                sql: lineage::RECORD,
                params: vec![&scope, id, origin.as_str(), &encoded],
            });
        }
        let rows = self
            .sql
            .transaction("tasks.transition", &statements)
            .await?;
        if first(&rows).ok_or(Error::RevisionConflict)? != encoded {
            return Err(Error::InvalidRecord);
        }
        Ok(task)
    }
    pub async fn latest_event(&self, binding: &SessionBinding) -> Result<Option<TaskEvent>, Error> {
        self.read(binding.context().task())
            .await?
            .authorize(binding)?;
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self.sql.run(SqlAccess::Read, "tasks.latest_event", &[SqlStatement {
            sql: "SELECT event FROM org_task_outbox WHERE scope = $1 AND id = $2 ORDER BY LENGTH(revision) DESC,revision DESC LIMIT 1",
            params: vec![&scope, binding.context().task().as_str()],
        }]).await?;
        let event = first(&rows)
            .map(serde_json::from_str::<TaskEvent>)
            .transpose()?;
        if let Some(event) = &event {
            self.check_event(binding, event).await?;
        }
        self.budget(&event)?;
        Ok(event)
    }

    pub async fn pending_events(&self, binding: &SessionBinding) -> Result<Vec<TaskEvent>, Error> {
        self.read(binding.context().task())
            .await?
            .authorize(binding)?;
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.outbox",
                &[SqlStatement {
                    sql: PENDING,
                    params: vec![&scope, binding.context().task().as_str()],
                }],
            )
            .await?;
        let events = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| Ok(serde_json::from_str(cell(row)?)?))
            .collect::<Result<Vec<TaskEvent>, Error>>()?;
        for event in &events {
            if &event.session != binding.session() || &event.task != binding.context().task() {
                return Err(Error::InvalidRecord);
            }
        }
        self.budget(&events)?;
        Ok(events)
    }
    pub async fn check_event(
        &self,
        binding: &SessionBinding,
        event: &TaskEvent,
    ) -> Result<Task, Error> {
        let task = self.read(binding.context().task()).await?;
        task.authorize(binding)?;
        if &event.session != binding.session() || &event.task != binding.context().task() {
            return Err(Error::WrongSession);
        }
        if self.event_at(binding, event.revision).await? != *event {
            return Err(Error::InvalidRecord);
        }
        Ok(task)
    }

    pub async fn event_at(
        &self,
        binding: &SessionBinding,
        revision: u64,
    ) -> Result<TaskEvent, Error> {
        Ok(self.event_delivery(binding, revision).await?.0)
    }

    pub async fn event_delivery(
        &self,
        binding: &SessionBinding,
        revision: u64,
    ) -> Result<(TaskEvent, bool), Error> {
        binding.authorize(&self.scope)?;
        let task = binding.context().task();
        let scope = serde_json::to_string(&self.scope)?;
        let encoded = revision.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.event",
                &[SqlStatement {
                    sql: EVENT_READ,
                    params: vec![&scope, task.as_str(), &encoded],
                }],
            )
            .await?;
        let row = rows
            .first()
            .and_then(|batch| batch.first())
            .ok_or(Error::NotFound)?;
        let [Some(record), Some(delivered)] = row.as_slice() else {
            return Err(Error::InvalidRecord);
        };
        let stored: TaskEvent = serde_json::from_str(record)?;
        if &stored.session != binding.session()
            || &stored.task != task
            || stored.revision != revision
        {
            return Err(Error::InvalidRecord);
        }
        let acknowledged = match delivered.as_str() {
            "yes" => true,
            "no" => false,
            _ => return Err(Error::InvalidRecord),
        };
        Ok((stored, acknowledged))
    }

    pub async fn acknowledge_event(
        &self,
        binding: &SessionBinding,
        event: &TaskEvent,
    ) -> Result<(), Error> {
        self.check_event(binding, event).await?;
        let scope = serde_json::to_string(&self.scope)?;
        let revision = event.revision.to_string();
        let encoded = serde_json::to_string(event)?;
        let rows = self
            .sql
            .transaction(
                "tasks.ack",
                &[SqlStatement {
                    sql: ACK,
                    params: vec![&scope, event.task.as_str(), &revision, &encoded],
                }],
            )
            .await?;
        if first(&rows).is_none() {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    fn decode(&self, encoded: &str) -> Result<Task, Error> {
        let task: Task = serde_json::from_str(encoded)?;
        task.validate()?;
        task.binding.authorize(&self.scope)?;
        Ok(task)
    }
    fn budget(&self, value: &impl Serialize) -> Result<(), Error> {
        let required = serde_json::to_vec(value)?.len();
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            });
        }
        Ok(())
    }
}
fn cell(row: &nanocode_durability_core::SqlRow) -> Result<&str, Error> {
    row.first()
        .and_then(Option::as_deref)
        .ok_or(Error::InvalidRecord)
}
fn first(rows: &[Vec<nanocode_durability_core::SqlRow>]) -> Option<&str> {
    rows.first()?.first()?.first()?.as_deref()
}
