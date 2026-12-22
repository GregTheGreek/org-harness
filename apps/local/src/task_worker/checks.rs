use super::*;
use crate::model;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::{
    Client,
    types::{HeaderMap, HeaderValue, StatusCode},
};
use org_harness::{RequestId, TaskId, TurnAuthorization, organization::Membership};
use std::num::NonZeroU32;

fn config(policy: &Policy) -> Config {
    Config {
        model: operator::Config {
            model: nanocode::ClaudeModel::Haiku55.into(),
            requests: NonZeroU64::new(4).unwrap(),
            output_tokens: NonZeroU32::new(1024).unwrap(),
            request_bytes: policy.request_bytes,
            timeout_ms: NonZeroU64::new(15_000).unwrap(),
            credentials: crate::backend::Credentials::Claude("synthetic-not-a-key".into()),
        },
        member: policy.scope.principal().clone(),
        turns: NonZeroU64::new(3).unwrap(),
        requests: NonZeroU64::new(6).unwrap(),
    }
}
fn root() -> Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/task-worker")
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(root)
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
async fn fixture() -> Result<(PathBuf, Policy, Arc<Sqlite>, Worker)> {
    let root = root()?;
    let policy = Policy::local()?;
    let sql = Arc::new(Sqlite::exclusive(
        &root.join("desk.sqlite"),
        nanocode_store_sqlite::Synchronous::Full,
    )?);
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    directory.save(&directory.load().await?).await?;
    let worker = Worker::open(&root, policy.clone(), sql.clone(), config(&policy)).await?;
    Ok((root, policy, sql, worker))
}
async fn create(policy: &Policy, sql: Arc<Sqlite>, id: &str) -> Result<()> {
    task::apply(
        policy,
        sql.clone(),
        policy.scope.principal(),
        task::Command::Create {
            id: TaskId::new(id)?,
            role: org_harness::RoleId::new("executive")?,
            details: TaskDetails {
                title: "Review release".into(),
                rationale: "Resolve evidence".into(),
                description: "No sending. Obtain scope, wait for release, and prepare an outcome."
                    .into(),
            },
        },
        desk::now()?,
    )
    .await?;
    let tasks = ScopedTasks::open(sql, policy.scope.clone(), policy.workspace_bytes).await?;
    let task = tasks.read(&TaskId::new(id)?).await?;
    tasks
        .change(
            task.binding(),
            task.revision(),
            TaskChange::Start {},
            desk::now()?,
        )
        .await?;
    Ok(())
}

struct Scripted {
    calls: Arc<AtomicU64>,
    release: Arc<AtomicBool>,
}
impl HttpTransport for Scripted {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            while n == 0 && !self.release.load(Ordering::SeqCst) {
                nanocode_executor::yield_now().await;
            }
            let body: Value = serde_json::from_str(&request.body)?;
            let wire = body.to_string();
            if request.endpoint != "https://api.anthropic.com/v1/messages"
                || !wire.contains("Task-attached execution")
                || wire.contains("OTHER_MEMBER_PRIVATE")
            {
                return Err(model::invalid("wrong task authority or isolation"));
            }
            let code = match n {
                0 => Some("const t=await tools.current_task_read({}); text(await tools.request_current_task_input_from_user({revision:t.revision,message:'Evidence reviewed. Which release should I check?'}));".into()),
                2 => {
                    if !wire.contains("Release A") || !wire.contains("input_answered") { return Err(model::invalid("answer not restored")); }
                    Some(format!("const t=await tools.current_task_read({{}}); text(await tools.schedule_current_task_follow_up({{revision:t.revision,run_at_ms:{},instruction:'Check Release A; report evidence if present, otherwise report what is missing. No sends.'}}));", desk::now().map_err(|_| model::invalid("clock"))? + 2_000))
                }
                4 => {
                    if !wire.contains("followup_due") || !wire.contains("Which release should I check?") { return Err(model::invalid("follow-up or session history not restored")); }
                    Some("const t=await tools.current_task_read({}); text(await tools.current_task_outcome({revision:t.revision,summary:'Release A evidence remains imported, not live. Review the unresolved uncertainty. No message was sent.'}));".into())
                }
                1 | 3 | 5 => None,
                _ => return Err(model::invalid("extra/replayed request")),
            };
            let text = match code {
                Some(code) => model::events(
                    json!({"type":"tool_use","id":format!("automatic_{n}"),"name":"exec","input":{}}),
                    json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                    "tool_use",
                ),
                None => model::answer("The durable handoff is ready."),
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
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
fn client(calls: Arc<AtomicU64>, release: Arc<AtomicBool>) -> Result<crate::backend::Client> {
    Ok(ClaudeClient::messages_api(
        "https://api.anthropic.com/v1",
        "synthetic-not-a-key",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Scripted { calls, release })
    .into())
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
async fn wait_state(url: &str, token: &str, status: &str) -> Result<Value> {
    nanocode_platform::timeout(Duration::from_secs(15), async {
        loop {
            let snapshot = api(url, token, json!({"op":"snapshot"}), StatusCode::OK).await?;
            if let Some(task) = snapshot["tasks"].as_array().and_then(|tasks| tasks.first())
                && task["state"]["status"] == status
                && !snapshot["task_worker"]["active"].as_bool().unwrap_or(true)
            {
                return Ok(task.clone());
            }
            nanocode_executor::yield_now().await;
        }
    })
    .await?
}

#[test]
fn desk_serves_http_during_inference_and_automatically_resumes_answer_and_due_checkin() -> Result<()>
{
    runtime()?.block_on(Box::pin(async {
        let root = root()?;
        let mut policy = Policy::local()?;
        policy.sweep_interval_ms = NonZeroU64::new(25).unwrap();
        let calls = Arc::new(AtomicU64::new(0)); let release = Arc::new(AtomicBool::new(false));
        let (c, r) = (calls.clone(), release.clone());
        let launch = Launch { config: config(&policy), client: Arc::new(move || client(c.clone(), r.clone())) };
        let dir = root.clone();
        let server = run::AbortOnDrop(nanocode_executor::spawn(async move { crate::desk::serve_for_check(&dir, policy, None, Some(launch)).await }));
        let marker = root.join("desk-url.txt");
        let access = nanocode_platform::timeout(Duration::from_secs(15), async {
            loop { if let Ok(url) = nanocode_executor::fs::read_to_string(&marker).await { break url; } nanocode_executor::yield_now().await; }
        }).await?;
        let (url, token) = access.trim().split_once("/#token=").ok_or("missing access URL")?;
        let created = api(url, token, json!({"op":"tasks","command":{"command":"create","id":"release","role":"executive","details":{"title":"Review release","rationale":"Resolve evidence","description":"No sends."}}}), StatusCode::OK).await?;
        api(url, token, json!({"op":"tasks","command":{"command":"change","id":"release","revision":created["revision"],"change":{"command":"start"}}}), StatusCode::OK).await?;
        nanocode_platform::timeout(Duration::from_secs(15), async { while calls.load(Ordering::SeqCst) == 0 { nanocode_executor::yield_now().await; } }).await?;
        let during = api(url, token, json!({"op":"snapshot"}), StatusCode::OK).await?;
        assert_eq!(during["task_worker"]["active"], true);
        assert_eq!(during["task_attempts"][0]["state"]["status"], "reserved");
        api(url, token, json!({"op":"tasks","command":{"command":"admit","id":"release"}}), StatusCode::CONFLICT).await?;
        api(url, token, json!({"op":"sweep"}), StatusCode::OK).await?;
        release.store(true, Ordering::SeqCst);
        let question = wait_state(url, token, "waiting_for_input").await?;
        api(url, token, json!({"op":"tasks","command":{"command":"change","id":"release","revision":question["revision"],"change":{"command":"answer","request":question["state"]["request"],"answer":"Release A"}}}), StatusCode::OK).await?;
        let outcome = wait_state(url, token, "reviewable").await?;
        assert_eq!(outcome["binding"]["session"], created["binding"]["session"]);
        assert_eq!(calls.load(Ordering::SeqCst), 6);
        let end = api(url, token, json!({"op":"snapshot"}), StatusCode::OK).await?;
        assert_eq!(end["task_worker"]["turns_remaining"], 0);
        assert_eq!(end["task_worker"]["requests_attempted"], 6);
        assert_eq!(end["task_attempts"][0]["state"]["status"], "finished");
        assert!(end["actions"].as_array().unwrap().is_empty());
        api(url, token, json!({"op":"tasks","command":{"command":"change","id":"release","revision":outcome["revision"],"change":{"command":"accept"}}}), StatusCode::OK).await?;
        assert_eq!(api(url, token, json!({"op":"snapshot"}), StatusCode::OK).await?["tasks"][0]["state"]["status"], "completed");
        drop(server);
        Ok(())
    }))
}

#[test]
fn failed_event_and_reserved_crash_are_not_replayed_after_reopening_worker() -> Result<()> {
    runtime()?.block_on(Box::pin(async {
        let (root, policy, sql, mut worker) = fixture().await?;
        create(&policy, sql.clone(), "a").await?;
        let task = worker.tasks.read(&TaskId::new("a")?).await?;
        assert!(
            worker
                .step(|| Err("injected client setup failure".into()))
                .await?
        );
        assert!(matches!(
            worker.attempts.list().await?[0].state,
            AttemptState::Failed { .. }
        ));
        let mut reopened =
            Worker::open(&root, policy.clone(), sql.clone(), config(&policy)).await?;
        assert!(!reopened.step(|| panic!("failed event retried")).await?);
        let next = worker
            .tasks
            .change(
                task.binding(),
                task.revision(),
                TaskChange::Followup {
                    message: "Inspected; retry with new instruction".into(),
                },
                desk::now()?,
            )
            .await?;
        reopened
            .attempts
            .reserve(&reopened.tasks, &next, desk::now()?)
            .await?
            .unwrap();
        drop(reopened);
        drop(worker);
        sql.close().await?;
        drop(sql);
        let sql = Arc::new(Sqlite::exclusive(
            &root.join("desk.sqlite"),
            nanocode_store_sqlite::Synchronous::Full,
        )?);
        let mut restarted = Worker::open(&root, policy.clone(), sql, config(&policy)).await?;
        assert!(!restarted.step(|| panic!("reserved event retried")).await?);
        assert!(
            restarted
                .attempts
                .reserve(&restarted.tasks, &next, desk::now()?)
                .await?
                .is_none()
        );
        assert!(
            restarted
                .attempts
                .finish(
                    next.binding(),
                    &restarted.attempts.list().await?[0],
                    Ok(()),
                    desk::now()?
                )
                .await
                .is_ok()
        );
        assert!(
            restarted
                .attempts
                .finish(
                    next.binding(),
                    &restarted.attempts.list().await?[0],
                    Ok(()),
                    desk::now()?
                )
                .await
                .is_err()
        );
        Ok(())
    }))
}

#[test]
fn membership_change_cancellation_and_new_event_invalidate_permit_and_foreign_scope_denies()
-> Result<()> {
    runtime()?.block_on(Box::pin(async {
        let (_, policy, sql, worker) = fixture().await?;
        create(&policy, sql.clone(), "a").await?;
        let task = worker.tasks.read(&TaskId::new("a")?).await?;
        let tiny = TaskAttempts::open(
            sql.clone(),
            policy.scope.clone(),
            std::num::NonZeroUsize::new(1).unwrap(),
        )
        .await?;
        assert!(
            tiny.reserve(&worker.tasks, &task, desk::now()?)
                .await
                .is_err()
        );
        assert!(worker.attempts.list().await?.is_empty());
        assert!(
            worker
                .attempts
                .reserve(&worker.tasks, &task, -1)
                .await
                .is_err()
        );
        let permit = TaskPermit::admit(
            worker.directory.clone(),
            worker.membership.clone(),
            worker.tasks.clone(),
            task.binding().clone(),
            worker.tasks.latest_event(task.binding()).await?.unwrap(),
            nanocode_platform::Instant::now() + Duration::from_secs(15),
        )
        .await?;
        permit.check(task.binding()).await?;
        assert!(
            TaskPermit::admit(
                worker.directory.clone(),
                worker.membership.clone(),
                worker.tasks.clone(),
                task.binding().clone(),
                worker.tasks.latest_event(task.binding()).await?.unwrap(),
                nanocode_platform::Instant::now(),
            )
            .await
            .is_err()
        );
        let waiting = worker
            .tasks
            .change(
                task.binding(),
                task.revision(),
                TaskChange::RequestInput {
                    request: RequestId::new("q")?,
                    message: "Which scope?".into(),
                },
                desk::now()?,
            )
            .await?;
        permit.check(task.binding()).await?;
        let next = worker
            .tasks
            .change(
                task.binding(),
                waiting.revision(),
                TaskChange::Answer {
                    request: RequestId::new("q")?,
                    answer: "new event".into(),
                },
                desk::now()?,
            )
            .await?;
        assert!(permit.check(task.binding()).await.is_err());
        let current_permit = TaskPermit::admit(
            worker.directory.clone(),
            worker.membership.clone(),
            worker.tasks.clone(),
            next.binding().clone(),
            worker.tasks.latest_event(next.binding()).await?.unwrap(),
            nanocode_platform::Instant::now() + Duration::from_secs(15),
        )
        .await?;
        current_permit.check(next.binding()).await?;
        worker
            .tasks
            .change(
                next.binding(),
                next.revision(),
                TaskChange::Cancel {
                    reason: "User stopped".into(),
                },
                desk::now()?,
            )
            .await?;
        assert!(current_permit.check(next.binding()).await.is_err());
        let foreign = TaskAttempts::open(
            sql.clone(),
            org_harness::Scope::new(
                policy.scope.organization().clone(),
                PrincipalId::new("foreign")?,
                policy.scope.project().clone(),
            ),
            policy.workspace_bytes,
        )
        .await?;
        assert!(foreign.list().await?.is_empty());
        assert!(
            foreign
                .reserve(&worker.tasks, &next, desk::now()?)
                .await
                .is_err()
        );
        let mut org = worker.directory.load().await?;
        org.set_member(
            policy.scope.principal(),
            PrincipalId::new("peer")?,
            Membership::Active {
                project: policy.scope.project().clone(),
                project_access: org_harness::memory::Access::Write,
                organization_access: org_harness::memory::Access::Write,
            },
        )
        .unwrap();
        worker.directory.save(&org).await?;
        let mut cfg = config(&policy);
        cfg.member = PrincipalId::new("peer")?;
        let mut peer = Worker::open(&worker.root, policy.clone(), sql.clone(), cfg).await?;
        let mut org = worker.directory.load().await?;
        org.set_member(
            policy.scope.principal(),
            PrincipalId::new("peer")?,
            Membership::Revoked,
        )
        .unwrap();
        worker.directory.save(&org).await?;
        assert!(
            peer.step(|| panic!("revoked member sent data"))
                .await
                .is_err()
        );
        Ok(())
    }))
}

#[test]
fn process_and_turn_request_budgets_block_dispatch_without_dropping_durable_question() -> Result<()>
{
    runtime()?.block_on(Box::pin(async {
        for (process_limit, turn_limit, expected_attempts) in [(1, 4, 1), (6, 1, 2)] {
            let (_, policy, sql, mut worker) = fixture().await?;
            worker.config.requests = NonZeroU64::new(process_limit).unwrap();
            Arc::get_mut(&mut worker.status).unwrap().request_limit = process_limit;
            worker.config.model.requests = NonZeroU64::new(turn_limit).unwrap();
            create(&policy, sql, "a").await?;
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                worker
                    .step(|| client(calls.clone(), Arc::new(AtomicBool::new(true))))
                    .await?
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                worker.status.requests.load(Ordering::SeqCst),
                expected_attempts
            );
            let task = worker.tasks.read(&TaskId::new("a")?).await?;
            assert!(matches!(task.state(), TaskState::WaitingForInput { .. }));
            assert!(matches!(
                worker.attempts.list().await?[0].state,
                AttemptState::Failed { .. }
            ));
            assert!(!worker.step(|| panic!("failed attempt repeated")).await?);
            if process_limit == 1 {
                let TaskState::WaitingForInput { request, .. } = task.state() else {
                    unreachable!()
                };
                worker
                    .tasks
                    .change(
                        task.binding(),
                        task.revision(),
                        TaskChange::Answer {
                            request: request.clone(),
                            answer: "Release A".into(),
                        },
                        desk::now()?,
                    )
                    .await?;
                assert!(
                    !worker
                        .step(|| panic!("exhausted process sent another request"))
                        .await?
                );
            }
        }
        Ok(())
    }))
}

#[test]
fn cancellation_during_model_response_blocks_tools_and_further_model_dispatch() -> Result<()> {
    runtime()?.block_on(Box::pin(async {
        let (_, policy, sql, mut worker) = fixture().await?;
        create(&policy, sql, "a").await?;
        let tasks = worker.tasks.clone();
        let calls = Arc::new(AtomicU64::new(0));
        let release = Arc::new(AtomicBool::new(false));
        let (c, r) = (calls.clone(), release.clone());
        let execution = nanocode_executor::spawn(async move {
            let result = worker.step(|| client(c, r)).await;
            (worker, result)
        });
        nanocode_platform::timeout(Duration::from_secs(15), async {
            while calls.load(Ordering::SeqCst) == 0 {
                nanocode_executor::yield_now().await;
            }
        })
        .await?;
        let task = tasks.read(&TaskId::new("a")?).await?;
        tasks
            .change(
                task.binding(),
                task.revision(),
                TaskChange::Cancel {
                    reason: "User stopped".into(),
                },
                desk::now()?,
            )
            .await?;
        release.store(true, Ordering::SeqCst);
        let (mut worker, result) =
            nanocode_platform::timeout(Duration::from_secs(15), execution).await??;
        assert!(result?);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(worker.status.requests.load(Ordering::SeqCst), 1);
        assert!(matches!(
            tasks.read(&TaskId::new("a")?).await?.state(),
            TaskState::Cancelled { .. }
        ));
        assert!(matches!(
            worker.attempts.list().await?[0].state,
            AttemptState::Failed { .. }
        ));
        assert!(!worker.step(|| panic!("cancelled task ran")).await?);
        Ok(())
    }))
}

#[test]
fn timeout_shuts_down_runtime_and_does_not_replay_or_block_another_task() -> Result<()> {
    runtime()?.block_on(Box::pin(async {
        let (_, policy, sql, mut worker) = fixture().await?;
        create(&policy, sql.clone(), "a").await?;
        worker.config.model.timeout_ms = NonZeroU64::new(1_000).unwrap();
        let calls = Arc::new(AtomicU64::new(0));
        assert!(
            nanocode_platform::timeout(
                Duration::from_secs(5),
                worker.step(|| client(calls.clone(), Arc::new(AtomicBool::new(false))))
            )
            .await??
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(matches!(
            worker.attempts.list().await?[0].state,
            AttemptState::Failed { .. }
        ));
        assert!(!worker.step(|| panic!("timed-out task repeated")).await?);
        create(&policy, sql, "b").await?;
        worker.config.model.timeout_ms = NonZeroU64::new(15_000).unwrap();
        let fresh_calls = Arc::new(AtomicU64::new(0));
        assert!(
            worker
                .step(|| client(fresh_calls.clone(), Arc::new(AtomicBool::new(true))))
                .await?
        );
        assert_eq!(fresh_calls.load(Ordering::SeqCst), 2);
        assert!(matches!(
            worker.tasks.read(&TaskId::new("b")?).await?.state(),
            TaskState::WaitingForInput { .. }
        ));
        Ok(())
    }))
}

#[test]
fn tiny_wire_budget_never_reaches_transport_and_failed_reservation_stays_visible() -> Result<()> {
    runtime()?.block_on(Box::pin(async {
        let (_, policy, sql, mut worker) = fixture().await?;
        create(&policy, sql, "a").await?;
        worker.config.model.request_bytes = std::num::NonZeroUsize::new(1).unwrap();
        let calls = Arc::new(AtomicU64::new(0));
        assert!(
            worker
                .step(|| client(calls.clone(), Arc::new(AtomicBool::new(true))))
                .await?
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(matches!(
            worker.attempts.list().await?[0].state,
            AttemptState::Failed { .. }
        ));
        assert!(
            !worker
                .step(|| panic!("wire-budget failure was retried"))
                .await?
        );
        Ok(())
    }))
}

#[test]
fn all_enabled_backends_preserve_automatic_question_answer_and_review_boundaries() -> Result<()> {
    runtime()?.block_on(async {
        for kind in ["codex", "antigravity", "pi"] {
            let (_root, policy, sql, mut worker) = fixture().await?;
            crate::backend::checks::configure(&mut worker.config.model, kind);
            create(&policy, sql.clone(), "native-task").await?;
            let calls = Arc::new(AtomicU64::new(0));
            assert!(
                worker
                    .step(|| crate::backend::checks::workflow(kind, true, calls.clone()))
                    .await?
            );
            let task = worker.tasks.read(&TaskId::new("native-task")?).await?;
            let TaskState::WaitingForInput { request, .. } = task.state() else {
                return Err("expected durable question".into());
            };
            let request = request.clone();
            assert!(
                !worker
                    .step(|| crate::backend::checks::workflow(kind, true, calls.clone()))
                    .await?
            );
            worker
                .tasks
                .change(
                    task.binding(),
                    task.revision(),
                    TaskChange::Answer {
                        request,
                        answer: "Release A".into(),
                    },
                    desk::now()?,
                )
                .await?;
            assert!(
                worker
                    .step(|| crate::backend::checks::workflow(kind, true, calls.clone()))
                    .await?
            );
            let task = worker.tasks.read(&TaskId::new("native-task")?).await?;
            assert!(matches!(task.state(), TaskState::Reviewable { .. }));
            assert!(
                !worker
                    .step(|| crate::backend::checks::workflow(kind, true, calls.clone()))
                    .await?
            );
            assert_eq!(calls.load(Ordering::SeqCst), 6);
            assert_eq!(worker.status.requests.load(Ordering::SeqCst), 6);
            sql.close().await?;
        }
        Ok(())
    })
}
