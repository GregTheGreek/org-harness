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
        sql.run(SqlAccess::Schema, "tasks.attempts.schema", &[
            SqlStatement {
                sql: "CREATE TABLE IF NOT EXISTS org_task_attempts (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))",
                params: vec![],
            },
            SqlStatement {
                sql: "CREATE TABLE IF NOT EXISTS org_task_attempt_finishes (scope TEXT NOT NULL,id TEXT NOT NULL,reserved TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))",
                params: vec![],
            },
        ]).await?;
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
    pub async fn reserved_at(&self, binding: &SessionBinding, revision: u64) -> Result<i64, Error> {
        binding.authorize(&self.scope)?;
        let scope = serde_json::to_string(&self.scope)?;
        let task = binding.context().task();
        let rev = revision.to_string();
        let rows = self.sql.run(SqlAccess::Read, "tasks.attempts.reserved", &[SqlStatement {
            sql: "SELECT record FROM org_task_attempts WHERE scope = $1 AND id = $2 AND revision = $3",
            params: vec![&scope, task.as_str(), &rev],
        }]).await?;
        let attempt: TaskAttempt =
            serde_json::from_str(first(&rows).ok_or(Error::RevisionConflict)?)?;
        if &attempt.task != task
            || &attempt.session != binding.session()
            || attempt.revision != revision
        {
            return Err(Error::InvalidRecord);
        }
        let AttemptState::Reserved { started_at_ms } = attempt.state else {
            return Err(Error::RevisionConflict);
        };
        super::time(started_at_ms)?;
        Ok(started_at_ms)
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
        let rows = self.sql.transaction("tasks.attempts.reserve", &[
            SqlStatement {
                sql: "INSERT INTO org_task_attempts (scope,id,revision,record) VALUES ($1,$2,$3,$4) ON CONFLICT(scope,id) DO UPDATE SET revision = excluded.revision,record = excluded.record WHERE LENGTH(org_task_attempts.revision) < LENGTH(excluded.revision) OR (LENGTH(org_task_attempts.revision) = LENGTH(excluded.revision) AND org_task_attempts.revision < excluded.revision) RETURNING record",
                params: vec![&scope, attempt.task.as_str(), &revision, &record],
            },
            SqlStatement {
                sql: "DELETE FROM org_task_attempt_finishes WHERE scope = $1 AND id = $2 AND EXISTS (SELECT 1 FROM org_task_attempts WHERE scope = $1 AND id = $2 AND record = $3)",
                params: vec![&scope, attempt.task.as_str(), &record],
            },
        ]).await?;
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
        finished.state = match &result {
            Ok(()) => AttemptState::Finished {
                finished_at_ms: now,
            },
            Err(reason) => AttemptState::Failed {
                finished_at_ms: now,
                reason: reason.clone(),
            },
        };
        let record = self.encode(&finished)?;
        let expected = self.encode(reserved)?;
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self.sql.transaction("tasks.attempts.finish", &[
            SqlStatement {
                sql: "INSERT INTO org_task_attempt_finishes (scope,id,reserved,record) SELECT scope,id,$1,$2 FROM org_task_attempts WHERE scope = $3 AND id = $4 AND record = $1 ON CONFLICT(scope,id) DO UPDATE SET reserved = excluded.reserved,record = excluded.record",
                params: vec![&expected, &record, &scope, reserved.task.as_str()],
            },
            SqlStatement {
                sql: "UPDATE org_task_attempts SET record = $1 WHERE scope = $2 AND id = $3 AND record = $4 RETURNING record",
                params: vec![&record, &scope, reserved.task.as_str(), &expected],
            },
            SqlStatement {
                sql: "SELECT finished.record FROM org_task_attempt_finishes AS finished JOIN org_task_attempts AS attempt ON attempt.scope = finished.scope AND attempt.id = finished.id AND attempt.record = finished.record WHERE finished.scope = $1 AND finished.id = $2 AND finished.reserved = $3",
                params: vec![&scope, reserved.task.as_str(), &expected],
            },
        ]).await?;
        let Some(record) = first(rows.get(2..).ok_or(Error::InvalidRecord)?) else {
            return Err(Error::RevisionConflict);
        };
        let committed: TaskAttempt = serde_json::from_str(record)?;
        if committed.task != reserved.task
            || committed.session != reserved.session
            || committed.revision != reserved.revision
        {
            return Err(Error::InvalidRecord);
        }
        match (&committed.state, result) {
            (AttemptState::Finished { finished_at_ms }, Ok(())) => super::time(*finished_at_ms),
            (
                AttemptState::Failed {
                    finished_at_ms,
                    reason,
                },
                Err(expected),
            ) if reason == &expected => super::time(*finished_at_ms),
            _ => Err(Error::RevisionConflict),
        }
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
