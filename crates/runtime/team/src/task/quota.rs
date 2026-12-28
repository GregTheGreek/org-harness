use crate::Result;
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use remorse_runtime::{Error, Scope};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    window_ms: NonZeroU32,
    turns: NonZeroU32,
    requests: NonZeroU32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    limits: Limits,
    reset_at_ms: i64,
    turns: u32,
    requests: u32,
}

pub(crate) enum Charge {
    Turn,
    Request,
}

const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS org_task_quota (caller TEXT PRIMARY KEY, record TEXT NOT NULL)";
const READ: &str = "SELECT record FROM org_task_quota WHERE caller=$1";
const WRITE: &str = "INSERT INTO org_task_quota (caller,record) SELECT $1,$2 WHERE $3='' OR EXISTS (SELECT 1 FROM org_task_quota WHERE caller=$1 AND record=$3) ON CONFLICT(caller) DO UPDATE SET record=excluded.record WHERE org_task_quota.record=$3 RETURNING record";

async fn load(sql: &dyn Sql, scope: &Scope) -> Result<(String, Option<Window>)> {
    let caller = serde_json::to_string(&(scope.organization(), scope.principal()))?;
    sql.run(
        SqlAccess::Schema,
        "tasks.quota.schema",
        &[SqlStatement {
            sql: SCHEMA,
            params: vec![],
        }],
    )
    .await?;
    let rows = sql
        .run(
            SqlAccess::Read,
            "tasks.quota.read",
            &[SqlStatement {
                sql: READ,
                params: vec![&caller],
            }],
        )
        .await?;
    let window = match rows.first().ok_or(Error::InvalidRecord)?.as_slice() {
        [] => None,
        [row] => {
            let [Some(value)] = row.as_slice() else {
                return Err(Error::InvalidRecord.into());
            };
            let window: Window = serde_json::from_str(value)?;
            if window.turns > window.limits.turns.get()
                || window.requests > window.limits.requests.get()
                || window.reset_at_ms < i64::from(window.limits.window_ms.get())
            {
                return Err(Error::InvalidRecord.into());
            }
            Some(window)
        }
        _ => return Err(Error::InvalidRecord.into()),
    };
    Ok((caller, window))
}

pub(crate) async fn status(sql: &dyn Sql, scope: &Scope) -> Result<Option<Window>> {
    Ok(load(sql, scope).await?.1)
}

pub(crate) async fn charge(
    sql: &dyn Sql,
    scope: &Scope,
    policy: Option<&str>,
    now: i64,
    charge: Charge,
) -> Result<Option<u64>> {
    let (caller, previous) = load(sql, scope).await?;
    let Some(policy) = policy else {
        return if previous.is_some() {
            Err("Restore the configured task quota before resuming".into())
        } else {
            Ok(None)
        };
    };
    let limits: Limits = serde_json::from_str(policy)
        .map_err(|_| Error::InvalidInput("Invalid host task quota".into()))?;
    let base = previous
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?
        .unwrap_or_default();
    let mut window = match previous {
        Some(current) if current.reset_at_ms > now => {
            if current.limits != limits
                || now < current.reset_at_ms - i64::from(current.limits.window_ms.get())
            {
                return Err("Task quota policy or clock changed during an active window".into());
            }
            current
        }
        _ => Window {
            limits,
            reset_at_ms: now
                .checked_add(i64::from(limits.window_ms.get()))
                .ok_or(Error::InvalidRecord)?,
            turns: 0,
            requests: 0,
        },
    };
    if window.requests == limits.requests.get()
        || (matches!(charge, Charge::Turn) && window.turns == limits.turns.get())
    {
        return Ok(Some(window.reset_at_ms.try_into()?));
    }
    match charge {
        Charge::Turn => window.turns += 1,
        Charge::Request => window.requests += 1,
    }
    let encoded = serde_json::to_string(&window)?;
    let saved = sql
        .transaction(
            "tasks.quota.charge",
            &[SqlStatement {
                sql: WRITE,
                params: vec![&caller, &encoded, &base],
            }],
        )
        .await?;
    if saved
        .first()
        .and_then(|r| r.first())
        .and_then(|r| r.first())
        .and_then(Option::as_deref)
        != Some(&encoded)
    {
        return Err(Error::RevisionConflict.into());
    }
    Ok(None)
}
