//! Shared space turns. Nanocode's loop guard does not know who sent a turn, so the
//! host records each turn's sender here before it prompts a space session, and
//! each steer's sender before it steers the running turn. The harness guard
//! rechecks every one of them on every check.

use crate::{
    AccountId, Error, PrincipalId, RequestId, Scope, SessionBinding, SessionId, SessionRegistry,
    actions::ActionStore,
    artifacts::ScopedArtifacts,
    memory::{MemoryScope, MemoryStore},
    organization::{Organization, SpaceState},
    records::RecordStore,
    tasks::{ScopedTasks, TaskAttempts},
};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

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

    /// The session's open turn, if any, so a host can close one that a restart
    /// left open. It checks no access; `authorize` does.
    pub async fn open_turn(&self, session: &SessionId) -> Result<Option<SpaceTurn>, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_turns.open",
                &[SqlStatement {
                    sql: CURRENT,
                    params: vec![session.as_str()],
                }],
            )
            .await?;
        rows.first()
            .and_then(|rows| rows.first())
            .map(|row| decode(row.first().and_then(Option::as_deref)))
            .transpose()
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

const MESSAGES: &str = "CREATE TABLE IF NOT EXISTS org_space_messages (space TEXT NOT NULL, seq INTEGER NOT NULL, request TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY(space, seq), UNIQUE(space, request))";
// `$4` is the newest message a pick answers: the post is refused when a later
// message already asked the agent, so a stale pick never answers the wrong question.
const POST: &str = "INSERT INTO org_space_messages (space, seq, request, record) SELECT $1, COALESCE((SELECT MAX(seq) FROM org_space_messages WHERE space = $1), 0) + 1, $2, $3 WHERE NOT EXISTS (SELECT 1 FROM org_space_messages WHERE space = $1 AND seq > CAST($4 AS INTEGER) AND json_extract(record, '$.mention') = 1) ON CONFLICT(space, request) DO NOTHING";
const POSTED: &str =
    "SELECT CAST(seq AS TEXT), record FROM org_space_messages WHERE space = $1 AND request = $2";
const PAGE: &str = "SELECT CAST(seq AS TEXT), record FROM org_space_messages WHERE space = $1 AND seq > CAST($2 AS INTEGER) ORDER BY seq LIMIT CAST($3 AS INTEGER)";
const REFUSALS: &str = "CREATE TABLE IF NOT EXISTS org_space_refusals (space TEXT NOT NULL, request TEXT NOT NULL, reason TEXT NOT NULL, PRIMARY KEY(space, request))";
const REFUSE: &str = "INSERT INTO org_space_refusals (space, request, reason) SELECT $1, $2, $3 WHERE EXISTS (SELECT 1 FROM org_space_messages WHERE space = $1 AND request = $2) ON CONFLICT(space, request) DO UPDATE SET reason = excluded.reason";
const REFUSED: &str = "SELECT request, reason FROM org_space_refusals WHERE space = $1 AND request IN (SELECT value FROM json_each($2))";

/// Why the space's agent did not take a message that mentioned it. Hosts record
/// one so members see what to do instead of a guess.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// No model is signed in on this host.
    NoModel,
    /// The host could not confirm the model sign-in.
    ModelUnconfirmed,
    /// The agent was answering another message in this space. Not shown as a refusal:
    /// the host answers the message once that reply ends.
    Busy,
    /// The conversation since the agent's last reply does not fit one request.
    TooLong,
    /// The space's session or the host used up its reply budget.
    TurnLimit,
    /// The turn could not start for another reason; the host logged it.
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Posted {
    request: RequestId,
    sender: PrincipalId,
    text: String,
    at_ms: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mention: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    attached: u32,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Whether a message asks the space's agent: it names `@agent` as a word.
pub fn mentions_agent(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '@' || c == '-' || c == '_'))
        .any(|word| word.eq_ignore_ascii_case("@agent"))
}

/// A message one member wrote in a space's shared chat. `seq` orders the
/// space's history; members page with it to see new messages.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpaceMessage {
    pub seq: u64,
    pub request: RequestId,
    pub sender: PrincipalId,
    pub text: String,
    pub at_ms: i64,
    /// The message asks the space's agent to answer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mention: bool,
    /// How many images the host stored with the message. A message with
    /// images may have no text.
    #[serde(skip_serializing_if = "is_zero")]
    pub attached: u32,
}

/// One page of a space's history after a known message. `next` is set when more
/// messages follow.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpacePage {
    pub messages: Vec<SpaceMessage>,
    pub next: Option<u64>,
}

/// The people-to-people chat of a space, like a channel. Posting runs no model:
/// it only records who wrote what. Every post rechecks that the sender is a
/// contributor of the open space, and every read that the reader is still a
/// member, so removed or revoked members lose the history at once.
#[derive(Clone)]
pub struct SpaceMessages {
    sql: Arc<dyn Sql + Send + Sync>,
}

impl SpaceMessages {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "space_messages.schema",
            &[
                SqlStatement {
                    sql: MESSAGES,
                    params: vec![],
                },
                SqlStatement {
                    sql: REFUSALS,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self { sql })
    }

    /// Records why the agent did not take the message `request`. A later
    /// reason replaces an earlier one; a reply, once recorded, takes precedence.
    pub async fn refuse(
        &self,
        space: &Scope,
        request: &RequestId,
        reason: Refusal,
    ) -> Result<(), Error> {
        let key = serde_json::to_string(space)?;
        let reason = serde_json::to_value(reason)?;
        let reason = reason.as_str().ok_or(Error::InvalidRecord)?;
        self.sql
            .transaction(
                "space_messages.refuse",
                &[SqlStatement {
                    sql: REFUSE,
                    params: vec![&key, request.as_str(), reason],
                }],
            )
            .await?;
        Ok(())
    }

    /// The recorded refusals among `requests`. It checks no access; `page` does.
    pub async fn refusals(
        &self,
        space: &Scope,
        requests: &[&RequestId],
    ) -> Result<std::collections::BTreeMap<RequestId, Refusal>, Error> {
        if requests.is_empty() {
            return Ok(Default::default());
        }
        let key = serde_json::to_string(space)?;
        let list = serde_json::to_string(requests)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_messages.refusals",
                &[SqlStatement {
                    sql: REFUSED,
                    params: vec![&key, &list],
                }],
            )
            .await?;
        rows.first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                let field = |i: usize| {
                    row.get(i)
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)
                };
                Ok((
                    RequestId::new(field(0)?)?,
                    serde_json::from_value(serde_json::Value::String(field(1)?.into()))?,
                ))
            })
            .collect()
    }

    pub async fn posted(
        &self,
        organization: &Organization,
        space: &Scope,
        request: &RequestId,
        reader: &PrincipalId,
    ) -> Result<SpaceMessage, Error> {
        organization.space_contributor(space, reader)?;
        let key = serde_json::to_string(space)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_messages.posted",
                &[SqlStatement {
                    sql: POSTED,
                    params: vec![&key, request.as_str()],
                }],
            )
            .await?;
        let post = message(
            rows.first()
                .and_then(|rows| rows.first())
                .ok_or(Error::NotFound)?,
        )?;
        if &post.request != request {
            return Err(Error::InvalidRecord);
        }
        organization.space_contributor(space, &post.sender)?;
        Ok(post)
    }

    /// Appends `text` from `sender`. Retrying the same request with the same
    /// sender and text returns the recorded message; anything else under that
    /// request ID is a conflict. With `after`, the post is refused when a
    /// message after that `seq` already mentions the agent.
    #[allow(clippy::too_many_arguments)]
    pub async fn post(
        &self,
        organization: &Organization,
        space: &Scope,
        request: RequestId,
        sender: PrincipalId,
        text: String,
        attached: u32,
        after: Option<u64>,
        now_ms: i64,
        max_bytes: NonZeroUsize,
    ) -> Result<SpaceMessage, Error> {
        organization.space_contributor(space, &sender)?;
        if text.trim().is_empty() && attached == 0 {
            return Err(Error::InvalidInput(
                "a message needs text or an image".into(),
            ));
        }
        if text.len() > max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: text.len(),
                allowed: max_bytes.get(),
            });
        }
        if now_ms < 0 {
            return Err(Error::InvalidInput("negative host time".into()));
        }
        let key = serde_json::to_string(space)?;
        let posted = Posted {
            request,
            sender,
            mention: mentions_agent(&text),
            text,
            at_ms: now_ms,
            attached,
        };
        let encoded = serde_json::to_string(&posted)?;
        let after = after.map_or(i64::MAX.to_string(), |seq| seq.to_string());
        let rows = self
            .sql
            .transaction(
                "space_messages.post",
                &[
                    SqlStatement {
                        sql: POST,
                        params: vec![&key, posted.request.as_str(), &encoded, &after],
                    },
                    SqlStatement {
                        sql: POSTED,
                        params: vec![&key, posted.request.as_str()],
                    },
                ],
            )
            .await?;
        let row = rows.get(1).and_then(|rows| rows.first()).ok_or_else(|| {
            Error::InvalidInput(
                "someone asked the agent again since; answer the newer question".into(),
            )
        })?;
        let stored = message(row)?;
        if stored.request != posted.request
            || stored.sender != posted.sender
            || stored.text != posted.text
            || stored.attached != posted.attached
        {
            return Err(Error::RequestConflict);
        }
        Ok(stored)
    }

    /// Messages after `after`, oldest first, for a current member of the space,
    /// contributor or viewer. Archived spaces stay readable; at most `limit`
    /// messages and `max_bytes` of text return.
    pub async fn page(
        &self,
        organization: &Organization,
        space: &Scope,
        reader: &PrincipalId,
        after: u64,
        limit: NonZeroU32,
        max_bytes: NonZeroUsize,
    ) -> Result<SpacePage, Error> {
        organization.space_member(space, reader)?;
        let key = serde_json::to_string(space)?;
        let after_text = after.to_string();
        let fetch = (u64::from(limit.get()) + 1).to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_messages.page",
                &[SqlStatement {
                    sql: PAGE,
                    params: vec![&key, &after_text, &fetch],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut messages = Vec::new();
        let mut bytes = 0usize;
        for row in rows.iter().take(limit.get() as usize) {
            let item = message(row)?;
            bytes = bytes.saturating_add(item.text.len());
            if bytes > max_bytes.get() {
                if messages.is_empty() {
                    return Err(Error::BudgetExceeded {
                        required: bytes,
                        allowed: max_bytes.get(),
                    });
                }
                break;
            }
            messages.push(item);
        }
        let next = (messages.len() < rows.len())
            .then(|| messages.last().map(|m| m.seq))
            .flatten();
        Ok(SpacePage { messages, next })
    }
}

fn message(row: &[Option<String>]) -> Result<SpaceMessage, Error> {
    let seq = row
        .first()
        .and_then(Option::as_deref)
        .and_then(|seq| seq.parse().ok())
        .ok_or(Error::InvalidRecord)?;
    let posted: Posted = serde_json::from_str(
        row.get(1)
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?,
    )?;
    Ok(SpaceMessage {
        seq,
        request: posted.request,
        sender: posted.sender,
        text: posted.text,
        at_ms: posted.at_ms,
        mention: posted.mention,
        attached: posted.attached,
    })
}

const TRIAGE: &str = "CREATE TABLE IF NOT EXISTS org_space_triage (space TEXT NOT NULL, request TEXT NOT NULL, day INTEGER NOT NULL, record TEXT NOT NULL, PRIMARY KEY(space, request))";
// SQLite numbers `$N` parameters by first appearance, so each statement uses them in order.
// `$5` caps how many messages of one space one UTC day may consider.
const CONSIDER: &str = "INSERT INTO org_space_triage (space, request, day, record) SELECT $1, $2, CAST($3 AS INTEGER), $4 WHERE EXISTS (SELECT 1 FROM org_space_messages WHERE space = $1 AND request = $2) AND (SELECT COUNT(*) FROM org_space_triage WHERE space = $1 AND day = CAST($3 AS INTEGER)) < CAST($5 AS INTEGER) ON CONFLICT(space, request) DO NOTHING";
const CONSIDERED: &str = "SELECT record FROM org_space_triage WHERE space = $1 AND request = $2";
const DECIDE: &str = "UPDATE org_space_triage SET record = $1 WHERE space = $2 AND request = $3 AND json_extract(record, '$.act') IS NULL";
const ACTED: &str = "SELECT COUNT(*) FROM org_space_triage WHERE space = $1 AND day = CAST($2 AS INTEGER) AND json_extract(record, '$.act') IN ('reply', 'remember', 'task')";
const TRIAGED: &str = "SELECT request, record FROM org_space_triage WHERE space = $1 AND request IN (SELECT value FROM json_each($2))";
const DAY_MS: i64 = 86_400_000;

/// What the agent does about a message nobody addressed to it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// A dispatched pass failed to return a valid decision.
    Incomplete,
    /// The message is not for the agent.
    Quiet,
    /// The agent answers it.
    Reply,
    /// Maintain the space's notes without posting a reply.
    Remember,
    /// The agent records work for a member to start.
    Task,
}

/// One considered message. `act` is empty while its first pass runs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Triage {
    pub at_ms: i64,
    pub act: Option<Act>,
}

/// The agent's first pass over messages that do not mention it. Each message
/// is considered at most once, and each space has a daily cap on passes and
/// on the replies they start.
#[derive(Clone)]
pub struct SpaceTriage {
    sql: Arc<dyn Sql + Send + Sync>,
}

impl SpaceTriage {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        SpaceMessages::open(sql.clone()).await?;
        sql.run(
            SqlAccess::Schema,
            "space_triage.schema",
            &[SqlStatement {
                sql: TRIAGE,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self { sql })
    }

    /// Starts the pass over `request`, a message in `space`. False when the
    /// message was already considered or the space reached `daily` passes today.
    pub async fn consider(
        &self,
        space: &Scope,
        request: &RequestId,
        now_ms: i64,
        daily: u32,
    ) -> Result<bool, Error> {
        let key = serde_json::to_string(space)?;
        let day = now_ms.div_euclid(DAY_MS).to_string();
        let record = serde_json::to_string(&Triage {
            at_ms: now_ms,
            act: None,
        })?;
        let daily = daily.to_string();
        let rows = self
            .sql
            .transaction(
                "space_triage.consider",
                &[
                    SqlStatement {
                        sql: CONSIDER,
                        params: vec![&key, request.as_str(), &day, &record, &daily],
                    },
                    SqlStatement {
                        sql: CONSIDERED,
                        params: vec![&key, request.as_str()],
                    },
                ],
            )
            .await?;
        let stored = rows
            .get(1)
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref);
        Ok(stored == Some(record.as_str()))
    }

    /// Records the pass's decision about a message still being considered.
    /// An act past the space's `daily` acting cap is recorded as quiet.
    /// Returns the recorded act.
    pub async fn decide(
        &self,
        space: &Scope,
        request: &RequestId,
        act: Act,
        daily: u32,
    ) -> Result<Act, Error> {
        let key = serde_json::to_string(space)?;
        let current = self.read(space, request).await?.ok_or(Error::NotFound)?;
        if let Some(act) = current.act {
            return Ok(act);
        }
        let day = current.at_ms.div_euclid(DAY_MS).to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_triage.acted",
                &[SqlStatement {
                    sql: ACTED,
                    params: vec![&key, &day],
                }],
            )
            .await?;
        let acted: u32 = rows
            .first()
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .and_then(|count| count.parse().ok())
            .ok_or(Error::InvalidRecord)?;
        let act = if matches!(act, Act::Reply | Act::Remember | Act::Task) && acted >= daily {
            Act::Quiet
        } else {
            act
        };
        let record = serde_json::to_string(&Triage {
            at_ms: current.at_ms,
            act: Some(act),
        })?;
        self.sql
            .transaction(
                "space_triage.decide",
                &[SqlStatement {
                    sql: DECIDE,
                    params: vec![&record, &key, request.as_str()],
                }],
            )
            .await?;
        self.read(space, request)
            .await?
            .and_then(|t| t.act)
            .ok_or(Error::InvalidRecord)
    }

    async fn read(&self, space: &Scope, request: &RequestId) -> Result<Option<Triage>, Error> {
        let key = serde_json::to_string(space)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_triage.read",
                &[SqlStatement {
                    sql: CONSIDERED,
                    params: vec![&key, request.as_str()],
                }],
            )
            .await?;
        rows.first()
            .and_then(|rows| rows.first())
            .map(|row| {
                Ok(serde_json::from_str(
                    row.first()
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)?,
                )?)
            })
            .transpose()
    }

    /// The recorded passes among `requests`. It checks no access; `page` does.
    pub async fn triaged(
        &self,
        space: &Scope,
        requests: &[&RequestId],
    ) -> Result<std::collections::BTreeMap<RequestId, Triage>, Error> {
        if requests.is_empty() {
            return Ok(Default::default());
        }
        let key = serde_json::to_string(space)?;
        let list = serde_json::to_string(requests)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "space_triage.triaged",
                &[SqlStatement {
                    sql: TRIAGED,
                    params: vec![&key, &list],
                }],
            )
            .await?;
        rows.first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                let field = |i: usize| {
                    row.get(i)
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)
                };
                Ok((RequestId::new(field(0)?)?, serde_json::from_str(field(1)?)?))
            })
            .collect()
    }
}

fn decode(encoded: Option<&str>) -> Result<SpaceTurn, Error> {
    Ok(serde_json::from_str(encoded.ok_or(Error::InvalidRecord)?)?)
}

/// Removes everything a deleted space stored in organization SQL: its sessions'
/// bindings and senders, chat messages, drafts, tasks, documents, imports, learning queue and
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
    RecordStore::open(sql.clone(), space.clone(), account.clone(), max_bytes).await?;
    ActionStore::open(sql.clone()).await?;
    ScopedTasks::open(sql.clone(), space.clone(), max_bytes).await?;
    TaskAttempts::open(sql.clone(), space.clone(), max_bytes).await?;
    ScopedArtifacts::open(sql.clone(), space.clone(), account.clone(), max_bytes).await?;
    MemoryStore::open(sql.clone()).await?;
    SpaceTurns::open(sql.clone()).await?;
    SpaceMessages::open(sql.clone()).await?;
    SpaceTriage::open(sql.clone()).await?;
    sql.run(
        SqlAccess::Schema,
        "conversation_schema",
        &[SqlStatement {
            sql: crate::conversation::SCHEMA,
            params: vec![],
        }],
    )
    .await?;
    crate::catalog::CatalogStore::open(sql.clone(), space.clone(), account.clone(), max_bytes)
        .await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let sessions = registry.sessions(space, max_bytes).await?;
    let scope = serde_json::to_string(space)?;
    let notes = serde_json::to_string(&MemoryScope::project(space))?;
    let mut statements: Vec<SqlStatement<'_>> = [
        "DELETE FROM org_catalog WHERE scope = $1",
        "DELETE FROM org_scope_records WHERE scope = $1",
        "DELETE FROM org_actions WHERE scope = $1",
        "DELETE FROM org_action_input WHERE scope = $1",
        "DELETE FROM org_action_outbox WHERE scope = $1",
        "DELETE FROM org_task_delegations WHERE scope = $1",
        "DELETE FROM org_tasks WHERE scope = $1",
        "DELETE FROM org_task_origins WHERE scope = $1",
        "DELETE FROM org_task_input WHERE scope = $1",
        "DELETE FROM org_task_outbox WHERE scope = $1",
        "DELETE FROM org_archived_tasks WHERE scope = $1",
        "DELETE FROM org_task_attempts WHERE scope = $1",
        "DELETE FROM org_task_attempt_finishes WHERE scope = $1",
        "DELETE FROM org_artifact_heads WHERE scope = $1",
        "DELETE FROM org_artifact_versions WHERE scope = $1",
        "DELETE FROM org_space_messages WHERE space = $1",
        "DELETE FROM org_space_refusals WHERE space = $1",
        "DELETE FROM org_space_triage WHERE space = $1",
    ]
    .into_iter()
    .map(|sql| SqlStatement {
        sql,
        params: vec![&scope],
    })
    .collect();
    for sql in [
        "DELETE FROM org_memory_terms WHERE space = $1",
        "DELETE FROM org_memory WHERE space = $1",
        "DELETE FROM org_memory_receipts WHERE space = $1",
    ] {
        statements.push(SqlStatement {
            sql,
            params: vec![&notes],
        });
    }
    for session in &sessions {
        statements.push(SqlStatement{
            sql:"INSERT INTO org_retired_sessions (session_id,scope) SELECT $1,$2 WHERE EXISTS (SELECT 1 FROM org_session_bindings WHERE session_id=$1)",
            params:vec![session.as_str(),&scope],
        });
        for sql in [
            "DELETE FROM org_session_starts WHERE session_id = $1",
            "DELETE FROM org_session_recall WHERE session_id = $1",
            "DELETE FROM org_session_bindings WHERE session_id = $1",
            "DELETE FROM org_space_turns WHERE session = $1",
            "DELETE FROM org_space_steers WHERE session = $1",
            "DELETE FROM org_conversations WHERE session = $1",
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
