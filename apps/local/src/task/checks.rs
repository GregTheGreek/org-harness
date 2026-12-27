use super::*;
use crate::{model, run};
use nanocode::{
    ClaudeClient, ClaudeModel,
    claude::transport::{HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport},
};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use org_harness::organization::Membership;
use std::{
    num::NonZeroU32,
    sync::atomic::{AtomicU64, Ordering},
};

fn root(name: &str) -> Result<std::path::PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/task-checks")
        .join(name)
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(root)
}
fn sql(root: &Path) -> Result<Arc<Sqlite>> {
    Ok(Arc::new(Sqlite::exclusive(
        &root.join("desk.sqlite"),
        Synchronous::Full,
    )?))
}
fn create() -> Command {
    Command::Create {
        id: TaskId::new("release").unwrap(),
        role: org_harness::RoleId::new("executive").unwrap(),
        details: TaskDetails {
            title: "Prepare release review".into(),
            rationale: "Resolve evidence and scope".into(),
            description: "Prepare a reviewable summary. Do not send anything.".into(),
        },
    }
}
async fn tasks(policy: &Policy, sql: Arc<Sqlite>) -> Result<ScopedTasks> {
    Ok(ScopedTasks::open(sql, policy.scope.clone(), policy.workspace_bytes).await?)
}

struct Scripted {
    calls: Arc<AtomicU64>,
    phase: u64,
    due: i64,
}
impl Scripted {
    fn response(&self, request: HttpRequest) -> std::result::Result<String, HttpError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_str(&request.body)?;
        let wire = body.to_string();
        let system = body["system"]
            .as_array()
            .ok_or_else(|| model::invalid("missing system"))?;
        for original in nanocode::claude::upstream::system_blocks() {
            let original = original["text"]
                .as_str()
                .ok_or_else(|| model::invalid("missing original text"))?;
            if !system.iter().any(|item| {
                item["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(original))
            }) {
                return Err(model::invalid("native upstream prompt changed"));
            }
        }
        let task = body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|message| message["content"].as_array())
            .flatten()
            .filter_map(|block| block["text"].as_str())
            .filter_map(|text| text.split("<task_start>\n").nth(1))
            .filter_map(|text| text.split("\n</task_start>").next())
            .filter_map(|text| serde_json::from_str::<Value>(text).ok())
            .next_back()
            .ok_or_else(|| model::invalid("missing task_start lifecycle data"))?;
        let expected = match self.phase {
            0 => "start",
            1 => "input_answered",
            2 => "followup_due",
            3 => "user_followup",
            _ => return Err(model::invalid("unexpected phase")),
        };
        if task["state"]["cause"]["kind"] != expected
            || task["details"]["title"] != "Prepare release review"
            || !wire.contains("Task-attached execution")
            || !wire.contains("resolved_events")
        {
            return Err(model::invalid("task mode or resolved event missing"));
        }
        if self.phase >= 1 && !wire.contains("Release A, public scope") {
            return Err(model::invalid("durable answer or prior history lost"));
        }
        if self.phase >= 2
            && !wire.contains("Check release evidence; if absent report missing, if present verify")
        {
            return Err(model::invalid("follow-up handoff lost"));
        }
        if self.phase == 3 && !wire.contains("Add the unresolved caveat") {
            return Err(model::invalid("user follow-up was not durable"));
        }
        if self.phase == 2 && n == 0 {
            return Ok(model::answer("Chat alone must not complete this task."));
        }
        let tool_step = if self.phase == 2 { 1 } else { 0 };
        if n == tool_step {
            let code = match self.phase {
                0 => "const t = await tools.current_task_read({}); if (t.revision !== 2) throw new Error('wrong start'); text(await tools.request_current_task_input_from_user({revision:t.revision,message:'Prepared evidence inventory. Which release and scope should I use?'}));".to_owned(),
                1 => format!("const t = await tools.current_task_read({{}}); if (t.state.cause.answer !== 'Release A, public scope') throw new Error('answer lost'); text(await tools.schedule_current_task_follow_up({{revision:t.revision,run_at_ms:{},instruction:'Check release evidence; if absent report missing, if present verify'}}));", self.due),
                2 => "const t = await tools.current_task_read({}); text(await tools.current_task_outcome({revision:t.revision,summary:'Release A reviewed. Imported evidence is not live. No message was sent. Please review the unresolved caveat.'}));".to_owned(),
                3 => "const t = await tools.current_task_read({}); text(await tools.current_task_outcome({revision:t.revision,summary:'Revised review includes the unresolved caveat. No external effects occurred.'}));".to_owned(),
                _ => return Err(model::invalid("unexpected tool phase")),
            };
            if self.phase == 2 && !wire.contains("Host Stop hook requests continuation") {
                return Err(model::invalid(
                    "native Stop hook did not enforce durable handoff",
                ));
            }
            return Ok(model::events(
                json!({"type":"tool_use","id":format!("task_{}_{}",self.phase,n),"name":"exec","input":{}}),
                json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                "tool_use",
            ));
        }
        if n != tool_step + 1 {
            return Err(model::invalid("extra or replayed model request"));
        }
        let latest = body["messages"]
            .as_array()
            .and_then(|items| items.last())
            .ok_or_else(|| model::invalid("missing tool result"))?
            .to_string();
        let status = match self.phase {
            0 => "waiting_for_input",
            1 => "waiting_for_followup",
            _ => "reviewable",
        };
        if !latest.contains(status) {
            return Err(model::invalid(&format!("task mutation failed: {latest}")));
        }
        Ok(model::answer(
            "The durable task handoff is ready for review.",
        ))
    }
}
impl HttpTransport for Scripted {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let response = self.response(request);
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(response?.into_bytes())
                })),
            ))
        })
    }
}
async fn execute_portable(root: &Path, policy: &Policy, phase: u64, due: i64) -> Result<u64> {
    let organization = sql(root)?;
    let session_sql = Arc::new(Sqlite::exclusive(
        &root.join("session.sqlite"),
        Synchronous::Full,
    )?);
    let tasks = tasks(policy, organization.clone()).await?;
    let current = tasks.read(&TaskId::new("release")?).await?;
    let binding = current.binding().clone();
    let brain = Arc::new(
        org_harness::brain::Brain::open(
            organization.clone(),
            policy.scope.clone(),
            binding.clone(),
            org_harness::brain::BrainLimits {
                state_bytes: policy.workspace_bytes,
                memory: org_harness::memory::MemoryLimits {
                    page_items: policy.memory_page_items,
                    result_bytes: policy.request_bytes,
                },
            },
        )
        .await?,
    );
    let mut tools = brain.tools(Arc::new(BindingFactory {
        scope: policy.scope.clone(),
        role: crate::roles::for_tasks(
            &crate::roles::open(organization.clone(), policy).await?,
            &binding,
        )
        .await?,
    }))?;
    tools.extend(
        TaskTools::new(binding.clone(), brain.tasks().clone(), policy.request_bytes)?.into_tools(),
    );
    let prompt = org_harness::ClaudePrompt::from_brain(brain.clone())?
        .task(brain.tasks().clone(), policy.request_bytes)?;
    let log = prepare_task_inbox(
        session_sql.clone(),
        brain.tasks(),
        &binding,
        policy.request_bytes,
    )
    .await?;
    let directory = OrganizationStore::open(
        organization.clone(),
        policy.scope.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let membership = directory
        .load()
        .await?
        .members
        .get(policy.scope.principal())
        .ok_or(Error::AccessDenied)?
        .clone();
    let queued = log.pending().await?;
    let [queued] = queued.as_slice() else {
        return Err("one task event required".into());
    };
    let event = serde_json::from_str(queued.metadata.get())?;
    let permit = Arc::new(
        TaskPermit::admit(
            directory,
            membership,
            brain.tasks().clone(),
            binding.clone(),
            event,
            nanocode_platform::Instant::now() + Duration::from_secs(15),
        )
        .await?,
    );
    let prompt = prompt.authorization(permit.clone());
    let calls = Arc::new(AtomicU64::new(0));
    let client = ClaudeClient::messages_api(
        "https://api.anthropic.com/v1",
        "synthetic-brain-only",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Scripted {
        calls: calls.clone(),
        phase,
        due,
    });
    let client = client.with_http_layer(org_harness::prompt::AuthorizedRequests::new(
        binding.clone(),
        permit,
        crate::live::RequestBudget {
            requests: Arc::new(AtomicU64::new(0)),
            limit: std::num::NonZeroU64::new(4).unwrap(),
            bytes: policy.request_bytes,
            output_tokens: NonZeroU32::new(1024).unwrap(),
            model: Some(ClaudeModel::Haiku55.as_str().into()),
        },
    ));
    let (sessions, logs) = nanocode::gates::gate_sessions(
        Arc::new(nanocode::gates::log::SqlGates::sole(session_sql.clone()).await?),
        Arc::new(nanocode::gates::ClaudeExtract::new(Vec::new())),
    );
    let fresh = !logs.facts().holds(binding.session().as_str()).await?;
    let hand_root = root.join("hand");
    nanocode_executor::fs::create_dir_all(&hand_root).await?;
    let hand =
        crate::hand::connect_empty(&hand_root, run::policy(15_000, policy.request_bytes.get())?)
            .await?;
    let hand_task = crate::run::AbortOnDrop(hand.task);
    let runtime = org_harness::compose_claude_with_prompt(
        prompt,
        client,
        org_harness::ClaudeOptions {
            model: ClaudeModel::Haiku55,
            thinking: nanocode::Thinking::Low,
            max_output_tokens: NonZeroU32::new(1024),
        },
        Arc::clone(logs.facts()),
        Some(hand.host),
        tools,
    )
    .await?;
    let result = async {
        let (agent, events) = if fresh {
            runtime
                .spawn()
                .session_id(binding.session().as_str())
                .build()
                .await?
        } else {
            runtime.open_session(binding.session().as_str()).await?
        };
        agent.leave_interrupted_turns_to_host();
        drive(
            Attach {
                runtime: (*runtime).clone(),
                agent,
                events,
                model: ClaudeModel::Haiku55.as_str().into(),
            },
            log,
        )
        .await
    }
    .await;
    let shutdown = runtime.shutdown().await;
    drop((runtime, sessions, logs, brain, tasks, hand_task));
    organization.close().await?;
    session_sql.close().await?;
    result?;
    shutdown?;
    Ok(calls.load(Ordering::SeqCst))
}

#[test]
fn portable_brain_uses_split_sql_and_remote_hand_for_native_task_lifecycle() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = root("split-brain")?;
            let policy = Policy::local()?;
            let now = desk::now()?;
            let due = now + 60_000;
            let sql = sql(&root)?;
            apply(
                &policy,
                sql.clone(),
                policy.scope.principal(),
                create(),
                now,
            )
            .await?;
            let tasks = tasks(&policy, sql.clone()).await?;
            let initial = tasks.read(&TaskId::new("release")?).await?;
            tasks
                .change(initial.binding(), 1, TaskChange::Start {}, now)
                .await?;
            sql.close().await?;
            assert_eq!(execute_portable(&root, &policy, 0, due).await?, 2);
            let sql = self::sql(&root)?;
            let tasks = self::tasks(&policy, sql.clone()).await?;
            let task = tasks.read(&TaskId::new("release")?).await?;
            let TaskState::WaitingForInput { request, .. } = task.state() else {
                return Err("missing durable input request".into());
            };
            tasks
                .change(
                    task.binding(),
                    task.revision(),
                    TaskChange::Answer {
                        request: request.clone(),
                        answer: "Release A, public scope".into(),
                    },
                    now,
                )
                .await?;
            sql.close().await?;
            assert_eq!(execute_portable(&root, &policy, 1, due).await?, 2);
            let sql = self::sql(&root)?;
            let tasks = self::tasks(&policy, sql.clone()).await?;
            advance_due_tasks(&tasks, due - 1).await?;
            assert!(matches!(
                tasks.read(&TaskId::new("release")?).await?.state(),
                TaskState::WaitingForFollowup { .. }
            ));
            advance_due_tasks(&tasks, due).await?;
            advance_due_tasks(&tasks, due).await?;
            sql.close().await?;
            assert_eq!(execute_portable(&root, &policy, 2, due).await?, 3);
            let sql = self::sql(&root)?;
            let tasks = self::tasks(&policy, sql.clone()).await?;
            let task = tasks.read(&TaskId::new("release")?).await?;
            assert!(matches!(task.state(), TaskState::Reviewable { .. }));
            assert_eq!(task.binding(), initial.binding());
            assert!(tasks.pending_events(task.binding()).await?.is_empty());
            let registry = SessionRegistry::open(sql.clone()).await?;
            assert_eq!(
                registry
                    .load(&policy.scope, task.binding().session())
                    .await?,
                *task.binding()
            );
            assert!(!root.join("operator-runtime").exists());
            assert!(!root.join("hand/desk.sqlite").exists());
            assert!(!root.join("hand/session.sqlite").exists());
            sql.close().await?;
            Ok(())
        })
}

async fn execute(root: &Path, policy: &Policy, phase: u64, due: i64) -> Result<u64> {
    let sql = sql(root)?;
    let tasks = tasks(policy, sql.clone()).await?;
    let current = tasks.read(&TaskId::new("release")?).await?;
    let calls = Arc::new(AtomicU64::new(0));
    let client = ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Scripted {
        calls: calls.clone(),
        phase,
        due,
    });
    let result = operator::execute_open(
        root,
        policy.clone(),
        policy.scope.principal().clone(),
        operator::Execution::Task {
            binding: Box::new(current.binding().clone()),
        },
        client,
        ClaudeModel::Haiku55,
        NonZeroU32::new(1024).unwrap(),
        run::policy(15_000, policy.request_bytes.get())?,
        sql.clone(),
    )
    .await;
    let close = sql.close().await;
    result?;
    close?;
    Ok(calls.load(Ordering::SeqCst))
}

#[test]
fn native_task_question_answer_followup_and_user_revision_survive_restarts() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let root = root("native")?;
        let policy = Policy::local()?;
        let now = desk::now()?;
        let due = now + 60_000;
        let sql = sql(&root)?;
        apply(&policy, sql.clone(), policy.scope.principal(), create(), now).await?;
        let tasks = tasks(&policy, sql.clone()).await?;
        let initial = tasks.read(&TaskId::new("release")?).await?;
        tasks.change(initial.binding(), 1, TaskChange::Start {}, now).await?;
        let event = tasks.pending_events(initial.binding()).await?.remove(0);
        let migrated = SessionLog::migrate(&*sql).await?;
        let log = SessionLog::new(sql.clone(), initial.binding().session().as_str(), &migrated).logical_limit(policy.request_bytes.get());
        assert!(!enqueue_task_event(&tasks, initial.binding(), &event, &log).await?.already_admitted);
        assert_eq!(tasks.pending_events(initial.binding()).await?.len(), 1);
        sql.close().await?;
        assert_eq!(execute(&root, &policy, 0, due).await?, 2);
        let sql = self::sql(&root)?;
        let tasks = self::tasks(&policy, sql.clone()).await?;
        let waiting = tasks.read(initial.binding().context().task()).await?;
        let TaskState::WaitingForInput { request, question, input_kind: org_harness::tasks::TaskInputKind::Question } = waiting.state() else { return Err("question not durable".into()); };
        assert!(question.contains("Which release"));
        assert!(tasks.pending_events(initial.binding()).await?.is_empty());
        assert!(tasks.change(waiting.binding(), 2, TaskChange::Answer { request: request.clone(), answer: "stale".into() }, now).await.is_err());
        tasks.change(waiting.binding(), waiting.revision(), TaskChange::Answer { request: request.clone(), answer: "Release A, public scope".into() }, now).await?;
        let event = tasks.pending_events(waiting.binding()).await?.remove(0);
        let migrated = SessionLog::migrate(&*sql).await?;
        let log = SessionLog::new(sql.clone(), waiting.binding().session().as_str(), &migrated).logical_limit(policy.request_bytes.get());
        assert!(!enqueue_task_event(&tasks, waiting.binding(), &event, &log).await?.already_admitted);
        assert!(enqueue_task_event(&tasks, waiting.binding(), &event, &log).await?.already_admitted);
        assert_eq!(log.pending().await?.len(), 1);
        sql.close().await?;
        assert_eq!(execute(&root, &policy, 1, due).await?, 2);
        let sql = self::sql(&root)?;
        apply(&policy, sql.clone(), policy.scope.principal(), Command::Tick {}, due - 1).await?;
        let tasks = self::tasks(&policy, sql.clone()).await?;
        let waiting = tasks.read(initial.binding().context().task()).await?;
        assert!(matches!(waiting.state(), TaskState::WaitingForFollowup { .. }));
        let log = prepare(sql.clone(), &tasks, waiting.binding(), policy.request_bytes).await?;
        assert!(log.pending().await?.is_empty());
        apply(&policy, sql.clone(), policy.scope.principal(), Command::Tick {}, due).await?;
        apply(&policy, sql.clone(), policy.scope.principal(), Command::Tick {}, due).await?;
        assert_eq!(log.pending().await?.len(), 1);
        sql.close().await?;
        assert_eq!(execute(&root, &policy, 2, due).await?, 3);
        let sql = self::sql(&root)?;
        let tasks = self::tasks(&policy, sql.clone()).await?;
        let task = tasks.read(initial.binding().context().task()).await?;
        assert!(matches!(task.state(), TaskState::Reviewable { .. }));
        assert_eq!(task.binding().session(), initial.binding().session());
        let completed = tasks.change(task.binding(), task.revision(), TaskChange::Accept {}, due).await?;
        tasks.change(task.binding(), completed.revision(), TaskChange::Followup { message: "Add the unresolved caveat".into() }, due).await?;
        sql.close().await?;
        assert_eq!(execute(&root, &policy, 3, due).await?, 2);
        let sql = self::sql(&root)?;
        let tasks = self::tasks(&policy, sql.clone()).await?;
        let task = tasks.read(initial.binding().context().task()).await?;
        assert!(matches!(task.state(), TaskState::Reviewable { summary } if summary.contains("Revised review")));
        assert!(prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes).await?.pending().await?.is_empty());
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn task_queue_cancels_superseded_work_and_refuses_dispatched_replay() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = root("queue")?;
            let policy = Policy::local()?;
            let sql = sql(&root)?;
            apply(&policy, sql.clone(), policy.scope.principal(), create(), 1).await?;
            let tasks = tasks(&policy, sql.clone()).await?;
            let task = tasks.read(&TaskId::new("release")?).await?;
            tasks
                .change(task.binding(), 1, TaskChange::Start {}, 1)
                .await?;
            let log = prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes).await?;
            let old = log.pending().await?.remove(0).request_id;
            tasks
                .change(
                    task.binding(),
                    2,
                    TaskChange::Followup {
                        message: "Use revised scope".into(),
                    },
                    2,
                )
                .await?;
            drop(log);
            let log = prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes).await?;
            assert_eq!(log.turn(&old).await?.unwrap().state, TurnState::Cancelled);
            let current = log.pending().await?.remove(0).request_id;
            assert_ne!(current, old);
            log.start(&current).await?;
            log.flush().await?;
            sql.close().await?;
            let sql = self::sql(&root)?;
            let tasks = self::tasks(&policy, sql.clone()).await?;
            let error = prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes)
                .await
                .err()
                .ok_or("running continuation was replayed")?
                .to_string();
            assert!(error.contains("uncertain outcome"));
            sql.close().await?;
            Ok(())
        })
}

#[test]
fn task_admission_budgets_authentication_and_foreign_events_fail_closed() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = root("isolation")?;
            let policy = Policy::local()?;
            let sql = sql(&root)?;
            apply(&policy, sql.clone(), policy.scope.principal(), create(), 1).await?;
            assert!(
                apply(
                    &policy,
                    sql.clone(),
                    &PrincipalId::new("outsider")?,
                    Command::List {},
                    1
                )
                .await
                .is_err()
            );
            let directory =
                OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                    .await?;
            let mut snapshot = directory.load().await?;
            snapshot.set_member(
                policy.scope.principal(),
                PrincipalId::new("colleague")?,
                Membership::Active {
                    project: policy.scope.project().clone(),
                    project_access: org_harness::memory::Access::Write,
                    organization_access: org_harness::memory::Access::Write,
                },
            )?;
            directory.save(&snapshot).await?;
            assert_eq!(
                apply(
                    &policy,
                    sql.clone(),
                    &PrincipalId::new("colleague")?,
                    Command::List {},
                    1
                )
                .await?,
                json!([])
            );
            let tasks = tasks(&policy, sql.clone()).await?;
            let task = tasks.read(&TaskId::new("release")?).await?;
            tasks
                .change(task.binding(), 1, TaskChange::Start {}, 1)
                .await?;
            let event = tasks.pending_events(task.binding()).await?.remove(0);
            let migrated = SessionLog::migrate(&*sql).await?;
            let tiny = SessionLog::new(sql.clone(), task.binding().session().as_str(), &migrated)
                .logical_limit(1);
            assert!(
                enqueue_task_event(&tasks, task.binding(), &event, &tiny)
                    .await
                    .is_err()
            );
            assert_eq!(tasks.pending_events(task.binding()).await?.len(), 1);
            assert!(tiny.pending().await?.is_empty());
            let other = SessionLog::new(sql.clone(), "other-session", &migrated);
            assert!(
                enqueue_task_event(&tasks, task.binding(), &event, &other)
                    .await
                    .is_err()
            );
            let mut forged = event.clone();
            forged.cause = ResumeCause::UserFollowup {
                message: "injected".into(),
                followed_by: None,
            };
            let log = SessionLog::new(sql.clone(), task.binding().session().as_str(), &migrated);
            assert!(
                enqueue_task_event(&tasks, task.binding(), &forged, &log)
                    .await
                    .is_err()
            );
            tasks
                .change(
                    task.binding(),
                    2,
                    TaskChange::Cancel {
                        reason: "user cancelled".into(),
                    },
                    2,
                )
                .await?;
            assert!(
                relay_task_event(&tasks, task.binding(), &event, &log)
                    .await?
                    .is_none()
            );
            assert!(log.pending().await?.is_empty());
            assert!(tasks.pending_events(task.binding()).await?.is_empty());
            sql.close().await?;
            Ok(())
        })
}
