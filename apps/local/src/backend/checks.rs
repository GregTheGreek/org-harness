use super::*;
use crate::{desk::Policy, operator, run};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::{
    AccountId, SessionRegistry,
    desk::{Command, DeskStore},
    memory::*,
};
use serde_json::{Value, json};
use std::path::Path;

struct Script {
    kind: String,
    round: AtomicU64,
    observed: nanocode_sync::Atom<Vec<String>>,
}
impl Sender for Script {
    fn send(&self, request: Request) -> BoxFuture<'_, std::result::Result<Response, Error>> {
        Box::pin(async move {
            let value: Value = serde_json::from_slice(&request.body.collect().await?)
                .map_err(|e| Error::new(e.to_string()))?;
            let text = value.to_string();
            assert!(text.contains("Executive operation"));
            assert!(text.contains("current-memory-"));
            assert!(!text.contains("COLLEAGUE_PRIVATE"));

            self.observed.update(|values| values.push(text.clone()));
            let round = self.round.fetch_add(1, Ordering::SeqCst);
            let call = round.is_multiple_of(2);
            let events = if self.kind == "antigravity" {
                vec![
                    json!({"candidates":[{"content":{"role":"model","parts":[if call {json!({"functionCall":{"name":"org_context","args":{}}})} else {json!({"text":"Inspected authorized context. No external actions."})}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":8,"candidatesTokenCount":4,"totalTokenCount":12}}),
                ]
            } else {
                let item = if call {
                    json!({"type":"function_call","id":format!("fc_{round}"),"call_id":format!("call_{round}"),"name":"org_context","arguments":"{}"})
                } else {
                    json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Inspected authorized context. No external actions."}]})
                };
                vec![
                    json!({"type":"response.created","response":{"id":format!("r_{round}"),"model":"gpt-6.2-astra"}}),
                    json!({"type":"response.output_item.done","item":item}),
                    json!({"type":"response.completed","response":{"id":format!("r_{round}"),"model":"gpt-6.2-astra","status":"completed","usage":{"input_tokens":8,"output_tokens":4}}}),
                ]
            };
            let body = events
                .iter()
                .map(|v| format!("data: {v}\n\n"))
                .collect::<String>();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(Response::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(
                    async move { Ok(body.into_bytes()) },
                )),
            ))
        })
    }
}

fn credentials(kind: &str) -> Credentials {
    match kind {
        "codex" => Credentials::Codex(OpenAiAuth::api_key("synthetic")),
        "pi" => Credentials::Pi(nanocode::pi::OpenAiEndpoint {
            api_key: Some("synthetic".into()),
            ..Default::default()
        }),
        _ => Credentials::Antigravity(
            nanocode::antigravity::Endpoint::from_env(|name| {
                (name == "GEMINI_API_KEY").then(|| "synthetic".into())
            })
            .unwrap(),
        ),
    }
}
fn client(kind: &str, model: &ModelSelection, script: Arc<Script>) -> Result<Client> {
    let auth = credentials(kind);
    let wire = auth.wire(model)?;
    let mut client = auth.client(Duration::from_secs(15))?;
    client.sender = Some(script);
    Ok(client.with_http_layer(Budget {
        wire,
        requests: Arc::new(AtomicU64::new(0)),
        limit: NonZeroU64::new(2).unwrap(),
        bytes: NonZeroUsize::new(2_097_152).unwrap(),
        output_tokens: NonZeroU32::new(1024).unwrap(),
        model: model.as_str().into(),
    }))
}

#[test]
fn enabled_native_desks_refresh_memory_and_resume_without_switching_backends() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            for kind in ["codex", "antigravity", "pi"] {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../output/backend-check")
                    .join(nanocode_platform::uuid_v7().to_string());
                std::fs::create_dir_all(&root)?;
                let policy = Policy::local()?;
                let script = Arc::new(Script {
                    kind: kind.into(),
                    round: AtomicU64::new(0),
                    observed: nanocode_sync::Atom::new(Vec::new()),
                });
                let model = ModelSelection::new(
                    nanocode::BackendId::new(kind),
                    if kind == "antigravity" {
                        "gemini-4-neon"
                    } else {
                        "gpt-6.2-astra"
                    },
                );
                let mut session = None;
                for round in 0..2 {
                    let sql = Arc::new(Sqlite::open(&root.join("desk.sqlite"), Synchronous::Full)?);
                    let desk = DeskStore::open(
                        sql.clone(),
                        policy.scope.clone(),
                        AccountId::new("local-imports")?,
                        policy.workspace_bytes,
                    )
                    .await?;
                    let memory = MemoryStore::open(sql.clone())
                        .await?
                        .scoped(MemoryAccess::personal(policy.scope.clone()));
                    memory
                        .commit(&MemoryMutation {
                            space: MemorySpace::personal(&policy.scope),
                            id: org_harness::MemoryId::new("style")?,
                            expected: (round == 1).then(|| NoteRevision::new(1).unwrap()),
                            request: org_harness::RequestId::new(format!("update-{round}"))?,
                            at_ms: round + 1,
                            replacement: NoteState::Active {
                                note: Note {
                                    title: format!("current-memory-{round}"),
                                    summary: format!("current-memory-{round}"),
                                    document: "Use concise drafts. Memory is not permission."
                                        .into(),
                                    kind: MemoryKind::Preference,
                                    provenance: Provenance::Unknown,
                                },
                            },
                        })
                        .await?;
                    let mut state = desk.load().await?;
                    state.apply(
                        Command::Import {
                            id: "source".into(),
                            title: "Synthetic source".into(),
                            content: "Draft only, no sending".into(),
                        },
                        round + 1,
                    )?;
                    desk.save(&state).await?;
                    sql.close().await?;
                    operator::turn(
                        &root,
                        policy.clone(),
                        policy.scope.principal().clone(),
                        session.clone(),
                        operator::Role::Executive,
                        "Inspect context without taking external actions".into(),
                        client(kind, &model, script.clone())?,
                        model.clone(),
                        NonZeroU32::new(1024).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        true,
                    )
                    .await?;
                    let sql = Arc::new(Sqlite::open(&root.join("desk.sqlite"), Synchronous::Full)?);
                    session = SessionRegistry::open(sql.clone())
                        .await?
                        .sessions(&policy.scope, policy.workspace_bytes)
                        .await?
                        .first()
                        .cloned();
                    assert!(session.is_some());
                    sql.close().await?;
                    assert!(script.observed.read(|values| {
                        values
                            .last()
                            .unwrap()
                            .contains(&format!("current-memory-{round}"))
                    }));
                }
                let other = ModelSelection::new(
                    nanocode::BackendId::new(if kind == "codex" { "pi" } else { "codex" }),
                    "gpt-6.2-astra",
                );
                assert!(
                    operator::turn(
                        &root,
                        policy.clone(),
                        policy.scope.principal().clone(),
                        session,
                        operator::Role::Executive,
                        "Do not switch backends".into(),
                        client(kind, &model, script.clone())?,
                        other,
                        NonZeroU32::new(1024).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        false
                    )
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("different backend")
                );
                assert_eq!(script.round.load(Ordering::SeqCst), 4);
            }
            Ok(())
        })
}

pub(crate) struct Workflow {
    pub(crate) kind: String,
    pub(crate) task: bool,
    pub(crate) calls: Arc<AtomicU64>,
}
impl Sender for Workflow {
    fn send(&self, request: Request) -> BoxFuture<'_, std::result::Result<Response, Error>> {
        Box::pin(async move {
            let body = request.body.collect().await?;
            let wire = String::from_utf8_lossy(&body);
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            let action = if self.task {
                if !wire.contains("Task-attached execution") {
                    return Err(Error::new("task policy missing"));
                }
                if matches!(n, 1 | 4) && !wire.contains("before stopping") {
                    return Err(Error::new("stop continuation missing"));
                }
                match n {
                    0 | 2 | 3 | 5 => None,
                    1 => Some((
                        "request_current_task_input_from_user",
                        json!({"revision":2,"message":"Which release should be reviewed?"}),
                    )),
                    4 => {
                        if !wire.contains("Release A") || !wire.contains("input_answered") {
                            return Err(Error::new("durable answer missing"));
                        }
                        Some((
                            "current_task_outcome",
                            json!({"revision":4,"summary":"Release A needs human review. No send or acceptance occurred."}),
                        ))
                    }
                    _ => return Err(Error::new("unexpected workflow request")),
                }
            } else {
                match n {
                    0 => Some(("org_review_source", json!({}))),
                    1 => Some(("org_review_finish", json!({"result":"no_durable_signal"}))),
                    2 => None,
                    _ => return Err(Error::new("unexpected reviewer request")),
                }
            };
            let events = if self.kind == "antigravity" {
                let part = action.map_or_else(
                    || json!({"text":"Review handoff recorded."}),
                    |(name, args)| json!({"functionCall":{"name":name,"args":args}}),
                );
                vec![
                    json!({"candidates":[{"content":{"role":"model","parts":[part]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":8,"candidatesTokenCount":4,"totalTokenCount":12}}),
                ]
            } else {
                let item = action.map_or_else(|| json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Review handoff recorded."}]}), |(name,args)| json!({"type":"function_call","id":format!("fc_{n}"),"call_id":format!("call_{n}"),"name":name,"arguments":args.to_string()}));
                vec![
                    json!({"type":"response.created","response":{"id":format!("r_{n}"),"model":"gpt-6.2-astra"}}),
                    json!({"type":"response.output_item.done","item":item}),
                    json!({"type":"response.completed","response":{"id":format!("r_{n}"),"model":"gpt-6.2-astra","status":"completed","usage":{"input_tokens":8,"output_tokens":4}}}),
                ]
            };
            let body = events
                .iter()
                .map(|v| format!("data: {v}\n\n"))
                .collect::<String>();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(Response::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(
                    async move { Ok(body.into_bytes()) },
                )),
            ))
        })
    }
}
pub(crate) fn workflow(kind: &str, task: bool, calls: Arc<AtomicU64>) -> Result<Client> {
    let mut client = credentials(kind).client(Duration::from_secs(15))?;
    client.sender = Some(Arc::new(Workflow {
        kind: kind.into(),
        task,
        calls,
    }));
    Ok(client)
}
pub(crate) fn configure(config: &mut operator::Config, kind: &str) {
    config.credentials = credentials(kind);
    config.model = ModelSelection::new(
        nanocode::BackendId::new(kind),
        if kind == "antigravity" {
            "gemini-4-neon"
        } else {
            "gpt-6.2-astra"
        },
    );
}
