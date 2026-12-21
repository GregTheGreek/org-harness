pub(crate) use org_harness::prompt::WorkspaceContextSource as ContextSource;

#[cfg(test)]
mod checks {
    use super::*;
    use crate::{Result, model};
    use nanocode::claude::transport::{
        HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
    };
    use nanocode::{ClaudeClient, ClaudeModel, PromptRequest, Thinking, gates};
    use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
    use nanocode_store_sqlite::{Sqlite, Synchronous};
    use nanocode_tool_host::embedded::HostFuture;
    use org_harness::{
        AccountId, ContextSnapshot, MemoryId, RequestId, Revision, SessionId, TaskId,
        desk::{Command, DeskStore},
        memory::{
            MemoryKind, MemoryLimits, MemoryMutation, MemorySpace, MemoryStore, Note, NoteState,
            Provenance,
        },
    };
    use org_harness::{
        Error, SessionBinding, TurnContextSource, organization::OrganizationStore,
        prompt::TurnContext,
    };
    use serde_json::{Value, json};
    use std::{
        num::NonZeroU32,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
        time::Duration,
    };

    struct Counted {
        source: ContextSource,
        loads: AtomicU64,
    }
    impl TurnContextSource for Counted {
        fn load<'a>(
            &'a self,
            binding: &'a SessionBinding,
        ) -> HostFuture<'a, std::result::Result<TurnContext, Error>> {
            Box::pin(async move {
                self.loads.fetch_add(1, Ordering::SeqCst);
                self.source.load(binding).await
            })
        }
    }

    struct Model(Arc<AtomicU64>);
    impl HttpTransport for Model {
        fn post(
            &self,
            request: HttpRequest,
        ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
            let count = self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                let body: Value = serde_json::from_str(&request.body)?;
                let contexts: Vec<Value> = body["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["content"].as_array())
                    .flatten()
                    .filter_map(|block| block["text"].as_str())
                    .flat_map(str::lines)
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .filter(|value| value.get("pinned_revision").is_some())
                    .collect();
                let current = contexts
                    .last()
                    .ok_or_else(|| model::invalid("missing current host context"))?;
                let (summary, revision, learning, expected_contexts, answer) = match count {
                    0 => ("first hint", 1, true, 1, "first native answer"),
                    1 | 2 => ("corrected hint", 2, false, 2, "second native answer"),
                    3 => (
                        "post-compaction hint",
                        3,
                        false,
                        1,
                        "post-compaction answer",
                    ),
                    _ => return Err(model::invalid("unexpected dispatch or duplicate replay")),
                };
                let expected_pin = match count {
                    0 => json!({"status":"current","revision":1}),
                    1 | 2 => json!({"status":"changed","revision":2}),
                    _ => json!({"status":"forgotten","revision":3}),
                };
                if current["pinned_memory"][0]["state"] != expected_pin
                    || current["pinned_memory"][0]["pinned_revision"] != 1
                    || request.body.contains("CORRECTED_PIN_REQUIRES_READ")
                    || contexts.len() != expected_contexts
                    || current["memory"][0]["entries"][0]["summary"] != summary
                    || current["memory"][0]["entries"][0]["revision"] != revision
                    || current["workspace"]["learning_enabled"] != learning
                    || request.body.contains("NOTE_BODY_REQUIRES_A_TOOL_READ")
                    || (count == 1 && !request.body.contains("first native answer"))
                    || (count == 2 && body["compaction"]["type"] != "summarize")
                    || (count == 3 && !request.body.contains("native synthetic compaction summary"))
                    || !request.body.contains("Use authorized context and tools")
                {
                    return Err(model::invalid(
                        "native reuse lost history, refreshed incorrectly, or exposed note bodies",
                    ));
                }
                let response = if count == 2 {
                    let events = [
                        json!({"type":"message_start","message":{"id":"compact_mock","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":0}}}),
                        json!({"type":"content_block_start","index":0,"content_block":{"type":"compaction","content":"native synthetic compaction summary","signature":"synthetic-not-a-provider-signature"}}),
                        json!({"type":"content_block_stop","index":0}),
                        json!({"type":"message_delta","delta":{"stop_reason":"compaction","stop_sequence":null},"usage":{"output_tokens":1}}),
                        json!({"type":"message_stop"}),
                    ];
                    events
                        .iter()
                        .map(|event| {
                            format!(
                                "event: {}\ndata: {event}\n\n",
                                event["type"].as_str().unwrap()
                            )
                        })
                        .collect()
                } else {
                    model::answer(answer)
                };
                let mut headers = HeaderMap::new();
                headers.insert(
                    "content-type",
                    HeaderValue::from_static("text/event-stream"),
                );
                Ok(HttpResponse::new(
                    StatusCode::OK,
                    headers,
                    Box::pin(nanocode_sync::stream::once(async move {
                        Ok(response.into_bytes())
                    })),
                ))
            })
        }
    }

    #[test]
    fn native_session_refreshes_after_compaction_and_deduplicates_without_reloading() -> Result<()>
    {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../output/context-native-reuse")
                    .join(nanocode_platform::uuid_v4().to_string());
                nanocode_executor::fs::create_dir_all(&root).await?;
                let policy = crate::desk::Policy::local()?;
                let scope = policy.scope.clone();
                let sql = Arc::new(Sqlite::open(&root.join("state.sqlite"), Synchronous::Full)?);
                let directory =
                    OrganizationStore::open(sql.clone(), scope.clone(), policy.workspace_bytes)
                        .await?;
                let memory = MemoryStore::open(sql.clone())
                    .await?
                    .scoped(directory.load().await?.authorize_scope(&scope)?);
                let mutation = MemoryMutation {
                    space: MemorySpace::organization(&scope),
                    id: MemoryId::new("rule")?,
                    expected: None,
                    request: RequestId::new("initial")?,
                    at_ms: 1,
                    replacement: NoteState::Active {
                        note: Note {
                            title: "rule".into(),
                            summary: "first hint".into(),
                            kind: MemoryKind::Reference,
                            document: "NOTE_BODY_REQUIRES_A_TOOL_READ".into(),
                            provenance: Provenance::Unknown,
                        },
                    },
                };
                let receipt = memory.commit(&mutation).await?;
                let desk = DeskStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let pin_mutation = MemoryMutation {
                    space: MemorySpace::personal(&scope),
                    id: MemoryId::new("preference")?,
                    request: RequestId::new("pin-initial")?,
                    replacement: NoteState::Active {
                        note: Note {
                            title: "preference".into(),
                            summary: "Writing preference".into(),
                            kind: MemoryKind::Preference,
                            document: "Initially selected preference".into(),
                            provenance: Provenance::Unknown,
                        },
                    },
                    ..mutation.clone()
                };
                let pin_receipt = memory.commit(&pin_mutation).await?;
                let binding = SessionBinding::new(
                    SessionId::new("session")?,
                    org_harness::assemble_context(
                        ContextSnapshot::new(
                            scope,
                            TaskId::new("task")?,
                            AccountId::new("local-imports")?,
                            Revision::new("context-v1")?,
                            vec![],
                            "Use authorized context and tools".into(),
                        )?,
                        &memory,
                        &[org_harness::MemorySelection {
                            space: pin_mutation.space.clone(),
                            id: pin_mutation.id.clone(),
                            revision: pin_receipt.revision,
                        }],
                        vec![],
                        &[],
                        policy.request_bytes,
                    )
                    .await?,
                );
                let source = Arc::new(Counted {
                    source: ContextSource::new(
                        directory,
                        desk.clone(),
                        memory.clone(),
                        MemoryLimits {
                            page_items: policy.memory_page_items,
                            result_bytes: policy.request_bytes,
                        },
                    ),
                    loads: AtomicU64::new(0),
                });
                let calls = Arc::new(AtomicU64::new(0));
                let client = ClaudeClient::messages_api(
                    "http://scripted.invalid/v1",
                    "synthetic",
                    Duration::from_secs(15),
                    Duration::from_secs(15),
                )?
                .with_transport(Model(calls.clone()));
                let (sessions, logs) = gates::gate_sessions(
                    gates::home_gates(&root.join("runtime")).await?,
                    Arc::new(gates::ClaudeExtract::new(Vec::new())),
                );
                let runtime = org_harness::compose_claude_with_prompt(
                    org_harness::ClaudePrompt::new(&binding)?
                        .turn_context(source.clone(), policy.request_bytes),
                    client,
                    org_harness::ClaudeOptions {
                        model: ClaudeModel::Haiku55,
                        thinking: Thinking::Low,
                        max_output_tokens: NonZeroU32::new(128),
                    },
                    Arc::clone(logs.facts()),
                    None,
                    vec![],
                )
                .await?;
                let result: Result<()> = async {
                    let (agent, _events) = runtime.spawn().session_id("session").build().await?;
                    let first = agent
                        .prompt(PromptRequest::new("first request").request_id("first"))
                        .await?
                        .result()
                        .await?;
                    assert_eq!(first.final_message(), "first native answer");
                    let mut updated = memory
                        .read(&mutation.space, &mutation.id)
                        .await?
                        .note()?
                        .clone();
                    updated.summary = "corrected hint".into();
                    let updated_receipt = memory
                        .commit(&MemoryMutation {
                            expected: Some(receipt.revision),
                            request: RequestId::new("update")?,
                            at_ms: 2,
                            replacement: NoteState::Active { note: updated },
                            ..mutation.clone()
                        })
                        .await?;
                    let mut note = memory
                        .read(&pin_mutation.space, &pin_mutation.id)
                        .await?
                        .note()?
                        .clone();
                    note.document = "CORRECTED_PIN_REQUIRES_READ".into();
                    let corrected_pin = memory
                        .commit(&MemoryMutation {
                            expected: Some(pin_receipt.revision),
                            request: RequestId::new("pin-update")?,
                            at_ms: 2,
                            replacement: NoteState::Active { note },
                            ..pin_mutation.clone()
                        })
                        .await?;
                    let mut state = desk.load().await?;
                    state.apply(
                        Command::Settings {
                            learning_enabled: false,
                            attention_enabled: true,
                        },
                        2,
                    )?;
                    desk.save(&state).await?;
                    let second = agent
                        .prompt(PromptRequest::new("second request").request_id("second"))
                        .await?
                        .result()
                        .await?;
                    assert_eq!(second.final_message(), "second native answer");
                    let repeated = agent
                        .prompt(PromptRequest::new("second request").request_id("second"))
                        .await?
                        .result()
                        .await?;
                    assert_eq!(repeated.final_message(), second.final_message());
                    let mut updated = memory
                        .read(&mutation.space, &mutation.id)
                        .await?
                        .note()?
                        .clone();
                    updated.summary = "post-compaction hint".into();
                    memory
                        .commit(&MemoryMutation {
                            expected: Some(updated_receipt.revision),
                            request: RequestId::new("post-compact")?,
                            at_ms: 3,
                            replacement: NoteState::Active { note: updated },
                            ..mutation
                        })
                        .await?;
                    memory
                        .commit(&MemoryMutation {
                            expected: Some(corrected_pin.revision),
                            request: RequestId::new("pin-forget")?,
                            at_ms: 3,
                            replacement: NoteState::Forgotten,
                            ..pin_mutation
                        })
                        .await?;
                    agent.compact().await?;
                    assert_eq!(source.loads.load(Ordering::SeqCst), 2);
                    let third = agent
                        .prompt(PromptRequest::new("after compaction").request_id("third"))
                        .await?
                        .result()
                        .await?;
                    assert_eq!(third.final_message(), "post-compaction answer");
                    let repeated = agent
                        .prompt(PromptRequest::new("after compaction").request_id("third"))
                        .await?
                        .result()
                        .await?;
                    assert_eq!(repeated.final_message(), third.final_message());
                    let (foreign, _events) = runtime.spawn().session_id("foreign").build().await?;
                    assert!(
                        foreign
                            .prompt(PromptRequest::new("foreign request").request_id("foreign"))
                            .await?
                            .result()
                            .await
                            .is_err()
                    );
                    assert_eq!(calls.load(Ordering::SeqCst), 4);
                    assert_eq!(source.loads.load(Ordering::SeqCst), 3);
                    agent.flush().await?;
                    Ok(())
                }
                .await;
                let shutdown = runtime.shutdown().await;
                drop((runtime, sessions, logs, source, desk, memory));
                sql.close().await?;
                result?;
                shutdown?;
                Ok(())
            })
    }
}
