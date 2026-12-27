use super::*;
use serde_json::Value;

pub(super) const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS org_turn_queue (session TEXT PRIMARY KEY, body TEXT NOT NULL)";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum QueueCommand {
    List {},
    Enqueue {
        revision: u64,
        request: RequestId,
        after: RequestId,
        prompt: String,
    },
    SendNext {
        revision: u64,
        request: RequestId,
        after: RequestId,
        prompt: String,
    },
    Delete {
        revision: u64,
        request: RequestId,
    },
    Promote {
        revision: u64,
        request: RequestId,
        after: RequestId,
        acknowledge: Option<RequestId>,
    },
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Queue {
    revision: u64,
    items: Vec<Message>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    request: RequestId,
    after: RequestId,
    prompt: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    send_next: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<String>,
}

pub enum QueueReply {
    List(Value),
    Promote(Promotion),
}

pub struct Promotion {
    binding: Box<SessionBinding>,
    message: Message,
    after: RequestId,
    acknowledge: Option<RequestId>,
    before: String,
    next: String,
}

impl Promotion {
    pub fn images(&self) -> &[String] {
        &self.message.images
    }

    pub fn input(&self) -> (RequestId, String, RequestId, Option<RequestId>) {
        (
            self.message.request.clone(),
            self.message.prompt.clone(),
            self.after.clone(),
            self.acknowledge.clone(),
        )
    }

    pub async fn admit(
        &self,
        log: &ConversationLog,
        process: &str,
        at_ms: i64,
    ) -> Result<(Conversation, bool), Error> {
        if log.binding != *self.binding {
            return Err(Error::AccessDenied);
        }
        let (id, prompt, after, ack) = self.input();
        log.admit_inner(
            id,
            prompt,
            Some(&after),
            ack.as_ref(),
            process,
            at_ms,
            Some(self),
        )
        .await
    }

    pub(super) async fn consume(
        &self,
        log: &ConversationLog,
        old: &str,
        new: &str,
    ) -> Result<(), Error> {
        let session = self.binding.session().as_str();
        let rows = log.sql.transaction("conversation.promote", &[
            SqlStatement {
                sql: "INSERT INTO org_conversations(session,body) VALUES ($1,
                        (SELECT $2 FROM org_conversations WHERE session=$1 AND body=$3))
                    ON CONFLICT(session) DO UPDATE SET body=CASE WHEN org_conversations.body=$3 THEN excluded.body END
                    RETURNING session",
                params: vec![session, new, old],
            },
            SqlStatement {
                sql: "INSERT INTO org_turn_queue(session,body) VALUES ($1,
                        (SELECT $2 FROM org_turn_queue WHERE session=$1 AND body=$3))
                    ON CONFLICT(session) DO UPDATE SET body=CASE WHEN org_turn_queue.body=$3 THEN excluded.body END
                    RETURNING session",
                params: vec![session, &self.next, &self.before],
            },
        ]).await?;
        if rows.len() != 2 || rows.iter().any(|rows| rows.len() != 1) {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }
}

impl ConversationLog {
    async fn read_queue(&self) -> Result<Queue, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "conversation.queue",
                &[SqlStatement {
                    sql: "SELECT body FROM org_turn_queue WHERE session=$1",
                    params: vec![self.binding.session().as_str()],
                }],
            )
            .await?;
        match rows.first().ok_or(Error::InvalidRecord)?.first() {
            None => Ok(Queue::default()),
            Some(row) => Ok(serde_json::from_str(
                row.first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?,
            )?),
        }
    }

    pub(super) async fn queued_correction(
        &self,
        after: &RequestId,
        request: &RequestId,
        revision: u64,
    ) -> Result<Promotion, Error> {
        let mut queue = self.read_queue().await?;
        if queue.revision != revision {
            return Err(Error::RevisionConflict);
        }
        let index = queue
            .items
            .iter()
            .position(|m| &m.request == request)
            .ok_or(Error::NotFound)?;
        let before = serde_json::to_string(&queue)?;
        let message = queue.items.remove(index);
        if &message.after != after || !message.images.is_empty() {
            return Err(Error::RequestConflict);
        }
        queue.revision = queue.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        Ok(Promotion {
            binding: Box::new(self.binding.clone()),
            message,
            after: after.clone(),
            acknowledge: None,
            before,
            next: serde_json::to_string(&queue)?,
        })
    }

    pub(super) async fn queued(&self, id: &RequestId) -> Result<bool, Error> {
        Ok(self
            .read_queue()
            .await?
            .items
            .iter()
            .any(|m| &m.request == id))
    }

    pub async fn next_input(&self, after: &RequestId) -> Result<Option<QueueCommand>, Error> {
        let queue = self.read_queue().await?;
        Ok(queue
            .items
            .into_iter()
            .find(|m| m.send_next && &m.after == after)
            .map(|m| QueueCommand::Promote {
                revision: queue.revision,
                request: m.request,
                after: after.clone(),
                acknowledge: None,
            }))
    }

    pub async fn queue(
        &self,
        command: QueueCommand,
        limit: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<QueueReply, Error> {
        self.queue_with_images(command, limit, bytes, Vec::new())
            .await
    }

    pub async fn queue_with_images(
        &self,
        command: QueueCommand,
        limit: NonZeroU32,
        bytes: NonZeroUsize,
        images: Vec<String>,
    ) -> Result<QueueReply, Error> {
        if !images.is_empty()
            && (!matches!(
                command,
                QueueCommand::Enqueue { .. } | QueueCommand::SendNext { .. }
            ) || images.iter().any(|id| {
                id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            }))
        {
            return Err(Error::InvalidRecord);
        }
        let session = self.binding.session();
        if self
            .binding
            .context()
            .scope()
            .principal()
            .as_str()
            .starts_with("space:")
        {
            return Err(Error::AccessDenied);
        }
        let mut queue = self.read_queue().await?;
        let send_next = matches!(command, QueueCommand::SendNext { .. });
        let expected = match command {
            QueueCommand::List {} => return Ok(QueueReply::List(serde_json::to_value(queue)?)),
            QueueCommand::Enqueue { revision, .. }
            | QueueCommand::SendNext { revision, .. }
            | QueueCommand::Delete { revision, .. }
            | QueueCommand::Promote { revision, .. } => revision,
        };
        if expected != queue.revision {
            return Err(Error::RevisionConflict);
        }
        let old = serde_json::to_string(&queue)?;
        let mut active = None;
        queue.revision = queue.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        match command {
            QueueCommand::SendNext {
                request,
                prompt,
                after,
                ..
            }
            | QueueCommand::Enqueue {
                request,
                prompt,
                after,
                ..
            } => {
                let current = self.load().await?;
                if !current.turns.last().is_some_and(|t| {
                    t.request == after && matches!(t.state, TurnState::Running { .. })
                }) || current
                    .turns
                    .iter()
                    .any(|t| t.request == request || t.correction(&request).is_some())
                    || queue.items.iter().any(|m| m.request == request)
                    || Turn::generated_request(&request)
                    || queue.items.len() >= limit.get() as usize
                    || (prompt.trim().is_empty() && images.is_empty())
                {
                    return Err(Error::RequestConflict);
                }
                active = Some((self.encode(&current)?, after.clone()));
                queue.items.push(Message {
                    images,
                    send_next,
                    request,
                    after,
                    prompt,
                });
            }
            QueueCommand::Delete { ref request, .. }
            | QueueCommand::Promote { ref request, .. } => {
                let i = queue
                    .items
                    .iter()
                    .position(|m| &m.request == request)
                    .ok_or(Error::NotFound)?;
                let message = queue.items.remove(i);
                if let QueueCommand::Promote {
                    after, acknowledge, ..
                } = command
                {
                    if message.send_next && message.after == after {
                        for next in queue
                            .items
                            .iter_mut()
                            .filter(|m| m.send_next && m.after == after)
                        {
                            next.after = message.request.clone();
                        }
                    }
                    return Ok(QueueReply::Promote(Promotion {
                        binding: Box::new(self.binding.clone()),
                        message,
                        after,
                        acknowledge,
                        before: old,
                        next: serde_json::to_string(&queue)?,
                    }));
                }
            }
            QueueCommand::List {} => return Err(Error::InvalidRecord),
        }
        let next = serde_json::to_string(&queue)?;
        let allowed = self.max_bytes.min(bytes).get();
        if next.len() > allowed {
            return Err(Error::BudgetExceeded {
                required: next.len(),
                allowed,
            });
        }
        let write = if expected > 0 {
            SqlStatement {
                sql: "UPDATE org_turn_queue SET body=$1 WHERE session=$2 AND body=$3 RETURNING session",
                params: vec![&next, session.as_str(), &old],
            }
        } else {
            SqlStatement {
                sql: "INSERT INTO org_turn_queue (session,body) VALUES ($1,$2) ON CONFLICT(session) DO NOTHING RETURNING session",
                params: vec![session.as_str(), &next],
            }
        };
        let mut statements = vec![];
        if let Some((body, request)) = &active {
            statements.push(SqlStatement {
                sql: "INSERT INTO org_conversations(session,body) VALUES ($1,
                        (SELECT $2 FROM org_conversations WHERE session=$1 AND body=$2 AND EXISTS
                         (SELECT 1 FROM org_turn_observations WHERE session=$1 AND request=$3 AND signal='admitted')))
                    ON CONFLICT(session) DO UPDATE SET body=CASE WHEN org_conversations.body=$2 THEN excluded.body END
                    RETURNING session",
                params: vec![session.as_str(), body, request.as_str()],
            });
        }
        statements.push(write);
        let rows = self
            .sql
            .transaction("conversation.enqueue", &statements)
            .await?;
        if rows.last().ok_or(Error::InvalidRecord)?.len() != 1 {
            return Err(Error::RevisionConflict);
        }
        Ok(QueueReply::List(serde_json::to_value(queue)?))
    }
}
