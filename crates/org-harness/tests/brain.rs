#![cfg(not(target_family = "wasm"))]
use nanocode::session_host::{SessionLog, TurnState};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput};
use org_harness::{brain::*, memory::*, organization::*, tasks::*, *};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn limits() -> BrainLimits {
    BrainLimits {
        state_bytes: NonZeroUsize::new(1_000_000).unwrap(),
        memory: MemoryLimits {
            page_items: NonZeroU32::new(10).unwrap(),
            result_bytes: NonZeroUsize::new(100_000).unwrap(),
        },
    }
}
fn scope(member: &str, project: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(member).unwrap(),
        ProjectId::new(project).unwrap(),
    )
}
fn binding(member: &str, project: &str, session: &str, account: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(session)?,
        ContextSnapshot::new(
            scope(member, project),
            TaskId::new(session)?,
            AccountId::new(account)?,
            Revision::new("task-v1")?,
            vec![],
            "Use authorized evidence and preserve approvals".into(),
        )?,
    ))
}
fn root() -> Result<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/brain")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(root)
}
fn open(root: &std::path::Path, name: &str) -> Result<Arc<Sqlite>> {
    Ok(Arc::new(Sqlite::open(&root.join(name), Synchronous::Full)?))
}
struct Factory(SessionBinding);
impl TaskBindingFactory for Factory {
    fn bind(&self, task: TaskId, session: SessionId) -> std::result::Result<SessionBinding, Error> {
        Ok(SessionBinding::new(
            session,
            ContextSnapshot::new(
                self.0.context().scope().clone(),
                task,
                self.0.context().read_account().clone(),
                Revision::new("task-v1")?,
                vec![],
                "Use authorized evidence and preserve approvals".into(),
            )?,
        ))
    }
}
async fn call(
    tools: &[FunctionTool],
    name: &str,
    input: Value,
    session: &str,
) -> Result<(bool, Value)> {
    let tool = tools
        .iter()
        .find(|tool| tool.definition().name() == name)
        .ok_or("missing tool")?;
    let output = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&input)?),
            ToolContext::new("brain-check", session, "call", &[], 100_000),
        )
        .await?;
    let raw = output.output.structured_result();
    let text = raw.as_str().ok_or("expected tool result text")?;
    Ok((
        output.success,
        if output.success {
            serde_json::from_str(text)?
        } else {
            json!(text)
        },
    ))
}
fn mutation(space: MemorySpace, id: &str) -> MemoryMutation {
    MemoryMutation {
        space,
        id: MemoryId::new(id).unwrap(),
        expected: None,
        request: RequestId::new(id).unwrap(),
        at_ms: 1,
        replacement: NoteState::Active {
            note: Note {
                title: id.into(),
                summary: id.into(),
                document: id.into(),
                kind: MemoryKind::Reference,
                provenance: Provenance::Unknown,
            },
        },
    }
}
#[test]
fn portable_brain_reopens_shared_organization_memory_without_sharing_private_state() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let sql = open(&root, "organization.sqlite")?;
        let owner = scope("owner", "executive");
        let directory =
            OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
        let mut organization = directory.load().await?;
        organization.set_member(
            owner.principal(),
            PrincipalId::new("engineer")?,
            Membership::Active {
                project: ProjectId::new("engineering")?,
                project_access: Access::Read,
                organization_access: Access::Read,
            },
        )?;
        directory.save(&organization).await?;
        let memory = MemoryStore::open(sql.clone())
            .await?
            .scoped(directory.load().await?.authorize_scope(&owner)?);
        memory
            .commit(&mutation(
                MemorySpace::organization(&owner),
                "shared-operating-rule",
            ))
            .await?;
        memory
            .commit(&mutation(
                MemorySpace::personal(&owner),
                "private-owner-note",
            ))
            .await?;
        let binding = binding(
            "engineer",
            "engineering",
            "engineering-session",
            "engineering-imports",
        )?;
        let brain =
            Arc::new(Brain::open(sql.clone(), owner.clone(), binding.clone(), limits()).await?);
        let tools = brain.tools(Arc::new(Factory(binding.clone())))?;
        let (ok, result) = call(
            &tools,
            "memory_search",
            json!({"query":""}),
            binding.session().as_str(),
        )
        .await?;
        assert!(ok, "{result}");
        assert_eq!(result["entries"].as_array().unwrap().len(), 1);
        assert_eq!(result["entries"][0]["id"], "shared-operating-rule");
        assert!(
            !call(
                &tools,
                "memory_read",
                json!({"space":MemorySpace::personal(&owner),"id":"private-owner-note"}),
                binding.session().as_str()
            )
            .await?
            .0
        );
        let context = brain.load(&binding).await?;
        let rendered = context.render(limits().memory.result_bytes)?;
        assert!(!rendered.contains("private-owner-note"));
        assert!(rendered.contains("engineering-imports"));
        let forged = SessionBinding::new(
            binding.session().clone(),
            ContextSnapshot::new(
                binding.context().scope().clone(),
                binding.context().task().clone(),
                AccountId::new("different-account")?,
                Revision::new("task-v1")?,
                vec![],
                "Changed policy".into(),
            )?,
        );
        assert!(matches!(
            brain.load(&forged).await,
            Err(Error::BindingConflict)
        ));
        assert!(matches!(
            Brain::open(sql.clone(), owner.clone(), forged, limits()).await,
            Err(Error::BindingConflict)
        ));
        drop((tools, brain, memory, directory));
        sql.close().await?;
        let sql = open(&root, "organization.sqlite")?;
        let brain =
            Arc::new(Brain::open(sql.clone(), owner.clone(), binding.clone(), limits()).await?);
        let tools = brain.tools(Arc::new(Factory(binding.clone())))?;
        assert!(
            call(
                &tools,
                "memory_read",
                json!({"id":"shared-operating-rule"}),
                binding.session().as_str()
            )
            .await?
            .0
        );
        let directory =
            OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
        let mut organization = directory.load().await?;
        organization.set_member(
            owner.principal(),
            PrincipalId::new("engineer")?,
            Membership::Revoked,
        )?;
        directory.save(&organization).await?;
        assert!(matches!(
            brain.check(&binding).await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            brain.load(&binding).await,
            Err(Error::AccessDenied)
        ));
        assert!(
            !call(
                &tools,
                "memory_read",
                json!({"id":"shared-operating-rule"}),
                binding.session().as_str()
            )
            .await?
            .0
        );
        assert!(matches!(
            Brain::open(sql.clone(), owner, binding, limits()).await,
            Err(Error::AccessDenied)
        ));
        sql.close().await?;
        Ok(())
    })
}
struct LoseAck {
    sql: Arc<Sqlite>,
    armed: AtomicBool,
}
impl Sql for LoseAck {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            if operation == "tasks.ack" && self.armed.swap(false, Ordering::SeqCst) {
                return Err(StoreError::Backend(
                    "lost organization acknowledgement".into(),
                ));
            }
            self.sql.transaction(operation, statements).await
        })
    }
}
fn details() -> TaskDetails {
    TaskDetails {
        title: "Inspect release".into(),
        rationale: "Resolve evidence gap".into(),
        description: "Read sources and prepare a reviewable outcome; do not send anything".into(),
    }
}
#[test]
fn split_task_and_session_storage_recovers_lost_ack_but_never_replays_running_work() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let organization = open(&root, "organization.sqlite")?;
        let session = open(&root, "session.sqlite")?;
        let binding = binding("owner", "executive", "attached", "imports")?;
        let tasks = ScopedTasks::open(Arc::new(LoseAck { sql: organization.clone(), armed: AtomicBool::new(true) }), binding.context().scope().clone(), limits().state_bytes).await?;
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        assert!(prepare_task_inbox(session.clone(), &tasks, &binding, limits().memory.result_bytes).await.is_err());
        assert_eq!(tasks.pending_events(&binding).await?.len(), 1);
        let migrated = SessionLog::migrate(&*session).await?;
        let log = SessionLog::new(session.clone(), binding.session().as_str(), &migrated);
        let queued = log.pending().await?;
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].state, TurnState::Queued);
        let request = queued[0].request_id.clone();
        drop((tasks, log));
        organization.close().await?;
        session.close().await?;
        let organization = open(&root, "organization.sqlite")?;
        let session = open(&root, "session.sqlite")?;
        let tasks = ScopedTasks::open(organization.clone(), binding.context().scope().clone(), limits().state_bytes).await?;
        let log = prepare_task_inbox(session.clone(), &tasks, &binding, limits().memory.result_bytes).await?;
        assert!(tasks.pending_events(&binding).await?.is_empty());
        let queued = log.pending().await?;
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].request_id, request);
        assert!(log.start(&request).await?.is_some());
        log.flush().await?;
        drop((log, tasks));
        organization.close().await?;
        session.close().await?;
        let organization = open(&root, "organization.sqlite")?;
        let session = open(&root, "session.sqlite")?;
        let tasks = ScopedTasks::open(organization.clone(), binding.context().scope().clone(), limits().state_bytes).await?;
        let result = prepare_task_inbox(session.clone(), &tasks, &binding, limits().memory.result_bytes).await;
        assert!(matches!(result, Err(Error::InvalidInput(message)) if message.contains("uncertain outcome")));
        assert_eq!(tasks.read(binding.context().task()).await?.revision(), 2);
        organization.close().await?;
        session.close().await?;
        Ok(())
    })
}
#[test]
fn repeated_alarm_admission_respects_followup_time_and_supersedes_only_queued_work() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let organization = open(&root, "organization.sqlite")?;
        let session = open(&root, "session.sqlite")?;
        let binding = binding("owner", "executive", "followup", "imports")?;
        let tasks = ScopedTasks::open(
            organization.clone(),
            binding.context().scope().clone(),
            limits().state_bytes,
        )
        .await?;
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let log = prepare_task_inbox(
            session.clone(),
            &tasks,
            &binding,
            limits().memory.result_bytes,
        )
        .await?;
        let previous = log.pending().await?[0].request_id.clone();
        tasks
            .change(
                &binding,
                2,
                TaskChange::Schedule {
                    id: RequestId::new("later")?,
                    run_at_ms: 10,
                    instruction: "Check release; report missing evidence if it has not appeared"
                        .into(),
                },
                2,
            )
            .await?;
        advance_due_tasks(&tasks, 9).await?;
        let log = prepare_task_inbox(
            session.clone(),
            &tasks,
            &binding,
            limits().memory.result_bytes,
        )
        .await?;
        assert!(log.pending().await?.is_empty());
        assert!(matches!(
            tasks.read(binding.context().task()).await?.state(),
            TaskState::WaitingForFollowup { .. }
        ));
        for _ in 0..2 {
            advance_due_tasks(&tasks, 10).await?;
        }
        for _ in 0..2 {
            prepare_task_inbox(
                session.clone(),
                &tasks,
                &binding,
                limits().memory.result_bytes,
            )
            .await?;
        }
        let queued = log.pending().await?;
        assert_eq!(queued.len(), 1);
        assert_ne!(queued[0].request_id, previous);
        assert_eq!(tasks.read(binding.context().task()).await?.revision(), 4);
        assert!(tasks.pending_events(&binding).await?.is_empty());
        organization.close().await?;
        session.close().await?;
        Ok(())
    })
}

struct SupersedeDuringIntake {
    sql: Arc<Sqlite>,
    tasks: ScopedTasks,
    binding: SessionBinding,
    armed: AtomicBool,
}
impl Sql for SupersedeDuringIntake {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            if operation == "pending" && self.armed.swap(false, Ordering::SeqCst) {
                self.tasks
                    .change(
                        &self.binding,
                        2,
                        TaskChange::Followup {
                            message: "Use the corrected scope".into(),
                        },
                        2,
                    )
                    .await
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
            }
            self.sql.transaction(operation, statements).await
        })
    }
}
#[test]
fn intake_rechecks_canonical_state_when_member_supersedes_work_during_session_read() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let organization = open(&root, "organization.sqlite")?;
        let session = open(&root, "session.sqlite")?;
        let binding = binding("owner", "executive", "racing-intake", "imports")?;
        let tasks = ScopedTasks::open(
            organization.clone(),
            binding.context().scope().clone(),
            limits().state_bytes,
        )
        .await?;
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let log = prepare_task_inbox(
            session.clone(),
            &tasks,
            &binding,
            limits().memory.result_bytes,
        )
        .await?;
        let before = log.pending().await?[0].request_id.clone();
        drop(log);
        let sql = Arc::new(SupersedeDuringIntake {
            sql: session.clone(),
            tasks: tasks.clone(),
            binding: binding.clone(),
            armed: AtomicBool::new(true),
        });
        let log =
            prepare_task_inbox(sql.clone(), &tasks, &binding, limits().memory.result_bytes).await?;
        assert!(!sql.armed.load(Ordering::SeqCst));
        let pending = log.pending().await?;
        assert_eq!(
            pending.len(),
            1,
            "superseded and current work must not both remain runnable"
        );
        assert_ne!(pending[0].request_id, before);
        assert_eq!(
            log.turn(&before).await?.unwrap().state,
            TurnState::Cancelled
        );
        assert_eq!(tasks.read(binding.context().task()).await?.revision(), 3);
        organization.close().await?;
        session.close().await?;
        Ok(())
    })
}

struct CountedRequests(Arc<std::sync::atomic::AtomicUsize>);
impl nanocode_http::layer::Layer for CountedRequests {
    fn send<'a>(
        &'a self,
        request: nanocode_http::layer::Request,
        next: nanocode_http::layer::Next<'a>,
    ) -> nanocode_http::layer::BoxFuture<
        'a,
        std::result::Result<nanocode_http::layer::Response, nanocode_http::layer::Error>,
    > {
        self.0.fetch_add(1, Ordering::SeqCst);
        next.send(request)
    }
}
struct CountedSender(std::sync::atomic::AtomicUsize);
impl nanocode_http::layer::Sender for CountedSender {
    fn send(
        &self,
        _request: nanocode_http::layer::Request,
    ) -> nanocode_http::layer::BoxFuture<
        '_,
        std::result::Result<nanocode_http::layer::Response, nanocode_http::layer::Error>,
    > {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Err(nanocode_http::layer::Error::new(
                "synthetic transport outcome",
            ))
        })
    }
}
fn model_request() -> nanocode_http::layer::Request {
    nanocode_http::layer::Request {
        method: nanocode_http::Method::POST,
        url: "https://synthetic.invalid/messages".into(),
        headers: nanocode_http::types::HeaderMap::new(),
        body: nanocode_http::layer::RequestBody::new(),
    }
}
#[test]
fn portable_permit_keeps_final_handoff_but_fences_new_events_membership_and_request_layers()
-> Result {
    use nanocode_http::layer::{Layer, Next};
    runtime()?.block_on(async {
        let root = root()?;
        let sql = open(&root, "organization.sqlite")?;
        let owner = scope("owner", "executive");
        let directory =
            OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
        let mut org = directory.load().await?;
        let member = PrincipalId::new("member")?;
        let membership = Membership::Active {
            project: ProjectId::new("executive")?,
            project_access: Access::Read,
            organization_access: Access::Read,
        };
        org.set_member(owner.principal(), member.clone(), membership.clone())?;
        directory.save(&org).await?;
        let binding = binding("member", "executive", "guarded", "imports")?;
        let tasks = ScopedTasks::open(
            sql.clone(),
            binding.context().scope().clone(),
            limits().state_bytes,
        )
        .await?;
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let event = tasks.latest_event(&binding).await?.unwrap();
        let deadline = nanocode::platform::Instant::now() + std::time::Duration::from_secs(15);
        let permit = Arc::new(
            TaskPermit::admit(
                directory.clone(),
                membership.clone(),
                tasks.clone(),
                binding.clone(),
                event.clone(),
                deadline,
            )
            .await?,
        );
        let foreign = SessionBinding::new(SessionId::new("foreign")?, binding.context().clone());
        assert!(matches!(
            permit.check(&foreign).await,
            Err(Error::AccessDenied)
        ));
        let budgets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sender = CountedSender(std::sync::atomic::AtomicUsize::new(0));
        let layer = org_harness::prompt::AuthorizedRequests::new(
            binding.clone(),
            permit.clone(),
            CountedRequests(budgets.clone()),
        );
        assert_eq!(
            layer
                .send(model_request(), Next::new(&sender))
                .await
                .err()
                .unwrap()
                .detail(),
            "synthetic transport outcome"
        );
        assert_eq!(budgets.load(Ordering::SeqCst), 1);
        assert_eq!(sender.0.load(Ordering::SeqCst), 1);
        tasks
            .change(
                &binding,
                2,
                TaskChange::RequestInput {
                    request: RequestId::new("q")?,
                    message: "Which release?".into(),
                },
                2,
            )
            .await?;
        permit.check(&binding).await?;
        assert!(
            TaskPermit::admit(
                directory.clone(),
                membership.clone(),
                tasks.clone(),
                binding.clone(),
                event,
                deadline
            )
            .await
            .is_err()
        );
        tasks
            .change(
                &binding,
                3,
                TaskChange::Answer {
                    request: RequestId::new("q")?,
                    answer: "Release A".into(),
                },
                3,
            )
            .await?;
        let blocked = layer
            .send(model_request(), Next::new(&sender))
            .await
            .err()
            .unwrap();
        assert!(blocked.detail().contains("no further request dispatched"));
        assert_eq!(budgets.load(Ordering::SeqCst), 1);
        assert_eq!(sender.0.load(Ordering::SeqCst), 1);
        let event = tasks.latest_event(&binding).await?.unwrap();
        let permit = TaskPermit::admit(
            directory.clone(),
            membership.clone(),
            tasks.clone(),
            binding.clone(),
            event.clone(),
            deadline,
        )
        .await?;
        assert!(
            TaskPermit::admit(
                directory.clone(),
                membership.clone(),
                tasks.clone(),
                binding.clone(),
                event.clone(),
                nanocode::platform::Instant::now()
            )
            .await
            .is_err()
        );
        let mut org = directory.load().await?;
        org.set_member(owner.principal(), member, Membership::Revoked)?;
        directory.save(&org).await?;
        assert!(matches!(
            permit.check(&binding).await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            TaskPermit::admit(directory, membership, tasks, binding, event, deadline).await,
            Err(Error::AccessDenied)
        ));
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn artifact_tools_preserve_private_scope_membership_and_memory_approval_boundaries() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let sql = open(&root, "artifacts.sqlite")?;
        let owner = scope("owner", "executive");
        let directory = OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
        let mut org = directory.load().await?;
        org.set_member(owner.principal(), PrincipalId::new("engineer")?, Membership::Active {
            project: ProjectId::new("engineering")?, project_access: Access::Read, organization_access: Access::Read,
        })?;
        directory.save(&org).await?;
        let binding = binding("engineer", "engineering", "artifact-session", "business")?;
        let brain = Brain::open(sql.clone(), owner.clone(), binding.clone(), limits()).await?;
        let tools = brain.tools(Arc::new(Factory(binding.clone())))?;
        let document = json!({"title":"Report","summary":"Evidence gaps","kind":"markdown","body":"# Private report","evidence":"Synthetic source","uncertainty":"Not independently verified"});
        let write = json!({"id":"report","expected":null,"document":document});
        assert!(!call(&tools,"artifacts_write",write.clone(),"foreign-session").await?.0);
        let (ok, info) = call(&tools,"artifacts_write",write.clone(),binding.session().as_str()).await?;
        assert!(ok);
        assert_eq!(info["revision"],1);
        assert!(!call(&tools,"artifacts_write",write,binding.session().as_str()).await?.0);
        let read = json!({"id":"report","revision":1});
        assert!(call(&tools,"artifacts_read",read.clone(),binding.session().as_str()).await?.0);
        assert!(call(&tools,"memory_search",json!({"query":""}),binding.session().as_str()).await?.1["entries"].as_array().unwrap().is_empty());
        assert_eq!(call(&tools,"actions_list",json!({}),binding.session().as_str()).await?.1,json!([]));
        for (member, project, session, account, allowed) in [
            ("engineer","engineering","next","business",true),
            ("engineer","engineering","personal","personal",false),
            ("owner","executive","owner","business",false),
        ] {
            let next = SessionBinding::new(SessionId::new(session)?,ContextSnapshot::new(scope(member,project),TaskId::new(session)?,AccountId::new(account)?,Revision::new("v1")?,vec![],"Authorized evidence only".into())?);
            let other = Brain::open(sql.clone(),owner.clone(),next.clone(),limits()).await?;
            let other_tools = other.tools(Arc::new(Factory(next)))?;
            assert_eq!(call(&other_tools,"artifacts_read",read.clone(),session).await?.0,allowed);
        }
        let mut org = directory.load().await?;
        org.set_member(owner.principal(),PrincipalId::new("engineer")?,Membership::Revoked)?;
        directory.save(&org).await?;
        for (name,input) in [("artifacts_read",read),("artifacts_list",json!({})),("artifacts_write",json!({"id":"after-revocation","expected":null,"document":document}))] {
            assert!(!call(&tools,name,input,binding.session().as_str()).await?.0);
        }
        sql.close().await?;
        Ok(())
    })
}
