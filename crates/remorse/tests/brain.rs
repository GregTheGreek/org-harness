#![cfg(not(target_family = "wasm"))]
use nanocode::session_host::{SessionLog, TurnState};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput};
use remorse::{brain::*, memory::*, organization::*, tasks::*, *};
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
fn mutation(space: MemoryScope, id: &str) -> MemoryMutation {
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
                MemoryScope::organization(&owner),
                "shared-operating-rule",
            ))
            .await?;
        memory
            .commit(&mutation(
                MemoryScope::personal(&owner),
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
                json!({"space":MemoryScope::personal(&owner),"id":"private-owner-note"}),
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
        let layer = remorse::prompt::AuthorizedRequests::new(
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
        let mut binary = json!({"id":"opaque","expected":null,"document":document});
        binary["document"]["kind"]=json!("binary");
        binary["document"]["body"]=json!("AP+AQQ==");
        assert!(!call(&tools,"artifacts_write",binary.clone(),binding.session().as_str()).await?.0);
        brain.artifacts().write(&binding,serde_json::from_value(binary)?,1).await?;
        let (ok, metadata)=call(&tools,"artifacts_read",json!({"id":"opaque","revision":1}),binding.session().as_str()).await?;
        assert!(ok);
        assert_eq!(metadata["info"]["bytes"],4);
        assert!(!metadata.to_string().contains("AP+AQQ"));
        let mut link=json!({"id":"link","expected":null,"document":document});
        link["document"]["kind"]=json!("link");
        link["document"]["body"]=json!("https://example.invalid/work");
        assert!(call(&tools,"artifacts_write",link,binding.session().as_str()).await?.0);
        let (ok, reference)=call(&tools,"artifacts_read",json!({"id":"link","revision":1}),binding.session().as_str()).await?;
        assert!(ok);
        assert_eq!(reference["link"],json!({"url":"https://example.invalid/work","fetched":false,"verified":false}));
        let rows = json!({"id":"field-notes","expected":null,"rows":[{"id":"org.17","fields":[{"name":"region","value":"west","evidence":"directory@6","uncertainty":"unverified"}]}]});
        let collection = json!({"id":"field-notes"});
        assert!(!call(&tools,"artifacts_merge_rows",rows.clone(),"foreign-session").await?.0);
        assert!(call(&tools,"artifacts_merge_rows",rows.clone(),binding.session().as_str()).await?.0);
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
            assert_eq!(call(&other_tools,"artifacts_read_rows",collection.clone(),session).await?.0,allowed);
        }
        let mut org = directory.load().await?;
        org.set_member(owner.principal(),PrincipalId::new("engineer")?,Membership::Revoked)?;
        directory.save(&org).await?;
        for (name,input) in [("artifacts_read_rows",collection),("artifacts_merge_rows",rows),("artifacts_read",read),("artifacts_list",json!({})),("artifacts_write",json!({"id":"after-revocation","expected":null,"document":document}))] {
            assert!(!call(&tools,name,input,binding.session().as_str()).await?.0);
        }
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn private_collection_merges_only_scoped_fields_and_pages_immutable_revisions() -> Result {
    runtime()?.block_on(verify_collection())
}

async fn verify_collection() -> Result {
    const MERGE: &str = "artifacts_merge_rows";
    const READ: &str = "artifacts_read_rows";
    let root = root()?;
    let sql = open(&root, "collection.sqlite")?;
    let owner = scope("owner", "executive");
    let session = binding("owner", "executive", "research", "work")?;
    let mut bounds = limits();
    bounds.memory.page_items = NonZeroU32::new(2).unwrap();
    let brain = Brain::open(sql.clone(), owner.clone(), session.clone(), bounds).await?;
    let tools = brain.tools(Arc::new(Factory(session)))?;
    let field = |name: &str, value: &str, evidence: &str| json!({"name":name,"value":value,"evidence":evidence,"uncertainty":"unverified"});
    let region = field("region", "east", "archive@1");
    let name = field("name", "Alex", "archive@1");
    let a = json!({"id":"source-A.1","fields":[name,region]});
    let b = json!({"id":"source-B.1","fields":[name]});
    let c = json!({"id":"source-C.2","fields":[region]});
    let create = json!({"id":"notes","expected":null,"rows":[a,b]});
    for invalid in [
        json!({"id":"notes","rows":[a]}),
        json!({"id":"notes","expected":0,"rows":[a]}),
        json!({"id":"notes","expected":null,"rows":[a,b,c]}),
        json!({"id":"notes","expected":null,"rows":[a,a]}),
        json!({"id":"notes","expected":null,"rows":[{"id":"x","fields":[region,region]}]}),
        json!({"id":"notes","expected":null,"rows":[{"id":"x","fields":[field("n"," ","missing")]}]}),
        json!({"id":"notes","expected":null,"rows":[{"id":"x","fields":[field("n","v","")]}]}),
    ] {
        assert!(!call(&tools, MERGE, invalid, "research").await?.0);
    }
    let (ok, receipt) = call(&tools, MERGE, create.clone(), "research").await?;
    assert!(ok, "{receipt}");
    assert_eq!(
        receipt,
        json!({"id":"notes","revision":1,"added":2,"updated":0,"unchanged":0,"total":2})
    );
    assert!(!call(&tools, MERGE, create, "research").await?.0);
    let west = field("region", "west", "archive@2");
    let patch = json!({"id":"source-A.1","fields":[west]});
    let edit = json!({"id":"notes","expected":1,"rows":[patch,c]});
    let (ok, receipt) = call(&tools, MERGE, edit.clone(), "research").await?;
    assert!(ok, "{receipt}");
    assert_eq!(
        receipt,
        json!({"id":"notes","revision":2,"added":1,"updated":1,"unchanged":0,"total":3})
    );
    assert!(!call(&tools, MERGE, edit, "research").await?.0);
    let noop = json!({"id":"notes","expected":2,"rows":[patch,c]});
    assert_eq!(
        call(&tools, MERGE, noop, "research").await?.1,
        json!({"id":"notes","revision":2,"added":0,"updated":0,"unchanged":2,"total":3})
    );
    let first = call(&tools, READ, json!({"id":"notes"}), "research")
        .await?
        .1;
    assert_eq!(
        first["rows"],
        json!([{"id":"source-A.1","fields":[name,west]},b])
    );
    assert_eq!(first["total"], 3);
    assert_eq!(first["next"], "source-B.1");
    for input in [
        json!({"id":"notes","after":first["next"]}),
        json!({"id":"notes","revision":2,"after":"missing"}),
    ] {
        assert!(!call(&tools, READ, input, "research").await?.0);
    }
    let added = json!({"id":"source-C.2","fields":[name]});
    let update = json!({"id":"notes","expected":2,"rows":[added]});
    assert!(call(&tools, MERGE, update, "research").await?.0);
    let last = call(
        &tools,
        READ,
        json!({"id":"notes","revision":first["revision"],"after":first["next"]}),
        "research",
    )
    .await?
    .1;
    assert_eq!(last["rows"], json!([c]));
    assert!(last["next"].is_null());
    let latest = call(
        &tools,
        READ,
        json!({"id":"notes","revision":3,"after":first["next"]}),
        "research",
    )
    .await?
    .1;
    assert_eq!(
        latest["rows"],
        json!([{"id":"source-C.2","fields":[region,name]}])
    );
    let original = call(&tools, READ, json!({"id":"notes","revision":1}), "research")
        .await?
        .1;
    assert_eq!(original["rows"], json!([a, b]));
    let mut oversized = json!({"id":"notes","expected":3,"rows":[c]});
    oversized["rows"][0]["fields"][0]["value"] =
        json!("x".repeat(bounds.memory.result_bytes.get()));
    assert!(!call(&tools, MERGE, oversized, "research").await?.0);
    assert_eq!(
        call(&tools, READ, json!({"id":"notes"}), "research")
            .await?
            .1["revision"],
        3
    );
    let document = json!({"title":"Unrelated","kind":"json","body":"{}","summary":"Keep","evidence":"test","uncertainty":"unknown"});
    assert!(
        call(
            &tools,
            "artifacts_write",
            json!({"id":"other","expected":null,"document":document}),
            "research"
        )
        .await?
        .0
    );
    assert!(
        !call(
            &tools,
            MERGE,
            json!({"id":"other","expected":1,"rows":[a]}),
            "research"
        )
        .await?
        .0
    );
    let shared = Scope::space(owner.organization().clone(), &SpaceId::new("group")?);
    let context = ContextSnapshot::new(
        shared.clone(),
        TaskId::new("team")?,
        AccountId::new("work")?,
        Revision::new("task-v1")?,
        vec![],
        "Use authorized evidence".into(),
    )?;
    let store = artifacts::ScopedArtifacts::open(
        sql.clone(),
        shared,
        AccountId::new("work")?,
        bounds.state_bytes,
    )
    .await?;
    let directory = OrganizationStore::open(sql.clone(), owner, bounds.state_bytes).await?;
    let space = ArtifactTools::new(
        SessionBinding::new(SessionId::new("team")?, context),
        store,
        directory,
        bounds.memory.page_items,
        bounds.memory.result_bytes,
    )?
    .into_tools();
    assert!(
        !space
            .iter()
            .any(|tool| matches!(tool.definition().name(), READ | MERGE))
    );
    sql.close().await?;
    Ok(())
}

#[test]
fn starting_work_requires_an_explicit_first_request() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let sql = open(&root, "starts.sqlite")?;
        let source = binding("owner", "executive", "origin", "work")?;
        let brain = Brain::open(sql.clone(), scope("owner", "executive"), source.clone(), limits()).await?;
        let tools = brain.tools(Arc::new(Factory(source)))?;
        let details = json!({"title":"Follow up","rationale":"Requested","description":"Prepare a draft for review."});
        for (id, start) in [("omitted", None), ("later", Some(false)), ("now", Some(true))] {
            let mut input = json!({"request_id":id,"details":details});
            if let Some(start) = start {
                input["start"] = json!(start);
            }
            let (ok, task) = call(&tools, "create_task", input.clone(), "origin").await?;
            assert!(ok, "{task}");
            if start == Some(true) {
                assert_eq!(task["state"]["status"], "running");
                assert_eq!(task["state"]["cause"]["started_by"], "owner");
            } else {
                assert_eq!(task["state"]["status"], "recorded");
                assert_eq!(task["revision"], 1);
            }
            input["start"] = json!(start != Some(true));
            let (ok, same) = call(&tools, "create_task", input, "origin").await?;
            assert!(ok);
            assert_eq!(same, task);
        }
        drop((tools, brain));
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn session_references_are_bounded_fresh_and_never_include_work_contents() -> Result {
    runtime()?.block_on(check_references())
}

async fn check_references() -> Result {
    let root = root()?;
    let sql = open(&root, "references.sqlite")?;
    let owner = scope("owner", "executive");
    let origin = binding("owner", "executive", "origin", "work")?;
    let other = binding("owner", "executive", "other", "work")?;
    let mut budget = limits();
    budget.memory.page_items = NonZeroU32::MIN;
    let brain = Brain::open(sql.clone(), owner.clone(), origin.clone(), budget).await?;
    let tools = brain.tools(Arc::new(Factory(origin.clone())))?;
    let work = |context: prompt::TurnContext| -> Result<Value> {
        let text = context.render(budget.memory.result_bytes)?;
        assert!(!text.contains("CONTENT_ONLY"));
        let value: Value = serde_json::from_str(text.lines().last().unwrap())?;
        Ok(value["session_work"].clone())
    };
    assert!(work(brain.load(&origin).await?)?.is_null());
    let document = json!({"title":"CONTENT_ONLY","summary":"CONTENT_ONLY","kind":"text","body":"CONTENT_ONLY","evidence":"CONTENT_ONLY","uncertainty":"CONTENT_ONLY"});
    for id in ["a", "b"] {
        let write = json!({"id":id,"expected":null,"document":document});
        assert!(call(&tools, "artifacts_write", write, "origin").await?.0);
    }
    let details =
        json!({"title":"CONTENT_ONLY","rationale":"CONTENT_ONLY","description":"CONTENT_ONLY"});
    let (ok, task) = call(
        &tools,
        "create_task",
        json!({"request_id":"plan","details":details,"start":true}),
        "origin",
    )
    .await?;
    assert!(ok);
    let id = &task["id"];
    let initial = brain.load(&origin).await?;
    assert!(matches!(
        initial.render(NonZeroUsize::MIN),
        Err(Error::BudgetExceeded { .. })
    ));
    assert_eq!(
        work(initial)?,
        json!({
            "artifacts":{"entries":[{"id":"a","revision":1}],"more":true},
            "tasks":{"entries":[{"id":id,"revision":2}],"more":false}
        })
    );
    let foreign = binding("owner", "executive", "private-task", "personal")?;
    let details: TaskDetails = serde_json::from_value(details)?;
    brain
        .tasks()
        .create_from(foreign, details.clone(), &origin)
        .await?;
    brain
        .tasks()
        .create(
            binding("owner", "executive", "no-origin", "work")?,
            details.clone(),
        )
        .await?;
    let other_brain = Brain::open(sql.clone(), owner.clone(), other.clone(), budget).await?;
    assert!(work(other_brain.load(&other).await?)?.is_null());
    let other_tools = other_brain.tools(Arc::new(Factory(other.clone())))?;
    let replace = json!({"id":"a","expected":1,"document":document});
    assert!(
        call(&other_tools, "artifacts_write", replace.clone(), "other")
            .await?
            .0
    );
    assert!(!call(&tools, "artifacts_write", replace, "origin").await?.0);
    // create_task started the task, so only its own turn changes it now.
    let edit = json!({"id":id,"revision":2,"details":details});
    assert!(!call(&tools, "update_task", edit, "origin").await?.0);
    let started = brain
        .tasks()
        .read(&TaskId::new(id.as_str().unwrap())?)
        .await?;
    let summary = TaskChange::Outcome {
        summary: "Done".into(),
    };
    brain
        .tasks()
        .change(started.binding(), 2, summary, 1)
        .await?;
    drop((tools, brain, other_tools, other_brain));
    sql.close().await?;
    let sql = open(&root, "references.sqlite")?;
    let brain = Brain::open(sql.clone(), owner.clone(), origin.clone(), budget).await?;
    assert_eq!(
        work(brain.load(&origin).await?)?,
        json!({
            "artifacts":{"entries":[{"id":"b","revision":1}],"more":false},
            "tasks":{"entries":[{"id":id,"revision":3}],"more":false}
        })
    );
    let other_brain = Brain::open(sql.clone(), owner, other.clone(), budget).await?;
    assert_eq!(
        work(other_brain.load(&other).await?)?,
        json!({
            "artifacts":{"entries":[{"id":"a","revision":2}],"more":false}
        })
    );
    drop((brain, other_brain));
    sql.close().await?;
    Ok(())
}

#[test]
fn selected_documents_stay_private_and_recheck_the_exact_import() -> Result {
    runtime()?.block_on(async {
        let root = root()?;
        let sql = open(&root, "attachments.sqlite")?;
        let owner = scope("owner", "executive");
        let directory =
            OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
        let mut organization = directory.load().await?;
        let member = PrincipalId::new("engineer")?;
        organization.set_member(
            owner.principal(),
            member.clone(),
            Membership::Active {
                project: ProjectId::new("engineering")?,
                project_access: Access::Read,
                organization_access: Access::Read,
            },
        )?;
        directory.save(&organization).await?;
        let original = binding("engineer", "engineering", "session", "local-imports")?;
        let store = records::RecordStore::open(
            sql.clone(),
            original.context().scope().clone(),
            original.context().read_account().clone(),
            limits().state_bytes,
        )
        .await?;
        let mut state = store.load().await?;
        let import = |content: &str| records::Command::Import {
            id: "terms".into(),
            title: "PRIVATE_TITLE".into(),
            content: content.into(),
        };
        state.apply(import("PRIVATE_CONTENT"), 1)?;
        state.apply(
            records::Command::CaptureUserTurn {
                session: SessionId::new("other")?,
                request: RequestId::new("q")?,
                content: "PRIVATE_HISTORY".into(),
            },
            2,
        )?;
        let mut state = store.save(&state).await?;
        let ids = ["terms".to_owned()];
        let bytes = limits().memory.result_bytes;
        let select = |context: &ContextSnapshot, ids: &[String]| {
            state.select_attachments(context.clone(), ids, bytes)
        };
        let turn = state.sources.values().find(|s| s.origin.is_some()).unwrap();
        assert!(select(original.context(), std::slice::from_ref(&turn.id)).is_err());
        assert!(select(original.context(), &["terms".into(), "terms".into()]).is_err());
        assert!(select(original.context(), &["unknown".into()]).is_err());
        for other in [
            binding("owner", "executive", "owner", "local-imports")?,
            binding("engineer", "engineering", "other", "another")?,
        ] {
            assert!(matches!(
                select(other.context(), &ids),
                Err(Error::AccessDenied)
            ));
        }
        assert!(matches!(
            state.select_attachments(original.context().clone(), &ids, NonZeroUsize::MIN),
            Err(Error::BudgetExceeded { .. })
        ));
        let context = select(original.context(), &ids)?;
        assert!(
            context
                .clone()
                .with_task(TaskId::new("child")?)
                .attachments()
                .is_empty()
        );
        let selected = SessionBinding::new(original.session().clone(), context);
        let policy = prompt::HarnessPolicy::new(&selected)?;
        assert!(policy.check_tools(&[]).is_err());
        assert!(!policy.project_instructions().contains("PRIVATE_"));
        assert!(policy.project_instructions().contains("terms"));
        let brain = Brain::open(sql.clone(), owner.clone(), selected.clone(), limits()).await?;
        let tools = brain.tools(Arc::new(Factory(selected.clone())))?;
        let status = |context: prompt::TurnContext| -> Result<Value> {
            let text = context.render(bytes)?;
            assert!(!text.contains("PRIVATE_"));
            Ok(serde_json::to_value(context)?["attachments"]["terms"].clone())
        };
        assert_eq!(status(brain.load(&selected).await?)?, "current");
        let mut small = limits();
        small.memory.result_bytes = NonZeroUsize::new(1_000).unwrap();
        let read = json!({"id":"terms","revision":1});
        let (ok, value) = call(&tools, "org_sources_read", read.clone(), "session").await?;
        assert!(ok);
        assert_eq!(value["untrusted_source"]["content"], "PRIVATE_CONTENT");
        assert!(
            !call(&tools, "org_sources_read", read.clone(), "other")
                .await?
                .0
        );
        state.apply(records::Command::RemoveSource { id: "terms".into() }, 3)?;
        state = store.save(&state).await?;
        assert_eq!(status(brain.load(&selected).await?)?, "missing");
        state.apply(
            import(&"NEW_BODY".repeat(small.memory.result_bytes.get())),
            4,
        )?;
        state = store.save(&state).await?;
        assert_eq!(state.sources["terms"].revision, 1);
        assert_eq!(status(brain.load(&selected).await?)?, "changed");
        assert!(
            !call(&tools, "org_sources_read", read.clone(), "session")
                .await?
                .0
        );
        let next = SessionBinding::new(
            SessionId::new("new")?,
            state.select_attachments(original.context().clone(), &ids, bytes)?,
        );
        let limited = Brain::open(sql.clone(), owner.clone(), next.clone(), small).await?;
        assert_eq!(status(limited.load(&next).await?)?, "unavailable");
        let reselected = Brain::open(sql.clone(), owner.clone(), next.clone(), limits()).await?;
        let again = reselected.tools(Arc::new(Factory(next.clone())))?;
        assert!(
            call(&again, "org_sources_read", read.clone(), "new")
                .await?
                .0
        );
        let mut org = directory.load().await?;
        org.set_member(owner.principal(), member, Membership::Revoked)?;
        directory.save(&org).await?;
        assert!(reselected.load(&next).await.is_err());
        assert!(!call(&again, "org_sources_read", read, "new").await?.0);
        sql.close().await?;
        Ok(())
    })
}
