use super::{ScopedTasks, Task, TaskState};
use crate::{Error, Scope, SessionBinding, SessionId, TaskId};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttemptState {
    Reserved { started_at_ms: i64 },
    Finished { finished_at_ms: i64 },
    Failed { finished_at_ms: i64, reason: String },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskAttempt {
    pub task: TaskId,
    pub session: SessionId,
    pub revision: u64,
    pub state: AttemptState,
}
#[derive(Clone)]
pub struct TaskAttempts {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    max_bytes: NonZeroUsize,
}
impl TaskAttempts {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(SqlAccess::Schema, "tasks.attempts.schema", &[SqlStatement {
            sql: "CREATE TABLE IF NOT EXISTS org_task_attempts (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))",
            params: vec![],
        }]).await?;
        Ok(Self {
            sql,
            scope,
            max_bytes,
        })
    }
    pub async fn list(&self) -> Result<Vec<TaskAttempt>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.attempts.list",
                &[SqlStatement {
                    sql: "SELECT record FROM org_task_attempts WHERE scope = $1 ORDER BY id",
                    params: vec![&scope],
                }],
            )
            .await?;
        let attempts = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                let encoded = row
                    .first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?;
                let attempt: TaskAttempt = serde_json::from_str(encoded)?;
                if attempt.revision == 0 {
                    return Err(Error::InvalidRecord);
                }
                match &attempt.state {
                    AttemptState::Reserved { started_at_ms } => super::time(*started_at_ms)?,
                    AttemptState::Finished { finished_at_ms } => super::time(*finished_at_ms)?,
                    AttemptState::Failed {
                        finished_at_ms,
                        reason,
                    } => {
                        super::time(*finished_at_ms)?;
                        super::text(reason)?;
                    }
                }
                Ok(attempt)
            })
            .collect::<Result<Vec<_>, Error>>()?;
        self.encode(&attempts)?;
        Ok(attempts)
    }
    pub async fn reserve(
        &self,
        tasks: &ScopedTasks,
        task: &Task,
        now: i64,
    ) -> Result<Option<TaskAttempt>, Error> {
        task.binding().authorize(&self.scope)?;
        if tasks.scope() != &self.scope {
            return Err(Error::AccessDenied);
        }
        let current = tasks.read(task.binding().context().task()).await?;
        current.authorize(task.binding())?;
        if current != *task || !matches!(task.state(), TaskState::Running { .. }) {
            return Err(Error::RevisionConflict);
        }
        super::time(now)?;
        let attempt = TaskAttempt {
            task: task.binding().context().task().clone(),
            session: task.binding().session().clone(),
            revision: task.revision(),
            state: AttemptState::Reserved { started_at_ms: now },
        };
        let record = self.encode(&attempt)?;
        let scope = serde_json::to_string(&self.scope)?;
        let revision = task.revision().to_string();
        let rows = self.sql.transaction("tasks.attempts.reserve", &[SqlStatement {
            sql: "INSERT INTO org_task_attempts (scope,id,revision,record) VALUES ($1,$2,$3,$4) ON CONFLICT(scope,id) DO UPDATE SET revision = excluded.revision,record = excluded.record WHERE LENGTH(org_task_attempts.revision) < LENGTH(excluded.revision) OR (LENGTH(org_task_attempts.revision) = LENGTH(excluded.revision) AND org_task_attempts.revision < excluded.revision) RETURNING record",
            params: vec![&scope, attempt.task.as_str(), &revision, &record],
        }]).await?;
        match first(&rows) {
            None => Ok(None),
            Some(value) if value == record => Ok(Some(attempt)),
            _ => Err(Error::InvalidRecord),
        }
    }
    pub async fn finish(
        &self,
        binding: &SessionBinding,
        reserved: &TaskAttempt,
        result: Result<(), String>,
        now: i64,
    ) -> Result<(), Error> {
        binding.authorize(&self.scope)?;
        if binding.context().task() != &reserved.task
            || binding.session() != &reserved.session
            || !matches!(reserved.state, AttemptState::Reserved { .. })
        {
            return Err(Error::AccessDenied);
        }
        super::time(now)?;
        if let Err(reason) = &result {
            super::text(reason)?;
        }
        let mut finished = reserved.clone();
        finished.state = match result {
            Ok(()) => AttemptState::Finished {
                finished_at_ms: now,
            },
            Err(reason) => AttemptState::Failed {
                finished_at_ms: now,
                reason,
            },
        };
        let record = self.encode(&finished)?;
        let expected = self.encode(reserved)?;
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self.sql.transaction("tasks.attempts.finish", &[SqlStatement {
            sql: "UPDATE org_task_attempts SET record = $1 WHERE scope = $2 AND id = $3 AND record = $4 RETURNING record",
            params: vec![&record, &scope, reserved.task.as_str(), &expected],
        }]).await?;
        if first(&rows) != Some(record.as_str()) {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }
    fn encode(&self, value: &impl Serialize) -> Result<String, Error> {
        let record = serde_json::to_string(value)?;
        if record.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: record.len(),
                allowed: self.max_bytes.get(),
            });
        }
        Ok(record)
    }
}
fn first(rows: &[Vec<nanocode_durability_core::SqlRow>]) -> Option<&str> {
    rows.first()?.first()?.first()?.as_deref()
}
