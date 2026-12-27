use super::*;
use nanocode_tool_host::ToolContext;
use serde_json::{Value, json};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_tool_questions (
    session TEXT NOT NULL, request TEXT NOT NULL, call_id TEXT NOT NULL,
    id TEXT NOT NULL UNIQUE, ticket TEXT NOT NULL, result TEXT,
    PRIMARY KEY(session, request, call_id))";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub question: String,
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub request: RequestId,
    pub call_id: String,
    pub tool: String,
    pub prompt: Prompt,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    Pending,
    Answered { answer: String },
    Cancelled,
    Failed { reason: StopReason },
}

impl State {
    pub(super) fn stopped(reason: &StopReason) -> Self {
        if *reason == StopReason::Cancelled {
            Self::Cancelled
        } else {
            Self::Failed {
                reason: reason.clone(),
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub id: RequestId,
    pub ticket: Ticket,
    pub state: State,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Pending { after: Option<RequestId> },
    Read { id: RequestId },
    Answer { id: RequestId, answer: String },
    Cancel { id: RequestId },
}

/// A member's private chat or a space's reply may ask; a task session never does.
/// In a space the host lets only the member whose message started the reply answer.
fn check_session(binding: &SessionBinding) -> Result<(), Error> {
    if binding.session().as_str() != binding.context().task().as_str() {
        return Err(Error::AccessDenied);
    }
    Ok(())
}

fn checked<T: Serialize>(value: &T, limit: usize) -> Result<(), Error> {
    let required = serde_json::to_vec(value)?.len();
    if required > limit {
        return Err(Error::BudgetExceeded {
            required,
            allowed: limit,
        });
    }
    Ok(())
}

impl ConversationLog {
    fn question_id(&self, ticket: &Ticket) -> Result<RequestId, Error> {
        let digest = nanocode_digest::blake3(&serde_json::to_vec(&(&self.binding, ticket))?);
        RequestId::new(digest.to_hex().to_string())
    }

    fn question_row(&self, row: &[Option<String>]) -> Result<Receipt, Error> {
        let [Some(id), Some(body), result] = row else {
            return Err(Error::InvalidRecord);
        };
        let ticket: Ticket = serde_json::from_str(body)?;
        let expected = self.question_id(&ticket)?;
        if expected.as_str() != id {
            return Err(Error::BindingConflict);
        }
        let state = match result {
            None => State::Pending,
            Some(raw) => match serde_json::from_str(raw)? {
                State::Pending => return Err(Error::InvalidRecord),
                terminal => terminal,
            },
        };
        Ok(Receipt {
            id: expected,
            ticket,
            state,
        })
    }

    pub async fn ask_member(
        &self,
        request: &RequestId,
        context: ToolContext<'_>,
        tool: &str,
        prompt: Prompt,
        bytes: NonZeroUsize,
    ) -> Result<Receipt, Error> {
        check_session(&self.binding)?;
        if context.session_id() != self.binding.session().as_str()
            || context.root_session_id() != context.session_id()
        {
            return Err(Error::WrongSession);
        }
        let conversation = self.load().await?;
        if !conversation.turns.last().is_some_and(|turn| {
            turn.request == *request
                && !turn.programmatic()
                && matches!(turn.state, TurnState::Running { .. })
        }) {
            return Err(Error::AccessDenied);
        }
        let bytes = bytes.get().min(self.max_bytes.get());
        checked(&prompt, bytes)?;
        let mut choices = std::collections::BTreeSet::new();
        if context.call_id().trim().is_empty()
            || tool.trim().is_empty()
            || prompt.question.trim().is_empty()
            || prompt
                .choices
                .iter()
                .any(|c| c.trim().is_empty() || c.trim() != c || !choices.insert(c))
        {
            return Err(Error::InvalidInput(
                "Provide one question and distinct, nonempty choices.".into(),
            ));
        }
        let ticket = Ticket {
            request: request.clone(),
            call_id: context.call_id().into(),
            tool: tool.into(),
            prompt,
        };
        let id = self.question_id(&ticket)?;
        let pending = Receipt {
            id,
            ticket,
            state: State::Pending,
        };
        checked(&json!({"pending":[&pending],"next":&pending.id}), bytes)?;
        let mut largest = "";
        let mut size = 0;
        for choice in &pending.ticket.prompt.choices {
            let encoded = serde_json::to_vec(choice)?.len();
            if encoded > size {
                largest = choice;
                size = encoded;
            }
        }
        checked(
            &json!({"id":pending.id,"ticket":pending.ticket,"state":{"status":"answered","answer":largest}}),
            bytes,
        )?;
        let body = serde_json::to_string(&pending.ticket)?;
        let session = self.binding.session().as_str();
        let current = self.encode(&conversation)?;
        let rows=self.sql.transaction("questions.open",&[
            SqlStatement{sql:"INSERT INTO org_tool_questions(session,request,call_id,id,ticket)
                SELECT $1,$2,$3,$4,$5 WHERE EXISTS(SELECT 1 FROM org_conversations WHERE session=$1 AND body=$6)
                ON CONFLICT(session,request,call_id) DO NOTHING",
                params:vec![session,request.as_str(),context.call_id(),pending.id.as_str(),&body,&current]},
            SqlStatement{sql:"SELECT id,ticket,result FROM org_tool_questions WHERE session=$1 AND request=$2 AND call_id=$3",
                params:vec![session,request.as_str(),context.call_id()]}
        ]).await?;
        let saved = self.question_row(
            rows.get(1)
                .and_then(|r| r.first())
                .ok_or(Error::RevisionConflict)?,
        )?;
        if saved.ticket != pending.ticket {
            return Err(Error::RequestConflict);
        }
        checked(&saved, bytes)?;
        Ok(saved)
    }

    pub async fn tool_question(&self, id: &RequestId) -> Result<Receipt, Error> {
        check_session(&self.binding)?;
        let rows=self.sql.run(SqlAccess::Read,"questions.read",&[SqlStatement{
            sql:"SELECT id,ticket,result FROM org_tool_questions WHERE session=$1 AND id=$2",params:vec![self.binding.session().as_str(),id.as_str()]
        }]).await?;
        self.question_row(
            rows.first()
                .and_then(|r| r.first())
                .ok_or(Error::NotFound)?,
        )
    }

    pub async fn question_control(
        &self,
        command: Command,
        limit: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<Value, Error> {
        check_session(&self.binding)?;
        let session = self.binding.session().as_str();
        let bytes = bytes.get().min(self.max_bytes.get());
        let (id, outcome) = match command {
            Command::Pending { after } => {
                if let Some(id) = &after {
                    self.tool_question(id).await?;
                }
                let count = (u64::from(limit.get()) + 1).to_string();
                let rows=self.sql.run(SqlAccess::Read,"questions.pending",&[SqlStatement{
                    sql:"SELECT id,ticket,result FROM org_tool_questions WHERE session=$1 AND result IS NULL AND id>$2 ORDER BY id LIMIT $3",
                    params:vec![session,after.as_ref().map_or("",RequestId::as_str),&count]
                }]).await?;
                let mut pending = vec![];
                let mut next = None;
                for row in rows.first().ok_or(Error::InvalidRecord)? {
                    let receipt = self.question_row(row)?;
                    let id = receipt.id.clone();
                    pending.push(receipt);
                    if pending.len() > limit.get() as usize
                        || checked(&json!({"pending":&pending,"next":id}), bytes).is_err()
                    {
                        pending.pop();
                        next = Some(
                            pending
                                .last()
                                .ok_or(Error::InvalidInput(
                                    "The pending question exceeds the page budget.".into(),
                                ))?
                                .id
                                .clone(),
                        );
                        break;
                    }
                }
                let page = json!({"pending":pending,"next":next});
                checked(&page, bytes)?;
                return Ok(page);
            }
            Command::Read { id } => {
                let receipt = self.tool_question(&id).await?;
                checked(&receipt, bytes)?;
                return Ok(serde_json::to_value(receipt)?);
            }
            Command::Answer { id, answer } => (id, State::Answered { answer }),
            Command::Cancel { id } => (id, State::Cancelled),
        };
        let mut receipt = self.tool_question(&id).await?;
        if let State::Answered { answer } = &outcome {
            let choices = &receipt.ticket.prompt.choices;
            if answer.trim().is_empty() || (!choices.is_empty() && !choices.contains(answer)) {
                return Err(Error::InvalidInput("Reply with one of the offered choices or nonempty free text for an open question.".into()));
            }
        }
        receipt.state = outcome;
        checked(&receipt, bytes)?;
        let result = serde_json::to_string(&receipt.state)?;
        self.sql.transaction("questions.settle",&[SqlStatement{
            sql:"UPDATE org_tool_questions SET result=$1 WHERE session=$2 AND id=$3 AND result IS NULL",
            params:vec![&result,session,id.as_str()]
        }]).await?;
        if self.tool_question(&id).await? != receipt {
            return Err(Error::RevisionConflict);
        }
        Ok(serde_json::to_value(receipt)?)
    }

    /// Whether the turn `request` waits on a tool question nobody answered yet.
    pub async fn awaits_member(&self, request: &RequestId) -> Result<bool, Error> {
        let rows = self.sql.run(SqlAccess::Read, "questions.awaits", &[SqlStatement {
            sql: "SELECT 1 FROM org_tool_questions WHERE session=$1 AND request=$2 AND result IS NULL LIMIT 1",
            params: vec![self.binding.session().as_str(), request.as_str()],
        }]).await?;
        Ok(rows.first().is_some_and(|rows| !rows.is_empty()))
    }

    pub async fn cancel_tool_questions(&self, request: &RequestId) -> Result<(), Error> {
        self.sql.transaction("questions.stop",&[SqlStatement{
            sql:"UPDATE org_tool_questions SET result=$1 WHERE session=$2 AND request=$3 AND result IS NULL",
            params:vec![&serde_json::to_string(&State::Cancelled)?,self.binding.session().as_str(), request.as_str()]
        }]).await?;
        Ok(())
    }
}
