//! The `activity` read: the work agents started, grouped by where it lives. The
//! caller's private tasks come only from their own scope; each space's tasks come
//! only from spaces they belong to now, rechecked on every read, so a removed
//! member or a deleted space shows nothing. Entries carry task details, lifecycle
//! and the latest execution receipt, never transcripts or model reasoning. A
//! task's origin is the session that recorded it, or null when none was recorded.
//! `archived` marks a task someone moved out of the lists; it changes nothing else.
use super::Policy;
use crate::Result;
use nanocode_durability_core::Sql;
use org_harness_runtime::{organization::OrganizationStore, tasks::*, *};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn read(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
) -> Result<Value> {
    let org = OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
        .await?
        .load()
        .await?;
    let private = org.access(principal)?.scope().clone();
    let mut places = vec![json!({"kind":"private","tasks":tasks(&sql, policy, &private).await?})];
    for (scope, space) in org.member_spaces(principal) {
        let (id, _) = org.space_of(&scope).ok_or(Error::AccessDenied)?;
        places.push(json!({
            "kind":"space",
            "space":id,
            "name":space.name,
            "state":space.state,
            "role":org.space_member(&scope, principal)?,
            "tasks":tasks(&sql, policy, &scope).await?,
        }));
    }
    let value = json!({"places":places});
    let required = serde_json::to_vec(&value)?.len();
    if required > policy.workspace_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: policy.workspace_bytes.get(),
        }
        .into());
    }
    Ok(value)
}

async fn tasks(
    sql: &Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    scope: &Scope,
) -> Result<Vec<Value>> {
    let store = ScopedTasks::open(sql.clone(), scope.clone(), policy.workspace_bytes).await?;
    let origins = store.origins().await?;
    let archived = store.archived().await?;
    let attempts = TaskAttempts::open(sql.clone(), scope.clone(), policy.workspace_bytes)
        .await?
        .list()
        .await?;
    Ok(store
        .list()
        .await?
        .into_iter()
        .map(|task| {
            let summary = task.summary();
            let attempt = attempts
                .iter()
                .find(|a| a.task == summary.id && a.session == summary.session);
            json!({
                "id":summary.id,
                "session":summary.session,
                "origin":origins.get(&summary.id),
                "details":summary.details,
                "revision":summary.revision,
                "state":summary.state,
                "attempt":attempt.map(|a| json!({"revision":a.revision,"state":a.state})),
                "archived":archived.contains(&summary.id),
            })
        })
        .collect())
}
