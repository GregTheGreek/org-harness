use super::*;
use crate::{operator, run, service::Policy};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{
    AccountId, SessionRegistry,
    memory::*,
    records::{Command, RecordStore},
};
use serde_json::{Value, json};
use std::path::Path;

pub(super) struct Script {
    pub(super) kind: String,
    pub(super) round: AtomicU64,
    pub(super) observed: nanocode_sync::Atom<Vec<String>>,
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
fn enabled_native_backends_refresh_memory_and_resume_without_switching_backends() -> Result<()> {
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
                    let sql = Arc::new(Sqlite::open(
                        &root.join("remorse.sqlite"),
                        Synchronous::Full,
                    )?);
                    let records = RecordStore::open(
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
                            id: remorse::MemoryId::new("style")?,
                            expected: (round == 1).then(|| NoteRevision::new(1).unwrap()),
                            request: remorse::RequestId::new(format!("update-{round}"))?,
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
                    let mut state = records.load().await?;
                    state.apply(
                        Command::Import {
                            id: "source".into(),
                            title: "Synthetic source".into(),
                            content: "Draft only, no sending".into(),
                        },
                        round + 1,
                    )?;
                    records.save(&state).await?;
                    if round == 0 {
                        let id = remorse::SessionId::new(nanocode_platform::uuid_v7().to_string())?;
                        let binding = remorse::SessionBinding::new(
                            id.clone(),
                            remorse::ContextSnapshot::new(
                                policy.scope.clone(),
                                remorse::TaskId::new(id.as_str())?,
                                AccountId::new("local-imports")?,
                                remorse::Revision::new(crate::roles::PromptVersion::V3.revision())?,
                                vec![],
                                crate::roles::LegacyRole::Executive
                                    .policy(crate::roles::PromptVersion::V3),
                            )?
                            .with_preference_profile(
                                remorse::preferences::load(&memory, policy.request_bytes).await?,
                                policy.request_bytes,
                            )?,
                        );
                        SessionRegistry::open(sql.clone())
                            .await?
                            .prepare(&binding)
                            .await?;
                        session = Some(id);
                    }
                    sql.close().await?;
                    operator::turn(
                        &root,
                        policy.clone(),
                        policy.scope.principal().clone(),
                        session.clone(),
                        remorse::RoleId::new("executive")?,
                        "Inspect context without taking external actions".into(),
                        client(kind, &model, script.clone())?,
                        model.clone(),
                        NonZeroU32::new(1024).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        true,
                    )
                    .await?;
                    let sql = Arc::new(Sqlite::open(
                        &root.join("remorse.sqlite"),
                        Synchronous::Full,
                    )?);
                    session = SessionRegistry::open(sql.clone())
                        .await?
                        .sessions(&policy.scope, policy.workspace_bytes)
                        .await?
                        .first()
                        .cloned();
                    assert!(session.is_some());
                    assert_eq!(
                        SessionRegistry::open(sql.clone())
                            .await?
                            .start_state(&policy.scope, session.as_ref().unwrap())
                            .await?,
                        Some(remorse::SessionStart::Claimed)
                    );
                    sql.close().await?;
                    assert!(script.observed.read(|values| {
                        values
                            .last()
                            .unwrap()
                            .contains(&format!("current-memory-{round}"))
                    }));
                }
                if kind == "codex" {
                    let requests = script.observed.read(|requests| {
                        requests
                            .iter()
                            .map(|r| serde_json::from_str::<Value>(r).unwrap())
                            .collect::<Vec<_>>()
                    });
                    let key = requests[0]["prompt_cache_key"].as_str().unwrap();
                    assert!(!key.is_empty());
                    assert_eq!(requests.len(), 4);
                    assert!(
                        requests
                            .iter()
                            .all(|r| r["prompt_cache_key"] == key && r["store"] == false)
                    );
                    let instructions = |r: &Value| {
                        r["input"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find_map(|item| {
                                item["content"][0]["text"]
                                    .as_str()
                                    .filter(|text| text.contains("## Bound context"))
                                    .map(str::to_owned)
                            })
                            .unwrap()
                    };
                    assert_eq!(instructions(&requests[0]), instructions(&requests[2]));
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
                        remorse::RoleId::new("executive")?,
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
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let registry = SessionRegistry::open(sql.clone()).await?;
                let ids = registry
                    .sessions(&policy.scope, policy.workspace_bytes)
                    .await?;
                let context = registry
                    .load(&policy.scope, &ids[0])
                    .await?
                    .context()
                    .clone();
                let interrupted_id =
                    remorse::SessionId::new(nanocode_platform::uuid_v7().to_string())?;
                let interrupted = remorse::SessionBinding::new(
                    interrupted_id.clone(),
                    context.with_task(remorse::TaskId::new(interrupted_id.as_str())?),
                );
                registry.prepare(&interrupted).await?;
                registry.claim_start(&interrupted).await?;
                sql.close().await?;
                assert!(
                    operator::turn(
                        &root,
                        policy.clone(),
                        policy.scope.principal().clone(),
                        Some(interrupted_id),
                        remorse::RoleId::new("executive")?,
                        "Do not replay interrupted startup".into(),
                        client(kind, &model, script.clone())?,
                        model.clone(),
                        NonZeroU32::new(1024).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        false
                    )
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("session metadata is unavailable")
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

struct Compute {
    kind: String,
    calls: AtomicU64,
}

impl Compute {
    fn response(&self, wire: &str) -> std::result::Result<String, String> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if !wire.contains("workbench_run") || !wire.contains("artifacts_write") {
            return Err("missing computation hand or deliverable tools".into());
        }
        let code = r#"const computed = await tools.workbench_run({script:"jq '[.[] | .amount] | add' source.json > total.json",files:[{path:'source.json',body:'[{"amount":7},{"amount":5}]'}],outputs:['total.json']}); if (computed.completion !== 'complete' || JSON.parse(computed.files[0].body) !== 12) throw new Error(JSON.stringify(computed)); const saved = await tools.artifacts_write({id:'computed-total',expected:null,document:{title:'Computed total',summary:'Two supplied rows',kind:'json',body:computed.files[0].body,evidence:'Synthetic input, two rows, exact readback',uncertainty:'Not live business evidence'}}); const read = await tools.artifacts_read({id:saved.id,revision:saved.revision}); if (JSON.parse(read.document.body) !== 12) throw new Error('artifact readback mismatch'); text('COMPUTATION_FILE_VERIFIED');"#;
        let code = format!(
            "{code} const result = await tools.workbench_run({}); if (result.saved.revision !== 2 || result.files[0].body !== undefined) throw new Error('missing receipt'); text('ARTIFACT_VERIFIED');",
            staged_compute()
        );
        let direct = matches!(self.kind.as_str(), "antigravity" | "pi");
        let mut output = Vec::new();
        if n > 0 {
            let request: Value = serde_json::from_str(wire).map_err(|error| error.to_string())?;
            output = if self.kind == "claude" {
                request["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["content"].as_array())
                    .flatten()
                    .filter(|part| part["type"] == "tool_result")
                    .cloned()
                    .collect()
            } else if self.kind == "antigravity" {
                request["contents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["parts"].as_array())
                    .flatten()
                    .filter_map(|part| part.get("functionResponse"))
                    .cloned()
                    .collect()
            } else {
                request["input"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|item| {
                        matches!(
                            item["type"].as_str(),
                            Some("function_call_output" | "custom_tool_call_output")
                        )
                    })
                    .cloned()
                    .collect()
            };
            if !direct
                && !serde_json::to_string(&output)
                    .map_err(|error| error.to_string())?
                    .contains("ARTIFACT_VERIFIED")
            {
                panic!(
                    "{} computation readback did not reach the native loop: {output:?}",
                    self.kind
                );
            }
        }
        if n > if direct { 4 } else { 1 } {
            return Err("unexpected computation model request".into());
        }
        let action = if direct {
            direct_compute(n, output)
        } else {
            None
        };
        if self.kind == "claude" {
            return Ok(if n == 0 {
                crate::model::events(
                    json!({"type":"tool_use","id":"compute","name":"exec","input":{}}),
                    json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                    "tool_use",
                )
            } else {
                crate::model::answer(
                    "Saved and read back computed-total. No action approved or memory published.",
                )
            });
        }
        let events = if self.kind == "antigravity" {
            let part = action.map_or_else(
                || json!({"text":"Computed total saved for review."}),
                |(name, args)| json!({"functionCall":{"name":name,"args":args}}),
            );
            vec![
                json!({"candidates":[{"content":{"role":"model","parts":[part]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":8,"candidatesTokenCount":4,"totalTokenCount":12}}),
            ]
        } else {
            let item = if n == if direct { 4 } else { 1 } {
                json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Computed total saved for review."}]})
            } else if self.kind == "codex" {
                json!({"type":"custom_tool_call","id":"fc_compute","call_id":"compute","name":"exec","input":code})
            } else {
                let (name, args) = action.expect("direct computation has a tool call");
                json!({"type":"function_call","id":format!("fc_{n}"),"call_id":format!("compute_{n}"),"name":name,"arguments":args.to_string()})
            };
            vec![
                json!({"type":"response.created","response":{"id":format!("r_{n}"),"model":"gpt-6.2-astra"}}),
                json!({"type":"response.output_item.done","item":item}),
                json!({"type":"response.completed","response":{"id":format!("r_{n}"),"model":"gpt-6.2-astra","status":"completed","usage":{"input_tokens":8,"output_tokens":4}}}),
            ]
        };
        Ok(events
            .iter()
            .map(|value| format!("data: {value}\n\n"))
            .collect())
    }
}

fn staged_compute() -> Value {
    json!({"script":"jq '. + 3' previous > adjusted","files":[{"path":"previous","artifact":{"id":"computed-total","revision":1}}],"outputs":["adjusted"],
        "save":{"path":"adjusted","id":"computed-total","expected":1,"title":"Adjusted total","summary":"Added three","kind":"json","evidence":"computed-total r1","uncertainty":"Synthetic"}})
}

fn direct_compute(n: u64, output: Vec<Value>) -> Option<(&'static str, Value)> {
    match n {
        0 => Some((
            "workbench_run",
            json!({"script":"jq '[.[] | .amount] | add' source.json > total.json","files":[{"path":"source.json","body":"[{\"amount\":7},{\"amount\":5}]"}],"outputs":["total.json"]}),
        )),
        1 => {
            let computed = decoded(output, "completion");
            assert_eq!(computed["completion"], "complete");
            let body = computed["files"][0]["body"].as_str().unwrap();
            assert_eq!(serde_json::from_str::<Value>(body).unwrap(), json!(12));
            Some((
                "artifacts_write",
                json!({"id":"computed-total","expected":null,"document":{"title":"Computed total","summary":"Two supplied rows","kind":"json","body":body,"evidence":"Synthetic input, two rows, exact readback","uncertainty":"Not live business evidence"}}),
            ))
        }
        2 => Some((
            "artifacts_read",
            json!({"id":"computed-total","revision":1}),
        )),
        3 => {
            let read = decoded(output, "document");
            assert_eq!(
                serde_json::from_str::<Value>(read["document"]["body"].as_str().unwrap()).unwrap(),
                json!(12)
            );
            Some(("workbench_run", staged_compute()))
        }
        4 => {
            let value = decoded(output, "saved");
            assert_eq!(value["saved"]["revision"], 2);
            assert!(value["files"][0].get("body").is_none());
            None
        }
        _ => panic!("unexpected direct computation step"),
    }
}
fn decoded(mut stack: Vec<Value>, key: &str) -> Value {
    let original = stack.clone();
    while let Some(value) = stack.pop() {
        if value.get(key).is_some() {
            return value;
        }
        match value {
            Value::Object(map) => stack.extend(map.into_values()),
            Value::Array(values) => stack.extend(values),
            Value::String(text) => {
                for line in text.lines() {
                    if let Ok(value) = serde_json::from_str::<Value>(line) {
                        stack.push(value);
                    }
                }
            }
            _ => (),
        }
    }
    panic!("missing {key} in tool results: {original:?}")
}

impl Sender for Compute {
    fn send(&self, request: Request) -> BoxFuture<'_, std::result::Result<Response, Error>> {
        Box::pin(async move {
            let bytes = request.body.collect().await?;
            let body = self
                .response(&String::from_utf8_lossy(&bytes))
                .map_err(Error::new)?;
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

struct ClaudeCompute(Arc<Compute>);
impl nanocode::claude::transport::HttpTransport for ClaudeCompute {
    fn post(
        &self,
        request: nanocode::claude::transport::HttpRequest,
    ) -> nanocode::claude::transport::HttpFuture<
        '_,
        std::result::Result<
            nanocode::claude::transport::HttpResponse,
            nanocode::claude::transport::HttpError,
        >,
    > {
        Box::pin(async move {
            let body = self
                .0
                .response(&request.body)
                .map_err(|error| crate::model::invalid(&error))?;
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(nanocode::claude::transport::HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(
                    async move { Ok(body.into_bytes()) },
                )),
            ))
        })
    }
}

#[test]
fn every_native_backend_computes_on_the_hand_and_saves_a_private_deliverable() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        for kind in ["claude", "codex", "antigravity", "pi"] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../output/workbench-native").join(nanocode_platform::uuid_v7().to_string());
            std::fs::create_dir_all(&root)?;
            let policy = Policy::local()?;
            let script = Arc::new(Compute { kind:kind.into(), calls:AtomicU64::new(0) });
            let model = ModelSelection::new(nanocode::BackendId::new(kind), match kind { "claude" => "claude-haiku-5-5", "antigravity" => "gemini-4-neon", _ => "gpt-6.2-astra" });
            let client = if kind == "claude" {
                Client::from(ClaudeClient::messages_api("http://scripted.invalid/v1", "synthetic", Duration::from_secs(15), Duration::from_secs(15))?.with_transport(ClaudeCompute(script.clone())))
            } else {
                let mut client = credentials(kind).client(Duration::from_secs(15))?;
                client.sender = Some(script.clone());
                client
            };
            operator::turn(&root, policy.clone(), policy.scope.principal().clone(), None, remorse::RoleId::new("executive")?, "Compute the supplied total and save a private deliverable; do not send or publish memory.".into(), client, model, NonZeroU32::new(1024).unwrap(), run::policy(15_000, policy.request_bytes.get())?, false).await?;
            assert_eq!(script.calls.load(Ordering::SeqCst), if matches!(kind, "antigravity" | "pi") {5} else {2});
            assert!(!root.join("source.json").exists());
            assert!(!root.join("total.json").exists());
            let sql = Arc::new(Sqlite::open(&root.join("remorse.sqlite"), Synchronous::Full)?);
            let artifacts = remorse::artifacts::ScopedArtifacts::open(sql.clone(), policy.scope.clone(), AccountId::new("local-imports")?, policy.request_bytes).await?;
            let artifact = artifacts.read(&remorse::ArtifactId::new("computed-total")?, Some(1)).await?;
            assert_eq!(serde_json::from_str::<Value>(&artifact.document.body)?, json!(12));
            let next = artifacts.read(&artifact.info.id,Some(2)).await?;
            assert_eq!(serde_json::from_str::<Value>(&next.document.body)?, json!(15));
            let records = RecordStore::open(sql.clone(), policy.scope.clone(), AccountId::new("local-imports")?, policy.workspace_bytes).await?.load().await?;
            assert_eq!(records.revision, 0);
            sql.close().await?;
        }
        Ok(())
    })
}

#[test]
fn server_foreground_http_supports_every_other_enabled_native_backend() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        for kind in ["codex","antigravity","pi"] {
            let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../output/backend-chat").join(nanocode_platform::uuid_v4().to_string());
            std::fs::create_dir_all(&root)?;
            let policy=Policy::local()?;
            let sql=Arc::new(Sqlite::exclusive(&root.join("remorse.sqlite"),Synchronous::Full)?);
            let memory=MemoryStore::open(sql.clone()).await?.scoped(MemoryAccess::personal(policy.scope.clone()));
            memory.commit(&MemoryMutation { space:MemorySpace::personal(&policy.scope),id:remorse::MemoryId::new("style")?,expected:None,request:remorse::RequestId::new("style")?,at_ms:1,replacement:NoteState::Active { note:Note { title:"current-memory-records".into(),summary:"current-memory-records".into(),document:"Memory never authorizes an action.".into(),kind:MemoryKind::Preference,provenance:Provenance::Unknown } } }).await?;
            sql.close().await?;
            let model=ModelSelection::new(nanocode::BackendId::new(kind),if kind=="antigravity" {"gemini-4-neon"} else {"gpt-6.2-astra"});
            let script=Arc::new(Script {kind:kind.into(),round:AtomicU64::new(0),observed:nanocode_sync::Atom::new(Vec::new())});
            let config=operator::Config {model:model.clone(),credentials:credentials(kind),requests:NonZeroU64::new(2).unwrap(),output_tokens:NonZeroU32::new(1024).unwrap(),request_bytes:policy.request_bytes,timeout_ms:NonZeroU64::new(15_000).unwrap()};
            let scripts=script.clone();
            let launch=crate::service::conversation::Launch { model:config,member:policy.scope.principal().clone(),turns:NonZeroU64::new(2).unwrap(),client:Arc::new(move || client(kind,&model,scripts.clone())) };
            let dir=root.clone();
            let server=crate::run::AbortOnDrop(nanocode_executor::spawn(async move { crate::service::serve_chat_for_check(&dir,policy,None,None,Some(launch)).await }));
            let access=nanocode_platform::timeout(Duration::from_secs(15),async { loop {if let Ok(url)=nanocode_executor::fs::read_to_string(root.join("local-url.txt")).await {break url;}nanocode_executor::yield_now().await;} }).await?;
            let (url,token)=access.trim().split_once("/#token=").unwrap();
            let api=|op:Value| async move {
                let response=nanocode_http::Client::new().post(format!("{url}/api")).header("authorization",format!("Bearer {token}")).header("origin",url).json(&op).send().await?;
                let status=response.status(); let value:Value=response.json().await?;assert_eq!(status,StatusCode::OK,"{value}");Ok::<_,Box<dyn std::error::Error+Send+Sync>>(value)
            };
            let reviewed=api(json!({"op":"session_new","role":"executive"})).await?;
            let session=reviewed["session"].as_str().unwrap();
            api(json!({"op":"session_create","session":session,"role":"executive","digest":reviewed["digest"]})).await?;
            for turn in 0..2 {
                api(json!({"op":"conversation_send","session":session,"request":format!("r{turn}"),"prompt":"Inspect authorized context; do not send anything", "after":if turn==0 {None} else {Some("r0")}})).await?;
                nanocode_platform::timeout(Duration::from_secs(15),async {
                    loop {
                        let page=api(json!({"op":"conversation","session":session})).await?;
                        if page["conversation"]["turns"][turn]["state"]["status"]=="completed" && page["host"]["active"].is_null() {
                            assert_eq!(page["conversation"]["turns"][turn]["state"]["answer"],"Inspected authorized context. No external actions."); break;
                        }
                        assert_ne!(page["conversation"]["turns"][turn]["state"]["status"],"interrupted","{page}");
                        nanocode_executor::sleep(Duration::from_millis(10)).await;
                    }
                    Ok::<_,Box<dyn std::error::Error+Send+Sync>>(())
                }).await??;
            }
            assert_eq!(script.round.load(Ordering::SeqCst),4);
            assert!(api(json!({"op":"snapshot"})).await?["actions"].as_array().unwrap().is_empty());
            drop(server);
        }
        Ok(())
    }))
}

#[test]
fn catalog_refresh_reaches_native_backends_and_stale_sessions_cannot_dispatch() -> Result<()> {
    use remorse::{catalog::*, *};
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            for kind in ["codex", "antigravity", "pi"] {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../output/catalog-native")
                    .join(nanocode_platform::uuid_v7().to_string());
                std::fs::create_dir_all(&root)?;
                let policy = Policy::local()?;
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let model = ModelSelection::new(
                    nanocode::BackendId::new(kind),
                    if kind == "antigravity" {
                        "gemini-4-neon"
                    } else {
                        "gpt-6.2-astra"
                    },
                );
                let memory = MemoryStore::open(sql.clone())
                    .await?
                    .scoped(MemoryAccess::personal(policy.scope.clone()));
                memory
                    .commit(&MemoryMutation {
                        space: MemorySpace::personal(&policy.scope),
                        id: MemoryId::new("voice")?,
                        expected: None,
                        request: RequestId::new("voice")?,
                        at_ms: 1,
                        replacement: NoteState::Active {
                            note: Note {
                                title: "current-memory-0".into(),
                                summary: "Current preference".into(),
                                document: "PERSONAL_VOICE".into(),
                                kind: MemoryKind::Preference,
                                provenance: Provenance::Unknown,
                            },
                        },
                    })
                    .await?;
                let store = CatalogStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let mut catalog = Catalog {
                    execution: ExecutionProfile {
                        provider: kind.into(),
                        model: model.as_str().into(),
                    },
                    accounts: vec![Account {
                        id: AccountId::new("source")?,
                        service: "fixture".into(),
                        label: "Account One".into(),
                        self_identity: "CATALOG_SELF_ONE".into(),
                        configuration: Revision::new("one")?,
                        health: Health::Available,
                    }],
                    capabilities: vec![],
                    procedures: vec![procedures::Procedure {
                        id: ProcedureId::new("prepare")?,
                        revision: Revision::new("one")?,
                        title: "Prepare".into(),
                        description: "Prepare evidence".into(),
                        required: vec![],
                        instructions: "PROCEDURE_INSTALLED_ONE".into(),
                    }],
                    selected: vec![ProcedureId::new("prepare")?],
                    writing: Some(WritingProfile {
                        platform: "email".into(),
                        preferences: vec![MemoryId::new("voice")?],
                    }),
                };
                store.replace(None, catalog.clone()).await?;
                sql.close().await?;
                let script = Arc::new(Script {
                    kind: kind.into(),
                    round: AtomicU64::new(0),
                    observed: nanocode_sync::Atom::new(Vec::new()),
                });
                operator::turn(
                    &root,
                    policy.clone(),
                    policy.scope.principal().clone(),
                    None,
                    remorse::RoleId::new("executive")?,
                    "Inspect reviewed procedure".into(),
                    client(kind, &model, script.clone())?,
                    model.clone(),
                    NonZeroU32::new(1024).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                assert!(
                    script
                        .observed
                        .read(|r| r[0].contains("PROCEDURE_INSTALLED_ONE")
                            && r[0].contains("Pinned account identities")
                            && r[0].contains("CATALOG_SELF_ONE"))
                );
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let registry = SessionRegistry::open(sql.clone()).await?;
                let id = registry
                    .sessions(&policy.scope, policy.workspace_bytes)
                    .await?[0]
                    .clone();
                catalog.accounts[0].self_identity = "CATALOG_SELF_TWO".into();
                catalog.accounts[0].configuration = Revision::new("two")?;
                catalog.procedures[0].revision = Revision::new("two")?;
                catalog.procedures[0].instructions = "PROCEDURE_INSTALLED_TWO".into();
                CatalogStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?
                .replace(Some(1), catalog)
                .await?;
                sql.close().await?;
                let result = operator::turn(
                    &root,
                    policy.clone(),
                    policy.scope.principal().clone(),
                    Some(id),
                    remorse::RoleId::new("executive")?,
                    "Do not use stale procedure".into(),
                    client(kind, &model, script.clone())?,
                    model.clone(),
                    NonZeroU32::new(1024).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await;
                assert!(result.is_err());
                assert_eq!(script.round.load(Ordering::SeqCst), 2);
                operator::turn(
                    &root,
                    policy.clone(),
                    policy.scope.principal().clone(),
                    None,
                    remorse::RoleId::new("executive")?,
                    "Use reviewed replacement".into(),
                    client(kind, &model, script.clone())?,
                    model,
                    NonZeroU32::new(1024).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                assert_eq!(script.round.load(Ordering::SeqCst), 4);
                assert!(
                    script
                        .observed
                        .read(|r| r[2].contains("PROCEDURE_INSTALLED_TWO")
                            && r[2].contains("CATALOG_SELF_TWO")
                            && !r[2].contains("PROCEDURE_INSTALLED_ONE"))
                );
            }
            Ok(())
        })
}

struct SubscriptionToken;
impl nanocode::claude::ClaudeAuthProvider for SubscriptionToken {
    fn headers(
        &self,
    ) -> nanocode::claude::ClaudeAuthFuture<
        '_,
        std::result::Result<
            nanocode_http::types::header::HeaderMap,
            nanocode::claude::ClaudeAuthUnavailable,
        >,
    > {
        Box::pin(async {
            let mut headers = nanocode_http::types::header::HeaderMap::new();
            headers.insert(
                "authorization",
                HeaderValue::from_static("Bearer synthetic-oauth"),
            );
            Ok(headers)
        })
    }
}
struct Captured(nanocode_sync::Atom<Vec<String>>);
impl Layer for Captured {
    fn send<'a>(
        &'a self,
        request: Request,
        _: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        Box::pin(async move {
            let auth = request
                .headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            self.0
                .update(|v| v.push(format!("{} {}", request.url, auth)));
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            let frames = crate::model::answer("synthetic answer");
            Ok(Response::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(frames.into_bytes())
                })),
            ))
        })
    }
}
async fn subscription_turn(wire: Wire) -> std::result::Result<Vec<String>, String> {
    use nanocode_agent::input::Prompt;
    use remorse::{ContextSnapshot, Revision, SessionBinding, SessionId, TaskId};
    let policy = Policy::local().map_err(|e| e.to_string())?;
    let model = ModelSelection::new(nanocode::BackendId::new("claude"), "claude-haiku-5-5");
    let capture = Arc::new(Captured(nanocode_sync::Atom::new(Vec::new())));
    struct Shared(Arc<Captured>);
    impl Layer for Shared {
        fn send<'a>(
            &'a self,
            r: Request,
            n: Next<'a>,
        ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
            self.0.send(r, n)
        }
    }
    let client = Client::from(
        ClaudeClient::subscription(ClaudeClient::http_client(), Arc::new(SubscriptionToken))
            .with_request_gzip(false),
    )
    .with_http_layer(Budget {
        wire,
        requests: Arc::new(AtomicU64::new(0)),
        limit: NonZeroU64::new(2).unwrap(),
        bytes: NonZeroUsize::new(2_097_152).unwrap(),
        output_tokens: NonZeroU32::new(1024).unwrap(),
        model: model.as_str().into(),
    })
    .with_http_layer(Shared(capture.clone()));
    let session = SessionId::new(nanocode_platform::uuid_v7().to_string()).unwrap();
    let binding = SessionBinding::new(
        session.clone(),
        ContextSnapshot::new(
            policy.scope.clone(),
            TaskId::new(session.as_str()).unwrap(),
            AccountId::new("synthetic").unwrap(),
            Revision::new("subscription-v1").unwrap(),
            vec![],
            "Answer briefly.".into(),
        )
        .unwrap(),
    );
    let runtime = client
        .ephemeral(
            remorse::prompt::HarnessPolicy::new(&binding).unwrap(),
            model,
            NonZeroU32::new(1024).unwrap(),
        )
        .await
        .map_err(|e| e.to_string())?;
    let result = async {
        let (agent, _events) = runtime
            .spawn()
            .session_id(session.as_str())
            .build()
            .await
            .map_err(|e| e.to_string())?;
        let turn = agent
            .prompt(Prompt::new("hello"))
            .await
            .map_err(|e| e.to_string())?;
        turn.result()
            .await
            .map_err(|e| e.to_string())
            .map(|r| r.into_final_message())
    }
    .await;
    let _ = runtime.shutdown().await;
    let answer = result?;
    assert_eq!(answer, "synthetic answer");
    Ok(capture.0.get().as_ref().clone())
}
#[test]
fn claude_subscription_requests_pass_only_their_own_budget_gate() {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let ok = subscription_turn(
                Credentials::ClaudeSubscription
                    .wire(&ModelSelection::new(
                        nanocode::BackendId::new("claude"),
                        "claude-haiku-5-5",
                    ))
                    .unwrap(),
            )
            .await;
            let api = subscription_turn(Wire::Claude).await;
            assert_eq!(
                ok.unwrap(),
                ["https://api.anthropic.com/v1/messages?beta=true Bearer synthetic-oauth"]
            );
            assert!(api.unwrap_err().contains("endpoint or method differs"));
        });
}
