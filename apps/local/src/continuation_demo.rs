use crate::{Result, fixture, hand, model};
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode::session_host::{
    Attach, Driven, InboxHost, LoggedEvent, SessionLog, TurnInbox, TurnState,
};
use nanocode::{ClaudeClient, ClaudeModel, Thinking, code_mode::remote::SocketPolicy, gates};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::embedded::HostFuture;
use org_harness::{actions::*, continuation::*, *};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub async fn phase(root: &Path, phase: &str, policy: SocketPolicy) -> Result<()> {
    let sql = Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?);
    let scope = fixture::scope("demo-user")?;
    let actions = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    let action = actions.read(&ActionId::new("followup-example")?).await?;
    let binding = SessionRegistry::open(sql.clone())
        .await?
        .load(&scope, &action.origin)
        .await?;
    let migrated = SessionLog::migrate(&*sql).await?;
    let log = Arc::new(
        SessionLog::new(sql, binding.session().as_str(), &migrated)
            .logical_limit(policy.max_frame_bytes),
    );
    let max_bytes = NonZeroUsize::new(policy.max_frame_bytes).ok_or("zero frame budget")?;
    if phase == "event-enqueue" {
        let events = actions.pending_events(max_bytes).await?;
        if events.is_empty() {
            return Err("missing action events".into());
        }
        let mut receipts = vec![];
        for event in &events {
            let receipt = enqueue_action_event(&actions, &binding, event, &log).await?;
            if receipt.already_admitted {
                return Err("unexpected prior queue entry".into());
            }
            receipts.push(receipt);
        }
        nanocode_executor::fs::write(
            root.join("continuation-events.json"),
            serde_json::to_vec_pretty(&events)?,
        )
        .await?;
        nanocode_executor::fs::write(
            root.join("continuation-enqueued.json"),
            serde_json::to_vec_pretty(&receipts)?,
        )
        .await?;
        println!(
            "Queued {} events in native nanocode SQL SessionLog. Ending this process before acknowledging the application outbox.",
            events.len()
        );
        return Ok(());
    }
    let events: Vec<ActionEvent> = serde_json::from_slice(
        &nanocode_executor::fs::read(root.join("continuation-events.json")).await?,
    )?;
    let mut requests = vec![];
    for event in &events {
        let receipt = relay_action_event(&actions, &binding, event, &log).await?;
        if !receipt.already_admitted {
            return Err("restart lost durable admission".into());
        }
        if receipt.state
            != if phase == "event-check" {
                TurnState::Completed
            } else {
                TurnState::Queued
            }
        {
            return Err("unexpected recovered turn state".into());
        }
        requests.push(receipt.request);
    }
    if !actions.pending_events(max_bytes).await?.is_empty() {
        return Err("outbox acknowledgment incomplete".into());
    }
    if phase == "event-check" {
        if !log.pending().await?.is_empty() {
            return Err("completed continuation was requeued".into());
        }
        println!(
            "A further process restart recovered {} completed continuations. Redelivery did not queue new work.",
            requests.len()
        );
        let mut report: Value = serde_json::from_slice(
            &nanocode_executor::fs::read(root.join("continuation-result.json")).await?,
        )?;
        report["completed_turns_survived_restart"] = json!(true);
        nanocode_executor::fs::write(
            root.join("continuation-result.json"),
            serde_json::to_vec_pretty(&report)?,
        )
        .await?;
        return Ok(());
    }
    if log.pending().await?.len() != events.len() {
        return Err("event redelivery duplicated native queue entries".into());
    }
    let (_sessions, logs) = gates::gate_sessions(
        gates::home_gates(&root.join("runtime")).await?,
        Arc::new(gates::ClaudeExtract::new(Vec::new())),
    );
    let calls = Arc::new(AtomicU64::new(0));
    let client = ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic-no-credential",
        policy.request_timeout,
        policy.request_timeout,
    )?
    .with_transport(ContinuationModel {
        calls: calls.clone(),
    });
    let hand = hand::connect(&root.join("hand"), &binding, policy).await?;
    let store = ActionStore::open(Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?))
    .await?;
    let runtime = compose_claude_with_tools(
        &binding,
        client,
        ClaudeModel::Haiku55,
        Thinking::Low,
        Arc::clone(logs.facts()),
        Some(hand.host),
        ActionTools::new(binding.clone(), &store, max_bytes).into_tools(),
    )
    .await?;
    let operation: Result<Value> = async {
        let (agent,runtime_events) = runtime.open_session(binding.session().as_str()).await?;
        let (inbox,pump) = TurnInbox::attach(Attach {runtime:(*runtime).clone(),agent,events:runtime_events,model:"claude-haiku-5-5".into()},log.clone(),Arc::new(Quiet),Duration::ZERO);
        let task = nanocode_executor::spawn(pump);
        let driven: Result<()> = async {
            for request in &requests {
                match inbox.drive(Some(request.as_str())).await? {
                    Driven::Finished(record) if record.state == TurnState::Completed => {},
                    other => return Err(format!("continuation did not finish: {other:?}").into()),
                }
            }
            if !matches!(inbox.drive(None).await?,Driven::Idle) { return Err("inbox was not idle after all continuations".into()); }
            Ok(())
        }.await;
        let shutdown = inbox.shutdown().await;
        task.abort();
        driven?;
        shutdown?;
        if calls.load(Ordering::SeqCst) != requests.len() as u64 * 2 || hand.reads.load(Ordering::SeqCst) != 0 { return Err("unexpected continuation calls or source reads".into()); }
        let provider: Value = serde_json::from_slice(&nanocode_executor::fs::read(root.join("mock-provider.json")).await?)?;
        if provider["sends"] != 1 { return Err("continuation repeated a provider effect".into()); }
        Ok(json!({"mode":"scripted-model-real-native-turn-inbox","events":events.len(),"native_model_requests":calls.load(Ordering::SeqCst),"queue_survived_process_restart":true,"redelivery_deduplicated":true,"canonical_action_read_each_turn":true,"provider_dispatches":1,"pending_outbox_events":0,"continuations_completed":requests.len(),"completed_turns_survived_restart":false}))
    }.await;
    let shutdown = runtime.shutdown().await;
    hand.task.abort();
    let report = operation?;
    shutdown?;
    nanocode_executor::fs::write(
        root.join("continuation-result.json"),
        serde_json::to_vec_pretty(&report)?,
    )
    .await?;
    println!(
        "Native TurnInbox continued all {} historical events against the current canonical action. No extra source read or provider send.",
        requests.len()
    );
    Ok(())
}

struct Quiet;
impl InboxHost for Quiet {
    fn publish(
        &self,
        _events: Vec<LoggedEvent>,
    ) -> HostFuture<'_, std::result::Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}
struct ContinuationModel {
    calls: Arc<AtomicU64>,
}
impl ContinuationModel {
    fn response(&self, request: HttpRequest) -> std::result::Result<String, HttpError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_str(&request.body)?;
        let system = body["system"]
            .as_array()
            .ok_or_else(|| model::invalid("missing system"))?;
        for original in nanocode::claude::upstream::system_blocks() {
            let text = original["text"]
                .as_str()
                .ok_or_else(|| model::invalid("missing upstream text"))?;
            if !system
                .iter()
                .any(|b| b["text"].as_str().is_some_and(|s| s.contains(text)))
            {
                return Err(model::invalid("native prompt changed"));
            }
        }
        if n.is_multiple_of(2) {
            let code = "const action = await tools.actions_read({id:'followup-example'}); if(action.state.status !== 'verified') throw new Error('action was not verified'); text(JSON.stringify(action));";
            Ok(model::events(
                json!({"type":"tool_use","id":format!("toolu_continuation_{n}"),"name":"exec","input":{}}),
                json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                "tool_use",
            ))
        } else {
            let latest = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .ok_or_else(|| model::invalid("missing latest tool result"))?
                .to_string();
            if !latest.contains("verified")
                || !latest.contains("would Tuesday work")
                || !latest.contains("synthetic-message-1")
            {
                return Err(model::invalid(
                    "continuation did not read canonical reviewed action",
                ));
            }
            Ok(model::answer(
                "The current action is verified against the exact reviewed message. Earlier events are stale. One synthetic send occurred; no resend is needed. Delivery verification does not establish the business outcome.",
            ))
        }
    }
}
impl HttpTransport for ContinuationModel {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let response = self.response(request);
        Box::pin(async move {
            let bytes = response?.into_bytes();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move { Ok(bytes) })),
            ))
        })
    }
}
