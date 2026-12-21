use crate::{Error, Scope, SessionBinding, SessionId};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_harness_sessions (session_id TEXT PRIMARY KEY, binding TEXT NOT NULL)";
const INSERT: &str = "INSERT INTO org_harness_sessions (session_id, binding) VALUES ($1, $2) ON CONFLICT (session_id) DO NOTHING";
const SELECT: &str = "SELECT binding FROM org_harness_sessions WHERE session_id = $1";
const LIST: &str = "SELECT binding FROM org_harness_sessions ORDER BY session_id";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u32,
    binding: SessionBinding,
}

pub struct SessionRegistry {
    sql: Arc<dyn Sql>,
}

impl SessionRegistry {
    pub async fn sessions(
        &self,
        scope: &Scope,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<SessionId>, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "org_sessions",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![],
                }],
            )
            .await?;
        let mut sessions = vec![];
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let binding = decode(
                row.first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?,
            )?;
            if binding.context().scope() == scope {
                sessions.push(binding.session().clone());
            }
        }
        let required = serde_json::to_vec(&sessions)?.len();
        if required > max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: max_bytes.get(),
            });
        }
        Ok(sessions)
    }
    pub async fn open(sql: Arc<dyn Sql>) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "org_schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self { sql })
    }

    pub async fn register(&self, binding: &SessionBinding) -> Result<(), Error> {
        binding.authorize(binding.context().scope())?;
        let encoded = serde_json::to_string(&Record {
            format: FORMAT,
            binding: binding.clone(),
        })?;
        let rows = self
            .sql
            .transaction(
                "org_register",
                &[
                    SqlStatement {
                        sql: INSERT,
                        params: vec![binding.session().as_str(), &encoded],
                    },
                    SqlStatement {
                        sql: SELECT,
                        params: vec![binding.session().as_str()],
                    },
                ],
            )
            .await?;
        let stored = rows
            .get(1)
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        let restored = decode(stored)?;
        if &restored != binding {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }

    pub async fn load(&self, scope: &Scope, session: &SessionId) -> Result<SessionBinding, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "org_load",
                &[SqlStatement {
                    sql: SELECT,
                    params: vec![session.as_str()],
                }],
            )
            .await?;
        let stored = rows
            .first()
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        let binding = decode(stored)?;
        binding.authorize(scope)?;
        if binding.session() != session {
            return Err(Error::InvalidRecord);
        }
        Ok(binding)
    }
}

fn decode(encoded: &str) -> Result<SessionBinding, Error> {
    let record: Record = serde_json::from_str(encoded)?;
    if record.format != FORMAT {
        return Err(Error::InvalidRecord);
    }
    Ok(record.binding)
}
