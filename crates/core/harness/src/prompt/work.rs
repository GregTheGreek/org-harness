use super::TurnContext;
use crate::{ActionId, ArtifactId, Error, SessionBinding, TaskId, actions::Status};
use nanocode_durability_core::{Sql, SqlAccess, SqlRow, SqlStatement};
use serde::Serialize;
use std::num::{NonZeroU32, NonZeroU64};

const FILES: [&str; 2] = [
    "SELECT id,revision FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND json_extract(record,'$.session')=$3 AND json_extract(record,'$.task')=$4 ORDER BY id LIMIT CAST($5 AS INTEGER)",
    "SELECT id,revision FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND record::jsonb->>'session'=$3 AND record::jsonb->>'task'=$4 ORDER BY id LIMIT CAST($5 AS BIGINT)",
];
const TASKS: [&str; 2] = [
    "SELECT t.id,t.revision FROM org_task_origins o JOIN org_tasks t ON t.scope=o.scope AND t.id=o.id WHERE o.scope=$1 AND o.session=$2 AND json_extract(t.record,'$.binding.context.read_account')=$3 ORDER BY o.id LIMIT CAST($4 AS INTEGER)",
    "SELECT t.id,t.revision FROM org_task_origins o JOIN org_tasks t ON t.scope=o.scope AND t.id=o.id WHERE o.scope=$1 AND o.session=$2 AND t.record::jsonb#>>'{binding,context,read_account}'=$3 ORDER BY o.id LIMIT CAST($4 AS BIGINT)",
];
const ACTIONS_AFTER_PAGE: [&str; 2] = [
    "SELECT id,revision,json_extract(record,'$.state.status') FROM org_actions WHERE scope=$1 AND json_extract(record,'$.message.account')=$2 AND json_extract(record,'$.origin')=$3 AND json_extract(record,'$.task')=$4 AND id>$5 ORDER BY id LIMIT CAST($6 AS INTEGER)",
    r#"SELECT id,revision,record::jsonb#>>'{state,status}' FROM org_actions WHERE scope=$1 AND record::jsonb->'message'->>'account'=$2 AND record::jsonb->>'origin'=$3 AND record::jsonb->>'task'=$4 AND id COLLATE "C">$5 ORDER BY id COLLATE "C" LIMIT CAST($6 AS BIGINT)"#,
];

#[derive(Clone, Debug, Serialize)]
pub(super) struct SessionWork {
    #[serde(skip_serializing_if = "Option::is_none")]
    artifacts: Option<References<ArtifactId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tasks: Option<References<TaskId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    off_page_actions: Option<References<ActionId>>,
}

#[derive(Clone, Debug, Serialize)]
struct References<Id> {
    entries: Vec<Reference<Id>>,
    more: bool,
}

#[derive(Clone, Debug, Serialize)]
struct Reference<Id> {
    id: Id,
    revision: NonZeroU64,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
}

fn references<Id: TryFrom<String, Error = Error> + Ord>(
    rows: &[SqlRow],
    limit: NonZeroU32,
    actions_after: Option<&Id>,
) -> Result<Option<References<Id>>, Error> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut entries = Vec::new();
    for row in rows.iter().take(limit.get() as usize) {
        let (id, revision, status) = match (actions_after, row.as_slice()) {
            (None, [Some(id), Some(revision)]) => (id, revision, None),
            (Some(_), [Some(id), Some(revision), Some(value)]) => (
                id,
                revision,
                Some(serde_json::from_value(serde_json::Value::String(
                    value.clone(),
                ))?),
            ),
            _ => return Err(Error::InvalidRecord),
        };
        let id = Id::try_from(id.clone())?;
        if entries
            .last()
            .map(|last: &Reference<Id>| &last.id)
            .or(actions_after)
            .is_some_and(|previous| previous >= &id)
        {
            return Err(Error::InvalidRecord);
        }
        entries.push(Reference {
            id,
            status,
            revision: revision.parse().map_err(|_| Error::InvalidRecord)?,
        });
    }
    Ok(Some(References {
        more: rows.len() > entries.len(),
        entries,
    }))
}

impl SessionWork {
    pub(super) fn has_files(&self) -> bool {
        self.artifacts.is_some()
    }

    pub(super) fn has_actions(&self) -> bool {
        self.off_page_actions.is_some()
    }
}

impl TurnContext {
    pub async fn with_session_work(
        mut self,
        binding: &SessionBinding,
        sql: &dyn Sql,
        limit: NonZeroU32,
    ) -> Result<Self, Error> {
        self.authorize(binding)?;
        let scope = serde_json::to_string(&self.scope)?;
        let count = (u64::from(limit.get()) + 1).to_string();
        let account = self.read_account.as_str();
        let session = self.session.as_str();
        let mut statements = vec![
            SqlStatement {
                sql: sql.dialect().pick(&FILES),
                params: vec![&scope, account, session, self.task.as_str(), &count],
            },
            SqlStatement {
                sql: sql.dialect().pick(&TASKS),
                params: vec![&scope, session, account, &count],
            },
        ];
        let after = self.account_actions.as_ref().and_then(|page| page.next());
        if let Some(id) = after {
            statements.push(SqlStatement {
                sql: sql.dialect().pick(&ACTIONS_AFTER_PAGE),
                params: vec![
                    &scope,
                    account,
                    session,
                    self.task.as_str(),
                    id.as_str(),
                    &count,
                ],
            });
        }
        let rows = sql
            .run(SqlAccess::Read, "session.work", &statements)
            .await?;
        let [artifacts, tasks, remainder @ ..] = rows.as_slice() else {
            return Err(Error::InvalidRecord);
        };
        let work = SessionWork {
            artifacts: references(artifacts, limit, None)?,
            tasks: references(tasks, limit, None)?,
            off_page_actions: match (after, remainder) {
                (None, []) => None,
                (Some(id), [rows]) => references(rows, limit, Some(id))?,
                _ => return Err(Error::InvalidRecord),
            },
        };
        self.session_work =
            (work.has_files() || work.tasks.is_some() || work.has_actions()).then_some(work);
        Ok(self)
    }
}
