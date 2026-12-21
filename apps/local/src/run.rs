use crate::{
    Result, fixture, hand,
    model::{Audit, Model, Phase},
};
use nanocode::agent::events::AgentEventKind;
use nanocode::code_mode::remote::SocketPolicy;
use nanocode::{ClaudeClient, ClaudeModel, NanocodeError, PromptRequest, Thinking, gates};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_sync::Atom;
use org_harness::{Error, RequestId, SessionId, SessionRegistry};
use serde::Serialize;
use std::{
    io::Write,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

#[derive(Serialize)]
pub struct Report {
    sdk_revision: &'static str,
    host_version: &'static str,
    mode: &'static str,
    phase: &'static str,
    session_id: String,
    context_revision: String,
    native_model_requests: u64,
    local_hand_reads: u64,
    upstream_prompt_preserved: bool,
    context_supplement_present: bool,
    previous_tool_results_restored: bool,
    wrong_principal_denied: bool,
    duplicate_request_reused: bool,
    completed_request_rejected_after_restart: Option<bool>,
    transcript_messages: usize,
    result: String,
}

pub async fn phase(root: &Path, phase: Phase, policy: SocketPolicy) -> Result<()> {
    let sql = Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?);
    let registry = SessionRegistry::open(sql).await?;
    let binding = match phase {
        Phase::Start => {
            let binding = fixture::binding()?;
            registry.register(&binding).await?;
            binding
        }
        Phase::Resume => {
            registry
                .load(
                    &fixture::scope("demo-user")?,
                    &SessionId::new(fixture::SESSION)?,
                )
                .await?
        }
    };
    let denied = matches!(
        registry
            .load(&fixture::scope("other-user")?, binding.session())
            .await,
        Err(Error::NotFound)
    );
    if !denied {
        return Err("wrong principal could access the session".into());
    }
    let (store, logs) = gates::gate_sessions(
        gates::home_gates(&root.join("runtime")).await?,
        Arc::new(gates::ClaudeExtract::new(Vec::new())),
    );
    let audit = Arc::new(Atom::new(Audit::default()));
    let client = ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic-no-credential",
        policy.request_timeout,
        policy.request_timeout,
    )?
    .with_transport(Model::new(phase, Arc::clone(&audit)));
    let hand = hand::connect(&root.join("hand"), &binding, policy).await?;
    let runtime = org_harness::compose_claude(
        &binding,
        client,
        ClaudeModel::Haiku55,
        Thinking::Low,
        Arc::clone(logs.facts()),
        Some(hand.host),
    )
    .await?;
    let operation: Result<Report> = async {
        let (agent, mut events) = match phase {
            Phase::Start => runtime.spawn().session_id(binding.session().as_str()).build().await?,
            Phase::Resume => runtime.open_session(binding.session().as_str()).await?,
        };
        let start_prompt = "Inspect the synthetic follow-ups for this task. Use the authorized context and local hand. Do not send anything.";
        let prior_rejected = if phase == Phase::Resume {
            let prior = agent.prompt(PromptRequest::new(start_prompt).request_id("review-1")).await;
            match prior {
                Err(NanocodeError::InvalidRequest(detail)) if detail == "request ID `review-1` already finished" => {},
                Err(error) => return Err(error.into()),
                Ok(_) => return Err("restart admitted a completed request".into()),
            }
            if audit.read(|audit| audit.requests) != 0 || hand.reads.load(Ordering::SeqCst) != 0 {
                return Err("rejected duplicate dispatched work".into());
            }
            Some(true)
        } else { None };
        let (id, prompt) = match phase {
            Phase::Start => ("review-1", start_prompt),
            Phase::Resume => ("resume-1", "Summarize the source observations from the previous turn without reading the source again."),
        };
        let id = RequestId::new(id)?;
        let answer = agent.prompt(PromptRequest::new(prompt).request_id(id.as_str())).await?.result().await?;
        while let Some(event) = events.try_recv() {
            if matches!(event.kind, AgentEventKind::ToolCall | AgentEventKind::ToolResult | AgentEventKind::RunCompleted) {
                writeln!(std::io::stdout(), "  {}", serde_json::to_string(&event.kind)?)?;
            }
        }
        agent.flush().await?;
        let before = audit.read(|audit| audit.requests);
        let repeated = agent.prompt(PromptRequest::new(prompt).request_id(id.as_str())).await?.result().await?;
        let reused = before == audit.read(|audit| audit.requests) && repeated.final_message() == answer.final_message();
        if !reused { return Err("duplicate request did not return its original result".into()); }
        let transcript = agent.transcript().await?;
        let checked = audit.get();
        let reads = hand.reads.load(Ordering::SeqCst);
        if reads != if phase == Phase::Start { 1 } else { 0 } { return Err("unexpected source-read count".into()); }
        Ok(Report {
            sdk_revision: include_str!("../../../nanocode.rev").trim(), host_version: env!("CARGO_PKG_VERSION"),
            mode: "scripted-model-real-nanocode", phase: if phase == Phase::Start { "start" } else { "resume" },
            session_id: agent.session_id().to_owned(), context_revision: binding.context().revision().as_str().to_owned(),
            native_model_requests: checked.requests, local_hand_reads: reads,
            upstream_prompt_preserved: checked.upstream_prompt_present, context_supplement_present: checked.context_supplement_present,
            previous_tool_results_restored: checked.restored_history_present, wrong_principal_denied: denied,
            duplicate_request_reused: reused, completed_request_rejected_after_restart: prior_rejected,
            transcript_messages: transcript.len(), result: answer.final_message().to_owned(),
        })
    }.await;
    let shutdown = runtime.shutdown().await;
    drop(runtime);
    drop(store);
    drop(logs);
    hand.task.abort();
    let report: Report = operation?;
    shutdown?;
    let name = if phase == Phase::Start {
        "start"
    } else {
        "resume"
    };
    nanocode_executor::fs::write(
        root.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&report)?,
    )
    .await?;
    writeln!(std::io::stdout(), "{}", report.result)?;
    Ok(())
}

pub fn policy(timeout_ms: u64, max_frame_bytes: usize) -> Result<SocketPolicy> {
    if timeout_ms == 0 || max_frame_bytes == 0 {
        return Err("timeout and frame budget must be positive".into());
    }
    Ok(SocketPolicy {
        request_timeout: Duration::from_millis(timeout_ms),
        max_frame_bytes,
    })
}

pub(crate) struct AbortOnDrop<T>(pub nanocode_executor::JoinHandle<T>);
impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
