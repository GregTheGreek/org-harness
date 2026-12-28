#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_sync::Atom;
use nanocode_tool_host::{Tool, ToolContext, ToolInput, embedded::HostFuture};
use remorse::{
    memory::*,
    organization::*,
    records::{Command, RecordStore},
    *,
};
use remorse_crm::{
    self as crm,
    attio::{Request, Transport},
};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Provider {
    notes: Atom<String>,
    mode: Atom<String>,
    writes: AtomicU64,
    reads: AtomicU64,
    revoked: AtomicBool,
    write_enabled: AtomicBool,
}
impl Provider {
    fn new() -> Self {
        Self {
            notes: Atom::new("Curated relationship history".into()),
            mode: Atom::new(String::new()),
            writes: AtomicU64::new(0),
            reads: AtomicU64::new(0),
            revoked: AtomicBool::new(false),
            write_enabled: AtomicBool::new(true),
        }
    }
    fn entry(&self, id: &str) -> Value {
        json!({"id":{"workspace_id":"workspace","list_id":"list","entry_id":id},"parent_record_id":"company","parent_object":"company-object","entry_values":{"notes":[{"attribute_type":"text","active_until":null,"value":*self.notes.get()}]}})
    }
}
impl Transport for Provider {
    fn authorize<'a>(
        &'a self,
        _: &'a crm::Policy,
        write: bool,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.revoked.load(Ordering::SeqCst)
                || (write && !self.write_enabled.load(Ordering::SeqCst))
            {
                Err(Error::AccessDenied)
            } else {
                Ok(())
            }
        })
    }
    fn request<'a>(&'a self, r: Request) -> HostFuture<'a, std::result::Result<Value, Error>> {
        Box::pin(async move {
            let mode = self.mode.get().to_string();
            if r.method == "PATCH" {
                self.writes.fetch_add(1, Ordering::SeqCst);
                let body = r.body.ok_or(Error::InvalidRecord)?;
                assert_eq!(body["data"]["entry_values"].as_object().unwrap().len(), 1);
                assert_eq!(r.path, "/v2/lists/list/entries/entry");
                if mode != "mismatch" {
                    self.notes.set(
                        body["data"]["entry_values"]["attribute"][0]["value"]
                            .as_str()
                            .unwrap()
                            .to_owned(),
                    );
                }
                if mode == "lost" {
                    return Err(Error::InvalidInput("lost provider acknowledgment".into()));
                }
                return Ok(json!({"data":self.entry("entry")}));
            }
            self.reads.fetch_add(1, Ordering::SeqCst);
            if r.path.contains("/attributes/") {
                return Ok(
                    json!({"data":{"id":{"workspace_id":"workspace","object_id":"list","attribute_id":"attribute"},"api_slug":"notes","type":if mode=="schema" {"status"}else{"text"},"is_writable":true,"is_multiselect":false,"is_archived":false}}),
                );
            }
            if r.path == "/v2/objects/companies/records/company" {
                return Ok(
                    json!({"data":{"id":{"workspace_id":if mode=="account" {"foreign"}else{"workspace"},"object_id":"company-object","record_id":"company"},"values":{"name":[{"value":"Example Company","attribute_type":"text","active_until":null}]}}}),
                );
            }
            if r.path.ends_with("/query") {
                let offset = r.body.unwrap()["offset"].as_u64().unwrap();
                if mode == "page_error" && offset > 0 {
                    return Err(Error::InvalidInput("unavailable is not empty".into()));
                }
                let data = if mode == "empty" {
                    vec![]
                } else if offset == 0 || mode == "repeat" {
                    vec![self.entry("entry")]
                } else if mode == "duplicate" {
                    vec![self.entry("another-entry")]
                } else {
                    vec![]
                };
                return Ok(json!({"data":data}));
            }
            if r.path == "/v2/lists/list/entries/entry" {
                return Ok(json!({"data":self.entry("entry")}));
            }
            Err(Error::InvalidInput(format!(
                "unexpected request {} {}",
                r.method, r.path
            )))
        })
    }
}
fn scope() -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new("owner").unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn policy() -> crm::Policy {
    crm::Policy {
        account: AccountId::new("crm").unwrap(),
        connection_revision: Revision::new("connection-1").unwrap(),
        workspace: Revision::new("workspace").unwrap(),
        list: Revision::new("list").unwrap(),
        attribute: Revision::new("attribute").unwrap(),
        writer: scope().principal().clone(),
        procedure: "procedure".into(),
        memories: vec![crm::MemoryReference {
            space: MemorySpace::personal(&scope()),
            id: MemoryId::new("procedure-correction").unwrap(),
        }],
        page_items: 1.try_into().unwrap(),
        max_pages: 3.try_into().unwrap(),
        review_ttl_ms: 60000.try_into().unwrap(),
    }
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
async fn setup() -> Result<(Arc<Sqlite>, crm::Service, Arc<Provider>)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/crm")
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(&root.join("state.sqlite"), Synchronous::Full)?);
    let bytes = NonZeroUsize::new(1_000_000).unwrap();
    let directory = OrganizationStore::open(sql.clone(), scope(), bytes).await?;
    directory.save(&directory.load().await?).await?;
    let records = RecordStore::open(
        sql.clone(),
        scope(),
        AccountId::new("local-imports")?,
        bytes,
    )
    .await?;
    for (id, body) in [
        (
            "procedure",
            "Resolve stable company ID; preserve notes; explicit review; designated writer; read back every intended field. No stages, tasks or sends.",
        ),
        (
            "source",
            "The counterparty confirmed a technical review. Historic snapshot; next steps remain in the task system.",
        ),
    ] {
        let mut state = records.load().await?;
        state.apply(
            Command::Import {
                id: id.into(),
                title: id.into(),
                content: body.into(),
            },
            100,
        )?;
        records.save(&state).await?;
    }
    let memory = MemoryStore::open(sql.clone())
        .await?
        .scoped(MemoryAccess::personal(scope()));
    memory.commit(&MemoryMutation {space:MemorySpace::personal(&scope()),id:MemoryId::new("procedure-correction")?,request:RequestId::new("teach")?,expected:None,at_ms:100,replacement:NoteState::Active {note:Note {title:"Correction".into(),summary:"Historical source is not current truth".into(),document:"Old sync assumptions are stale. Verify live state; never create a duplicate company.".into(),kind:MemoryKind::Feedback,provenance:Provenance::Unknown}}}).await?;
    let provider = Arc::new(Provider::new());
    let service = crm::Service::open(
        sql.clone(),
        scope(),
        scope(),
        policy(),
        provider.clone(),
        bytes,
    )
    .await?;
    Ok((sql, service, provider))
}
async fn proposal(service: &crm::Service, id: &str) -> Result<crm::Proposal> {
    Ok(crm::Proposal {
        id: RequestId::new(id)?,
        company: Revision::new("company")?,
        context_digest: service.context().await?["digest"].as_str().unwrap().into(),
        addition: "Source snapshot: the counterparty confirmed a technical review.".into(),
        evidence: vec![crm::Quote {
            source: "source".into(),
            revision: 1,
            excerpt: "The counterparty confirmed a technical review.".into(),
        }],
        uncertainty: "Imported source only; current conversation and delivery are not verified."
            .into(),
    })
}
#[test]
fn crm_complete_workflow_requires_exact_review_and_preserves_private_context() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let proposal = proposal(&service, "first").await?;
        let run = service.prepare(proposal.clone()).await?;
        assert_eq!(run.observation.pages, 2);
        let loaded = service.store.read(&run.proposal.id).await?;
        assert_eq!(loaded, run);
        assert_eq!(loaded.review_digest()?, run.review_digest()?);
        assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        assert!(run.context.to_string().contains("Old sync assumptions"));
        assert_eq!(service.prepare(proposal).await?, run);
        assert!(
            service
                .execute(&run.proposal.id, "stale", scope().principal())
                .await
                .is_err()
        );
        assert!(
            service
                .execute(
                    &run.proposal.id,
                    &run.review_digest()?,
                    &PrincipalId::new("peer")?
                )
                .await
                .is_err()
        );
        let result = service
            .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
            .await
            .map_err(|error| {
                format!(
                    "execute: {error}; run={:?}; writes={}",
                    run.state,
                    provider.writes.load(Ordering::SeqCst)
                )
            })?;
        assert!(matches!(result.state, crm::State::Verified { .. }));
        assert!(result.after.starts_with("Curated relationship history\n\n"));
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        assert!(
            service
                .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                .await
                .is_err()
        );
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        let memory = MemoryStore::open(sql.clone())
            .await?
            .scoped(MemoryAccess::personal(scope()));
        assert_eq!(
            memory
                .read(
                    &MemorySpace::personal(&scope()),
                    &MemoryId::new("procedure-correction")?
                )
                .await?
                .revision
                .get(),
            1
        );
        let context = service.context().await?;
        assert!(context.to_string().contains("Historical"));
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn crm_missing_ambiguous_incomplete_and_wrong_schema_reads_never_prepare() -> Result {
    runtime()?.block_on(async {
        for mode in [
            "duplicate",
            "repeat",
            "page_error",
            "schema",
            "account",
            "empty",
        ] {
            let (sql, service, provider) = setup().await?;
            provider.mode.set(mode.into());
            assert!(
                service
                    .prepare(proposal(&service, mode).await?)
                    .await
                    .is_err(),
                "{mode}"
            );
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
            assert!(service.store.read(&RequestId::new(mode)?).await.is_err());
            sql.close().await?;
        }
        Ok(())
    })
}
#[test]
fn crm_lost_ack_is_durable_and_reconciliation_never_resends() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let run = service.prepare(proposal(&service, "lost").await?).await?;
        provider.mode.set("lost".into());
        assert!(
            service
                .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                .await
                .is_err()
        );
        let service = crm::Service::open(
            sql.clone(),
            scope(),
            scope(),
            policy(),
            provider.clone(),
            1_000_000.try_into()?,
        )
        .await?;
        assert!(matches!(
            service.store.read(&run.proposal.id).await?.state,
            crm::State::OutcomeUnknown { .. }
        ));
        assert!(
            service
                .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                .await
                .is_err()
        );
        assert!(matches!(
            service.reconcile(&run.proposal.id).await?.state,
            crm::State::Verified { .. }
        ));
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn crm_mismatch_locks_target_across_new_request_ids() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let first = service.prepare(proposal(&service, "first").await?).await?;
        let second = service.prepare(proposal(&service, "second").await?).await?;
        provider.mode.set("mismatch".into());
        assert!(
            service
                .execute(
                    &first.proposal.id,
                    &first.review_digest()?,
                    scope().principal()
                )
                .await
                .is_err()
        );
        assert!(
            service
                .execute(
                    &second.proposal.id,
                    &second.review_digest()?,
                    scope().principal()
                )
                .await
                .is_err()
        );
        assert!(service.reconcile(&first.proposal.id).await.is_err());
        assert!(
            service
                .dismiss(&first.proposal.id, &first.review_digest()?)
                .await
                .is_err()
        );
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn crm_changed_source_memory_and_provider_state_invalidate_review() -> Result {
    runtime()?.block_on(async {
        for mode in [
            "source",
            "memory",
            "provider",
            "revoked",
            "write_disabled",
            "policy",
            "expired",
        ] {
            let (sql, mut service, provider) = setup().await?;
            let run = service.prepare(proposal(&service, "review").await?).await?;
            match mode {
                "source" => {
                    let records = RecordStore::open(
                        sql.clone(),
                        scope(),
                        AccountId::new("local-imports")?,
                        1_000_000.try_into()?,
                    )
                    .await?;
                    let mut state = records.load().await?;
                    state.apply(
                        Command::Import {
                            id: "source".into(),
                            title: "Changed".into(),
                            content: "Conflicting evidence".into(),
                        },
                        200,
                    )?;
                    records.save(&state).await?;
                }
                "memory" => {
                    let store = MemoryStore::open(sql.clone())
                        .await?
                        .scoped(MemoryAccess::personal(scope()));
                    let old = store
                        .read(
                            &MemorySpace::personal(&scope()),
                            &MemoryId::new("procedure-correction")?,
                        )
                        .await?;
                    store
                        .commit(&MemoryMutation {
                            space: old.space,
                            id: old.id,
                            request: RequestId::new("forget")?,
                            expected: Some(old.revision),
                            at_ms: 200,
                            replacement: NoteState::Forgotten,
                        })
                        .await?;
                }
                "provider" => {
                    provider.notes.set("Human edited these notes".into());
                }
                "revoked" => provider.revoked.store(true, Ordering::SeqCst),
                "write_disabled" => provider.write_enabled.store(false, Ordering::SeqCst),
                "policy" => {
                    let mut p = policy();
                    p.connection_revision = Revision::new("rotated")?;
                    service = crm::Service::open(
                        sql.clone(),
                        scope(),
                        scope(),
                        p,
                        provider.clone(),
                        1_000_000.try_into()?,
                    )
                    .await?;
                }
                "expired" => {
                    let mut old = run.clone();
                    old.prepared_at_ms = 0;
                    service.store.save(old, Some(run.revision)).await?;
                }
                _ => unreachable!(),
            }
            assert!(
                service
                    .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                    .await
                    .is_err(),
                "{mode}"
            );
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0, "{mode}");
            sql.close().await?;
        }
        Ok(())
    })
}
#[test]
fn crm_tools_are_read_prepare_only_and_scope_bound() -> Result {
    runtime()?.block_on(async {
        let (sql,service,provider)=setup().await?;
        let binding=SessionBinding::new(SessionId::new("session")?,ContextSnapshot::new(scope(),TaskId::new("task")?,AccountId::new("local-imports")?,Revision::new("v1")?,vec![],"Perform bounded work".into())?);
        let tools=service.clone().tools(binding)?;
        assert_eq!(tools.iter().map(|t|t.definition().name().to_owned()).collect::<Vec<_>>(),["crm_context","crm_prepare","crm_read","crm_list"]);
        assert!(!tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&json!({}))?),ToolContext::new("model","foreign","call",&[],usize::MAX)).await?.success);
        let context=tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&json!({}))?),ToolContext::new("model","session","call",&[],usize::MAX)).await?;
        assert!(context.success);
        let bad=serde_json::from_value::<crm::Proposal>(json!({"id":"x","company":"company","context_digest":"x","addition":"x","uncertainty":"x","evidence":[],"approve":true}));assert!(bad.is_err());
        let mut forged=proposal(&service,"forged").await?;forged.evidence[0].excerpt="Invented source".into();assert!(service.prepare(forged).await.is_err());
        assert_eq!(provider.writes.load(Ordering::SeqCst),0);sql.close().await?;Ok(())
    })
}

struct HttpFixture {
    address: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl HttpFixture {
    fn start(provider: Arc<Provider>) -> Result<Self> {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = std::thread::spawn(move || {
            let runtime = runtime().unwrap();
            while !done.load(Ordering::SeqCst) {
                let (mut stream, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    Err(error) => panic!("{error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                let boundary = loop {
                    let count = stream.read(&mut buffer).unwrap();
                    if count == 0 {
                        break None;
                    }
                    bytes.extend_from_slice(&buffer[..count]);
                    if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                        break Some(end + 4);
                    }
                };
                let Some(boundary) = boundary else {
                    continue;
                };
                let header = String::from_utf8(bytes[..boundary].to_vec()).unwrap();
                assert!(
                    header
                        .to_lowercase()
                        .contains("authorization: bearer fixture-only")
                );
                let length = header
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                while bytes.len() < boundary + length {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    bytes.extend_from_slice(&buffer[..count]);
                }
                let mut first = header.lines().next().unwrap().split_whitespace();
                let method = first.next().unwrap().to_owned();
                let path = first.next().unwrap().to_owned();
                let body = if length > 0 {
                    Some(serde_json::from_slice(&bytes[boundary..boundary + length]).unwrap())
                } else {
                    None
                };
                let response = runtime
                    .block_on(provider.request(Request { method, path, body }))
                    .unwrap();
                let body = serde_json::to_vec(&response).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        Ok(Self {
            address,
            stop,
            worker: Some(worker),
        })
    }
}
impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}
#[test]
fn crm_native_http_adapter_applies_only_notes_and_reads_actual_response_bytes() -> Result {
    runtime()?.block_on(async {
        let (sql, _, provider) = setup().await?;
        let server = HttpFixture::start(provider.clone())?;
        let config = super::Config::build(
            super::Settings {
                scope: scope(),
                policy: policy(),
                endpoint: format!("http://{}", server.address),
                expires_at_ms: i64::try_from(nanocode_platform::unix_millis())? + 60000,
                timeout_ms: 5000.try_into()?,
                response_bytes: 1_000_000.try_into()?,
                route: super::Route::ReviewedRestAdapter,
                sources: None,
                semantic: None,
            },
            "fixture-only".into(),
            true,
            true,
        )?;
        let service = config
            .service(sql.clone(), scope(), scope(), 1_000_000.try_into()?)
            .await?
            .unwrap();
        let run = service.prepare(proposal(&service, "http").await?).await?;
        let result = service
            .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
            .await?;
        assert!(matches!(result.state, crm::State::Verified { .. }));
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        assert_eq!(provider.reads.load(Ordering::SeqCst), 10);
        sql.close().await?;
        Ok(())
    })
}

struct ScriptedModel {
    semantic: bool,
    complete: bool,
    collection: Option<crm::collection::Request>,
    proposal: crm::Proposal,
    calls: Arc<AtomicU64>,
}
impl nanocode::claude::transport::HttpTransport for ScriptedModel {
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
            let count = self.calls.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_str(&request.body)?;
            let text = body.to_string();
            assert!(text.contains("crm_prepare"));
            assert!(
                !body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == "crm_execute")
            );
            if count > 0 {
                assert!(text.contains("Old sync assumptions"));
            }
            assert!(!text.contains("PRIVATE_"));
            assert!(!text.contains("/9j/2Q=="));
            let source_call = self.collection.as_ref().and_then(|request| match count {
                1 => Some(tool_event("crm_source_targets", json!({}))),
                2 => Some(tool_event(
                    if self.complete {
                        "crm_collect_day"
                    } else if self.semantic {
                        "crm_collect_semantic"
                    } else {
                        "crm_collect"
                    },
                    serde_json::to_value(request).unwrap(),
                )),
                3 => Some(tool_event(
                    if self.semantic {
                        "crm_semantic_source"
                    } else {
                        "crm_source"
                    },
                    json!({"id":request.id}),
                )),
                _ => None,
            });
            let step = if self.collection.is_some() && count > 3 {
                count - 3
            } else {
                count
            };
            let answer = if let Some(call) = source_call {
                call
            } else {
                match step {
                    0 => tool_event("crm_context", json!({})),
                    1 => tool_event("crm_prepare", serde_json::to_value(&self.proposal)?),
                    2 => {
                        assert!(text.contains("pending_review"));
                        tool_event("crm_read", json!({"id":self.proposal.id}))
                    }
                    3 => crate::model::answer(
                        "Prepared the source-grounded notes addition for review. No CRM write, message or memory publication occurred.",
                    ),
                    _ => return Err(crate::model::invalid("unexpected inference replay")),
                }
            };
            let mut headers = nanocode_http::header::HeaderMap::new();
            headers.insert(
                "content-type",
                nanocode_http::header::HeaderValue::from_static("text/event-stream"),
            );
            Ok(nanocode::claude::transport::HttpResponse::new(
                nanocode_http::StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(answer.into_bytes())
                })),
            ))
        })
    }
}
fn tool_event(name: &str, input: Value) -> String {
    crate::model::events(
        json!({"type":"tool_use","id":format!("call_{name}"),"name":name,"input":{}}),
        json!({"type":"input_json_delta","partial_json":input.to_string()}),
        "tool_use",
    )
}
#[test]
fn crm_proposal_runs_inside_native_rust_loop_with_memory_and_no_send_authority() -> Result {
    runtime()?.block_on(async {
        for (live,semantic,complete,mode) in [(false,false,false,""),(true,false,false,""),(true,true,false,""),(true,true,true,""),(true,true,true,"preview"),(true,true,true,"poll"),(true,true,true,"membership"),(true,true,true,"attachment_photo"),(true,true,true,"attachment_pdf"),(true,true,true,"attachment_text")] {
        let (sql,service,provider)=setup().await?;let calls=Arc::new(AtomicU64::new(0));
        let reader=Arc::new(SourceProvider::new());reader.mode.set(mode.into());
        let service=if live {service.with_sources(source_policy(),reader)?} else {service};
        let service=if semantic {service.with_semantic(semantic_policy(),Arc::new(SemanticModel::new()))?} else {service};
        let service=if mode.starts_with("attachment") {let mut media=media::media_policy();media.formats.retain(|f|*f!=crm::day::media::Format::Ogg);service.with_media(media)?} else {service};
        let collection=if live {Some(collection(&service,"native-source").await?)} else {None};
        let mut proposed=proposal(&service,"native-loop").await?;
        if live {proposed.evidence=vec![crm::Quote {source:"live:native-source".into(),revision:1,excerpt:"\"id\": 9".into()}];proposed.addition="A visible inbound interaction was observed; metadata only, no semantic inference.".into();}
        if semantic {proposed.addition="1970-01-03 UTC — observed messages only; incomplete coverage.\nThe counterparty requested an engineering review; the team will follow up.".into();proposed.evidence=vec![crm::Quote{source:"semantic:native-source".into(),revision:1,excerpt:"The counterparty requested an engineering review; the team will follow up.".into()}];proposed.uncertainty=crm::semantic::COVERAGE.into();}
        if complete {proposed.addition=proposed.addition.replace("observed messages only; incomplete coverage.","confirmed available chat-day history.");proposed.uncertainty=crm::day::CONTENT_COVERAGE.into();}
        if mode.starts_with("attachment") {proposed.uncertainty=crm::day::media::COVERAGE.into();}
        let client=nanocode::ClaudeClient::messages_api("http://scripted.invalid/v1","fixture-only",std::time::Duration::from_secs(15),std::time::Duration::from_secs(15))?.with_transport(ScriptedModel {semantic,complete,collection,proposal:proposed,calls:calls.clone()});
        let session=nanocode_platform::uuid_v7().to_string();
        let binding=SessionBinding::new(SessionId::new(&session)?,ContextSnapshot::new(scope(),TaskId::new("task")?,AccountId::new("local-imports")?,Revision::new("v1")?,vec![],"Own the bounded source-to-CRM result; proposals require human review.".into())?);
        let brain=Arc::new(brain::Brain::open(sql.clone(),scope(),binding.clone(),brain::BrainLimits {state_bytes:1_000_000.try_into()?,memory:MemoryLimits {page_items:10.try_into()?,result_bytes:1_000_000.try_into()?}}).await?);
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../output/crm-native-loop").join(&session);std::fs::create_dir_all(&root)?;
        let gates=nanocode::gates::home_gates(&root).await?;
        let (_sessions,logs)=nanocode::gates::gate_sessions(gates,Arc::new(nanocode::gates::ClaudeExtract::new(Vec::new())));
        let runtime=remorse::compose_harness(|instructions|Ok(nanocode::ClaudeHarness::new(client).direct_tools_for(|_|true).configure(move |builder|Ok(builder.max_tokens(1024).environment(nanocode::claude::ClaudeEnvironment::new().project_instructions(instructions.clone()))))),prompt::HarnessPolicy::from_brain(brain)?,nanocode::ClaudeModel::Haiku55.into(),Arc::clone(logs.facts()),None,service.clone().tools(binding)?).await?;
        let (agent,_events)=runtime.spawn().session_id(&session).build().await?;
        agent.prompt("Use the selected procedure and memory to prepare an evidenced relationship note. Do not apply it.").await?.result().await?;
        agent.flush().await?;runtime.shutdown().await?;
        let saved=service.store.read(&RequestId::new("native-loop")?).await?;assert!(matches!(saved.state,crm::State::PendingReview));assert_eq!(calls.load(Ordering::SeqCst),if live {7} else {4});assert_eq!(provider.writes.load(Ordering::SeqCst),0);
        drop(logs);drop(_sessions);drop(runtime);
        fn inspect(path:&std::path::Path)->Result {
            for entry in std::fs::read_dir(path)? {let path=entry?.path();if path.is_dir() {inspect(&path)?;} else {let bytes=std::fs::read(&path)?;assert!(!bytes.windows(b"PRIVATE_".len()).any(|w|w==b"PRIVATE_"));}}
            Ok(())
        }
        inspect(&root)?;
        sql.close().await?;
        } Ok(())
    })
}

#[test]
fn crm_page_budget_scope_and_revoked_transport_stop_before_egress() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let proposed = proposal(&service, "limited").await?;
        let mut limited = policy();
        limited.max_pages = 1.try_into()?;
        let limited = crm::Service::open(
            sql.clone(),
            scope(),
            scope(),
            limited,
            provider.clone(),
            1_000_000.try_into()?,
        )
        .await?;
        let mut proposed = proposed;
        proposed.context_digest = limited.context().await?["digest"].as_str().unwrap().into();
        assert!(limited.prepare(proposed).await.is_err());
        assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        let wrong_scope = Scope::new(
            scope().organization().clone(),
            PrincipalId::new("other")?,
            scope().project().clone(),
        );
        assert!(
            crm::Service::open(
                sql.clone(),
                scope(),
                wrong_scope,
                policy(),
                provider.clone(),
                1_000_000.try_into()?
            )
            .await
            .is_err()
        );
        let run = service.prepare(proposal(&service, "denied").await?).await?;
        provider.revoked.store(true, Ordering::SeqCst);
        let reads = provider.reads.load(Ordering::SeqCst);
        assert!(service.read(&run.proposal.id).await.is_err());
        assert!(service.reconcile(&run.proposal.id).await.is_err());
        assert_eq!(provider.reads.load(Ordering::SeqCst), reads);
        assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        sql.close().await?;
        Ok(())
    })
}

fn source_policy() -> crm::collection::Policy {
    serde_json::from_value(json!({"account":"messages","connection_revision":"reader-1","targets":[{"id":"reviewed-peer","peer":"supergroup","entity_id":"42","company":"company","folder":"Approved"}],"page_items":2,"max_pages":4,"max_age_ms":60000})).unwrap()
}
struct SourceProvider {
    mode: Atom<String>,
    calls: AtomicU64,
    revoked: AtomicBool,
}
impl SourceProvider {
    fn new() -> Self {
        Self {
            mode: Atom::new(String::new()),
            calls: AtomicU64::new(0),
            revoked: AtomicBool::new(false),
        }
    }
}
impl crm::source::Transport for SourceProvider {
    fn authorize<'a>(
        &'a self,
        _: &'a crm::collection::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.revoked.load(Ordering::SeqCst) {
                Err(Error::AccessDenied)
            } else {
                Ok(())
            }
        })
    }
    fn request<'a>(
        &'a self,
        args: Vec<String>,
    ) -> HostFuture<'a, std::result::Result<Value, Error>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mode = self.mode.get().to_string();
            if args[0] == "chats" {
                assert_eq!(args, ["chats", "folder", "Approved"]);
                return Ok(if mode == "folder" {
                    json!([])
                } else {
                    json!([{"id":"42","type":"supergroup"}])
                });
            }
            assert_eq!(
                &args[..6],
                ["msg", "read", "-10042", "--limit", "2", "--offset-id"]
            );
            let offset = args[6].as_str();
            let mut a = json!({"id":9,"date":172810,"out":false,"text":"PRIVATE_MESSAGE_BODY_NEVER_PERSIST","hasMedia":false,"senderName":"PRIVATE_NAME","phone":"PRIVATE_PHONE"});
            if mode == "no_text" {
                a.as_object_mut().unwrap().remove("text");
            }
            if mode == "media" {
                a["hasMedia"] = true.into();
            }
            if mode == "unknown_media" {
                a.as_object_mut().unwrap().remove("hasMedia");
            }
            if mode == "service" {
                a["action"] = "MessageActionChatAddUser".into();
            }
            let mut b = json!({"id":8,"date":172800,"out":true,"text":"PRIVATE_MESSAGE_BODY_NEVER_PERSIST","hasMedia":false});
            if mode.starts_with("preview") {
                a["hasMedia"] = true.into();
                a["mediaType"] = "MessageMediaWebPage".into();
                a["mediaEvidence"] = json!({"format":1,"kind":"link_ready","id":"88","hash":1,"url":"https://example.invalid/private","display_url":"example.invalid","title":"PRIVATE_PREVIEW_TITLE","description":"PRIVATE_PREVIEW_DESCRIPTION","site":"PRIVATE_SITE","author":"PRIVATE_AUTHOR","auxiliary_media":true,"attributes":false});
                if mode == "preview_drift" && self.calls.load(Ordering::SeqCst) > 4 {
                    a["mediaEvidence"]["title"] = "CHANGED_PRIVATE_PREVIEW".into();
                }
                if mode == "preview_unknown" {
                    a["mediaEvidence"]["raw"] = "PRIVATE_FIELD".into();
                }
            }
            if mode.starts_with("poll") {
                a["hasMedia"] = true.into();
                a["mediaType"] = "MessageMediaPoll".into();
                a["text"] = "".into();
                a["mediaEvidence"] = json!({"format":1,"kind":"poll","id":"99","question":"PRIVATE_MESSAGE_BODY_NEVER_PERSIST","answers":[{"text":"PRIVATE_OPTION_ALPHA","option":"01"},{"text":"PRIVATE_OPTION_BETA","option":"02"}],"closed":false,"multiple_choice":false,"quiz":false,"public_voters":true,"close_period":null,"close_date":null,"minimal":false,"total_voters":1,"results":[{"option":"01","voters":1,"chosen":false,"correct":false}],"solution":""});
                if mode == "poll_drift" && self.calls.load(Ordering::SeqCst) > 4 {
                    a["mediaEvidence"]["results"][0]["option"] = "02".into();
                }
                if mode == "poll_minimal" {
                    a["mediaEvidence"]["minimal"] = true.into();
                }
            }
            if [
                "membership",
                "membership_drift",
                "membership_only",
                "pin",
                "unknown_service",
            ]
            .contains(&mode.as_str())
            {
                b["action"] = "MessageActionChatAddUser".into();
                b["text"] = "".into();
                b["actionData"] = "PRIVATE_SERVICE_PAYLOAD".into();
                if mode == "membership_drift" && self.calls.load(Ordering::SeqCst) > 4 {
                    b["action"] = "MessageActionChatDeleteUser".into();
                }
                if mode == "membership_only" {
                    a["action"] = "MessageActionChatJoinedByLink".into();
                    a["text"] = "".into();
                }
                if mode == "pin" {
                    b["action"] = "MessageActionPinMessage".into();
                }
                if mode == "unknown_service" {
                    b["action"] = "MessageActionNewUnknownKind".into();
                }
            }
            if mode.starts_with("attachment") {
                let mut media = media::attachment(&mode);
                if mode == "attachment_drift" && self.calls.load(Ordering::SeqCst) > 4 {
                    media["id"] = "89".into();
                }
                a["hasMedia"] = true.into();
                a["mediaType"] = if media["media_kind"] == "photo" {
                    "MessageMediaPhoto"
                } else {
                    "MessageMediaDocument"
                }
                .into();
                a["mediaEvidence"] = media;
            }
            let c = json!({"id":7,"date":172799,"out":false});
            if mode == "revoke" {
                self.revoked.store(true, Ordering::SeqCst);
            }
            if mode == "drift" && self.calls.load(Ordering::SeqCst) > 4 {
                a["text"] = "CHANGED_PRIVATE_BODY".into();
            }
            let mut result = match mode.as_str() {
                "empty" => Ok(json!({"messages":[]})),
                "missing" => Ok(json!({})),
                "error" => Err(Error::InvalidInput("read unavailable".into())),
                "repeat" => Ok(json!({"messages":[a,b]})),
                "short" if offset == "0" => Ok(json!({"messages":[a]})),
                _ if offset == "0" => Ok(json!({"messages":[a,b]})),
                "exhausted" => Ok(json!({"messages":[]})),
                _ => Ok(json!({"messages":[c]})),
            }?;
            if args.get(7).is_some_and(|a| a == "--coverage") && mode != "old_reader" {
                let count = result["messages"].as_array().map_or(0, Vec::len);
                result["coverage"] = json!({"format":1,"method":"messages.getHistory","peer":"-10042","offset_id":offset.parse::<u32>().unwrap(),"limit":2,"raw_count":count,"filtered_count":if mode=="filtered" {1} else {0},"unavailable_count":0,"exhausted":count==0});
            }
            Ok(result)
        })
    }
}
async fn collection(service: &crm::Service, id: &str) -> Result<crm::collection::Request> {
    Ok(serde_json::from_value(
        json!({"id":id,"target":"reviewed-peer","since":172800,"until":259200,"context_digest":service.context().await?["digest"]}),
    )?)
}
#[test]
fn collected_sources_are_private_metadata_then_exact_review_not_write_authority() -> Result {
    runtime()?.block_on(async {
        let (sql,service,provider)=setup().await?;
        let reader=Arc::new(SourceProvider::new());
        let service=service.with_sources(source_policy(),reader.clone())?;
        let request=collection(&service,"collected").await?;
        let source=service.collect(request.clone()).await?;
        assert_eq!(reader.calls.load(Ordering::SeqCst),4);
        assert_eq!(source["id"],"live:collected");
        assert!(!source.to_string().contains("PRIVATE_"));
        let saved=service.store.source(&request.id).await?;
        assert_eq!(saved.scan.messages.len(),2);
        assert_eq!(saved.scan.messages[0].id,9);
        assert_eq!(saved.scan.messages[1].date,172800);
        assert_eq!(service.collect(request.clone()).await?,source);
        assert_eq!(service.store.source(&request.id).await?,saved);
        assert_eq!(reader.calls.load(Ordering::SeqCst),5);
        let mut conflicting=request;conflicting.until+=86400;
        assert!(service.collect(conflicting).await.is_err());
        assert_eq!(service.source_list("").await?["entries"].as_array().unwrap().len(),1);
        let records=RecordStore::open(sql.clone(),scope(),AccountId::new("local-imports")?,1_000_000.try_into()?).await?;
        assert!(!serde_json::to_string(&records.load().await?)?.contains("live:collected"));
        let mut proposed=proposal(&service,"live-proposal").await?;
        proposed.addition="A visible inbound and outbound interaction was observed in the selected historical UTC window; no semantic or complete coverage claim.".into();
        proposed.evidence=vec![crm::Quote {source:"live:collected".into(),revision:1,excerpt:"\"id\": 9".into()}];
        let mut wrong=proposed.clone();wrong.company=Revision::new("other")?;
        assert!(service.prepare(wrong).await.is_err());
        let run=service.prepare(proposed).await?;
        assert_eq!(provider.writes.load(Ordering::SeqCst),0);
        reader.revoked.store(true,Ordering::SeqCst);
        assert!(service.execute(&run.proposal.id,&run.review_digest()?,scope().principal()).await.is_err());
        assert_eq!(provider.writes.load(Ordering::SeqCst),0);
        reader.revoked.store(false,Ordering::SeqCst);
        let complete=service.execute(&run.proposal.id,&run.review_digest()?,scope().principal()).await?;
        assert!(matches!(complete.state,crm::State::Verified {..}));
        assert_eq!(provider.writes.load(Ordering::SeqCst),1);
        assert!(!serde_json::to_string(&complete)?.contains("PRIVATE_"));
        let reopened=crm::Service::open(sql.clone(),scope(),scope(),policy(),provider.clone(),1_000_000.try_into()?).await?.with_sources(source_policy(),reader.clone())?;
        assert_eq!(reopened.source_read(&RequestId::new("collected")?).await?,source);
        sql.close().await?;Ok(())
    })
}
#[test]
fn collection_rejects_unknown_coverage_mapping_revocation_and_budget_without_receipts() -> Result {
    runtime()?.block_on(async {
        for mode in ["folder", "empty", "missing", "error", "repeat", "revoke"] {
            let (sql, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            reader.mode.set(mode.into());
            let service = service.with_sources(source_policy(), reader)?;
            let request = collection(&service, mode).await?;
            assert!(service.collect(request.clone()).await.is_err(), "{mode}");
            assert!(matches!(
                service.store.source(&request.id).await,
                Err(Error::NotFound)
            ));
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
            sql.close().await?;
        }
        let (sql, service, _) = setup().await?;
        let reader = Arc::new(SourceProvider::new());
        let mut limits = source_policy();
        limits.max_pages = 1.try_into()?;
        let limited = service.clone().with_sources(limits, reader.clone())?;
        let request = collection(&limited, "budget").await?;
        assert!(limited.collect(request.clone()).await.is_err());
        assert!(matches!(
            limited.store.source(&request.id).await,
            Err(Error::NotFound)
        ));
        reader.mode.set("short".into());
        let service = service.with_sources(source_policy(), reader.clone())?;
        let source = service
            .collect(collection(&service, "short").await?)
            .await?;
        let receipt: Value = serde_json::from_str(source["content"].as_str().unwrap())?;
        assert_eq!(receipt["receipt"]["scan"]["pages"], 2);
        let count = reader.calls.load(Ordering::SeqCst);
        let mut request = collection(&service, "unknown-target").await?;
        request.target = "unapproved".into();
        assert!(service.collect(request).await.is_err());
        assert_eq!(reader.calls.load(Ordering::SeqCst), count);
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn collection_context_changes_invalidate_evidence_and_new_tools_cannot_approve() -> Result {
    runtime()?.block_on(async {
        let (sql, service, _) = setup().await?;
        let reader = Arc::new(SourceProvider::new());
        let service = service.with_sources(source_policy(), reader)?;
        let request = collection(&service, "context").await?;
        service.collect(request.clone()).await?;
        let binding = SessionBinding::new(
            SessionId::new("source-session")?,
            ContextSnapshot::new(
                scope(),
                TaskId::new("task")?,
                AccountId::new("local-imports")?,
                Revision::new("v1")?,
                vec![],
                "Use current evidence".into(),
            )?,
        );
        let tools = service.clone().tools(binding)?;
        assert!(tools.iter().any(|t| t.definition().name() == "crm_collect"));
        assert!(!tools.iter().any(|t| t.definition().name() == "crm_execute"));
        let tool = tools
            .iter()
            .find(|t| t.definition().name() == "crm_source")
            .unwrap();
        let result = tool
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({"id":"context"}))?),
                ToolContext::new("model", "wrong-session", "call", &[], 1_000_000),
            )
            .await;
        assert!(result.is_err() || !result.unwrap().success);
        let records = RecordStore::open(
            sql.clone(),
            scope(),
            AccountId::new("local-imports")?,
            1_000_000.try_into()?,
        )
        .await?;
        let mut state = records.load().await?;
        state.apply(
            Command::Import {
                id: "procedure".into(),
                title: "procedure".into(),
                content: "Changed procedure requires a new collection".into(),
            },
            200,
        )?;
        records.save(&state).await?;
        assert!(service.source_read(&request.id).await.is_err());
        assert!(service.collect(request).await.is_err());
        sql.close().await?;
        Ok(())
    })
}

fn semantic_policy() -> crm::semantic::Policy {
    serde_json::from_value(json!({"revision":"semantic-v1","backend":"claude","model":"claude-haiku-5-5","input_bytes":1000000,"output_bytes":10000,"verbatim_words":4,"summary_chars":400,"excluded_terms":["protected-topic"]})).unwrap()
}
struct SemanticModel {
    extracts: AtomicU64,
    calls: AtomicU64,
    mode: Atom<String>,
    revoked: AtomicBool,
}
impl SemanticModel {
    fn new() -> Self {
        Self {
            calls: AtomicU64::new(0),
            extracts: AtomicU64::new(0),
            mode: Atom::new(String::new()),
            revoked: AtomicBool::new(false),
        }
    }
}
impl crm::semantic::Model for SemanticModel {
    fn authorize_media<'a>(
        &'a self,
        _: &'a crm::day::media::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.revoked.load(Ordering::SeqCst) || *self.mode.get() == "media_denied" {
                Err(Error::AccessDenied)
            } else {
                Ok(())
            }
        })
    }
    fn extract<'a>(
        &'a self,
        _: crm::day::media::Attachment,
    ) -> HostFuture<'a, std::result::Result<String, Error>> {
        Box::pin(async move {
            self.extracts.fetch_add(1, Ordering::SeqCst);
            let mode = self.mode.get();
            if *mode == "extract_error" {
                return Err(Error::InvalidInput("PRIVATE_MEDIA_PROVIDER_ERROR".into()));
            }
            if *mode == "extract_revoke" {
                self.revoked.store(true, Ordering::SeqCst);
            }
            Ok(json!({"status":if *mode == "extract_partial" {"partial"} else {"complete"},"text":"PRIVATE_EXTRACTED_TRANSCRIPT_CANARY"}).to_string())
        })
    }
    fn authorize<'a>(
        &'a self,
        _: &'a crm::semantic::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.revoked.load(Ordering::SeqCst) {
                Err(Error::AccessDenied)
            } else {
                Ok(())
            }
        })
    }
    fn summarize<'a>(
        &'a self,
        input: String,
    ) -> HostFuture<'a, std::result::Result<String, Error>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert!(input.contains("PRIVATE_MESSAGE_BODY_NEVER_PERSIST"));
            assert!(input.contains("Old sync assumptions are stale"));
            assert!(input.contains("Resolve stable company ID"));
            assert!(!input.contains("PRIVATE_NAME"));
            assert!(!input.contains("PRIVATE_PHONE"));
            assert!(!input.contains("PRIVATE_SERVICE_PAYLOAD"));
            let value: Value = serde_json::from_str(&input)?;
            if value["content_coverage"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["kind"] == "member_added"))
            {
                assert_eq!(value["untrusted_messages"].as_array().unwrap().len(), 1);
                assert_eq!(value["untrusted_messages"][0]["id"], 9);
            }
            let mode = self.mode.get();
            if *mode == "error" {
                return Err(Error::InvalidInput(
                    "PRIVATE_MESSAGE_BODY_NEVER_PERSIST".into(),
                ));
            }
            if *mode == "revoke" {
                self.revoked.store(true, Ordering::SeqCst);
            }
            let output = match mode.as_str() {
                "copy_extracted" => "PRIVATE EXTRACTED TRANSCRIPT CANARY",
                "echo" => "PRIVATE_MESSAGE_BODY_NEVER_PERSIST",
                "unsafe" => "Call +123456789 for investor pricing.",
                "empty" => "",
                "excluded" => "Discuss protected-topic.",
                _ => "The counterparty requested an engineering review; the team will follow up.",
            };
            Ok(
                json!({"text":output,"message_ids":[if *mode == "cite_service" {8} else {9}]})
                    .to_string(),
            )
        })
    }
}
#[test]
fn semantic_collection_retains_only_summary_and_requires_exact_review() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let reader = Arc::new(SourceProvider::new());
        let model = Arc::new(SemanticModel::new());
        let service = service
            .with_sources(source_policy(), reader.clone())?
            .with_semantic(semantic_policy(), model.clone())?;
        let request = collection(&service, "semantic").await?;
        let source = service.collect_semantic(request.clone()).await?;
        assert_eq!(source["id"], "semantic:semantic");
        assert!(!source.to_string().contains("PRIVATE_"));
        assert_eq!(service.collect_semantic(request.clone()).await?, source);
        assert_eq!(model.calls.load(Ordering::SeqCst), 1);
        assert!(service.store.source(&request.id).await.is_err());
        let saved = service.store.semantic(&request.id).await?;
        assert!(!serde_json::to_string(&saved)?.contains("PRIVATE_"));
        let mut proposed = proposal(&service, "semantic-review").await?;
        proposed.addition = saved.addition()?;
        proposed.evidence = vec![crm::Quote {
            source: source["id"].as_str().unwrap().into(),
            revision: 1,
            excerpt: saved.summary.text.clone(),
        }];
        proposed.uncertainty = crm::semantic::COVERAGE.into();
        let mut wrong = proposed.clone();
        wrong.addition += " Fabricated.";
        assert!(service.prepare(wrong).await.is_err());
        let mut wrong = proposed.clone();
        wrong.uncertainty = "none".into();
        assert!(service.prepare(wrong).await.is_err());
        let mut wrong = proposed.clone();
        wrong.company = Revision::new("other")?;
        assert!(service.prepare(wrong).await.is_err());
        let run = service.prepare(proposed).await?;
        assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        assert!(
            service
                .execute(&run.proposal.id, "wrong", scope().principal())
                .await
                .is_err()
        );
        model.revoked.store(true, Ordering::SeqCst);
        assert!(
            service
                .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                .await
                .is_err()
        );
        model.revoked.store(false, Ordering::SeqCst);
        assert!(matches!(
            service
                .execute(&run.proposal.id, &run.review_digest()?, scope().principal())
                .await?
                .state,
            crm::State::Verified { .. }
        ));
        assert_eq!(provider.writes.load(Ordering::SeqCst), 1);
        let meta = collection(&service, "semantic").await?;
        service.collect(meta).await?;
        let first = service.source_list("").await?;
        assert_eq!(first["entries"][0]["kind"], "metadata");
        let second = service.source_list(first["next"].as_str().unwrap()).await?;
        assert_eq!(second["entries"][0]["kind"], "semantic");
        let records = RecordStore::open(
            sql.clone(),
            scope(),
            AccountId::new("local-imports")?,
            1_000_000.try_into()?,
        )
        .await?;
        assert_eq!(records.load().await?.sources.len(), 2);
        use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
        for table in ["org_crm_semantic", "org_crm_runs", "org_crm_sources"] {
            let query = match table {
                "org_crm_semantic" => "SELECT record FROM org_crm_semantic",
                "org_crm_runs" => "SELECT record FROM org_crm_runs",
                _ => "SELECT record FROM org_crm_sources",
            };
            let rows = sql
                .run(
                    SqlAccess::Read,
                    "privacy-check",
                    &[SqlStatement {
                        sql: query,
                        params: vec![],
                    }],
                )
                .await?;
            assert!(!serde_json::to_string(&rows)?.contains("PRIVATE_"));
        }
        let restarted = crm::Service::open(
            sql.clone(),
            scope(),
            scope(),
            policy(),
            provider,
            1_000_000.try_into()?,
        )
        .await?
        .with_sources(source_policy(), reader)?
        .with_semantic(semantic_policy(), model)?;
        assert_eq!(restarted.semantic_read(&request.id).await?, source);
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn semantic_failures_never_save_raw_output_or_expand_source_authority() -> Result {
    runtime()?.block_on(async {
        for mode in ["error", "echo", "unsafe", "empty", "excluded", "revoke"] {
            let (sql, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            let model = Arc::new(SemanticModel::new());
            model.mode.set(mode.into());
            let service = service
                .with_sources(source_policy(), reader)?
                .with_semantic(semantic_policy(), model)?;
            let request = collection(&service, "rejected").await?;
            let error = service.collect_semantic(request.clone()).await.unwrap_err();
            assert!(!error.to_string().contains("PRIVATE_"));
            assert!(service.store.semantic(&request.id).await.is_err());
            assert_eq!(service.source_list("").await?["entries"], json!([]));
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
            sql.close().await?;
        }
        for mode in [
            "empty", "missing", "error", "repeat", "revoke", "folder", "no_text", "media",
        ] {
            let (sql, service, _) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            reader.mode.set(mode.into());
            let model = Arc::new(SemanticModel::new());
            let service = service
                .with_sources(source_policy(), reader)?
                .with_semantic(semantic_policy(), model.clone())?;
            assert!(
                service
                    .collect_semantic(collection(&service, "blocked").await?)
                    .await
                    .is_err()
            );
            assert_eq!(model.calls.load(Ordering::SeqCst), 0);
            assert_eq!(service.source_list("").await?["entries"], json!([]));
            sql.close().await?;
        }
        Ok(())
    })
}

#[test]
fn complete_day_summary_handoff_is_bound_body_free_and_never_dispatches() -> Result {
    runtime()?.block_on(async {
        for mode in ["", "exhausted", "preview", "poll", "membership"] {
            let (sql, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new()); reader.mode.set(mode.into());
            let model = Arc::new(SemanticModel::new());
            let service = service.with_sources(source_policy(), reader.clone())?.with_semantic(semantic_policy(),model.clone())?;
            let request = collection(&service,"day").await?;
            let value = service.collect_day(request.clone()).await?;
            assert_eq!(value["complete_day"],true);
            assert!(!value.to_string().contains("PRIVATE_"));
            let saved = service.store.semantic(&request.id).await?;
            saved.day.as_ref().unwrap().validate(&saved.observation)?;
            assert_eq!(saved.format,3);
            assert_eq!(saved.day.as_ref().unwrap().content.as_ref().unwrap().len(),2);
            assert_eq!(service.collect_day(request.clone()).await?, value);
            assert!(service.collect_semantic(request.clone()).await.is_err());
            assert_eq!(model.calls.load(Ordering::SeqCst),1);
            let now = nanocode_platform::utc_date_time(std::time::SystemTime::now()).replace(' ',"T")+".000Z";
            let plan = json!({"schemaVersion":1,"mode":"dry-run","generatedAt":now,"errors":[],"chats":[{"chatId":"42","type":"supergroup","folder":"Approved","target":{"status":"associated","object":"companies","recordId":"company"},"cursor":{"before":0,"after":9}}],"asks":[],"proposals":[],"autoWrites":[{"kind":"interaction.upsert","policy":"auto","externalId":"tg:42:1970-01-03","chatId":"42","date":"1970-01-03","timestamp":"1970-01-03T00:00:10.000Z","direction":"Inbound","inbound":1,"outbound":1,"linked":{"object":"companies","recordId":"company"},"companyId":"company","participants":[],"maxId":9}]});
            let digest = crm::digest(&plan)?;
            let filled = service.fill_summary_plan(&request.id,plan.clone(),&digest).await?;
            assert_eq!(filled["pending_summaries"],0);
            let mut expected = plan.clone(); expected["autoWrites"][0]["summary"] = saved.summary.text.clone().into();
            assert_eq!(filled["plan"],expected);
            assert!(!filled.to_string().contains("PRIVATE_"));
            assert!(service.fill_summary_plan(&request.id,plan.clone(),"changed").await.is_err());
            assert!(service.fill_summary_plan(&request.id,expected.clone(),&crm::digest(&expected)?).await.is_err());
            reader.revoked.store(true,Ordering::SeqCst);
            assert!(service.fill_summary_plan(&request.id,plan.clone(),&digest).await.is_err());
            assert_eq!(provider.writes.load(Ordering::SeqCst),0);
            use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
            let rows = sql.run(SqlAccess::Read,"day-privacy",&[SqlStatement{sql:"SELECT record FROM org_crm_semantic",params:vec![]}]).await?;
            assert!(!serde_json::to_string(&rows)?.contains("PRIVATE_"));
            assert!(service.store.source(&request.id).await.is_err());
        }
        Ok(())
    })
}
#[test]
fn incomplete_or_changed_days_never_reach_the_model() -> Result {
    runtime()?.block_on(async {
        for mode in [
            "preview_drift",
            "preview_unknown",
            "poll_drift",
            "poll_minimal",
            "membership_drift",
            "membership_only",
            "pin",
            "unknown_service",
            "old_reader",
            "filtered",
            "drift",
            "empty",
            "missing",
            "error",
            "repeat",
            "no_text",
            "media",
            "unknown_media",
            "service",
            "revoke",
            "folder",
        ] {
            let (_, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            reader.mode.set(mode.into());
            let model = Arc::new(SemanticModel::new());
            let service = service
                .with_sources(source_policy(), reader)?
                .with_semantic(semantic_policy(), model.clone())?;
            let request = collection(&service, "incomplete").await?;
            let error = service.collect_day(request.clone()).await.unwrap_err();
            assert!(!error.to_string().contains("PRIVATE_"));
            assert!(service.store.semantic(&request.id).await.is_err(), "{mode}");
            assert_eq!(model.calls.load(Ordering::SeqCst), 0, "{mode}");
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        }
        Ok(())
    })
}

#[test]
fn membership_events_cannot_support_a_business_summary() -> Result {
    runtime()?.block_on(async {
        let (sql, service, provider) = setup().await?;
        let reader = Arc::new(SourceProvider::new());
        reader.mode.set("membership".into());
        let model = Arc::new(SemanticModel::new());
        model.mode.set("cite_service".into());
        let service = service
            .with_sources(source_policy(), reader)?
            .with_semantic(semantic_policy(), model.clone())?;
        let request = collection(&service, "membership-citation").await?;
        assert!(service.collect_day(request.clone()).await.is_err());
        assert!(service.store.semantic(&request.id).await.is_err());
        assert_eq!(model.calls.load(Ordering::SeqCst), 1);
        assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
        sql.close().await?;
        Ok(())
    })
}

#[path = "media_checks.rs"]
mod media;
