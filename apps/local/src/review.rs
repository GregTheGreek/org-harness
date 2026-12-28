use crate::{
    Result, hand, history_import, operator, run,
    service::{self, Policy},
};
#[cfg(test)]
use nanocode::{ClaudeClient, ClaudeModel};
use nanocode::{PromptRequest, gates};
use nanocode_store_sqlite::Sqlite;
use remorse::memory::review::{INSTRUCTIONS, ReviewRequests, ReviewTools};
use remorse::{
    AccountId, ContextSnapshot, Error, PrincipalId, Revision, SessionBinding, SessionId, TaskId,
    memory::{MemoryLimits, MemorySpace, MemoryStore, MemoryTools},
    organization::OrganizationStore,
    records::{
        Command, MemoryReviewStatus, RecordStore, ReviewPermit, ScopeRecords,
        learning_tools_for_review,
    },
};
#[cfg(test)]
use serde_json::{Value, json};
use std::{
    num::{NonZeroU64, NonZeroUsize},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

pub struct Config {
    model: operator::Config,
    member: PrincipalId,
    interval_ms: NonZeroU64,
    recheck_ms: NonZeroU64,
    max_reviews: NonZeroU64,
    import_history: bool,
}
pub struct Status {
    member: PrincipalId,
    remaining: AtomicU64,
    start_failed: AtomicBool,
    history_enabled: bool,
    history_failed: AtomicBool,
}
impl Status {
    pub fn member(&self) -> &PrincipalId {
        &self.member
    }
    pub fn remaining(&self) -> u64 {
        self.remaining.load(Ordering::SeqCst)
    }
    pub fn start_failed(&self) -> bool {
        self.start_failed.load(Ordering::SeqCst)
    }
    pub fn history_enabled(&self) -> bool {
        self.history_enabled
    }
    pub fn history_failed(&self) -> bool {
        self.history_failed.load(Ordering::SeqCst)
    }
}
impl Config {
    pub fn from_env() -> Result<Self> {
        crate::backend::authorize("AUTOREVIEW_AUTHORIZE", true)?;
        let config = Self {
            model: operator::Config::from_env()?,
            member: PrincipalId::new(std::env::var("AUTOREVIEW_MEMBER")?)?,
            interval_ms: std::env::var("AUTOREVIEW_INTERVAL_MS")?.parse()?,
            recheck_ms: std::env::var("AUTOREVIEW_RECHECK_MS")?.parse()?,
            max_reviews: std::env::var("AUTOREVIEW_MAX_REVIEWS_PER_PROCESS")?.parse()?,
            import_history: match std::env::var("AUTOREVIEW_IMPORT_HISTORY") {
                Ok(value) if value == "retained-member-operator-prompts" => true,
                Err(std::env::VarError::NotPresent) => false,
                _ => return Err("unset AUTOREVIEW_IMPORT_HISTORY, or set it to retained-member-operator-prompts to copy retained foreground prompts into private review sources".into()),
            },
        };
        for ms in [
            config.interval_ms,
            config.recheck_ms,
            config.model.timeout_ms,
        ] {
            std::time::Instant::now()
                .checked_add(Duration::from_millis(ms.get()))
                .ok_or("review duration exceeds host clock range")?;
            i64::try_from(ms.get())?;
        }
        Ok(config)
    }
}

pub async fn launch(
    root: &Path,
    policy: Policy,
    sql: Arc<Sqlite>,
    config: Config,
) -> Result<Arc<Status>> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let scope = directory
        .load()
        .await?
        .access(&config.member)?
        .scope()
        .clone();
    let store = RecordStore::open(
        sql.clone(),
        scope,
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    recover(&store, policy.request_timeout_ms).await?;
    eprintln!(
        "Automatic memory review enabled for member {}: at most {} reviews in this process, one per {} ms; previously reviewed sources may be revisited after {} ms. Each review has separate request and time limits, not a dollar cap. Selected local sources and accessible memory may be sent to the explicitly configured provider.",
        config.member.as_str(),
        config.max_reviews,
        config.interval_ms,
        config.recheck_ms
    );
    if config.import_history {
        eprintln!(
            "History import enabled for this member: retained foreground operator prompts may be copied into private review sources and sent to the explicitly configured provider by the reviewer. Assistant replies, unrecognized sessions, and compacted-away history are not covered."
        );
    }
    let root = root.to_owned();
    let status = Arc::new(Status {
        member: config.member.clone(),
        remaining: AtomicU64::new(config.max_reviews.get()),
        start_failed: AtomicBool::new(false),
        history_enabled: config.import_history,
        history_failed: AtomicBool::new(false),
    });
    let task_status = status.clone();
    nanocode_executor::spawn(async move {
        let mut used = 0u64;
        let mut rotation = history_import::Rotation::default();
        loop {
            if used >= config.max_reviews.get() {
                eprintln!("automatic memory review stopped: process review limit reached");
                return;
            }
            if config.import_history {
                match history_import::scan_next(
                    &root,
                    &policy,
                    sql.clone(),
                    &config.member,
                    &mut rotation,
                )
                .await
                {
                    Ok(()) => task_status.history_failed.store(false, Ordering::SeqCst),
                    Err(error) => {
                        task_status.history_failed.store(true, Ordering::SeqCst);
                        eprintln!("automatic history import incomplete: {error}");
                    }
                }
            }
            match process_one(&root, &policy, sql.clone(), &config, config.model.client()).await {
                Ok(true) => {
                    task_status.start_failed.store(false, Ordering::SeqCst);
                    used += 1;
                    task_status
                        .remaining
                        .store(config.max_reviews.get() - used, Ordering::SeqCst);
                }
                Ok(false) => {
                    task_status.start_failed.store(false, Ordering::SeqCst);
                }
                Err(error) => {
                    task_status.start_failed.store(true, Ordering::SeqCst);
                    eprintln!("automatic memory review could not start: {error}");
                }
            }
            nanocode_executor::sleep(Duration::from_millis(config.interval_ms.get())).await;
        }
    });
    Ok(status)
}

pub(crate) async fn recover(store: &RecordStore, timeout: NonZeroU64) -> Result<()> {
    let state = store.load().await?;
    for (source, review) in &state.reviews {
        if matches!(review.status, MemoryReviewStatus::Running) {
            update(store, Command::InterruptMemoryReview {
                source: source.clone(), attempt: review.attempt.clone(),
                reason: "The process ended before this review was confirmed. Inspect its proposals before explicitly retrying.".into(),
            }, timeout).await?;
        }
    }
    Ok(())
}

fn due(state: &ScopeRecords, now: i64, recheck: i64) -> Result<Option<(String, u64)>> {
    Ok(remorse::memory::review::due(
        state,
        now,
        u64::try_from(recheck)?.try_into()?,
    )?)
}

async fn update(store: &RecordStore, command: Command, timeout: NonZeroU64) -> Result<()> {
    nanocode_platform::timeout(Duration::from_millis(timeout.get()), async {
        loop {
            let mut state = store.load().await?;
            state.apply(command.clone(), service::now()?)?;
            match store.save(&state).await {
                Ok(_) => return Ok(()),
                Err(Error::RevisionConflict) => nanocode_executor::yield_now().await,
                Err(error) => return Err(error.into()),
            }
        }
    })
    .await?
}

async fn process_one(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    config: &Config,
    client: Result<impl Into<crate::backend::Client>>,
) -> Result<bool> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let access = directory.load().await?.access(&config.member)?;
    let scope = access.scope().clone();
    let store = RecordStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let Some((source, revision)) = due(
        &store.load().await?,
        service::now()?,
        i64::try_from(config.recheck_ms.get())?,
    )?
    else {
        return Ok(false);
    };
    let attempt = nanocode_platform::uuid_v4().to_string();
    update(
        &store,
        Command::BeginMemoryReview {
            source: source.clone(),
            source_revision: revision,
            attempt: attempt.clone(),
        },
        policy.request_timeout_ms,
    )
    .await?;
    let permit = ReviewPermit::new(source.clone(), revision, attempt.clone())?;
    let result = match client {
        Ok(client) => {
            run_review(
                root,
                policy,
                sql,
                directory,
                access,
                store.clone(),
                permit,
                client,
                config.model.model.clone(),
                config.model.output_tokens,
                config.model.request_bytes,
                config.model.timeout_ms,
            )
            .await
        }
        Err(error) => Err(error),
    };
    let command = match result {
        Ok(proposal_calls) => Command::FinishMemoryReview {
            source: source.clone(),
            attempt: attempt.clone(),
            proposal_calls,
        },
        Err(error) => {
            eprintln!(
                "automatic memory review incomplete; inspect proposals before retrying: {error}"
            );
            Command::InterruptMemoryReview { source: source.clone(), attempt: attempt.clone(), reason: "Review did not finish and confirm cleanly. Inspect proposed notes before explicitly retrying; provider work or proposals may already have occurred.".into() }
        }
    };
    if let Err(error) = update(&store, command, policy.request_timeout_ms).await {
        eprintln!("automatic memory review could not record completion: {error}");
        let _ = update(&store, Command::InterruptMemoryReview { source, attempt, reason: "Source, membership, or learning settings changed, or completion could not be recorded. Inspect proposals before retrying.".into() }, policy.request_timeout_ms).await;
    }
    Ok(true)
}

struct HandTask(
    nanocode_executor::JoinHandle<
        std::result::Result<(), nanocode_tool_host::embedded::CodeModeHostError>,
    >,
);
impl Drop for HandTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_review(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    directory: OrganizationStore,
    access: remorse::memory::MemoryAccess,
    store: RecordStore,
    permit: ReviewPermit,
    client: impl Into<crate::backend::Client>,
    model: nanocode::ModelSelection,
    output_tokens: std::num::NonZeroU32,
    request_bytes: NonZeroUsize,
    timeout_ms: NonZeroU64,
) -> Result<u64> {
    let scope = access.scope().clone();
    let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
    let binding = SessionBinding::new(
        session.clone(),
        ContextSnapshot::new(
            scope.clone(),
            TaskId::new(session.as_str())?,
            AccountId::new("local-imports")?,
            Revision::new("memory-review-v1")?,
            vec![],
            INSTRUCTIONS.into(),
        )?,
    );
    let memory = MemoryStore::open(sql.clone()).await?.scoped(access);
    let prompt_context = remorse::prompt::HarnessPolicy::new(&binding)?.turn_context(
        Arc::new(crate::context::ContextSource::new(
            directory.clone(),
            store.clone(),
            memory.clone(),
            MemoryLimits {
                page_items: policy.memory_page_items,
                result_bytes: request_bytes,
            },
        )),
        request_bytes,
    );
    let mut tools = MemoryTools::new(
        binding.clone(),
        memory.clone(),
        MemoryLimits {
            page_items: policy.memory_page_items,
            result_bytes: request_bytes,
        },
    )?
    .with_default_space(MemorySpace::organization(&scope))?
    .with_membership(directory.clone())
    .with_recall_context()
    .into_tools();
    tools.extend(learning_tools_for_review(
        binding.clone(),
        store.clone(),
        request_bytes,
        memory,
        directory.clone(),
        permit.clone(),
    )?);
    let control = Arc::new(ReviewTools::new(
        binding.clone(),
        directory,
        store,
        permit,
        request_bytes,
    ));
    tools.extend(control.tools());
    if root.join("operator-runtime").exists() {
        tools.push(control.history_tool(
            sql,
            gates::home_gates(&root.join("operator-runtime")).await?,
            nanocode::log_query::QueryBounds {
                max_rows: policy.memory_page_items.get(),
                max_bytes: u32::try_from(request_bytes.get())?,
                ..nanocode::log_query::QueryBounds::default()
            },
        )?);
    }
    let prompt_context = prompt_context.authorization(control.clone());
    let (sessions, logs) = gates::gate_sessions(
        gates::home_gates(&root.join("review-runtime")).await?,
        Arc::new(gates::ClaudeExtract::new(Vec::new())),
    );
    let hand =
        hand::connect_empty(root, run::policy(timeout_ms.get(), request_bytes.get())?).await?;
    let task = HandTask(hand.task);
    let runtime = client
        .into()
        .with_http_layer(ReviewRequests(control.clone()))
        .compose(
            prompt_context,
            model,
            output_tokens,
            Arc::clone(logs.facts()),
            hand.host,
            tools,
        )
        .await?;
    let result: Result<u64> = match nanocode_platform::timeout(Duration::from_millis(timeout_ms.get()), async {
        let (agent, _events) = runtime.spawn().session_id(session.as_str()).build().await?;
        let request = nanocode_platform::uuid_v4().to_string();
        agent.prompt(PromptRequest::new("Review the authorized source against current memory, propose only useful grounded changes, and finish the review.").request_id(&request)).await?.result().await?;
        agent.flush().await?;
        Ok(control.outcome().await?)
    }).await { Ok(result) => result, Err(error) => Err(error.into()) };
    task.0.abort();
    let shutdown =
        nanocode_platform::timeout(Duration::from_millis(timeout_ms.get()), runtime.shutdown())
            .await;
    drop(runtime);
    drop(sessions);
    drop(logs);
    let count = result?;
    shutdown??;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model;
    use nanocode::claude::transport::{
        HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
    };
    use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
    use remorse::{MemoryId, RequestId, memory::*, records::LearningState};
    use std::{num::NonZeroU32, sync::atomic::Ordering};

    #[derive(Clone, Copy)]
    enum Script {
        Update,
        Empty,
        Unfinished,
        Invalid,
        Context,
    }
    struct Scripted {
        calls: Arc<AtomicU64>,
        script: Script,
    }
    impl HttpTransport for Scripted {
        fn post(
            &self,
            request: HttpRequest,
        ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            let script = self.script;
            Box::pin(async move {
                let body: Value = serde_json::from_str(&request.body)?;
                let wire = body.to_string();
                if !wire.contains("narrow, read-only memory-review worker") {
                    return Err(model::invalid("missing review operating policy"));
                }
                let event = if call == 0 {
                    let code = match script {
                        Script::Update | Script::Unfinished => {
                            let finish = if matches!(script, Script::Update) { "await tools.org_review_finish({result:'proposals'});" } else { "" };
                            format!("const source=await tools.org_review_source({{}}); const hits=await tools.memory_search({{query:'shared-rule'}}); const note=await tools.memory_read({{space:hits.space,id:hits.entries[0].id}}); const proposal=await tools.org_learning_propose({{source:source.untrusted_source.id,source_revision:source.untrusted_source.revision,excerpt:'Always send the short recap.',title:'Follow-up guidance',summary:'Revised team practice',document:'Send the short recap after a meeting.',uncertainty:'One imported source; verify its scope.',target:{{space:hits.space,id:hits.entries[0].id,revision:note.revision}}}}); {finish} text(JSON.stringify({{source,note,proposal}}));")
                        }
                        Script::Context => "const source=await tools.org_review_source({}); const context=await tools.log_query({sql:'SELECT scope,turn_id,prompt,response FROM nanocode_log_turns',params:[]}); await tools.org_review_finish({result:'no_durable_signal'}); text(JSON.stringify({source,context}));".into(),
                        Script::Empty => "const source=await tools.org_review_source({}); const result=await tools.org_review_finish({result:'no_durable_signal'}); text(JSON.stringify({source,result}));".into(),
                        Script::Invalid => "const source=await tools.org_review_source({}); try { await tools.org_learning_propose({source:'not-authorized',source_revision:1,excerpt:'Always send the short recap.',title:'x',summary:'x',document:'x',uncertainty:'x'}); } catch(e) {} try { await tools.org_review_finish({result:'no_durable_signal'}); } catch(e) {} text(JSON.stringify(source));".into(),
                    };
                    model::events(
                        json!({"type":"tool_use","id":"toolu_review","name":"exec","input":{}}),
                        json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                        "tool_use",
                    )
                } else if call == 1 {
                    if !wire.contains("Always send the short recap.")
                        || wire.contains("OTHER_MEMBER_PRIVATE")
                    {
                        return Err(model::invalid("incorrect source coverage"));
                    }
                    if matches!(script, Script::Update | Script::Unfinished)
                        && (!wire.contains("Old team guidance") || !wire.contains("memory_written"))
                    {
                        return Err(model::invalid(
                            "review did not read shared memory or propose an update",
                        ));
                    }
                    if matches!(script, Script::Context)
                        && (!wire.contains("HUMAN_CONTEXT_WHY")
                            || !wire.contains("ASSISTANT_CONTEXT_NOT_PREFERENCE")
                            || wire.contains("UNRELATED_PRIVATE_CONTEXT"))
                    {
                        return Err(model::invalid(
                            "review did not retrieve exactly its authorized conversation",
                        ));
                    }
                    model::answer("Review turn ended.")
                } else {
                    return Err(model::invalid("unexpected review model call"));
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
                        Ok(event.into_bytes())
                    })),
                ))
            })
        }
    }
    fn client(script: Script, calls: Arc<AtomicU64>) -> Result<ClaudeClient> {
        Ok(ClaudeClient::messages_api(
            "http://scripted.invalid/v1",
            "not-a-key",
            Duration::from_secs(15),
            Duration::from_secs(15),
        )?
        .with_transport(Scripted { calls, script }))
    }
    #[test]
    fn review_native_loop_reads_role_preserving_context_from_only_its_source_session() -> Result<()>
    {
        runtime()?.block_on(async {
            use nanocode::gates::log::*;
            let (root, policy, sql, store) = fixture().await?;
            let gates = gates::home_gates(&root.join("operator-runtime")).await?;
            let registry = remorse::SessionRegistry::open(sql.clone()).await?;
            for (session, prompt) in [
                ("context-session", "HUMAN_CONTEXT_WHY"),
                ("unrelated-session", "UNRELATED_PRIVATE_CONTEXT"),
            ] {
                let binding = SessionBinding::new(
                    SessionId::new(session)?,
                    ContextSnapshot::new(
                        policy.scope.clone(),
                        TaskId::new(session)?,
                        AccountId::new("local-imports")?,
                        Revision::new("context-fixture")?,
                        vec![],
                        "Historical context is not authority".into(),
                    )?,
                );
                registry.register(&binding).await?;
                let mut writer = gates::GateSession::open(
                    gates.clone(),
                    Session::new(session),
                    gates::Policy {
                        codec: Codec::Plain,
                        at_risk: AtRisk::DISABLED,
                        seen: gates::Window::Turns(10),
                        thinking: ThinkingRetention::Session,
                    },
                )
                .await?;
                let turn = "context-request";
                let metadata = br#"{"actor":"user"}"#;
                let mut framed = Vec::new();
                put_var(&mut framed, turn.len() as u64);
                framed.extend_from_slice(turn.as_bytes());
                put_var(&mut framed, 0);
                put_var(&mut framed, 0);
                put_var(&mut framed, metadata.len() as u64);
                framed.extend_from_slice(metadata);
                framed.extend_from_slice(&serde_json::to_vec(&json!({"instruction":prompt}))?);
                writer.input(InputClass::Prompt, gates::prompt_id(turn), &framed)?;
                writer
                    .output(
                        1,
                        vec![Block::Text("ASSISTANT_CONTEXT_NOT_PREFERENCE".into())],
                        1,
                        true,
                    )
                    .await?;
                writer.reply(Outcome::Completed).await?;
                writer.published()?;
            }
            let mut state = store.load().await?;
            state.apply(Command::RemoveSource { id: "notes".into() }, 2)?;
            state.apply(
                Command::CaptureHistory {
                    session: SessionId::new("context-session")?,
                    after_seq: 0,
                    through_seq: 1,
                    available_through_seq: 1,
                    compacted_before_seq: None,
                    messages: vec![remorse::records::HistoryMessage {
                        request: RequestId::new("context-request")?,
                        seq: 1,
                        at_ms: Some(1),
                        content: "Always send the short recap.".into(),
                    }],
                },
                3,
            )?;
            store.save(&state).await?;
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql,
                    &config(&policy),
                    Ok(client(Script::Context, calls.clone())?)
                )
                .await?
            );
            let state = store.load().await?;
            assert!(matches!(
                state.reviews["turn-context-request"].status,
                MemoryReviewStatus::Completed {
                    proposal_calls: 0,
                    ..
                }
            ));
            assert!(state.candidates.is_empty());
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            Ok(())
        })
    }

    fn config(policy: &Policy) -> Config {
        Config {
            model: operator::Config {
                model: ClaudeModel::Haiku55.into(),
                requests: NonZeroU64::new(4).unwrap(),
                output_tokens: NonZeroU32::new(128).unwrap(),
                request_bytes: policy.request_bytes,
                timeout_ms: NonZeroU64::new(15_000).unwrap(),
                credentials: crate::backend::Credentials::Claude("not-a-key".into()),
            },
            member: policy.scope.principal().clone(),
            interval_ms: NonZeroU64::new(1_000).unwrap(),
            recheck_ms: NonZeroU64::new(3_600_000).unwrap(),
            max_reviews: NonZeroU64::new(2).unwrap(),
            import_history: false,
        }
    }
    async fn fixture() -> Result<(std::path::PathBuf, Policy, Arc<Sqlite>, RecordStore)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../output/review-test")
            .join(nanocode_platform::uuid_v4().to_string());
        std::fs::create_dir_all(&root)?;
        let sql = Arc::new(Sqlite::open(
            &root.join("remorse.sqlite"),
            nanocode_store_sqlite::Synchronous::Full,
        )?);
        let policy = Policy::local()?;
        let store = RecordStore::open(
            sql.clone(),
            policy.scope.clone(),
            AccountId::new("local-imports")?,
            policy.workspace_bytes,
        )
        .await?;
        let mut state = store.load().await?;
        state.apply(
            Command::Import {
                id: "notes".into(),
                title: "Meeting".into(),
                content: "Always send the short recap.".into(),
            },
            1,
        )?;
        store.save(&state).await?;
        let other_scope = remorse::Scope::new(
            policy.scope.organization().clone(),
            PrincipalId::new("other")?,
            policy.scope.project().clone(),
        );
        let other = RecordStore::open(
            sql.clone(),
            other_scope,
            AccountId::new("local-imports")?,
            policy.workspace_bytes,
        )
        .await?;
        let mut other_state = other.load().await?;
        other_state.apply(
            Command::Import {
                id: "other".into(),
                title: "Private".into(),
                content: "OTHER_MEMBER_PRIVATE".into(),
            },
            1,
        )?;
        other.save(&other_state).await?;
        let memory = MemoryStore::open(sql.clone())
            .await?
            .scoped(MemoryAccess::personal(policy.scope.clone()).with_organization(Access::Write));
        memory
            .commit(&MemoryMutation {
                space: MemorySpace::organization(&policy.scope),
                id: MemoryId::new("shared-rule")?,
                expected: None,
                request: RequestId::new("seed-rule")?,
                at_ms: 1,
                replacement: NoteState::Active {
                    note: Note {
                        title: "shared-rule".into(),
                        summary: "Team practice".into(),
                        document: "Old team guidance".into(),
                        kind: MemoryKind::Procedure,
                        provenance: Provenance::MemberReview {
                            principal: policy.scope.principal().clone(),
                            request: RequestId::new("seed-review")?,
                            evidence: "Reviewed team guidance".into(),
                            uncertainty: "May be outdated".into(),
                        },
                    },
                },
            })
            .await?;
        Ok((root, policy, sql, store))
    }
    fn runtime() -> Result<nanocode_executor::Runtime> {
        Ok(nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?)
    }

    #[test]
    fn periodic_review_uses_real_runtime_and_proposes_existing_shared_revision_without_writing_it()
    -> Result<()> {
        runtime()?.block_on(async {
            let (root, policy, sql, store) = fixture().await?;
            let config = config(&policy);
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql.clone(),
                    &config,
                    Ok(client(Script::Update, calls.clone())?)
                )
                .await?
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            let state = store.load().await?;
            assert_eq!(state.format, 3);
            let MemoryReviewStatus::Completed {
                finished_at_ms,
                proposal_calls,
            } = state.reviews["notes"].status
            else {
                panic!("review did not complete")
            };
            assert_eq!(proposal_calls, 1);
            let candidate = state.candidates.values().next().unwrap();
            assert!(matches!(candidate.state, LearningState::Proposed));
            assert_eq!(
                candidate.target.as_ref().unwrap().id,
                MemoryId::new("shared-rule")?
            );
            assert_eq!(candidate.target.as_ref().unwrap().revision.get(), 1);
            let memory = MemoryStore::open(sql.clone()).await?.scoped(
                MemoryAccess::personal(policy.scope.clone()).with_organization(Access::Read),
            );
            let record = memory
                .read(
                    &MemorySpace::organization(&policy.scope),
                    &MemoryId::new("shared-rule")?,
                )
                .await?;
            assert_eq!(record.revision.get(), 1);
            assert_eq!(record.note()?.document, "Old team guidance");
            assert!(due(&state, finished_at_ms + 3_599_999, 3_600_000)?.is_none());
            assert_eq!(
                due(&state, finished_at_ms + 3_600_000, 3_600_000)?
                    .unwrap()
                    .0,
                "notes"
            );
            let no_calls = Arc::new(AtomicU64::new(0));
            assert!(
                !process_one(
                    &root,
                    &policy,
                    sql,
                    &config,
                    Ok(client(Script::Empty, no_calls.clone())?)
                )
                .await?
            );
            assert_eq!(no_calls.load(Ordering::SeqCst), 0);
            Ok(())
        })
    }

    #[test]
    fn incomplete_review_is_not_replayed_until_explicit_reset_and_checked_empty_is_distinct()
    -> Result<()> {
        runtime()?.block_on(async {
            let (root, policy, sql, store) = fixture().await?;
            let config = config(&policy);
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql.clone(),
                    &config,
                    Ok(client(Script::Unfinished, calls.clone())?)
                )
                .await?
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            let mut state = store.load().await?;
            assert!(matches!(
                state.reviews["notes"].status,
                MemoryReviewStatus::Incomplete { .. }
            ));
            assert_eq!(state.candidates.len(), 1);
            let skipped = Arc::new(AtomicU64::new(0));
            assert!(
                !process_one(
                    &root,
                    &policy,
                    sql.clone(),
                    &config,
                    Ok(client(Script::Empty, skipped.clone())?)
                )
                .await?
            );
            assert_eq!(skipped.load(Ordering::SeqCst), 0);
            state.apply(
                Command::ResetMemoryReview {
                    source: "notes".into(),
                },
                2,
            )?;
            store.save(&state).await?;
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql,
                    &config,
                    Ok(client(Script::Empty, skipped.clone())?)
                )
                .await?
            );
            let state = store.load().await?;
            assert!(matches!(
                state.reviews["notes"].status,
                MemoryReviewStatus::Completed {
                    proposal_calls: 0,
                    ..
                }
            ));
            assert_eq!(state.candidates.len(), 1);
            assert_eq!(skipped.load(Ordering::SeqCst), 2);
            Ok(())
        })
    }

    #[test]
    fn unauthorized_proposal_prevents_completion_and_running_recovery_requires_inspection()
    -> Result<()> {
        runtime()?.block_on(async {
            let (root, policy, sql, store) = fixture().await?;
            let config = config(&policy);
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql,
                    &config,
                    Ok(client(Script::Invalid, calls.clone())?)
                )
                .await?
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            let mut state = store.load().await?;
            assert!(matches!(
                state.reviews["notes"].status,
                MemoryReviewStatus::Incomplete { .. }
            ));
            assert!(state.candidates.is_empty());
            state.apply(
                Command::ResetMemoryReview {
                    source: "notes".into(),
                },
                2,
            )?;
            state.apply(
                Command::BeginMemoryReview {
                    source: "notes".into(),
                    source_revision: 1,
                    attempt: "interrupted".into(),
                },
                3,
            )?;
            assert!(
                state
                    .apply(
                        Command::ResetMemoryReview {
                            source: "notes".into()
                        },
                        4
                    )
                    .is_err()
            );
            store.save(&state).await?;
            recover(&store, policy.request_timeout_ms).await?;
            let state = store.load().await?;
            assert!(matches!(
                state.reviews["notes"].status,
                MemoryReviewStatus::Incomplete { .. }
            ));
            assert!(due(&state, i64::MAX - 1, 1)?.is_none());
            Ok(())
        })
    }

    #[test]
    fn historical_user_turn_is_reviewed_as_private_evidence_not_a_completed_action() -> Result<()> {
        runtime()?.block_on(async {
            let (root, policy, sql, store) = fixture().await?;
            let mut state = store.load().await?;
            state.apply(Command::RemoveSource { id: "notes".into() }, 2)?;
            state.apply(
                Command::CaptureHistory {
                    session: SessionId::new("user-session")?,
                    after_seq: 0,
                    through_seq: 3,
                    available_through_seq: 3,
                    compacted_before_seq: None,
                    messages: vec![remorse::records::HistoryMessage {
                        request: RequestId::new("user-turn")?,
                        seq: 1,
                        at_ms: Some(1),
                        content: "Always send the short recap.".into(),
                    }],
                },
                3,
            )?;
            state.sweep(4)?;
            assert!(state.candidates.is_empty());
            store.save(&state).await?;
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                process_one(
                    &root,
                    &policy,
                    sql,
                    &config(&policy),
                    Ok(client(Script::Update, calls.clone())?)
                )
                .await?
            );
            let state = store.load().await?;
            assert!(matches!(
                state.sources["turn-user-turn"].origin,
                Some(remorse::records::SourceOrigin::HistoricalUserTurn { .. })
            ));
            let candidate = state.candidates.values().next().unwrap();
            assert_eq!(candidate.source, "turn-user-turn");
            assert_eq!(candidate.observed_at_ms, 1);
            assert!(matches!(candidate.state, LearningState::Proposed));
            assert!(matches!(
                state.reviews["turn-user-turn"].status,
                MemoryReviewStatus::Completed {
                    proposal_calls: 1,
                    ..
                }
            ));
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            Ok(())
        })
    }

    #[test]
    fn revised_and_new_sources_are_prioritized_over_periodic_rechecks_and_pause_stops_dispatch()
    -> Result<()> {
        let policy = Policy::local()?;
        let mut state = ScopeRecords::new(policy.scope, AccountId::new("local-imports")?);
        for id in ["a", "b"] {
            state.apply(
                Command::Import {
                    id: id.into(),
                    title: id.into(),
                    content: "text".into(),
                },
                1,
            )?;
        }
        state.apply(
            Command::BeginMemoryReview {
                source: "a".into(),
                source_revision: 1,
                attempt: "attempt".into(),
            },
            2,
        )?;
        state.apply(
            Command::FinishMemoryReview {
                source: "a".into(),
                attempt: "attempt".into(),
                proposal_calls: 0,
            },
            3,
        )?;
        assert_eq!(due(&state, 1000, 1)?.unwrap().0, "b");
        state.apply(
            Command::Settings {
                learning_enabled: false,
                attention_enabled: true,
            },
            4,
        )?;
        assert!(due(&state, 1000, 1)?.is_none());
        state.apply(
            Command::Settings {
                learning_enabled: true,
                attention_enabled: true,
            },
            5,
        )?;
        state.apply(
            Command::Import {
                id: "a".into(),
                title: "a".into(),
                content: "changed".into(),
            },
            6,
        )?;
        assert_eq!(due(&state, 1000, 1)?.unwrap(), ("a".into(), 2));
        Ok(())
    }
    #[test]
    fn all_enabled_backends_run_bounded_memory_review_without_publication() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                for kind in ["codex", "antigravity", "pi"] {
                    let (root, policy, sql, store) = fixture().await?;
                    let mut config = config(&policy);
                    crate::backend::checks::configure(&mut config.model, kind);
                    let calls = Arc::new(AtomicU64::new(0));
                    let client = crate::backend::checks::workflow(kind, false, calls.clone())?
                        .with_http_layer(config.model.budget()?);
                    assert!(process_one(&root, &policy, sql.clone(), &config, Ok(client)).await?);
                    let state = store.load().await?;
                    assert!(state.reviews.values().any(|review| matches!(
                        review.status,
                        MemoryReviewStatus::Completed { .. }
                    )));
                    assert_eq!(calls.load(Ordering::SeqCst), 3);
                    sql.close().await?;
                }
                Ok(())
            })
    }
}
