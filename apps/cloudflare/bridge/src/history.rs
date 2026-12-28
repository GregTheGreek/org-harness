use crate::Limits;
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use remorse::{Error, SessionBinding, history::remote::HistoryRead};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Bind { binding: Box<SessionBinding> },
    Check { read: Box<HistoryRead> },
    Read { read: Box<HistoryRead> },
    ReadChat { read: Box<HistoryRead> },
}

pub async fn execute(
    sql: Arc<dyn Sql + Send + Sync>,
    limits: Limits,
    command: Command,
) -> Result<Value, Error> {
    remorse::upgrade_scopes(sql.as_ref()).await?;
    sql.run(SqlAccess::Schema, "history.schema", &[SqlStatement {
        sql: "CREATE TABLE IF NOT EXISTS org_history_host (id INTEGER PRIMARY KEY CHECK(id = 1), binding TEXT NOT NULL)", params: vec![],
    }]).await?;
    match command {
        Command::Bind { binding } => {
            binding.authorize(binding.context().scope())?;
            let encoded = serde_json::to_string(&binding)?;
            sql.transaction("history.bind", &[SqlStatement {
                sql: "INSERT INTO org_history_host (id,binding) VALUES (1,$1) ON CONFLICT(id) DO NOTHING", params: vec![&encoded],
            }]).await?;
            if load(&*sql).await? != *binding {
                return Err(Error::BindingConflict);
            }
            Ok(json!({"bound":true}))
        }
        Command::Check { read } => {
            check(&*sql, &read).await?;
            Ok(
                json!({"op":"session","scope":read.caller().context().scope(),"session":read.caller().session(),"command":{"op":"history_validate","read":read}}),
            )
        }
        Command::Read { read } => project(sql, limits, &read, None).await,
        Command::ReadChat { read } => {
            check(&*sql, &read).await?;
            let Some(provider) = crate::chat::history_provider(&*sql, read.target()).await? else {
                return Ok(
                    json!({"success":false,"output":"No private conversation has been started for this session"}),
                );
            };
            project(sql, limits, &read, Some(provider)).await
        }
    }
}

async fn project(
    sql: Arc<dyn Sql + Send + Sync>,
    limits: Limits,
    read: &HistoryRead,
    provider: Option<&str>,
) -> Result<Value, Error> {
    check(&*sql, read).await?;
    let projection = provider.map(remorse::history_projection).transpose()?;
    read.project(
        sql,
        limits.into(),
        limits.tool_output_tokens,
        projection.as_deref(),
    )
    .await
}

async fn check(sql: &dyn Sql, read: &HistoryRead) -> Result<(), Error> {
    if load(sql).await? != *read.target() {
        return Err(Error::BindingConflict);
    }
    if read.caller().context().scope() != read.target().context().scope()
        || read.caller().context().read_account() != read.target().context().read_account()
    {
        return Err(Error::AccessDenied);
    }
    Ok(())
}

async fn load(sql: &dyn Sql) -> Result<SessionBinding, Error> {
    let rows = sql
        .run(
            SqlAccess::Read,
            "history.binding",
            &[SqlStatement {
                sql: "SELECT binding FROM org_history_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    let encoded = rows
        .first()
        .and_then(|rows| rows.first())
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
        .ok_or(Error::NotFound)?;
    Ok(serde_json::from_str(encoded)?)
}
