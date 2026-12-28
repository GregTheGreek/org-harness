//! Where a task came from. An operator turn that records a task names its own
//! session as the task's origin, in the same transaction that creates the task.
//! Tasks recorded by a person, delegated by a host or created before origins
//! were kept have none; readers show that instead of guessing a parent.
use super::*;
use std::collections::BTreeMap;

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_task_origins (scope TEXT NOT NULL,id TEXT NOT NULL,session TEXT NOT NULL,PRIMARY KEY(scope,id))";
pub(super) const BY_SESSION: &str =
    "CREATE INDEX IF NOT EXISTS org_task_origins_session ON org_task_origins(scope,session,id)";
/// Records the origin only beside the exact task record this transaction saved.
pub(super) const RECORD: &str = "INSERT INTO org_task_origins (scope,id,session) SELECT $1,$2,$3 WHERE EXISTS (SELECT 1 FROM org_tasks WHERE scope = $1 AND id = $2 AND record = $4) ON CONFLICT(scope,id) DO NOTHING";
const LIST: &str = "SELECT id,session FROM org_task_origins WHERE scope = $1 ORDER BY id";

impl ScopedTasks {
    /// Records a task started from `origin`, a session in this same scope.
    pub async fn create_from(
        &self,
        binding: SessionBinding,
        details: TaskDetails,
        origin: &SessionBinding,
    ) -> Result<Task, Error> {
        self.record(binding, details, origin, Guard::Task(0)).await
    }

    pub async fn propose_from(
        &self,
        binding: SessionBinding,
        details: TaskDetails,
        origin: &SessionBinding,
        records_revision: u64,
    ) -> Result<Task, Error> {
        self.record(binding, details, origin, Guard::Records(records_revision))
            .await
    }

    async fn record(
        &self,
        binding: SessionBinding,
        details: TaskDetails,
        origin: &SessionBinding,
        guard: Guard,
    ) -> Result<Task, Error> {
        origin.authorize(&self.scope)?;
        binding.authorize(&self.scope)?;
        self.save(
            guard,
            Task::recorded(binding, details),
            None,
            Some(origin.session()),
        )
        .await
    }

    /// The recorded origin session of each task in this scope that has one.
    pub async fn origins(&self) -> Result<BTreeMap<TaskId, SessionId>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.origins",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![&scope],
                }],
            )
            .await?;
        let origins = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                let text = |i: usize| {
                    row.get(i)
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)
                };
                Ok((TaskId::new(text(0)?)?, SessionId::new(text(1)?)?))
            })
            .collect::<Result<BTreeMap<_, _>, Error>>()?;
        self.budget(&origins)?;
        Ok(origins)
    }
}
