mod recall;
use crate::{Error, Scope, SessionBinding, SessionId};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
pub use recall::RecallPage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_harness_sessions (session_id TEXT PRIMARY KEY, binding TEXT NOT NULL)";
/// Session IDs that can never be bound again: a deleted space's sessions, and since
/// private chats became deletable, a deleted chat's session too. The name predates that.
const RETIRED: &str = "CREATE TABLE IF NOT EXISTS org_retired_space_sessions (session_id TEXT PRIMARY KEY, scope TEXT NOT NULL)";
const ARCHIVED: &str =
    "CREATE TABLE IF NOT EXISTS org_archived_sessions (session_id TEXT PRIMARY KEY)";
const INSERT: &str = "INSERT INTO org_harness_sessions (session_id, binding) SELECT $1,$2 WHERE NOT EXISTS (SELECT 1 FROM org_retired_space_sessions WHERE session_id=$1) ON CONFLICT (session_id) DO NOTHING";
const SELECT: &str = "SELECT binding FROM org_harness_sessions WHERE session_id = $1";
const LIST: &str = "SELECT binding FROM org_harness_sessions ORDER BY session_id";
const RECOVERY: &str = "CREATE TABLE IF NOT EXISTS org_session_recoveries (
    source TEXT NOT NULL, request TEXT NOT NULL, destination TEXT NOT NULL UNIQUE,
    PRIMARY KEY(source,request))";
const CLAIM: &str = "INSERT INTO org_session_recoveries(source,request,destination)
    VALUES ($1,$2,(SELECT session_id FROM org_harness_sessions WHERE session_id=$3 AND binding=$4))
    ON CONFLICT(source,request) DO UPDATE SET destination=CASE
        WHEN org_session_recoveries.destination=excluded.destination THEN excluded.destination END";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u32,
    binding: SessionBinding,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStart {
    Prepared,
    Claimed,
}

pub struct SessionRegistry {
    sql: Arc<dyn Sql>,
}

impl SessionRegistry {
    pub async fn prepare(&self, binding: &SessionBinding) -> Result<(), Error> {
        binding.authorize(binding.context().scope())?;
        let scope = serde_json::to_string(binding.context().scope())?;
        let encoded = serde_json::to_string(&Record {
            format: FORMAT,
            binding: binding.clone(),
        })?;
        let mut statements = vec![
            SqlStatement {
                sql: "INSERT INTO org_session_starts (session_id, state) SELECT $1, 'prepared' WHERE NOT EXISTS (SELECT 1 FROM org_harness_sessions WHERE session_id = $1) AND NOT EXISTS (SELECT 1 FROM org_retired_space_sessions WHERE session_id = $1) ON CONFLICT(session_id) DO NOTHING",
                params: vec![binding.session().as_str()],
            },
            SqlStatement {
                sql: INSERT,
                params: vec![binding.session().as_str(), &encoded],
            },
            SqlStatement {
                sql: SELECT,
                params: vec![binding.session().as_str()],
            },
            recall::index(&scope, binding, &encoded),
        ];
        if let Some(clean) = binding.recovery() {
            statements.push(SqlStatement {
                sql: CLAIM,
                params: vec![
                    clean.source().as_str(),
                    clean.request()?.as_str(),
                    binding.session().as_str(),
                    &encoded,
                ],
            });
        }
        let rows = self.sql.transaction("org_prepare", &statements).await?;
        let stored = rows
            .get(2)
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        if decode(stored)? != *binding
            || self
                .start_state(binding.context().scope(), binding.session())
                .await?
                .is_none()
        {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }

    pub async fn start_state(
        &self,
        scope: &Scope,
        session: &SessionId,
    ) -> Result<Option<SessionStart>, Error> {
        self.load(scope, session).await?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "org_start_state",
                &[SqlStatement {
                    sql: "SELECT state FROM org_session_starts WHERE session_id = $1",
                    params: vec![session.as_str()],
                }],
            )
            .await?;
        match rows.first().ok_or(Error::InvalidRecord)?.first() {
            None => Ok(None),
            Some(row) => match row.first().and_then(Option::as_deref) {
                Some("prepared") => Ok(Some(SessionStart::Prepared)),
                Some("claimed") => Ok(Some(SessionStart::Claimed)),
                _ => Err(Error::InvalidRecord),
            },
        }
    }

    pub async fn claim_start(&self, binding: &SessionBinding) -> Result<(), Error> {
        if self
            .load(binding.context().scope(), binding.session())
            .await?
            != *binding
        {
            return Err(Error::BindingConflict);
        }
        let rows = self.sql.transaction("org_claim_start", &[SqlStatement {
            sql: "UPDATE org_session_starts SET state = 'claimed' WHERE session_id = $1 AND state = 'prepared' RETURNING state",
            params: vec![binding.session().as_str()],
        }]).await?;
        if rows.first().ok_or(Error::InvalidRecord)?.len() != 1 {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }

    pub async fn retired_space_sessions(
        &self,
        org: &crate::organization::Organization,
        scope: &Scope,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<SessionId>, Error> {
        if org
            .space_of(scope)
            .is_none_or(|(_, space)| space.state != crate::organization::SpaceState::Deleted)
        {
            return Err(Error::AccessDenied);
        }
        let scope = serde_json::to_string(scope)?;
        let query =
            "SELECT session_id FROM org_retired_space_sessions WHERE scope=$1 ORDER BY session_id";
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "spaces.retired",
                &[SqlStatement {
                    sql: query,
                    params: vec![&scope],
                }],
            )
            .await?;
        let sessions = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                let [Some(id)] = row.as_slice() else {
                    return Err(Error::InvalidRecord);
                };
                SessionId::new(id.clone())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let required = serde_json::to_vec(&sessions)?.len();
        if required > max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: max_bytes.get(),
            });
        }
        Ok(sessions)
    }

    /// Whether a session in `scope` is archived. Archiving only moves a chat out of
    /// the main list; it keeps the binding, history and everything the chat started.
    pub async fn archived(&self, scope: &Scope, session: &SessionId) -> Result<bool, Error> {
        self.load(scope, session).await?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "org_session_archived",
                &[SqlStatement {
                    sql: "SELECT 1 FROM org_archived_sessions WHERE session_id = $1",
                    params: vec![session.as_str()],
                }],
            )
            .await?;
        Ok(!rows.first().ok_or(Error::InvalidRecord)?.is_empty())
    }

    pub async fn set_archived(
        &self,
        scope: &Scope,
        session: &SessionId,
        archived: bool,
    ) -> Result<(), Error> {
        self.load(scope, session).await?;
        let sql = if archived {
            "INSERT INTO org_archived_sessions (session_id) VALUES ($1) ON CONFLICT(session_id) DO NOTHING"
        } else {
            "DELETE FROM org_archived_sessions WHERE session_id = $1"
        };
        self.sql
            .transaction(
                "org_session_archive",
                &[SqlStatement {
                    sql,
                    params: vec![session.as_str()],
                }],
            )
            .await?;
        Ok(())
    }

    /// Deletes a session of `scope` for good: retires its ID so it is never bound
    /// again, then removes its binding, start, recall entry, archive mark and the
    /// conversation log kept in this SQL, in one transaction. A host that keeps the
    /// native transcript elsewhere erases it after this returns. Repeating the call
    /// for an already deleted session of the same scope succeeds, so a host can
    /// finish its own erasure after a lost response.
    pub async fn delete(&self, scope: &Scope, session: &SessionId) -> Result<(), Error> {
        let encoded = serde_json::to_string(scope)?;
        match self.load(scope, session).await {
            Ok(_) => {}
            Err(Error::NotFound) => {
                let rows = self
                    .sql
                    .run(
                        SqlAccess::Read,
                        "org_session_retired",
                        &[SqlStatement {
                            sql: "SELECT 1 FROM org_retired_space_sessions WHERE session_id = $1 AND scope = $2",
                            params: vec![session.as_str(), &encoded],
                        }],
                    )
                    .await?;
                return if rows.first().ok_or(Error::InvalidRecord)?.is_empty() {
                    Err(Error::NotFound)
                } else {
                    Ok(())
                };
            }
            Err(error) => return Err(error),
        }
        self.sql
            .run(
                SqlAccess::Schema,
                "conversation_schema",
                &[
                    SqlStatement {
                        sql: crate::conversation::SCHEMA,
                        params: vec![],
                    },
                    SqlStatement {
                        sql: crate::conversation::questions::SCHEMA,
                        params: vec![],
                    },
                ],
            )
            .await?;
        let mut statements = vec![SqlStatement {
            sql: "INSERT INTO org_retired_space_sessions (session_id,scope) VALUES ($1,$2) ON CONFLICT(session_id) DO NOTHING",
            params: vec![session.as_str(), &encoded],
        }];
        for sql in [
            "DELETE FROM org_session_starts WHERE session_id = $1",
            "DELETE FROM org_session_recall WHERE session_id = $1",
            "DELETE FROM org_archived_sessions WHERE session_id = $1",
            "DELETE FROM org_conversations WHERE session = $1",
            "DELETE FROM org_tool_questions WHERE session = $1",
            "DELETE FROM org_deferred_reads WHERE session_id = $1",
            "DELETE FROM org_harness_sessions WHERE session_id = $1",
        ] {
            statements.push(SqlStatement {
                sql,
                params: vec![session.as_str()],
            });
        }
        self.sql
            .transaction("org_session_delete", &statements)
            .await?;
        Ok(())
    }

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
        let schema = [
            SCHEMA,
            RETIRED,
            RECOVERY,
            ARCHIVED,
            "CREATE TABLE IF NOT EXISTS org_session_starts (session_id TEXT PRIMARY KEY, state TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS org_deferred_reads (session_id TEXT NOT NULL, request TEXT NOT NULL, revision TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY(session_id,request))",
            recall::INDEX,
            recall::PROGRESS,
            recall::START,
        ].map(|sql| SqlStatement { sql, params: vec![] });
        sql.run(SqlAccess::Schema, "org_schema", &schema).await?;
        Ok(Self { sql })
    }

    pub async fn register(&self, binding: &SessionBinding) -> Result<(), Error> {
        binding.authorize(binding.context().scope())?;
        if binding.recovery().is_some() || binding.branch().is_some() {
            if self
                .load(binding.context().scope(), binding.session())
                .await?
                != *binding
            {
                return Err(Error::BindingConflict);
            }
            return Ok(());
        }
        let scope = serde_json::to_string(binding.context().scope())?;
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
                    recall::index(&scope, binding, &encoded),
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
