use super::*;
use crate::model;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::{
    Client,
    types::{HeaderMap, HeaderValue, StatusCode},
};
use std::{num::NonZeroU32, sync::atomic::AtomicU64};

struct Script {
    calls: Arc<AtomicU64>,
    release: Arc<AtomicBool>,
}
impl HttpTransport for Script {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            let wire = request.body;
            assert!(wire.contains("Executive operation"));
            if wire.contains("RECOVERY_FIXTURE") {
                if n == 0 {
                    return Ok(HttpResponse::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        HeaderMap::new(),
                        Box::pin(nanocode_sync::stream::once(async {
                            Ok(b"oversized".to_vec())
                        })),
                    ));
                }
                assert!(wire.contains("New private session after an oversized request"));
                assert!(wire.contains("FRESH_INSTRUCTION"));
            } else {
                assert!(wire.contains("PINNED_PRIVATE_STYLE"));
            }
            assert!(!wire.contains("FOREIGN_TRANSCRIPT"));
            if wire.contains("LAST_REQUEST") {
                assert!(wire.contains("Model requests available this turn including this one: 1."));
            }
            if n == 2 {
                assert!(wire.contains("First desk answer"));
                assert!(wire.contains("Remember this draft"));
            }
            let text = if n == 0 && wire.contains("PRIVATE_MEMORY_REQUEST") {
                model::events(
                    json!({"type":"tool_use","id":"learn","name":"exec","input":{}}),
                    json!({"type":"input_json_delta","partial_json":json!({"code":"text(await tools.org_learning_propose({excerpt:'Use short replies.',title:'Length',summary:'Short replies',document:'Keep replies brief.',uncertainty:'Stated once.'}));"}).to_string()}),
                    "tool_use",
                )
            } else if n == 0 || n == 3 {
                model::events(
                    json!({"type":"tool_use","id":format!("chat_{n}"),"name":"exec","input":{}}),
                    json!({"type":"input_json_delta","partial_json":json!({"code":format!("text(await tools.actions_prepare({{id:'chat-draft-{n}',destination:{{kind:'new_message',recipient:'review@example.test'}},body:'Review before sending'}}));")}).to_string()}),
                    "tool_use",
                )
            } else if n == 4 && wire.contains("Check the diagram") {
                model::events(
                    json!({"type":"tool_use","id":"read_plan","name":"exec","input":{}}),
                    json!({"type":"input_json_delta","partial_json":json!({"code":"text(await tools.artifacts_read({id:'plan'}));"}).to_string()}),
                    "tool_use",
                )
            } else {
                model::answer(if n == 1 {
                    "First desk answer"
                } else if n == 2 {
                    "[waiting:human]\nDraft prepared. Which date should I use?"
                } else {
                    "Continued desk answer"
                })
            };
            while n >= 3 && !self.release.load(Ordering::SeqCst) {
                nanocode_executor::yield_now().await;
            }
            let split = text.find("event: message_delta").unwrap_or(text.len());
            let first = text.as_bytes()[..split].to_vec();
            let last = text.as_bytes()[split..].to_vec();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            use nanocode_sync::stream::StreamExt;
            let release = self.release.clone();
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move { Ok(first) }).chain(
                    nanocode_sync::stream::once(async move {
                        while n == 1 && !release.load(Ordering::SeqCst) {
                            nanocode_executor::yield_now().await;
                        }
                        nanocode_executor::sleep(Duration::from_millis(100)).await;
                        Ok(last)
                    }),
                )),
            ))
        })
    }
}
fn launch(policy: &Policy, calls: Arc<AtomicU64>, release: Arc<AtomicBool>) -> Launch {
    Launch {
        model: operator::Config {
            model: nanocode::ClaudeModel::Haiku55.into(),
            requests: NonZeroU64::new(4).unwrap(),
            output_tokens: NonZeroU32::new(1024).unwrap(),
            request_bytes: policy.request_bytes,
            timeout_ms: NonZeroU64::new(15_000).unwrap(),
            credentials: crate::backend::Credentials::Claude("synthetic-not-a-key".into()),
        },
        member: policy.scope.principal().clone(),
        turns: NonZeroU64::new(4).unwrap(),
        client: Arc::new(move || {
            Ok(nanocode::ClaudeClient::messages_api(
                "https://api.anthropic.com/v1",
                "synthetic-not-a-key",
                Duration::from_secs(15),
                Duration::from_secs(15),
            )?
            .with_transport(Script {
                calls: calls.clone(),
                release: release.clone(),
            })
            .into())
        }),
    }
}
fn root() -> Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/chat-check")
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(root)
}
async fn api(url: &str, token: &str, op: Value, expected: StatusCode) -> Result<Value> {
    let response = Client::new()
        .post(format!("{url}/api"))
        .header("authorization", format!("Bearer {token}"))
        .header("origin", url)
        .json(&op)
        .send()
        .await?;
    let status = response.status();
    let value: Value = response.json().await?;
    assert_eq!(status, expected, "{value}");
    Ok(value)
}
async fn wait(url: &str, token: &str, session: &str, count: usize, status: &str) -> Result<Value> {
    nanocode_platform::timeout(Duration::from_secs(20), async {
        loop {
            let value = api(
                url,
                token,
                json!({"op":"conversation","session":session}),
                StatusCode::OK,
            )
            .await?;
            if value["conversation"]["turns"].as_array().unwrap().len() == count
                && value["conversation"]["turns"][count - 1]["state"]["status"] == status
                && value["host"]["active"].is_null()
            {
                return Ok(value);
            }
            nanocode_executor::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?
}
#[test]
fn oversized_recovery_requires_review_and_a_fresh_turn() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        let root=root()?; let policy=Policy::local()?;
        let calls=Arc::new(AtomicU64::new(0)); let release=Arc::new(AtomicBool::new(true));
        let config=launch(&policy,calls.clone(),release); let dir=root.clone();
        let _server=crate::run::AbortOnDrop(nanocode_executor::spawn(async move { super::super::server::run_with_chat(&dir,policy,None,None,Some(config)).await }));
        let access=nanocode_platform::timeout(Duration::from_secs(15),async { loop { if let Ok(url)=nanocode_executor::fs::read_to_string(root.join("desk-url.txt")).await { break url; } nanocode_executor::yield_now().await; } }).await?;
        let (url,token)=access.trim().split_once("/#token=").unwrap();
        let session=nanocode_platform::uuid_v4().to_string();
        let review=api(url,token,json!({"op":"session_review","session":session,"role":"executive"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"session_create","session":session,"role":"executive","digest":review["digest"]}),StatusCode::OK).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"first","prompt":"RECOVERY_FIXTURE"}),StatusCode::OK).await?;
        let failed = wait(url,token,&session,1,"interrupted").await?;
        assert_eq!(failed["conversation"]["turns"][0]["state"]["reason"],"request_too_large");
        let destination="0190a3f4-0000-7000-8000-000000000045";
        let mut op=json!({"op":"conversation_recovery","session":session,"command":{"destination":destination,"request":"first","revision":failed["conversation"]["revision"],"attachments":[],"artifacts":[]}});
        let preview=api(url,token,op.clone(),StatusCode::OK).await?;
        op["command"]["digest"]=preview["digest"].clone();
        assert_eq!(api(url,token,op,StatusCode::OK).await?["created"],true);
        assert_eq!(calls.load(Ordering::SeqCst),1);
        api(url,token,json!({"op":"conversation_send","session":destination,"request":"followup","prompt":"FRESH_INSTRUCTION"}),StatusCode::OK).await?;
        wait(url,token,destination,1,"completed").await?;
        assert_eq!(calls.load(Ordering::SeqCst),2);
        Ok(())
    }))
}

#[test]
fn final_request_cannot_dispatch_a_tool() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        let root=root()?; let policy=Policy::local()?;
        let calls=Arc::new(AtomicU64::new(0)); let release=Arc::new(AtomicBool::new(true));
        let mut config=launch(&policy,calls.clone(),release.clone()); config.model.requests=NonZeroU64::MIN; let dir=root.clone();
        let _server=crate::run::AbortOnDrop(nanocode_executor::spawn(async move { super::super::server::run_with_chat(&dir,policy,None,None,Some(config)).await }));
        let access=nanocode_platform::timeout(Duration::from_secs(15),async { loop { if let Ok(url)=nanocode_executor::fs::read_to_string(root.join("desk-url.txt")).await { break url; } nanocode_executor::yield_now().await; } }).await?;
        let (url,token)=access.trim().split_once("/#token=").unwrap();
        api(url,token,json!({"op":"memory_write","id":"style","request":"style","at_ms":1,"title":"Style","summary":"Personal style","document":"PINNED_PRIVATE_STYLE","kind":"preference"}),StatusCode::OK).await?;
        let session=nanocode_platform::uuid_v4().to_string();
        let review=api(url,token,json!({"op":"session_review","session":session,"role":"executive"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"session_create","session":session,"role":"executive","digest":review["digest"]}),StatusCode::OK).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"last","prompt":"LAST_REQUEST"}),StatusCode::OK).await?;
        let stopped=wait(url,token,&session,1,"interrupted").await?;
        assert_eq!(stopped["conversation"]["turns"][0]["state"]["reason"],"budget_exhausted");
        let snapshot=api(url,token,json!({"op":"snapshot"}),StatusCode::OK).await?;
        assert!(snapshot["actions"].as_array().unwrap().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst),1);
        Ok(())
    }))
}

#[test]
fn foreground_learning_uses_only_the_admitted_message() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        let root=root()?; let policy=Policy::local()?;
        let calls=Arc::new(AtomicU64::new(0)); let release=Arc::new(AtomicBool::new(true));
        let config=launch(&policy,calls.clone(),release.clone()); let dir=root.clone();
        let server=crate::run::AbortOnDrop(nanocode_executor::spawn(async move { super::super::server::run_with_chat(&dir,policy,None,None,Some(config)).await }));
        let access=nanocode_platform::timeout(Duration::from_secs(15),async { loop { if let Ok(url)=nanocode_executor::fs::read_to_string(root.join("desk-url.txt")).await { break url; } nanocode_executor::yield_now().await; } }).await?;
        let (url,token)=access.trim().split_once("/#token=").unwrap();
        api(url,token,json!({"op":"memory_write","id":"style","request":"style","at_ms":1,"title":"Style","summary":"Personal style","document":"PINNED_PRIVATE_STYLE","kind":"preference"}),StatusCode::OK).await?;
        let session=nanocode_platform::uuid_v4().to_string();
        let review=api(url,token,json!({"op":"session_review","session":session,"role":"executive"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"session_create","session":session,"role":"executive","digest":review["digest"]}),StatusCode::OK).await?;
        let prompt="PRIVATE_MEMORY_REQUEST Please remember this. Use short replies.";
        api(url,token,json!({"op":"conversation_send","session":session,"request":"remember","prompt":prompt}),StatusCode::OK).await?;
        wait(url,token,&session,1,"completed").await?;
        let snapshot=api(url,token,json!({"op":"snapshot"}),StatusCode::OK).await?;
        let desk=&snapshot["desk"];
        assert_eq!(desk["sources"].as_object().unwrap().len(),1);
        assert_eq!(desk["sources"]["turn-remember"]["content"],prompt);
        let candidates=desk["candidates"].as_object().unwrap();
        assert_eq!(candidates.len(),1);
        let proposal=candidates.values().next().unwrap();
        assert_eq!(proposal["source"],"turn-remember");
        assert_eq!(proposal["excerpt"],"Use short replies.");
        assert_eq!(proposal["state"]["status"],"proposed");
        assert_eq!(calls.load(Ordering::SeqCst),2);
        drop(server);
        Ok(())
    }))
}

#[test]
fn foreground_http_runs_native_tools_resumes_and_stops_without_replay() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        let root=root()?; let policy=Policy::local()?;
        let calls=Arc::new(AtomicU64::new(0)); let release=Arc::new(AtomicBool::new(false));
        let config=launch(&policy,calls.clone(),release.clone()); let dir=root.clone();
        let server=crate::run::AbortOnDrop(nanocode_executor::spawn(async move { super::super::server::run_with_chat(&dir,policy,None,None,Some(config)).await }));
        let access=nanocode_platform::timeout(Duration::from_secs(15),async { loop { if let Ok(url)=nanocode_executor::fs::read_to_string(root.join("desk-url.txt")).await { break url; } nanocode_executor::yield_now().await; } }).await?;
        let (url,token)=access.trim().split_once("/#token=").unwrap();
        api(url,token,json!({"op":"memory_write","id":"style","request":"style","at_ms":1,"title":"Style","summary":"Personal style","document":"PINNED_PRIVATE_STYLE","kind":"preference"}),StatusCode::OK).await?;
        let session=nanocode_platform::uuid_v4().to_string();
        let review=api(url,token,json!({"op":"session_review","session":session,"role":"executive"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"session_create","session":session,"role":"executive","digest":review["digest"]}),StatusCode::OK).await?;
        let send=json!({"op":"conversation_send","session":session,"request":"first","prompt":"Remember this draft for the contract"});
        api(url,token,send.clone(),StatusCode::OK).await?;
        api(url,token,send.clone(),StatusCode::OK).await?;
        nanocode_platform::timeout(Duration::from_secs(15),async {
            loop {
                let page=api(url,token,json!({"op":"conversation","session":session}),StatusCode::OK).await?;
                if page["conversation"]["turns"][0]["state"]["partial"].as_str().is_some_and(|text|text.contains("First desk answer")) { assert_eq!(page["conversation"]["turns"][0]["state"]["status"],"running");break; }
                nanocode_executor::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_,Box<dyn std::error::Error+Send+Sync>>(())
        }).await??;
        release.store(true,Ordering::SeqCst);
        let first=wait(url,token,&session,1,"completed").await?;
        assert_eq!(first["conversation"]["turns"][0]["state"]["answer"],"First desk answer");
        assert_eq!(first["host"]["turn_evidence"]["phase"],"answered");
        assert!(first["host"]["turn_evidence"]["tool_starts"].as_u64().is_some_and(|count|count>=1));
        assert_eq!(first["host"]["turn_evidence"]["unmatched_tool_starts"],0);
        assert_eq!(first["host"]["vision_grounding"],json!({"mode":"shadow","request":"first","trigger":"prompt","observed":[]}));
        let snapshot=api(url,token,json!({"op":"snapshot"}),StatusCode::OK).await?;
        assert_eq!(snapshot["actions"][0]["state"]["status"],"pending_review");
        assert!(snapshot["desk"]["endorsements"].as_object().unwrap().is_empty());
        assert!(snapshot["desk"]["sources"].as_object().unwrap().is_empty());
        api(url,token,json!({"op":"conversation_send","session":session,"request":"first","prompt":"changed"}),StatusCode::CONFLICT).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"second","prompt":"Continue without sending","after":"first"}),StatusCode::OK).await?;
        let second=wait(url,token,&session,2,"waiting").await?;
        assert!(second["host"].get("vision_grounding").is_none());
        assert_eq!(second["conversation"]["turns"][1]["state"]["kind"],"human");
        assert_eq!(second["host"]["turn_evidence"]["phase"],"handoff");
        let receipt=|id:&str|json!({"op":"conversation_receipt","session":session,"request":id});
        let decision=api(url,token,receipt("second"),StatusCode::OK).await?;
        assert_eq!(decision["poll"],false);
        assert_eq!(decision["latest"],true);
        assert_eq!(decision["state"],second["conversation"]["turns"][1]["state"]);
        assert_eq!(api(url,token,receipt("first"),StatusCode::OK).await?["latest"],false);
        api(url,token,receipt("unknown"),StatusCode::CONFLICT).await?;
        let page=api(url,token,json!({"op":"conversation_page","session":session,"window":{"limit":1}}),StatusCode::OK).await?;
        assert_eq!(page["turns"][0]["request"],"first");
        assert_eq!(page["total"],2);
        let next=json!({"op":"conversation_page","session":session,"window":{"limit":1,"cursor":page["next"]}});
        let last=api(url,token,next.clone(),StatusCode::OK).await?;
        assert_eq!(last["turns"][0]["state"]["question"],"Draft prepared. Which date should I use?");
        assert!(last["next"].is_null());
        api(url,token,json!({"op":"conversation_send","session":session,"request":"stale","prompt":"Tuesday","after":"first"}),StatusCode::CONFLICT).await?;
        assert_eq!(calls.load(Ordering::SeqCst),3);
        release.store(false,Ordering::SeqCst);
        api(url,token,json!({"op":"conversation_send","session":session,"request":"third","prompt":"Wait for my review","after":"second"}),StatusCode::OK).await?;
        nanocode_platform::timeout(Duration::from_secs(15),async { while calls.load(Ordering::SeqCst)<4 { nanocode_executor::yield_now().await; } }).await?;
        api(url,token,json!({"op":"snapshot"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"overlap","prompt":"Do not overlap","after":"third"}),StatusCode::CONFLICT).await?;
        let queue=|command: Value|json!({"op":"conversation_queue","session":session,"command":command});
        let new_prompt="I reviewed existing work; continue. Check the diagram.";
        let enqueued=api(url,token,queue(json!({"op":"enqueue","revision":0,"request":"fourth","prompt":new_prompt,"after":"third"})),StatusCode::OK).await?;
        assert_eq!(enqueued["revision"],1);
        let promote=queue(json!({"op":"promote","request":"fourth","after":"third","revision":1,"acknowledge":"third"}));
        api(url,token,promote.clone(),StatusCode::CONFLICT).await?;
        api(url,token,json!({"op":"conversation_stop","session":session,"request":"first"}),StatusCode::CONFLICT).await?;
        api(url,token,json!({"op":"conversation_stop","session":session,"request":"third"}),StatusCode::OK).await?;
        let stopped=wait(url,token,&session,3,"interrupted").await?;
        api(url,token,next,StatusCode::CONFLICT).await?;
        assert_eq!(stopped["conversation"]["turns"][2]["state"]["reason"],"cancelled");
        release.store(true,Ordering::SeqCst);
        api(url,token,json!({"op":"conversation_send","session":session,"request":"fourth","prompt":"I reviewed existing work; continue","after":"third"}),StatusCode::CONFLICT).await?;
        api(url,token,json!({"op":"artifact_write","write":{"id":"plan","expected":null,"document":{"title":"Plan","summary":"Draft","kind":"markdown","body":"PRIVATE_CONTENT","evidence":"Notes","uncertainty":"Draft only"}}}),StatusCode::OK).await?;
        api(url,token,queue(json!({"op":"promote","request":"fourth","after":"third","revision":1})),StatusCode::CONFLICT).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"fourth","prompt":new_prompt,"after":"third","acknowledge":"third"}),StatusCode::CONFLICT).await?;
        api(url,token,promote.clone(),StatusCode::OK).await?;
        let fourth=wait(url,token,&session,4,"completed").await?;
        assert_eq!(fourth["conversation"]["turns"][3]["prompt"],new_prompt);
        api(url,token,promote,StatusCode::CONFLICT).await?;
        assert_eq!(api(url,token,queue(json!({"op":"list"})),StatusCode::OK).await?,json!({"revision":2,"items":[]}));
        assert_eq!(fourth["host"]["vision_grounding"],json!({"mode":"shadow","request":"fourth","trigger":"prompt","observed":["document_context"]}));
        assert_eq!(calls.load(Ordering::SeqCst),6,"one document read and no replay after interruption");
        api(url,token,send,StatusCode::OK).await?;
        api(url,token,json!({"op":"conversation_send","session":session,"request":"budget","prompt":"extra","after":"fourth"}),StatusCode::CONFLICT).await?;
        let end=api(url,token,json!({"op":"snapshot"}),StatusCode::OK).await?;
        assert_eq!(end["actions"].as_array().unwrap().len(),1,"cancelled tool ran");
        assert_eq!(end["actions"][0]["state"]["status"],"pending_review");
        let team=api(url,token,json!({"op":"team"}),StatusCode::OK).await?;
        api(url,token,json!({"op":"team_set","revision":team["revision"],"principal":"colleague","membership":{"status":"active","project":"executive","project_access":"read","organization_access":"read"}}),StatusCode::OK).await?;
        let team=api(url,token,json!({"op":"team"}),StatusCode::OK).await?;
        let invited=api(url,token,json!({"op":"team_invite","revision":team["revision"],"principal":"colleague"}),StatusCode::OK).await?;
        let foreign=invited["token"].as_str().unwrap();
        api(url,foreign,receipt("second"),StatusCode::CONFLICT).await?;
        api(url,foreign,json!({"op":"conversation","session":session}),StatusCode::CONFLICT).await?;
        api(url,foreign,json!({"op":"conversation_stop","session":session,"request":"fourth"}),StatusCode::CONFLICT).await?;
        drop(server); Ok(())
    }))
}

#[test]
fn foreground_revocation_and_timeout_prevent_late_tool_effects() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(Box::pin(async {
            for revoke in [true, false] {
                let root = root()?;
                let policy = Policy::local()?;
                let sql = Arc::new(Sqlite::exclusive(
                    &root.join("desk.sqlite"),
                    nanocode_store_sqlite::Synchronous::Full,
                )?);
                let directory = OrganizationStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    policy.workspace_bytes,
                )
                .await?;
                let member = PrincipalId::new("peer")?;
                let mut org = directory.load().await?;
                org.set_member(
                    policy.scope.principal(),
                    member.clone(),
                    Membership::Active {
                        project: policy.scope.project().clone(),
                        project_access: memory::Access::Read,
                        organization_access: memory::Access::Read,
                    },
                )?;
                directory.save(&org).await?;
                let scope = org.access(&member)?.scope().clone();
                let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
                let memory = memory::MemoryStore::open(sql.clone())
                    .await?
                    .scoped(memory::MemoryAccess::personal(scope.clone()));
                memory
                    .commit(&memory::MemoryMutation {
                        space: memory::MemorySpace::personal(&scope),
                        id: MemoryId::new("style")?,
                        expected: None,
                        request: RequestId::new("style")?,
                        at_ms: 1,
                        replacement: memory::NoteState::Active {
                            note: memory::Note {
                                title: "Style".into(),
                                summary: "Personal style".into(),
                                document: "PINNED_PRIVATE_STYLE".into(),
                                kind: memory::MemoryKind::Preference,
                                provenance: memory::Provenance::Unknown,
                            },
                        },
                    })
                    .await?;
                let binding = SessionBinding::new(
                    session.clone(),
                    ContextSnapshot::new(
                        scope.clone(),
                        TaskId::new(session.as_str())?,
                        AccountId::new("local-imports")?,
                        Revision::new("desk-v3")?,
                        vec![],
                        crate::roles::LegacyRole::Executive.policy(crate::roles::PromptVersion::V3),
                    )?
                    .with_preference_profile(
                        preferences::load(&memory, policy.request_bytes).await?,
                        policy.request_bytes,
                    )?,
                );
                SessionRegistry::open(sql.clone())
                    .await?
                    .prepare(&binding)
                    .await?;
                let calls = Arc::new(AtomicU64::new(3));
                let release = Arc::new(AtomicBool::new(false));
                let mut config = launch(&policy, calls.clone(), release.clone());
                config.member = member.clone();
                if !revoke {
                    config.model.timeout_ms = NonZeroU64::new(1000).unwrap();
                }
                let mut chat = Chat::open(&root, policy.clone(), sql.clone(), Some(config)).await?;
                chat.handle(
                    &member,
                    Operation::ConversationSend {
                        session: session.clone(),
                        request: RequestId::new("late")?,
                        prompt: "Prepare only an authorized draft".into(),
                        after: None,
                        acknowledge: None,
                    },
                )
                .await?;
                nanocode_platform::timeout(Duration::from_secs(10), async {
                    while calls.load(Ordering::SeqCst) < 4 {
                        nanocode_executor::yield_now().await;
                    }
                })
                .await?;
                if revoke {
                    let mut org = directory.load().await?;
                    org.set_member(
                        policy.scope.principal(),
                        member.clone(),
                        Membership::Revoked,
                    )?;
                    directory.save(&org).await?;
                    release.store(true, Ordering::SeqCst);
                }
                nanocode_platform::timeout(Duration::from_secs(10), async {
                    while !chat
                        .active
                        .as_ref()
                        .unwrap()
                        .finished
                        .load(Ordering::SeqCst)
                    {
                        nanocode_executor::yield_now().await;
                    }
                })
                .await?;
                release.store(true, Ordering::SeqCst);
                let log =
                    ConversationLog::open(sql.clone(), binding, policy.workspace_bytes).await?;
                assert!(matches!(
                    log.load().await?.turns[0].state,
                    TurnState::Interrupted { .. }
                ));
                assert!(
                    actions::ActionStore::open(sql.clone())
                        .await?
                        .scoped(scope)
                        .list(policy.workspace_bytes)
                        .await?
                        .is_empty()
                );
                assert_eq!(calls.load(Ordering::SeqCst), 4);
                if revoke {
                    assert!(
                        chat.handle(&member, Operation::Conversation { session })
                            .await
                            .is_err()
                    );
                }
                drop(chat);
                sql.close().await?;
            }
            Ok(())
        }))
}

#[test]
fn foreground_unconfirmed_admission_is_uncertain_not_replayed() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = root()?;
            let policy = Policy::local()?;
            let sql = Arc::new(Sqlite::exclusive(
                &root.join("desk.sqlite"),
                nanocode_store_sqlite::Synchronous::Full,
            )?);
            let mut team =
                super::super::team::Team::open(sql.clone(), policy.clone(), "synthetic".into())
                    .await?;
            let reviewed = team
                .handle(
                    policy.scope.principal(),
                    Operation::SessionNew {
                        role: org_harness::RoleId::new("executive")?,
                        previous: None,
                    },
                )
                .await?;
            let session: SessionId = serde_json::from_value(reviewed["session"].clone())?;
            team.handle(
                policy.scope.principal(),
                Operation::SessionCreate {
                    session: session.clone(),
                    role: org_harness::RoleId::new("executive")?,
                    previous: None,
                    digest: reviewed["digest"].as_str().unwrap().into(),
                },
            )
            .await?;
            let mut chat = Chat::open(&root, policy.clone(), sql.clone(), None).await?;
            let binding = SessionRegistry::open(sql.clone())
                .await?
                .load(&policy.scope, &session)
                .await?;
            let log = ConversationLog::open(sql.clone(), binding, policy.workspace_bytes).await?;
            log.admit(
                RequestId::new("lost")?,
                "Durable input; worker never acknowledged".into(),
                None,
                None,
                &chat.process,
                1,
            )
            .await?;
            let page = chat
                .handle(
                    policy.scope.principal(),
                    Operation::Conversation {
                        session: session.clone(),
                    },
                )
                .await?;
            assert_eq!(
                page["conversation"]["turns"][0]["state"]["status"],
                "interrupted"
            );
            chat.handle(
                policy.scope.principal(),
                Operation::ConversationSend {
                    session,
                    request: RequestId::new("lost")?,
                    prompt: "Durable input; worker never acknowledged".into(),
                    after: None,
                    acknowledge: None,
                },
            )
            .await?;
            assert_eq!(log.load().await?.turns.len(), 1);
            sql.close().await?;
            Ok(())
        })
}

struct SpaceScript {
    calls: Arc<AtomicU64>,
    release: Arc<AtomicBool>,
}
impl HttpTransport for SpaceScript {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            let wire = request.body;
            assert!(
                !wire.contains("PINNED_PRIVATE_STYLE"),
                "a space never sees a member's private memory"
            );
            if n == 0 {
                assert!(wire.contains("maya: Morning, the term sheet is in"));
                assert!(wire.contains("maya: @agent what should we check first?"));
            }
            while n >= 1 && !self.release.load(Ordering::SeqCst) {
                nanocode_executor::yield_now().await;
            }
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            let text = model::answer(if n == 0 {
                "Check the liquidation preference first."
            } else {
                "Late answer"
            });
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(
                    async move { Ok(text.into_bytes()) },
                )),
            ))
        })
    }
}

async fn reply(url: &str, token: &str, space: &str, request: &str, status: &str) -> Result<Value> {
    nanocode_platform::timeout(Duration::from_secs(20), async {
        loop {
            let page = api(
                url,
                token,
                json!({"op":"space_messages","space":space}),
                StatusCode::OK,
            )
            .await?;
            if let Some(message) = page["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["request"] == request)
                && message["reply"]["status"] == status
            {
                return Ok(message.clone());
            }
            nanocode_executor::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?
}

#[test]
fn space_agent_answers_only_mentions_from_current_contributors() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(Box::pin(async {
        let root = root()?;
        let policy = Policy::local()?;
        let calls = Arc::new(AtomicU64::new(0));
        let release = Arc::new(AtomicBool::new(false));
        let mut config = launch(&policy, calls.clone(), release.clone());
        let (script_calls, script_release) = (calls.clone(), release.clone());
        config.client = Arc::new(move || {
            Ok(nanocode::ClaudeClient::messages_api("https://api.anthropic.com/v1", "synthetic-not-a-key", Duration::from_secs(15), Duration::from_secs(15))?
                .with_transport(SpaceScript { calls: script_calls.clone(), release: script_release.clone() })
                .into())
        });
        let dir = root.clone();
        let _server = crate::run::AbortOnDrop(nanocode_executor::spawn(async move { super::super::server::run_with_chat(&dir, policy, None, None, Some(config)).await }));
        let access = nanocode_platform::timeout(Duration::from_secs(15), async { loop { if let Ok(url) = nanocode_executor::fs::read_to_string(root.join("desk-url.txt")).await { break url; } nanocode_executor::yield_now().await; } }).await?;
        let (url, owner) = access.trim().split_once("/#token=").unwrap();
        api(url, owner, json!({"op":"memory_write","id":"style","request":"style","at_ms":1,"title":"Style","summary":"Personal style","document":"PINNED_PRIVATE_STYLE","kind":"preference"}), StatusCode::OK).await?;
        for member in ["maya", "dave"] {
            let revision = api(url, owner, json!({"op":"team"}), StatusCode::OK).await?["revision"].clone();
            api(url, owner, json!({"op":"team_set","revision":revision,"principal":member,"membership":{"status":"active","project":"research","project_access":"write","organization_access":"read"}}), StatusCode::OK).await?;
        }
        let invite = |member: &'static str| async move {
            let revision = api(url, owner, json!({"op":"team"}), StatusCode::OK).await?["revision"].clone();
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(api(url, owner, json!({"op":"team_invite","revision":revision,"principal":member}), StatusCode::OK).await?["token"].as_str().unwrap().to_owned())
        };
        let (maya, dave) = (invite("maya").await?, invite("dave").await?);
        let space = api(url, owner, json!({"op":"space_create","name":"Bridge round","goal":"Close the round"}), StatusCode::OK).await?["id"].as_str().unwrap().to_owned();
        api(url, owner, json!({"op":"space_member","space":space,"principal":"maya","role":"contributor"}), StatusCode::OK).await?;

        // Ordinary posts stay human-only.
        let chatter = api(url, &maya, json!({"op":"space_send","space":space,"request":"m1","text":"Morning, the term sheet is in"}), StatusCode::OK).await?;
        assert!(chatter.get("mention").is_none());
        let asked = api(url, &maya, json!({"op":"space_send","space":space,"request":"m2","text":"@agent what should we check first?"}), StatusCode::OK).await?;
        assert_eq!(asked["mention"], true);
        let answered = reply(url, owner, &space, "m2", "completed").await?;
        assert_eq!(answered["reply"]["answer"], "Check the liquidation preference first.");
        let history=json!({"op":"space_history","space":space});
        let catalog=api(url,&maya,history.clone(),StatusCode::OK).await?;
        assert!(answered["reply_session"].is_string());
        assert_eq!(catalog["sessions"],json!([answered["reply_session"]]));
        assert_eq!(catalog,api(url,owner,history.clone(),StatusCode::OK).await?);
        assert!(!catalog.to_string().contains("term sheet"));
        api(url,&dave,history.clone(),StatusCode::CONFLICT).await?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let page = api(url, &maya, json!({"op":"space_messages","space":space}), StatusCode::OK).await?;
        assert!(page["messages"][0].get("reply").is_none(), "{page}");
        assert!(!api(url, owner, json!({"op":"sessions"}), StatusCode::OK).await?.to_string().contains("term sheet"));

        // A pick answering m2 still lands after more chatter, not after a newer mention.
        api(url, owner, json!({"op":"space_send","space":space,"request":"m3","text":"Agreed"}), StatusCode::OK).await?;
        api(url, &maya, json!({"op":"space_send","space":space,"request":"pick","text":"Liquidation preference","after":asked["seq"]}), StatusCode::OK).await?;

        // Nonmembers can neither ask nor stop the agent.
        api(url, &dave, json!({"op":"space_send","space":space,"request":"d1","text":"@agent let me in"}), StatusCode::CONFLICT).await?;
        api(url, &dave, json!({"op":"space_stop","space":space,"request":"m2"}), StatusCode::CONFLICT).await?;

        // Removing the sender mid-reply stops the reply.
        let held = api(url, &maya, json!({"op":"space_send","space":space,"request":"m4","text":"@agent and the board seat?"}), StatusCode::OK).await?;
        reply(url, owner, &space, "m4", "running").await?;
        api(url, &maya, json!({"op":"space_send","space":space,"request":"stale","text":"Liquidation preference","after":asked["seq"]}), StatusCode::CONFLICT).await?;
        api(url, owner, json!({"op":"space_member","space":space,"principal":"maya","role":null}), StatusCode::OK).await?;
        release.store(true, Ordering::SeqCst);
        api(url,&maya,history,StatusCode::CONFLICT).await?;
        let stopped = reply(url, owner, &space, "m4", "interrupted").await?;
        assert_ne!(stopped["reply"].get("answer"), Some(&json!("Late answer")), "{held}");
        api(url, &maya, json!({"op":"space_send","space":space,"request":"m5","text":"@agent still there?"}), StatusCode::CONFLICT).await?;

        // Other contributors can still ask once the stopped reply is over.
        api(url, owner, json!({"op":"space_send","space":space,"request":"m6","text":"@agent wrap up"}), StatusCode::OK).await?;
        let wrapped = reply(url, owner, &space, "m6", "completed").await?;
        assert_eq!(wrapped["reply"]["answer"], "Late answer");
        Ok(())
    }))
}
