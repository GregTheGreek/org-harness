use super::*;
pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_task_delegations (scope TEXT NOT NULL,id TEXT NOT NULL,intent TEXT NOT NULL,PRIMARY KEY(scope,id))";
const INTENT: &str = "SELECT intent FROM org_task_delegations WHERE scope=$1 AND id=$2";

impl ScopedTasks {
    pub async fn delegated(
        &self,
        id: &TaskId,
        intent: &TaskDelegation,
    ) -> Result<Option<Task>, Error> {
        self.budget(intent)?;
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.delegated",
                &[SqlStatement {
                    sql: INTENT,
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let Some(encoded) = first(&rows) else {
            return Ok(None);
        };
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        if serde_json::from_str::<TaskDelegation>(encoded)? != *intent {
            return Err(Error::RequestConflict);
        }
        self.read(id).await.map(Some)
    }

    /// Atomically records the original intent, running task and single start event.
    /// An identical retry reads current state, including terminal or interrupted work.
    pub async fn delegate(
        &self,
        binding: SessionBinding,
        intent: &TaskDelegation,
        now_ms: i64,
    ) -> Result<Task, Error> {
        binding.authorize(&self.scope)?;
        self.budget(intent)?;
        let task = Task {
            format: 1,
            binding,
            details: intent.details.clone(),
            revision: 1,
            state: TaskState::Recorded {},
        }
        .preview(1, TaskChange::Start {}, now_ms)?;
        task.validate()?;
        self.budget(&task)?;
        let TaskState::Running { cause } = &task.state else {
            return Err(Error::InvalidRecord);
        };
        let event = TaskEvent {
            task: task.binding.context().task().clone(),
            session: task.binding.session().clone(),
            revision: task.revision,
            cause: cause.clone(),
        };
        self.budget(&event)?;
        let scope = serde_json::to_string(&self.scope)?;
        let id = task.binding.context().task().as_str();
        let encoded_intent = serde_json::to_string(intent)?;
        let encoded = serde_json::to_string(&task)?;
        let encoded_event = serde_json::to_string(&event)?;
        let revision = task.revision.to_string();
        let rows=self.sql.transaction("tasks.delegate",&[
            SqlStatement{sql:"INSERT INTO org_task_delegations (scope,id,intent) SELECT $1,$2,$3 WHERE NOT EXISTS (SELECT 1 FROM org_tasks WHERE scope=$1 AND id=$2) ON CONFLICT(scope,id) DO NOTHING",params:vec![&scope,id,&encoded_intent]},
            SqlStatement{sql:"INSERT INTO org_tasks (scope,id,revision,record) SELECT $1,$2,$3,$4 WHERE EXISTS (SELECT 1 FROM org_task_delegations WHERE scope=$1 AND id=$2 AND intent=$5) ON CONFLICT(scope,id) DO NOTHING",params:vec![&scope,id,&revision,&encoded,&encoded_intent]},
            SqlStatement{sql:EVENT,params:vec![&scope,id,&revision,&encoded_event,&encoded]},
            SqlStatement{sql:INTENT,params:vec![&scope,id]},
            SqlStatement{sql:READ,params:vec![&scope,id]},
        ]).await?;
        let saved_intent = rows
            .get(3)
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref);
        if saved_intent != Some(encoded_intent.as_str()) {
            return Err(Error::RequestConflict);
        }
        let encoded = rows
            .get(4)
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        let saved = self.decode(encoded)?;
        if saved.binding.context().task() != task.binding.context().task() {
            return Err(Error::InvalidRecord);
        }
        Ok(saved)
    }
}
