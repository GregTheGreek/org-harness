use crate::fixture;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use nanocode_sync::Atom;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub const CODE: &str = "const context = await tools.org_context({}); const source = await tools.demo_source_read({account: context.read_account}); text(JSON.stringify({context, source}));";
pub const START_ANSWER: &str = "Read two synthetic follow-ups using the scoped context and local hand. No messages were sent. This is a scripted transport demonstration, not a model-quality evaluation.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    Resume,
}

#[derive(Clone, Default, Serialize)]
pub struct Audit {
    pub requests: u64,
    pub upstream_prompt_present: bool,
    pub context_supplement_present: bool,
    pub source_result_present: bool,
    pub restored_history_present: bool,
}

pub struct Model {
    phase: Phase,
    calls: AtomicU64,
    audit: Arc<Atom<Audit>>,
}

impl Model {
    pub fn new(phase: Phase, audit: Arc<Atom<Audit>>) -> Self {
        Self {
            phase,
            calls: AtomicU64::new(0),
            audit,
        }
    }

    fn response(&self, request: HttpRequest) -> Result<String, HttpError> {
        let number = self.calls.fetch_add(1, Ordering::SeqCst);
        self.audit.update(|audit| audit.requests += 1);
        let body: Value = serde_json::from_str(&request.body)?;
        let text = body.to_string();
        let upstream = nanocode::claude::upstream::system_blocks();
        let system = body
            .get("system")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("missing system prompt"))?;
        let native = !upstream.is_empty()
            && upstream.iter().all(|original| {
                original
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|expected| {
                        system
                            .iter()
                            .filter_map(|block| block.get("text").and_then(Value::as_str))
                            .any(|text| text.contains(expected))
                    })
            });
        let supplement = text.contains("Executive operation")
            && text.contains(fixture::PREFERENCE)
            && text.contains("executive-v1");
        let source = text.contains("lead-001") && text.contains("lead-002");
        self.audit.update(|audit| {
            audit.upstream_prompt_present |= native;
            audit.context_supplement_present |= supplement;
            audit.source_result_present |= source;
            audit.restored_history_present |= self.phase == Phase::Resume && source;
        });
        if !native {
            return Err(invalid("native upstream prompt was not preserved"));
        }
        if !supplement {
            return Err(invalid(
                "organizational context supplement missing from effective request",
            ));
        }
        match (self.phase, number) {
            (Phase::Start, 0) => Ok(events(
                json!({"type":"tool_use","id":"toolu_demo_read","name":"exec","input":{}}),
                json!({"type":"input_json_delta","partial_json":json!({"code":CODE}).to_string()}),
                "tool_use",
            )),
            (Phase::Start, 1) if source => Ok(answer(START_ANSWER)),
            (Phase::Resume, 0) if source => Ok(answer(
                "Reopened the persisted session. The prior source observations and context revision are present. No source read or external action was repeated.",
            )),
            _ => Err(invalid(
                "unexpected model request or missing real tool results",
            )),
        }
    }
}

impl HttpTransport for Model {
    fn post(&self, request: HttpRequest) -> HttpFuture<'_, Result<HttpResponse, HttpError>> {
        let response = self.response(request);
        Box::pin(async move {
            let body = response?.into_bytes();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move { Ok(body) })),
            ))
        })
    }
}

pub(crate) fn invalid(detail: &str) -> HttpError {
    HttpError::Transport {
        detail: detail.to_owned(),
        retryable: false,
        timeout: false,
        unsent: true,
    }
}

pub(crate) fn answer(text: &str) -> String {
    events(
        json!({"type":"text","text":""}),
        json!({"type":"text_delta","text":text}),
        "end_turn",
    )
}

pub(crate) fn events(block: Value, delta: Value, stop: &str) -> String {
    let events = [
        json!({"type":"message_start","message":{"id":"msg_demo","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":0}}}),
        json!({"type":"content_block_start","index":0,"content_block":block}),
        json!({"type":"content_block_delta","index":0,"delta":delta}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":1}}),
        json!({"type":"message_stop"}),
    ];
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap_or("invalid")
            )
        })
        .collect()
}
