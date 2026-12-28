use super::*;
use nanocode_agent_core::events::{AgentEvent, AgentEventKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_turn_observations (
    session TEXT NOT NULL, request TEXT NOT NULL, signal TEXT NOT NULL, item TEXT NOT NULL,
    PRIMARY KEY(session,request,signal,item))";
const RECORD: &str = "INSERT INTO org_turn_observations (session,request,signal,item)
    SELECT $1,$2,$3,$4 WHERE $3='admitted' OR EXISTS (
        SELECT 1 FROM org_turn_observations WHERE session=$1 AND request=$2 AND signal='admitted')
    ON CONFLICT(session,request,signal,item) DO NOTHING";
const COUNTS: &str = "SELECT signal, CAST(COUNT(*) AS TEXT) FROM org_turn_observations
    WHERE session=$1 AND request=$2 GROUP BY signal
    UNION ALL SELECT 'unmatched', CAST(COUNT(*) AS TEXT) FROM org_turn_observations c
    WHERE session=$1 AND request=$2 AND signal='call' AND NOT EXISTS (
        SELECT 1 FROM org_turn_observations r WHERE r.session=c.session AND r.request=c.request
            AND r.signal='result' AND r.item=c.item)";

impl ConversationLog {
    pub(super) async fn mark(
        &self,
        request: &RequestId,
        signal: &str,
        item: &str,
    ) -> Result<(), Error> {
        self.sql
            .transaction(
                "conversation.phase",
                &[SqlStatement {
                    sql: RECORD,
                    params: vec![
                        self.binding.session().as_str(),
                        request.as_str(),
                        signal,
                        item,
                    ],
                }],
            )
            .await?;
        Ok(())
    }

    /// Keeps the tool names a turn called once it settles, so a transcript still shows its work. Task and space
    /// turns record no other observation, so this row needs no admission.
    pub(super) async fn keep_steps(
        &self,
        request: &RequestId,
        steps: &[String],
    ) -> Result<(), Error> {
        if steps.is_empty() {
            return Ok(());
        }
        let item = serde_json::to_string(steps)?;
        self.sql
            .transaction(
                "conversation.steps",
                &[SqlStatement {
                    sql: "INSERT INTO org_turn_observations (session,request,signal,item) VALUES ($1,$2,'steps',$3)
                        ON CONFLICT(session,request,signal,item) DO NOTHING",
                    params: vec![self.binding.session().as_str(), request.as_str(), &item],
                }],
            )
            .await?;
        Ok(())
    }

    /// The turns, each settled turn with the tool names it called under `steps`. A running turn has them in its state. A task
    /// turn's prompt is what a person wrote for it, empty when nobody did.
    pub async fn transcript(&self) -> Result<Value, Error> {
        let conversation = self.load().await?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "conversation.transcript",
                &[SqlStatement {
                    sql: "SELECT request, item FROM org_turn_observations WHERE session=$1 AND signal='steps'",
                    params: vec![self.binding.session().as_str()],
                }],
            )
            .await?;
        let mut steps = BTreeMap::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(request), Some(item)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            steps.insert(request.clone(), serde_json::from_str::<Vec<String>>(item)?);
        }
        let mut turns = Vec::with_capacity(conversation.turns.len());
        for turn in &conversation.turns {
            let mut value = serde_json::to_value(turn)?;
            // A task turn's prompt is the host's event wrapper for the model; people see only what a person wrote.
            if let Some((event, said, sender)) = crate::tasks::task_event_message(&turn.prompt) {
                value["prompt"] = json!(said);
                if let Some(sender) = sender
                    && &event.session == self.binding.session()
                    && &event.task == self.binding.context().task()
                    && crate::tasks::task_event_turn(self.binding.context().scope(), &event)?.0
                        == turn.request
                {
                    value["sender"] = json!(sender);
                }
            }
            if let Some(names) = steps.get(turn.request.as_str()) {
                value["steps"] = json!(names);
            }
            turns.push(value);
        }
        Ok(json!({ "turns": turns }))
    }

    pub async fn observe_deadline(&self, request: &RequestId) -> Result<(), Error> {
        self.mark(request, "deadline", "").await
    }

    pub async fn observe_foreground(
        &self,
        request: &RequestId,
        event: &AgentEvent,
    ) -> Result<(), Error> {
        use AgentEventKind::*;
        let signal = match event.kind {
            InputAccepted => {
                #[derive(Deserialize)]
                struct Input {
                    request_id: String,
                }
                if !event
                    .decode_payload::<Input>()
                    .is_ok_and(|input| input.request_id == request.as_str())
                {
                    return Ok(());
                }
                "accepted"
            }
            ModelCallStarted => "model",
            ModelCallCompleted => "response",
            AssistantMessage => {
                #[derive(Deserialize)]
                struct Message {
                    phase: Option<String>,
                    text: String,
                }
                let Ok(message) = event.decode_payload::<Message>() else {
                    return Ok(());
                };
                if message.text.trim().is_empty() {
                    return Ok(());
                }
                if message.phase.as_deref() == Some("final_answer") {
                    "final_text"
                } else {
                    "message"
                }
            }
            ToolCall | ToolResult => {
                #[derive(Deserialize)]
                struct Call {
                    call_id: String,
                    status: Option<nanocode_agent_core::events::ToolStatus>,
                }
                if event.kind == ToolResult {
                    self.observe_result(request, event).await?;
                }
                if let Ok(call) = event.decode_payload::<Call>()
                    && !call.call_id.is_empty()
                    && (event.kind == ToolCall || call.status.is_some())
                {
                    let key = nanocode_digest::blake3(call.call_id.as_bytes()).to_hex();
                    let signal = if event.kind == ToolCall {
                        "call"
                    } else {
                        "result"
                    };
                    self.mark(request, signal, key.as_str()).await?;
                    self.observe_method(request, event).await?;
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.mark(request, signal, "").await
    }

    pub async fn turn_evidence(&self, turn: &Turn) -> Result<Option<Value>, Error> {
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "conversation.evidence",
                &[SqlStatement {
                    sql: COUNTS,
                    params: vec![self.binding.session().as_str(), turn.request.as_str()],
                }],
            )
            .await?;
        let mut counts = BTreeMap::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(signal), Some(n)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            counts.insert(
                signal.as_str(),
                n.parse::<u64>().map_err(|_| Error::InvalidRecord)?,
            );
        }
        let seen = |signal| counts.contains_key(signal);
        if !seen("admitted") {
            return Ok(None);
        }
        let unmatched = *counts.get("unmatched").ok_or(Error::InvalidRecord)?;
        let phase = match &turn.state {
            TurnState::Completed { .. } => "answered",
            TurnState::Waiting { .. } => "handoff",
            _ if seen("empty_final") => "missing_final",
            _ if unmatched > 0 => "tool_result_unobserved",
            _ if seen("final_text") => "final_text_unconfirmed",
            TurnState::Running { partial, .. } | TurnState::Interrupted { partial, .. }
                if !partial.trim().is_empty() || seen("message") =>
            {
                "assistant_output"
            }
            _ if seen("result") => "tool_result_observed",
            _ if seen("response") => "model_response",
            _ if seen("model") => "model_started",
            _ if seen("accepted") => "input_accepted",
            _ => "admitted",
        };
        Ok(Some(json!({"request":turn.request,"phase":phase,
            "input_accepted":seen("accepted"),"model_started":seen("model"),
            "tool_starts":counts.get("call").copied().unwrap_or_default(),
            "unmatched_tool_starts":unmatched,"deadline_elapsed":seen("deadline")})))
    }
}
