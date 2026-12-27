#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput};
use org_harness::{organization::*, tasks::*, *};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn bytes() -> NonZeroUsize {
    NonZeroUsize::new(1_000_000).unwrap()
}
fn scope(user: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(user).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn binding(user: &str, task: &str, session: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(session)?,
        ContextSnapshot::new(
            scope(user),
            TaskId::new(task)?,
            AccountId::new("imports")?,
            Revision::new("task-v1")?,
            vec![],
            "POLICY_MUST_NOT_APPEAR_IN_CATALOG".into(),
        )?,
    ))
}
fn details(title: &str) -> TaskDetails {
    TaskDetails {
        title: title.into(),
        rationale: "Supported by source A".into(),
        description: "Investigate source A; prepare evidence and disclose uncertainty".into(),
    }
}
struct Factory(Scope);
impl TaskBindingFactory for Factory {
    fn bind(&self, task: TaskId, session: SessionId) -> std::result::Result<SessionBinding, Error> {
        Ok(SessionBinding::new(
            session,
            ContextSnapshot::new(
                self.0.clone(),
                task,
                AccountId::new("imports")?,
                Revision::new("task-v1")?,
                vec![],
                "POLICY_MUST_NOT_APPEAR_IN_CATALOG".into(),
            )?,
        ))
    }
}
fn tools(tasks: ScopedTasks, max_bytes: NonZeroUsize) -> Result<Vec<FunctionTool>> {
    Ok(TaskCatalog::new(
        binding("alice", "foreground", "session")?,
        tasks,
        Arc::new(Factory(scope("alice"))),
        NonZeroU32::new(2).unwrap(),
        max_bytes,
    )?
    .into_tools())
}
async fn call(
    tools: &[FunctionTool],
    name: &str,
    input: Value,
    session: &str,
) -> Result<(bool, String)> {
    let tool = tools
        .iter()
        .find(|tool| tool.definition().name() == name)
        .ok_or("missing tool")?;
    let result = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&input)?),
            ToolContext::new("catalog", session, "call", &[], usize::MAX),
        )
        .await?;
    Ok((
        result.success,
        result
            .output
            .structured_result()
            .as_str()
            .ok_or("expected text result")?
            .to_owned(),
    ))
}
async fn fixture() -> Result<(std::path::PathBuf, Arc<Sqlite>, ScopedTasks)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/task-catalog")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(&root.join("state.sqlite"), Synchronous::Full)?);
    let tasks = ScopedTasks::open(sql.clone(), scope("alice"), bytes()).await?;
    Ok((root, sql, tasks))
}
#[test]
fn catalog_pages_are_scoped_complete_and_do_not_disclose_pinned_policy() -> Result {
    runtime()?.block_on(async {
        let (_, sql, tasks) = fixture().await?;
        for id in ["a", "b", "c"] {
            tasks.create(binding("alice", id, id)?, details(id)).await?;
        }
        ScopedTasks::open(sql, scope("bob"), bytes())
            .await?
            .create(
                binding("bob", "private", "private")?,
                details("BOB_PRIVATE"),
            )
            .await?;
        let first = tasks.page(None, NonZeroU32::new(2).unwrap()).await?;
        assert_eq!(
            first
                .entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(first.next.as_ref().map(TaskId::as_str), Some("b"));
        let second = tasks
            .page(first.next.as_ref(), NonZeroU32::new(2).unwrap())
            .await?;
        assert_eq!(second.entries.len(), 1);
        assert_eq!(second.entries[0].id.as_str(), "c");
        assert!(second.next.is_none());
        let tools = tools(tasks, bytes())?;
        let (ok, output) = call(&tools, "list_tasks", json!({}), "session").await?;
        assert!(ok, "{output}");
        assert!(!output.contains("POLICY_MUST_NOT"));
        assert!(!output.contains("BOB_PRIVATE"));
        assert!(
            !call(&tools, "read_task", json!({"id":"private"}), "session")
                .await?
                .0
        );
        assert!(!call(&tools, "list_tasks", json!({}), "foreign").await?.0);
        Ok(())
    })
}
#[test]
fn catalog_record_edit_withdraw_and_reopen_never_start_work() -> Result {
    runtime()?.block_on(async {
        let (root, sql, tasks) = fixture().await?;
        let catalog = tools(tasks.clone(), bytes())?;
        let input = json!({"request_id":"intent-a","details":details("First title")});
        let (ok, output) = call(&catalog, "create_task", input.clone(), "session").await?;
        assert!(ok, "{output}");
        let recorded: TaskSummary = serde_json::from_str(&output)?;
        assert!(matches!(recorded.state, TaskState::Recorded {}));
        assert_eq!(
            nanocode::platform::Uuid::parse_str(recorded.session.as_str())?.get_version_num(),
            7
        );
        assert_eq!(tasks.list().await?.len(), 1);
        assert!(
            call(&catalog, "create_task", input.clone(), "session")
                .await?
                .0
        );
        // The recording session is the task's origin, recorded once across retries.
        let origins = tasks.origins().await?;
        assert_eq!(origins.len(), 1);
        assert_eq!(origins[&recorded.id].as_str(), "session");
        let current = tasks.read(&recorded.id).await?;
        assert!(tasks.pending_events(current.binding()).await?.is_empty());
        let revised = json!({"id":recorded.id,"revision":1,"details":details("Revised title")});
        assert!(
            call(&catalog, "update_task", revised.clone(), "session")
                .await?
                .0
        );
        assert!(!call(&catalog, "update_task", revised, "session").await?.0);
        assert!(!call(&catalog, "create_task", input, "session").await?.0);
        let current = tasks.read(&recorded.id).await?;
        assert_eq!(current.details().title, "Revised title");
        assert_eq!(current.binding().session(), &recorded.session);
        assert_eq!(current.revision(), 2);
        assert!(
            call(
                &catalog,
                "dismiss_task",
                json!({"id":recorded.id,"revision":2,"reason":"User abandoned work"}),
                "session"
            )
            .await?
            .0
        );
        drop((catalog, current, tasks));
        sql.close().await?;
        let sql = Arc::new(Sqlite::open(&root.join("state.sqlite"), Synchronous::Full)?);
        let tasks = ScopedTasks::open(sql, scope("alice"), bytes()).await?;
        let current = tasks.read(&recorded.id).await?;
        assert!(matches!(current.state(), TaskState::Cancelled { .. }));
        assert_eq!(current.revision(), 3);
        assert!(tasks.pending_events(current.binding()).await?.is_empty());
        assert_eq!(tasks.list().await?.len(), 1);
        Ok(())
    })
}
#[test]
fn catalog_budgets_and_unknown_arguments_fail_before_mutation() -> Result {
    runtime()?.block_on(async {
        let (_, _, tasks) = fixture().await?;
        let catalog = tools(tasks.clone(), bytes())?;
        for extra in ["start_work", "scope", "role", "session_id", "approval"] {
            let mut input = json!({"request_id":"intent","details":details("Title")});
            input[extra] = json!(true);
            assert!(!call(&catalog, "create_task", input, "session").await?.0);
        }
        let tiny = tools(tasks.clone(), NonZeroUsize::new(1).unwrap())?;
        assert!(
            !call(
                &tiny,
                "create_task",
                json!({"request_id":"intent","details":details("Title")}),
                "session"
            )
            .await?
            .0
        );
        assert!(tasks.list().await?.is_empty());
        tasks
            .create(binding("alice", "recorded", "recorded")?, details("Title"))
            .await?;
        for (name, input) in [
            (
                "update_task",
                json!({"id":"recorded","revision":1,"details":details("New title")}),
            ),
            (
                "dismiss_task",
                json!({"id":"recorded","revision":1,"reason":"Abandoned"}),
            ),
        ] {
            assert!(!call(&tiny, name, input, "session").await?.0);
        }
        assert_eq!(tasks.read(&TaskId::new("recorded")?).await?.revision(), 1);
        assert!(!call(&tiny, "list_tasks", json!({}), "session").await?.0);
        Ok(())
    })
}
#[test]
fn catalog_cannot_rewrite_started_work_or_accept_outcomes() -> Result {
    runtime()?.block_on(async {
        let (_, _, tasks) = fixture().await?;
        let binding = binding("alice", "active", "active")?;
        tasks.create(binding.clone(), details("Active")).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let catalog = tools(tasks.clone(), bytes())?;
        for (name, input) in [
            (
                "update_task",
                json!({"id":"active","revision":2,"details":details("Rewrite")}),
            ),
            (
                "dismiss_task",
                json!({"id":"active","revision":2,"reason":"Tidy up"}),
            ),
        ] {
            assert!(!call(&catalog, name, input, "session").await?.0);
        }
        assert!(
            tasks
                .change(
                    &binding,
                    2,
                    TaskChange::Edit {
                        details: details("Core rewrite")
                    },
                    2
                )
                .await
                .is_err()
        );
        assert_eq!(tasks.read(binding.context().task()).await?.revision(), 2);
        assert_eq!(tasks.pending_events(&binding).await?.len(), 1);
        assert!(catalog.iter().all(|tool| {
            !["start_task", "accept_task", "answer_task"].contains(&tool.definition().name())
        }));
        Ok(())
    })
}
#[test]
fn catalog_rechecks_membership_and_rejects_forged_factory_scope() -> Result {
    runtime()?.block_on(async {
        let (_, sql, tasks) = fixture().await?;
        let directory = OrganizationStore::open(sql, scope("owner"), bytes()).await?;
        let mut org = directory.load().await?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("alice")?,
            Membership::Active {
                project: ProjectId::new("project")?,
                project_access: memory::Access::Read,
                organization_access: memory::Access::Read,
            },
        )?;
        directory.save(&org).await?;
        let catalog = TaskCatalog::new(
            binding("alice", "foreground", "session")?,
            tasks.clone(),
            Arc::new(Factory(scope("alice"))),
            NonZeroU32::new(2).unwrap(),
            bytes(),
        )?
        .with_membership(directory.clone())
        .into_tools();
        assert!(call(&catalog, "list_tasks", json!({}), "session").await?.0);
        assert!(
            call(&catalog, "organization_work", json!({}), "session")
                .await?
                .0
        );
        let mut org = directory.load().await?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("alice")?,
            Membership::Revoked,
        )?;
        directory.save(&org).await?;
        for (name, input) in [
            ("list_tasks", json!({})),
            ("organization_work", json!({})),
            (
                "create_task",
                json!({"request_id":"intent","details":details("Title")}),
            ),
        ] {
            assert!(!call(&catalog, name, input, "session").await?.0);
        }
        let forged = TaskCatalog::new(
            binding("alice", "foreground", "session")?,
            tasks.clone(),
            Arc::new(Factory(scope("bob"))),
            NonZeroU32::new(2).unwrap(),
            bytes(),
        )?
        .into_tools();
        assert!(
            !call(
                &forged,
                "create_task",
                json!({"request_id":"intent","details":details("Title")}),
                "session"
            )
            .await?
            .0
        );
        assert!(tasks.list().await?.is_empty());
        Ok(())
    })
}

#[test]
fn repeated_catalog_creation_preserves_a_legacy_session_binding() -> Result {
    runtime()?.block_on(async {
        let (_, _, tasks) = fixture().await?;
        let request = "legacy-intent";
        let source = binding("alice", "foreground", "session")?;
        let digest = nanocode_digest::blake3(&serde_json::to_vec(&(&source, request))?)
            .to_hex()
            .to_string();
        let task = format!("task-{digest}");
        let session = format!("task-session-{digest}");
        tasks
            .create(binding("alice", &task, &session)?, details("Legacy"))
            .await?;
        let catalog = tools(tasks.clone(), bytes())?;
        let input = json!({"request_id":request,"details":details("Legacy")});
        for _ in 0..2 {
            let (ok, output) = call(&catalog, "create_task", input.clone(), "session").await?;
            assert!(ok, "{output}");
            let recorded: TaskSummary = serde_json::from_str(&output)?;
            assert_eq!(recorded.session.as_str(), session);
        }
        assert_eq!(tasks.list().await?.len(), 1);
        Ok(())
    })
}

#[test]
fn compact_task_discovery_filters_before_paging_and_preserves_private_context() -> Result {
    runtime()?.block_on(async {
        let (_,sql,tasks)=fixture().await?;
        let old=SessionBinding::new(SessionId::new("previous")?,ContextSnapshot::new(
            scope("alice"),TaskId::new("old")?,AccountId::new("previous")?,Revision::new("task-v1")?,vec![],"private account policy".into())?);
        tasks.create(old,details("OTHER_ACCOUNT")).await?;
        ScopedTasks::open(sql,scope("bob"),bytes()).await?.create(binding("bob","b","b")?,details("OTHER_USER")).await?;
        for id in ["a","c","d","e"] {
            let task=binding("alice",id,id)?;
            let mut data=details(id);
            data.description="private case history".repeat(250);
            tasks.create(task.clone(),data).await?;
            if id=="a" {continue;}
            tasks.change(&task,1,TaskChange::Start{},1).await?;
            tasks.change(&task,2,TaskChange::ScheduleWithHandoff{
                id:RequestId::new(id)?,run_at_ms:if id=="c"{100}else{200},
                instruction:"private check".into(),agent_message:Some("private wake".into())
            },2).await?;
        }
        let catalog=tools(tasks.clone(),bytes())?;
        let query=|input|call(&catalog,"list_tasks",input,"session");
        let (_,first)=query(json!({"search":{}})).await?;
        let first:Value=serde_json::from_str(&first)?;
        assert_eq!(first["entries"][0],json!({"id":"a","revision":1,"title":"a","status":"recorded"}));
        assert_eq!(first["next"],"c");
        let (_,last)=query(json!({"search":{},"after":first["next"]})).await?;
        let last:Value=serde_json::from_str(&last)?;
        assert_eq!(last["entries"][0]["id"],"d");
        assert_eq!(last["entries"][1]["id"],"e");
        assert_eq!(last["next"],Value::Null);
        let due=json!({"status":"waiting_for_followup","scheduled_at_from_ms":200,"scheduled_at_before_ms":201,"limit":1});
        let (_,d)=query(json!({"search":due})).await?;
        let d:Value=serde_json::from_str(&d)?;
        assert_eq!(d,json!({"entries":[{"id":"d","revision":3,"title":"d","status":"waiting_for_followup","scheduled_at_ms":200}],"next":"d"}));
        let (_,e)=query(json!({"search":due,"after":d["next"]})).await?;
        let e:Value=serde_json::from_str(&e)?;
        assert_eq!(e["entries"][0]["id"],"e");
        assert_eq!(e["next"],Value::Null);
        let small=tools(tasks.clone(),NonZeroUsize::new(serde_json::to_vec(&d)?.len()).unwrap())?;
        let (ok,limited)=call(&small,"list_tasks",json!({"search":{"scheduled_at_from_ms":200}}),"session").await?;
        assert!(ok,"{limited}");
        assert_eq!(serde_json::from_str::<Value>(&limited)?,d);
        let tiny=tools(tasks,NonZeroUsize::MIN)?;
        assert!(!call(&tiny,"list_tasks",json!({"search":{}}),"session").await?.0);
        for invalid in [
            json!({"limit":0}),json!({"limit":3}),json!({"account":"previous"}),
            json!({"status":"done"}),json!({"scheduled_at_from_ms":-1}),
            json!({"scheduled_at_from_ms":200,"scheduled_at_before_ms":200}),
        ] {assert!(!query(json!({"search":invalid})).await?.0);}
        Ok(())
    })
}
