use crate::{AccountId, ActionId, Error, Scope, SessionId, TaskId, actions, tasks};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, sync::Arc};

macro_rules! bounded {
    ($sqlite:literal, $postgres:literal) => {
        [
            concat!("WITH headings AS (", $sqlite, "), sized AS (
             SELECT id,heading,1+SUM(1+COALESCE(length(CAST(heading AS BLOB)),0)) OVER () AS bytes,
                    ROW_NUMBER() OVER (ORDER BY id) AS position FROM headings
             ) SELECT CASE WHEN bytes<=CAST($2 AS INTEGER) THEN heading END,CAST(bytes AS TEXT)
             FROM sized WHERE position=1 OR bytes<=CAST($2 AS INTEGER) ORDER BY id"),
            concat!("WITH headings AS (", $postgres, "), sized AS (
             SELECT id,heading,1+SUM(1+COALESCE(octet_length(heading),0)) OVER () AS bytes,
                    ROW_NUMBER() OVER (ORDER BY id) AS position FROM headings
             ) SELECT CASE WHEN bytes<=$2::text::numeric THEN heading END,bytes::text
             FROM sized WHERE position=1 OR bytes<=$2::text::numeric ORDER BY id"),
        ]
    };
}

const TASKS: [&str; 2] = bounded!(
    "SELECT t.id,
        CASE WHEN t.record->>'$.format'=1 AND t.record->>'$.binding.context.scope'=json(t.scope)
             AND t.record->>'$.binding.context.task'=t.id AND t.record->'$.revision'=t.revision
             AND (a.id IS NULL OR (a.record->>'$.task'=t.id AND a.record->'$.revision'=a.revision
                  AND a.record->>'$.session'=t.record->>'$.binding.session'))
        THEN json_object('id',t.id,'revision',t.record->'$.revision','session',t.record->'$.binding.session',
             'title',t.record->'$.details.title','status',t.record->'$.state.status',
             'attempt',CASE WHEN a.id IS NOT NULL THEN json_object('revision',a.record->'$.revision',
                'status',a.record->'$.state.status','at_ms',CASE WHEN a.record->>'$.state.status'='reserved'
                 THEN a.record->'$.state.started_at_ms' ELSE a.record->'$.state.finished_at_ms' END) END)
        END AS heading
     FROM org_tasks t LEFT JOIN org_task_attempts a ON a.scope=t.scope AND a.id=t.id WHERE t.scope=$1",
    r#"SELECT t.id COLLATE "C" AS id,
        CASE WHEN t.record::jsonb->>'format'='1' AND t.record::jsonb#>'{binding,context,scope}'=t.scope::jsonb
             AND t.record::jsonb#>>'{binding,context,task}'=t.id AND t.record::jsonb->>'revision'=t.revision
             AND (a.id IS NULL OR (a.record::jsonb->>'task'=t.id AND a.record::jsonb->>'revision'=a.revision
                  AND a.record::jsonb->>'session'=t.record::jsonb#>>'{binding,session}'))
        THEN jsonb_build_object('id',t.id,'revision',t.record::jsonb->'revision','session',t.record::jsonb#>'{binding,session}',
             'title',t.record::jsonb#>'{details,title}','status',t.record::jsonb#>'{state,status}',
             'attempt',CASE WHEN a.id IS NOT NULL THEN jsonb_build_object('revision',a.record::jsonb->'revision',
                'status',a.record::jsonb#>'{state,status}','at_ms',CASE WHEN a.record::jsonb#>>'{state,status}'='reserved'
                 THEN a.record::jsonb#>'{state,started_at_ms}' ELSE a.record::jsonb#>'{state,finished_at_ms}' END) END)::text
        END AS heading
     FROM org_tasks t LEFT JOIN org_task_attempts a ON a.scope=t.scope AND a.id=t.id WHERE t.scope=$1"#
);

const ACTIONS: [&str; 2] = bounded!(
    "SELECT id,CASE WHEN record->>'$.format'=CASE record->>'$.message.destination.kind' WHEN 'addressed_reply' THEN 2 ELSE 1 END AND record->>'$.scope'=json(scope)
         AND record->>'$.id'=id AND record->'$.revision'=revision
       THEN json_object('id',id,'revision',record->'$.revision','origin',record->'$.origin','task',record->'$.task',
            'account',record->'$.message.account','destination',record->'$.message.destination','status',record->'$.state.status')
       END AS heading FROM org_actions WHERE scope=$1",
    r#"SELECT id COLLATE "C" AS id,CASE WHEN record::jsonb->>'format'=CASE record::jsonb#>>'{message,destination,kind}' WHEN 'addressed_reply' THEN '2' ELSE '1' END AND record::jsonb->'scope'=scope::jsonb
         AND record::jsonb->>'id'=id AND record::jsonb->>'revision'=revision
       THEN jsonb_build_object('id',id,'revision',record::jsonb->'revision','origin',record::jsonb->'origin','task',record::jsonb->'task',
            'account',record::jsonb#>'{message,account}','destination',record::jsonb#>'{message,destination}','status',record::jsonb#>'{state,status}')::text
       END AS heading FROM org_actions WHERE scope=$1"#
);

#[derive(Deserialize, Serialize)]
struct Attempt {
    status: String,
    revision: u64,
    at_ms: i64,
}

#[derive(Deserialize, Serialize)]
pub struct TaskHeading {
    pub id: TaskId,
    pub revision: u64,
    pub session: SessionId,
    pub title: String,
    pub status: String,
    #[serde(skip)]
    pub terminal: bool,
    attempt: Option<Attempt>,
}

#[derive(Deserialize, Serialize)]
pub struct ActionHeading {
    pub id: ActionId,
    pub task: TaskId,
    pub revision: u64,
    pub status: String,
    #[serde(skip_serializing)]
    pub origin: SessionId,
    #[serde(skip_serializing)]
    pub account: AccountId,
    #[serde(skip_serializing)]
    pub destination: actions::Destination,
}

impl ActionHeading {
    pub fn refresh(&mut self, action: actions::Action) -> Result<(), Error> {
        if self.id != action.id
            || self.task != action.task
            || self.origin != action.origin
            || self.account != action.message.account
            || self.destination != action.message.destination
            || self.revision.checked_add(1) != Some(action.revision)
        {
            return Err(Error::RevisionConflict);
        }
        self.revision = action.revision;
        self.status = action.state.label().to_owned();
        Ok(())
    }
}

pub struct WorkHistory {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    bytes: NonZeroUsize,
}

impl WorkHistory {
    pub fn new(sql: Arc<dyn Sql + Send + Sync>, scope: Scope, bytes: NonZeroUsize) -> Self {
        Self { sql, scope, bytes }
    }

    pub async fn tasks(&self) -> Result<Vec<TaskHeading>, Error> {
        tasks::ScopedTasks::open(self.sql.clone(), self.scope.clone(), self.bytes).await?;
        tasks::TaskAttempts::open(self.sql.clone(), self.scope.clone(), self.bytes).await?;
        let mut rows = self.read::<TaskHeading>("work.tasks", &TASKS).await?;
        for task in &mut rows {
            if task.revision == 0
                || task.title.trim().is_empty()
                || !tasks::TaskSearch::STATUSES.contains(&task.status.as_str())
                || task.attempt.as_ref().is_some_and(|a| {
                    a.revision == 0
                        || a.revision > task.revision
                        || a.at_ms < 0
                        || !matches!(a.status.as_str(), "reserved" | "finished" | "failed")
                })
            {
                return Err(Error::InvalidRecord);
            }
            task.terminal = matches!(task.status.as_str(), "completed" | "cancelled");
        }
        Ok(rows)
    }

    pub async fn actions(&self) -> Result<Vec<ActionHeading>, Error> {
        actions::ActionStore::open(self.sql.clone()).await?;
        let rows = self.read::<ActionHeading>("work.actions", &ACTIONS).await?;
        for action in &rows {
            if action.revision == 0
                || serde_json::from_value::<actions::Status>(action.status.clone().into()).is_err()
            {
                return Err(Error::InvalidRecord);
            }
        }
        Ok(rows)
    }

    async fn read<T: serde::de::DeserializeOwned>(
        &self,
        operation: &'static str,
        query: &[&'static str; 2],
    ) -> Result<Vec<T>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let size = self.bytes.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                operation,
                &[SqlStatement {
                    sql: self.sql.dialect().pick(query),
                    params: vec![&scope, &size],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut result = Vec::with_capacity(rows.len());
        for row in rows {
            let [heading, Some(total)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let required = total.parse().map_err(|_| Error::InvalidRecord)?;
            if required > self.bytes.get() {
                return Err(Error::BudgetExceeded {
                    required,
                    allowed: self.bytes.get(),
                });
            }
            result.push(serde_json::from_str(
                heading.as_deref().ok_or(Error::InvalidRecord)?,
            )?);
        }
        Ok(result)
    }
}
