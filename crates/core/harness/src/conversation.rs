use crate::{Error, RequestId, SessionBinding, SessionRegistry};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Starting,
    Thinking,
    Tool,
    Compacting,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Cancelled,
    Failed,
    HostRestarted,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TurnState {
    Running {
        process: String,
        stage: Stage,
        partial: String,
    },
    Completed {
        answer: String,
    },
    Interrupted {
        reason: StopReason,
        partial: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub request: RequestId,
    pub prompt: String,
    pub at_ms: i64,
    pub state: TurnState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    pub binding: SessionBinding,
    pub revision: u64,
    pub turns: Vec<Turn>,
}

pub(crate) const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS org_conversations (session TEXT PRIMARY KEY, body TEXT NOT NULL)";

#[derive(Clone)]
pub struct ConversationLog {
    sql: Arc<dyn Sql + Send + Sync>,
    binding: SessionBinding,
    max_bytes: NonZeroUsize,
}
impl ConversationLog {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        binding: SessionBinding,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        if SessionRegistry::open(sql.clone())
            .await?
            .load(binding.context().scope(), binding.session())
            .await?
            != binding
        {
            return Err(Error::BindingConflict);
        }
        sql.run(
            SqlAccess::Schema,
            "conversation_schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self {
            sql,
            binding,
            max_bytes,
        })
    }

    pub async fn load(&self) -> Result<Conversation, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "conversation_read",
                &[SqlStatement {
                    sql: "SELECT body FROM org_conversations WHERE session = $1",
                    params: vec![self.binding.session().as_str()],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(Conversation {
                binding: self.binding.clone(),
                revision: 0,
                turns: vec![],
            });
        };
        let value: Conversation = serde_json::from_str(
            row.first()
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?,
        )?;
        if value.binding != self.binding {
            return Err(Error::BindingConflict);
        }
        self.encode(&value)?;
        Ok(value)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn admit(
        &self,
        request: RequestId,
        prompt: String,
        after: Option<&RequestId>,
        acknowledge: Option<&RequestId>,
        process: &str,
        at_ms: i64,
    ) -> Result<(Conversation, bool), Error> {
        let old = self.load().await?;
        if let Some(turn) = old.turns.iter().find(|turn| turn.request == request) {
            if turn.prompt != prompt {
                return Err(Error::RequestConflict);
            }
            return Ok((old, false));
        }
        if prompt.trim().is_empty() || process.is_empty() {
            return Err(Error::InvalidInput(
                "message and process must be nonempty".into(),
            ));
        }
        if old.turns.last().map(|turn| &turn.request) != after {
            return Err(Error::RevisionConflict);
        }
        if let Some(turn) = old.turns.last() {
            match &turn.state {
                TurnState::Running { .. } => return Err(Error::RevisionConflict),
                TurnState::Interrupted { .. } if acknowledge != Some(&turn.request) => return Err(Error::InvalidInput("review the interrupted turn and explicitly acknowledge it before continuing; it will not replay".into())),
                _ => (),
            }
        }
        let mut next = old.clone();
        next.turns.push(Turn {
            request,
            prompt,
            at_ms,
            state: TurnState::Running {
                process: process.into(),
                stage: Stage::Starting,
                partial: String::new(),
            },
        });
        self.save(&old, &mut next).await?;
        Ok((next, true))
    }

    pub async fn progress(
        &self,
        request: &RequestId,
        stage: Stage,
        delta: &str,
    ) -> Result<(), Error> {
        let old = self.load().await?;
        let mut next = old.clone();
        match &mut Self::active(&mut next, request)?.state {
            TurnState::Running {
                stage: current,
                partial,
                ..
            } => {
                *current = stage;
                partial.push_str(delta);
            }
            _ => return Err(Error::RevisionConflict),
        }
        self.save(&old, &mut next).await
    }

    pub async fn finish(
        &self,
        request: &RequestId,
        answer: Result<String, StopReason>,
    ) -> Result<(), Error> {
        let old = self.load().await?;
        let mut next = old.clone();
        let turn = Self::active(&mut next, request)?;
        let TurnState::Running { partial, .. } = &turn.state else {
            return Err(Error::RevisionConflict);
        };
        turn.state = match answer {
            Ok(answer) => TurnState::Completed { answer },
            Err(reason) => TurnState::Interrupted {
                reason,
                partial: partial.clone(),
            },
        };
        self.save(&old, &mut next).await
    }

    pub async fn recover(&self, process: &str) -> Result<Conversation, Error> {
        let value = self.load().await?;
        if let Some(turn) = value.turns.last()
            && let TurnState::Running { process: owner, .. } = &turn.state
            && owner != process
        {
            self.finish(&turn.request, Err(StopReason::HostRestarted))
                .await?;
            return self.load().await;
        }
        Ok(value)
    }

    fn active<'a>(value: &'a mut Conversation, request: &RequestId) -> Result<&'a mut Turn, Error> {
        value
            .turns
            .last_mut()
            .filter(|turn| &turn.request == request)
            .ok_or(Error::RevisionConflict)
    }
    fn encode(&self, value: &Conversation) -> Result<String, Error> {
        let body = serde_json::to_string(value)?;
        if body.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: body.len(),
                allowed: self.max_bytes.get(),
            });
        }
        Ok(body)
    }
    async fn save(&self, old: &Conversation, next: &mut Conversation) -> Result<(), Error> {
        next.revision = old.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        let before = self.encode(old)?;
        let body = self.encode(next)?;
        if let Some(turn) = next.turns.last()
            && let TurnState::Running { partial, .. } = &turn.state
        {
            let mut terminal = next.clone();
            terminal.turns.last_mut().ok_or(Error::InvalidRecord)?.state = TurnState::Interrupted {
                reason: StopReason::HostRestarted,
                partial: partial.clone(),
            };
            self.encode(&terminal)?;
        }

        let sql = if old.revision == 0 {
            "INSERT INTO org_conversations (session, body) VALUES ($1, $2) ON CONFLICT(session) DO NOTHING RETURNING body"
        } else {
            "UPDATE org_conversations SET body = $1 WHERE session = $2 AND body = $3 RETURNING body"
        };
        let params = if old.revision == 0 {
            vec![self.binding.session().as_str(), body.as_str()]
        } else {
            vec![
                body.as_str(),
                self.binding.session().as_str(),
                before.as_str(),
            ]
        };
        let rows = self
            .sql
            .transaction("conversation_write", &[SqlStatement { sql, params }])
            .await?;
        if rows.first().ok_or(Error::InvalidRecord)?.len() != 1 {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }
}
