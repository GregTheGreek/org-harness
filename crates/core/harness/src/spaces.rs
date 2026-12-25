//! Shared space turns. Nanocode's loop guard does not know who sent a turn, so the
//! host records each turn's sender here before it prompts a space session, and
//! each steer's sender before it steers the running turn. The harness guard
//! rechecks every one of them on every check.

use crate::{
    AccountId, Error, PrincipalId, RequestId, Scope, SessionBinding, SessionId, SessionRegistry,
    actions::ActionStore,
    artifacts::ScopedArtifacts,
    desk::DeskStore,
    memory::{MemorySpace, MemoryStore},
    organization::{Organization, SpaceState},
    tasks::{ScopedTasks, TaskAttempts},
};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, sync::Arc};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_space_turns (session TEXT NOT NULL, request TEXT NOT NULL, open TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY(session, request))";
const ADMIT: &str = "INSERT INTO org_space_turns (session, request, open, record) SELECT $1, $2, 'yes', $3 WHERE NOT EXISTS (SELECT 1 FROM org_space_turns WHERE session = $1 AND open = 'yes') ON CONFLICT(session, request) DO NOTHING";
const READ: &str = "SELECT record, open FROM org_space_turns WHERE session = $1 AND request = $2";
const CURRENT: &str = "SELECT record FROM org_space_turns WHERE session = $1 AND open = 'yes'";
const FINISH: &str = "UPDATE org_space_turns SET open = 'no' WHERE session = $1 AND request = $2";
const STEERS: &str = "CREATE TABLE IF NOT EXISTS org_space_steers (session TEXT NOT NULL, steer TEXT NOT NULL, turn TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY(session, steer))";
const STEER: &str = "INSERT INTO org_space_steers (session, steer, turn, record) SELECT $1, $2, $3, $4 WHERE EXISTS (SELECT 1 FROM org_space_turns WHERE session = $1 AND request = $3 AND open = 'yes') ON CONFLICT(session, steer) DO NOTHING";
const STEER_READ: &str = "SELECT record FROM org_space_steers WHERE session = $1 AND steer = $2";
const TURN_STEERS: &str =
    "SELECT record FROM org_space_steers WHERE session = $1 AND turn = $2 ORDER BY steer";

/// A message a member steered into a running space turn.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceSteer {
    pub session: SessionId,
    pub turn: RequestId,
    pub steer: RequestId,
    pub sender: PrincipalId,
    pub admitted_at_ms: i64,
}

/// One turn in a space session and the member who sent it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceTurn {
    pub session: SessionId,
    pub request: RequestId,
    pub sender: PrincipalId,
    pub admitted_at_ms: i64,
}

#[derive(Clone)]
pub struct SpaceTurns {
    sql: Arc<dyn Sql + Send + Sync>,
}

impl SpaceTurns {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "space_turns.schema",
            &[
                SqlStatement {
                    sql: SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: STEERS,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self { sql })
    }

    /// Records `sender` on a new turn of a space session. A session holds at most
    /// one open turn: while one runs, record later messages with `steer` and
    /// steer them into it, as Amp does. Retrying the same request by the same
    /// sender returns the recorded turn.
    pub async fn admit(
        &self,
        organization: &Organization,
        binding: &SessionBinding,
        request: RequestId,
        sender: PrincipalId,
        now_ms: i64,
    ) -> Result<SpaceTurn, Error> {
        organization.authorize_session(binding)?;
        organization.space_contributor(binding.context().scope(), &sender)?;
        if now_ms < 0 {
            return Err(Error::InvalidInput("negative host time".into()));
        }
        let turn = SpaceTurn {
            session: binding.session().clone(),
            request,
            sender,
            admitted_at_ms: now_ms,
        };
        let encoded = serde_json::to_string(&turn)?;
        let rows = self
            .sql
            .transaction(
                "space_turns.admit",
                &[
                    SqlStatement {
                        sql: ADMIT,
                        params: vec![turn.session.as_str(), turn.request.as_str(), &encoded],
                    },
                    SqlStatement {
                        sql: READ,
                        params: vec![turn.session.as_str(), turn.request.as_str()],
                    },
                ],
            )
            .await?;
        let row = rows.get(1).and_then(|rows| rows.first()).ok_or_else(|| {
            Error::InvalidInput("another space turn is still open in this session".into())
        })?;
        let stored = decode(row.first().and_then(Option::as_deref))?;
        if stored.session != turn.session
            || stored.request != turn.request
            || stored.sender != turn.sender
        {
            return Err(Error::RequestConflict);
        }
        if row.get(1).and_then(Option::as_deref) != Some("yes") {
            return Err(Error::InvalidInput("space turn already finished".into()));
        }
        Ok(stored)
    }

    /// Records `sender` on a message that joins the session's open turn. The host
    /// then passes it to nanocode with `Turn::steer_with_id` under the same ID.
    /// From then on the guard rechecks this sender with the turn's own sender.
    pub async fn steer(
        &self,
        organization: &Organization,
        binding: &SessionBinding,
        steer: RequestId,
        sender: PrincipalId,
        now_ms: i64,
    ) -> Result<SpaceSteer, Error> {
        organization.space_contributor(binding.context().scope(), &sender)?;
        let turn = self
            .authorize(organization, binding)
            .await?
            .ok_or(Error::AccessDenied)?;
        if now_ms < 0 {
            return Err(Error::InvalidInput("negative host time".into()));
        }
        let record = SpaceSteer {
            session: binding.session().clone(),
            turn: turn.request,
            steer,
            sender,
            admitted_at_ms: now_ms,
        };
        let encoded = serde_json::to_string(&record)?;
        let rows = self
            .sql
            .transaction(
                "space_turns.steer",
                &[
                    SqlStatement {
                        sql: STEER,
                        params: vec![
                            record.session.as_str(),
                            record.steer.as_str(),
                            record.turn.as_str(),
                            &encoded,
                        ],
                    },
                    SqlStatement {
                        sql: STEER_READ,
                        params: vec![record.session.as_str(), record.steer.as_str()],
                    },
                ],
            )
            .await?;
        let stored: SpaceSteer = serde_json::from_str(
            rows.get(1)
                .and_then(|rows| rows.first())
                .and_then(|row| row.first())
                .and_then(Option::as_deref)
                .ok_or_else(|| {
                    Error::InvalidInput("the turn already finished; admit a new turn".into())
                })?,
        )?;
        if stored.session != record.session
            || stored.turn != record.turn
            || stored.sender != record.sender
        {
            return Err(Error::RequestConflict);
        }
        Ok(stored)
    }

    /// Closes the turn after its result. The sender stays recorded.
    pub async fn finish(&self, binding: &SessionBinding, request: &RequestId) -> Result<(), Error> {
        let rows = self
            .sql
            .transaction(
                "space_turns.finish",
                &[
                    SqlStatement {
                        sql: FINISH,
                        params: vec![binding.session().as_str(), request.as_str()],
                    },
                    SqlStatement {
                        sql: READ,
                        params: vec![binding.session().as_str(), request.as_str()],
                    },
                ],
            )
            .await?;
        let row = rows
            .get(1)
            .and_then(|rows| rows.first())
            .ok_or(Error::NotFound)?;
        if decode(row.first().and_then(Option::as_deref))?.session != *binding.session() {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }

    /// The sender of a recorded turn.
    pub async fn read(&self, session: &SessionId, request: &RequestId) -> Result<SpaceTurn, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_turns.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![session.as_str(), request.as_str()],
                }],
            )
            .await?;
        let row = rows
            .first()
            .and_then(|rows| rows.first())
            .ok_or(Error::NotFound)?;
        let turn = decode(row.first().and_then(Option::as_deref))?;
        if turn.session != *session || turn.request != *request {
            return Err(Error::InvalidRecord);
        }
        Ok(turn)
    }

    /// Checks that a space session still belongs to its open space and that the
    /// sender of its open turn, and of every message steered into it, is still a
    /// contributor. Returns `None` for a member's private session, which this
    /// check does not cover.
    pub async fn authorize(
        &self,
        organization: &Organization,
        binding: &SessionBinding,
    ) -> Result<Option<SpaceTurn>, Error> {
        organization.authorize_session(binding)?;
        if organization.space_of(binding.context().scope()).is_none() {
            return Ok(None);
        }
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_turns.current",
                &[SqlStatement {
                    sql: CURRENT,
                    params: vec![binding.session().as_str()],
                }],
            )
            .await?;
        let row = rows
            .first()
            .and_then(|rows| rows.first())
            .ok_or(Error::AccessDenied)?;
        let turn = decode(row.first().and_then(Option::as_deref))?;
        if turn.session != *binding.session() {
            return Err(Error::InvalidRecord);
        }
        let scope = binding.context().scope();
        organization.space_contributor(scope, &turn.sender)?;
        let steers = self
            .sql
            .run(
                SqlAccess::Read,
                "space_turns.steers",
                &[SqlStatement {
                    sql: TURN_STEERS,
                    params: vec![turn.session.as_str(), turn.request.as_str()],
                }],
            )
            .await?;
        for row in steers.first().ok_or(Error::InvalidRecord)? {
            let steer: SpaceSteer = serde_json::from_str(
                row.first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?,
            )?;
            if steer.session != turn.session || steer.turn != turn.request {
                return Err(Error::InvalidRecord);
            }
            organization.space_contributor(scope, &steer.sender)?;
        }
        Ok(Some(turn))
    }
}

fn decode(encoded: Option<&str>) -> Result<SpaceTurn, Error> {
    Ok(serde_json::from_str(encoded.ok_or(Error::InvalidRecord)?)?)
}

/// Removes everything a deleted space stored in organization SQL: its sessions'
/// bindings and senders, drafts, tasks, documents, imports, learning queue and
/// notes. Returns the removed session IDs, whose native transcripts live in the
/// host's session stores for the host to delete. Safe to repeat.
pub async fn purge(
    sql: Arc<dyn Sql + Send + Sync>,
    organization: &Organization,
    space: &Scope,
    max_bytes: NonZeroUsize,
) -> Result<Vec<SessionId>, Error> {
    let (_, record) = organization.space_of(space).ok_or(Error::NotFound)?;
    if record.state != SpaceState::Deleted {
        return Err(Error::InvalidInput(
            "delete the space before purging it".into(),
        ));
    }
    let account: &AccountId = &record.account;
    DeskStore::open(sql.clone(), space.clone(), account.clone(), max_bytes).await?;
    ActionStore::open(sql.clone()).await?;
    ScopedTasks::open(sql.clone(), space.clone(), max_bytes).await?;
    TaskAttempts::open(sql.clone(), space.clone(), max_bytes).await?;
    ScopedArtifacts::open(sql.clone(), space.clone(), account.clone(), max_bytes).await?;
    MemoryStore::open(sql.clone()).await?;
    SpaceTurns::open(sql.clone()).await?;
    crate::catalog::CatalogStore::open(sql.clone(), space.clone(), account.clone(), max_bytes)
        .await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let sessions = registry.sessions(space, max_bytes).await?;
    let scope = serde_json::to_string(space)?;
    let notes = serde_json::to_string(&MemorySpace::project(space))?;
    let mut statements: Vec<SqlStatement<'_>> = [
        "DELETE FROM org_catalog WHERE scope = $1",
        "DELETE FROM org_desk WHERE scope = $1",
        "DELETE FROM org_actions WHERE scope = $1",
        "DELETE FROM org_action_outbox WHERE scope = $1",
        "DELETE FROM org_task_delegations WHERE scope = $1",
        "DELETE FROM org_tasks WHERE scope = $1",
        "DELETE FROM org_task_outbox WHERE scope = $1",
        "DELETE FROM org_task_attempts WHERE scope = $1",
        "DELETE FROM org_task_attempt_finishes WHERE scope = $1",
        "DELETE FROM org_artifact_heads WHERE scope = $1",
        "DELETE FROM org_artifact_versions WHERE scope = $1",
    ]
    .into_iter()
    .map(|sql| SqlStatement {
        sql,
        params: vec![&scope],
    })
    .collect();
    for sql in [
        "DELETE FROM org_memory WHERE space = $1",
        "DELETE FROM org_memory_receipts WHERE space = $1",
    ] {
        statements.push(SqlStatement {
            sql,
            params: vec![&notes],
        });
    }
    for session in &sessions {
        for sql in [
            "DELETE FROM org_session_starts WHERE session_id = $1",
            "DELETE FROM org_harness_sessions WHERE session_id = $1",
            "DELETE FROM org_space_turns WHERE session = $1",
            "DELETE FROM org_space_steers WHERE session = $1",
        ] {
            statements.push(SqlStatement {
                sql,
                params: vec![session.as_str()],
            });
        }
    }
    sql.transaction("spaces.purge", &statements).await?;
    Ok(sessions)
}
