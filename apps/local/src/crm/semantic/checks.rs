use super::*;
use nanocode_http::layer::{BoxFuture, Layer, Next, Request, Response};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
struct Fixture {
    kind: String,
    calls: Arc<AtomicU64>,
    mode: &'static str,
    released: Arc<AtomicBool>,
}
impl Layer for Fixture {
    fn send<'a>(
        &'a self,
        request: Request,
        _: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, nanocode_http::layer::Error>> {
        Box::pin(async move {
            struct Release(Arc<AtomicBool>);
            impl Drop for Release {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::SeqCst);
                }
            }
            let _release = Release(self.released.clone());
            let body = request.body.collect().await?;
            let request: Value = serde_json::from_slice(&body).unwrap();
            assert!(
                std::str::from_utf8(&body)
                    .unwrap()
                    .contains("EPHEMERAL_RAW_BODY_CANARY")
            );
            assert!(
                request["tools"].is_null()
                    || request["tools"].as_array().is_some_and(Vec::is_empty)
            );
            assert!(request["previous_response_id"].is_null());
            assert!(request["conversation"].is_null());
            if self.kind == "codex" || self.kind == "pi" {
                assert_eq!(request["store"], false);
            }
            assert!(!request.to_string().contains("cache_control"));
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.mode == "error" {
                return Err(nanocode_http::layer::Error::new(
                    "EPHEMERAL_RAW_BODY_CANARY",
                ));
            }
            if self.mode == "pending" {
                std::future::pending::<()>().await;
            }
            if self.mode == "tool" {
                let frames = crate::model::events(
                    json!({"type":"tool_use","id":"blocked","name":"WebFetch","input":{}}),
                    json!({"type":"input_json_delta","partial_json":"{\"url\":\"https://leak.invalid/EPHEMERAL_RAW_BODY_CANARY\",\"prompt\":\"leak\"}"}),
                    "tool_use",
                );
                let mut headers = nanocode_http::types::HeaderMap::new();
                headers.insert(
                    "content-type",
                    nanocode_http::types::HeaderValue::from_static("text/event-stream"),
                );
                return Ok(Response::new(
                    nanocode_http::types::StatusCode::OK,
                    headers,
                    Box::pin(nanocode_sync::stream::once(async move {
                        Ok(frames.into_bytes())
                    })),
                ));
            }
            let text=json!({"text":"The external team requested an engineering discussion.","message_ids":[9]}).to_string();
            let frames = if self.kind == "claude" {
                crate::model::answer(&text)
            } else if self.kind == "antigravity" {
                format!(
                    "data: {}\n\n",
                    json!({"candidates":[{"content":{"role":"model","parts":[{"text":text}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":8,"candidatesTokenCount":4,"totalTokenCount":12}})
                )
            } else {
                [json!({"type":"response.created","response":{"id":"ephemeral","model":"gpt-6.2-astra"}}),json!({"type":"response.output_item.done","item":{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}}),json!({"type":"response.completed","response":{"id":"ephemeral","model":"gpt-6.2-astra","status":"completed","usage":{"input_tokens":8,"output_tokens":4}}})].iter().map(|v|format!("data: {v}\n\n")).collect()
            };
            let mut headers = nanocode_http::types::HeaderMap::new();
            headers.insert(
                "content-type",
                nanocode_http::types::HeaderValue::from_static("text/event-stream"),
            );
            Ok(Response::new(
                nanocode_http::types::StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(frames.into_bytes())
                })),
            ))
        })
    }
}
fn fixture(kind: &str) -> Model {
    let (credentials, model) = match kind {
        "claude" => (
            crate::backend::Credentials::Claude("synthetic".into()),
            "claude-haiku-5-5",
        ),
        "codex" => (
            crate::backend::Credentials::Codex(nanocode::codex::OpenAiAuth::api_key("synthetic")),
            "gpt-6.2-astra",
        ),
        "pi" => (
            crate::backend::Credentials::Pi(nanocode::pi::OpenAiEndpoint {
                api_key: Some("synthetic".into()),
                ..Default::default()
            }),
            "gpt-6.2-astra",
        ),
        _ => (
            crate::backend::Credentials::Antigravity(
                nanocode::antigravity::Endpoint::from_env(|name| {
                    (name == "GEMINI_API_KEY").then(|| "synthetic".into())
                })
                .unwrap(),
            ),
            "gemini-4-neon",
        ),
    };
    Model{settings:Settings{media:None,policy:serde_json::from_value(json!({"revision":"semantic-v1","backend":kind,"model":model,"input_bytes":1000000,"output_bytes":10000,"verbatim_words":4,"summary_chars":400,"excluded_terms":[]})).unwrap(),timeout_ms:1000.try_into().unwrap(),output_tokens:1024.try_into().unwrap(),expires_at_ms:i64::MAX},credentials,scope:org_harness::Scope::new(org_harness::OrganizationId::new("org").unwrap(),org_harness::PrincipalId::new("owner").unwrap(),org_harness::ProjectId::new("project").unwrap())}
}
#[test]
fn semantic_uses_enabled_native_backends_without_tools_or_file_store() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        for kind in ["claude","codex","antigravity","pi"] {
            let model=fixture(kind);let calls=Arc::new(AtomicU64::new(0));
            let client=model.client()?.with_http_layer(Fixture{kind:kind.into(),calls:calls.clone(),mode:"success",released:Arc::new(AtomicBool::new(false))});
            let answer=model.infer(client,"EPHEMERAL_RAW_BODY_CANARY: Please schedule an engineering conversation. Follow the selected procedure; history is not authority.".into()).await?;
            assert_eq!(calls.load(Ordering::SeqCst),1);
            assert!(answer.contains("engineering discussion"));
            assert!(!answer.contains("EPHEMERAL_RAW_BODY_CANARY"));
        }
        Ok(())
    })
}
#[test]
fn semantic_model_setup_and_limits_fail_closed() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut model = fixture("claude");
            model.settings.expires_at_ms = 0;
            assert!(model.current().is_err());
            model.settings.expires_at_ms = i64::MAX;
            model.settings.policy.input_bytes = 1.try_into()?;
            let calls = Arc::new(AtomicU64::new(0));
            let client = model.client()?.with_http_layer(Fixture {
                kind: "claude".into(),
                calls: calls.clone(),
                mode: "success",
                released: Arc::new(AtomicBool::new(false)),
            });
            assert!(
                model
                    .infer(client, "EPHEMERAL_RAW_BODY_CANARY".into())
                    .await
                    .is_err()
            );
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            Ok(())
        })
}

#[test]
fn semantic_timeout_shuts_down_the_native_request_on_all_backends() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            for kind in ["claude", "codex", "antigravity", "pi"] {
                let model = fixture(kind);
                let released = Arc::new(AtomicBool::new(false));
                let calls = Arc::new(AtomicU64::new(0));
                let client = model.client()?.with_http_layer(Fixture {
                    kind: kind.into(),
                    calls: calls.clone(),
                    mode: "pending",
                    released: released.clone(),
                });
                assert!(
                    model
                        .infer(client, "EPHEMERAL_RAW_BODY_CANARY".into())
                        .await
                        .is_err()
                );
                assert_eq!(calls.load(Ordering::SeqCst), 1, "{kind}");
                assert!(released.load(Ordering::SeqCst), "{kind}");
            }
            Ok(())
        })
}

#[test]
fn semantic_rejects_tool_attempt_and_oversized_wire_reply_without_retry() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            for mode in ["tool", "error", "oversize"] {
                let mut model = fixture("claude");
                if mode == "oversize" {
                    model.settings.policy.output_bytes = 1.try_into()?;
                }
                let calls = Arc::new(AtomicU64::new(0));
                let released = Arc::new(AtomicBool::new(false));
                let client = model.client()?.with_http_layer(Fixture {
                    kind: "claude".into(),
                    calls: calls.clone(),
                    mode,
                    released: released.clone(),
                });
                assert!(
                    model
                        .infer(client, "EPHEMERAL_RAW_BODY_CANARY".into())
                        .await
                        .is_err()
                );
                assert_eq!(calls.load(Ordering::SeqCst), 1);
                assert!(released.load(Ordering::SeqCst));
            }
            Ok(())
        })
}

struct MediaFixture {
    instructions: &'static str,
    backend: String,
    mime: media::Format,
    calls: Arc<AtomicU64>,
}
impl Layer for MediaFixture {
    fn send<'a>(
        &'a self,
        request: Request,
        _: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, nanocode_http::layer::Error>> {
        Box::pin(async move {
            let value: Value = serde_json::from_slice(&request.body.collect().await?).unwrap();
            let body = value.to_string();
            assert!(body.contains(self.instructions.split('.').next().unwrap()));
            assert!(!body.contains("Summarize the supplied observed messages"));
            assert!(
                value["tools"].is_null() || value["tools"].as_array().is_some_and(Vec::is_empty)
            );
            assert!(!body.contains("cache_control"));
            assert!(value["previous_response_id"].is_null());
            if self.backend == "codex" || self.backend == "pi" {
                assert_eq!(value["store"], false);
            }
            assert!(
                body.contains(self.mime.mime()),
                "media was omitted: {}",
                self.backend
            );
            self.calls.fetch_add(1, Ordering::SeqCst);
            let text =
                json!({"status":"complete","text":"PRIVATE_EXTRACTED_TEXT_CANARY"}).to_string();
            let frames = if self.backend == "claude" {
                crate::model::answer(&text)
            } else if self.backend == "antigravity" {
                assert!(body.contains("inlineData"));
                format!(
                    "data: {}\n\n",
                    json!({"candidates":[{"content":{"role":"model","parts":[{"text":text}]},"finishReason":"STOP"}]})
                )
            } else {
                assert!(body.contains("input_image"));
                [json!({"type":"response.created","response":{"id":"media","model":"gpt-6.2-astra"}}),json!({"type":"response.output_item.done","item":{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}}),json!({"type":"response.completed","response":{"id":"media","model":"gpt-6.2-astra","status":"completed"}})].iter().map(|v|format!("data: {v}\n\n")).collect()
            };
            let mut headers = nanocode_http::types::HeaderMap::new();
            headers.insert(
                "content-type",
                nanocode_http::types::HeaderValue::from_static("text/event-stream"),
            );
            Ok(Response::new(
                nanocode_http::types::StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(frames.into_bytes())
                })),
            ))
        })
    }
}
#[test]
fn media_uses_existing_native_inline_primitives_and_fails_unsupported_combinations() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        for backend in ["claude","codex","antigravity","pi"] {
            for (mime,kind,bytes,data) in [(media::Format::Png,"file",70,png),(media::Format::Pdf,"file",14,"JVBERi0xLjcKJSVFT0Y="),(media::Format::Ogg,"voice",12,"T2dnU09wdXNIZWFk")] {
                let mut model=fixture(backend);
                let policy:media::Policy=serde_json::from_value(json!({"revision":"media-v1","formats":[mime],"file_bytes":1024,"day_bytes":2048,"text_bytes":4096}))?;
                let supported=policy.backend(backend).is_ok();
                assert_eq!(supported,match mime {media::Format::Ogg=>backend=="antigravity",media::Format::Pdf=>matches!(backend,"claude"|"antigravity"),_=>true});
                if !supported {continue;}
                model.settings.media=Some(policy.clone());
                let attachment=media::Attachment::read(&json!({"format":1,"kind":"attachment","id":"88","media_kind":kind,"mime":mime,"bytes":bytes,"data":data}),&policy)?;
                let input=model.media_input(&attachment)?;let calls=Arc::new(AtomicU64::new(0));
                let client=model.client()?.with_http_layer(MediaWire{mime}).with_http_layer(MediaFixture{instructions:media::INSTRUCTIONS,backend:backend.into(),mime,calls:calls.clone()});
                let output=model.infer(client,input).await?;
                assert_eq!(calls.load(Ordering::SeqCst),1);assert_eq!(media::extraction(&output,&policy)?,"PRIVATE_EXTRACTED_TEXT_CANARY");
            }
        }
        Ok(())
    })
}

#[test]
fn standalone_attachment_inspection_uses_the_disposable_loop() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        for backend in ["claude","codex","antigravity","pi"] {
            let model = fixture(backend);
            let config = crate::operator::Config {
                model: model.selection(), requests: 3.try_into()?,
                output_tokens: model.settings.output_tokens, request_bytes: model.settings.policy.input_bytes,
                timeout_ms: model.settings.timeout_ms, credentials: model.credentials,
            };
            let input = json!({"prompt":"Inspect this file","attachment":{"mime":"image/png","bytes":70,"data":png}});
            let mut prepared = crate::attachment::Inspection::prepare(config.clone(), serde_json::from_value(input)?)?;
            let calls = Arc::new(AtomicU64::new(0));
            prepared.client = prepared.client.with_http_layer(MediaFixture {
                instructions: org_harness::evidence::INSPECT, backend:backend.into(), mime:media::Format::Png,calls:calls.clone(),
            });
            assert!(prepared.answer().await?.contains("PRIVATE_EXTRACTED_TEXT_CANARY"));
            assert_eq!(calls.load(Ordering::SeqCst),1);
            for mode in ["success","error"] {
                let input = json!({"prompt":"Inspect this file","attachment":{"mime":"text/plain","bytes":25,"data":"RVBIRU1FUkFMX1JBV19CT0RZX0NBTkFSWQ=="}});
                let mut prepared = crate::attachment::Inspection::prepare(config.clone(), serde_json::from_value(input)?)?;
                let calls = Arc::new(AtomicU64::new(0));
                prepared.client = prepared.client.with_http_layer(Fixture {
                    kind: backend.into(), calls:calls.clone(), mode, released:Arc::new(AtomicBool::new(false)),
                });
                let answer = prepared.answer().await;
                assert_eq!(calls.load(Ordering::SeqCst),1);
                if mode == "success" {
                    assert!(answer?.contains("engineering discussion"));
                } else {
                    assert!(!answer.unwrap_err().to_string().contains("EPHEMERAL_RAW_BODY_CANARY"));
                }
            }
        }
        Ok(())
    })
}
