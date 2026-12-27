use super::*;
use org_harness::tasks::{
    ScopedTasks, StagedProposal, TaskCatalog, TaskChange, TaskDetails, TaskState,
};

async fn commit(sql: &(dyn Sql + Send + Sync), writes: &[&StagedProposal]) -> Result {
    let statements = writes
        .iter()
        .flat_map(|w| w.statements())
        .collect::<Vec<_>>();
    sql.transaction("check.proposals", &statements).await?;
    Ok(())
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>, bytes: NonZeroUsize) -> Result {
    let scope = Scope::new(
        OrganizationId::new("proposals")?,
        PrincipalId::new("owner")?,
        ProjectId::new("work")?,
    );
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let binding = |id: &str, account: &str| -> Result<SessionBinding> {
        Ok(SessionBinding::new(
            SessionId::new(id)?,
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new(id)?,
                AccountId::new(account)?,
                Revision::new("v1")?,
                vec![],
                "Private review".into(),
            )?,
        ))
    };
    let bind = |id: &str| binding(id, "imports");
    let details = |title: &str| TaskDetails {
        title: title.into(),
        rationale: "Owner decision".into(),
        description: "Check the signed revision".into(),
    };
    let edit = |title| TaskChange::Edit {
        details: details(title),
    };
    let dismiss = || TaskChange::Cancel {
        reason: "Already covered".into(),
    };
    let first = tasks.stage_proposal(bind("first")?, details("First"))?;
    let other = tasks.stage_proposal(bind("other")?, details("Other"))?;
    let late = tasks.stage_proposal(bind("late")?, details("Late"))?;
    let owner = tasks.create(bind("owner")?, details("Owner")).await?;
    assert!(
        tasks
            .stage_revision(owner.binding().context().task(), 1, dismiss(), 2)
            .await
            .is_err()
    );
    assert!(tasks.proposals().await?.is_empty());
    commit(sql.as_ref(), &[&first, &other]).await?;
    assert_eq!(tasks.proposals().await?.len(), 2);
    let foreign =
        tasks.stage_proposal(binding("elsewhere", "personal")?, details("Other account"))?;
    commit(sql.as_ref(), &[&foreign]).await?;
    let catalog = TaskCatalog::new(
        bind("review")?,
        tasks.clone(),
        Arc::new(Factory(bind("review")?)),
        NonZeroU32::MIN,
        bytes,
    )?
    .into_tools();
    let scan = |query| call(&catalog, "list_tasks", query, "review", "review");
    let suggested = json!({"search":{"review_only":true,"status":"recorded"}});
    assert_eq!(
        scan(suggested.clone()).await?,
        json!({
            "entries":[{"id":"first","revision":1,"title":"First","status":"recorded","review_only":true}],
            "next":"first"
        })
    );
    assert_eq!(
        scan(json!({"search":{"review_only":true},"after":"first"})).await?,
        json!({
            "entries":[{"id":"other","revision":1,"title":"Other","status":"recorded","review_only":true}],
            "next":null
        })
    );
    assert_eq!(
        scan(json!({"search":{"review_only":false}})).await?,
        json!({
            "entries":[{"id":"owner","revision":1,"title":"Owner","status":"recorded"}],
            "next":null
        })
    );
    assert!(
        call(
            &catalog,
            "list_tasks",
            suggested.clone(),
            "review",
            "foreign"
        )
        .await
        .is_err()
    );
    let keep = tasks.stage_adoption(foreign.id(), 1).await?;
    commit(sql.as_ref(), &[&keep]).await?;
    assert!(
        tasks
            .stage_revision(first.id(), 1, TaskChange::Start {}, 3)
            .await
            .is_err()
    );
    assert!(commit(sql.as_ref(), &[&late, &first]).await.is_err());
    assert!(matches!(tasks.read(late.id()).await, Err(Error::NotFound)));
    let old_adoption = tasks.stage_adoption(first.id(), 1).await?;
    let revised = tasks
        .stage_revision(first.id(), 1, edit("Revised"), 4)
        .await?;
    let stale = tasks.stage_revision(other.id(), 1, dismiss(), 4).await?;
    let adopted = tasks.stage_adoption(other.id(), 1).await?;
    commit(sql.as_ref(), &[&adopted]).await?;
    assert_eq!(tasks.read(other.id()).await?.revision(), 1);
    assert_eq!(scan(suggested.clone()).await?["next"], Value::Null);
    assert_eq!(
        scan(json!({"search":{"review_only":false}})).await?["entries"][0]["id"],
        "other"
    );
    assert!(
        commit(sql.as_ref(), &[&revised, &late, &stale])
            .await
            .is_err()
    );
    assert_eq!(tasks.read(first.id()).await?.revision(), 1);
    assert!(matches!(tasks.read(late.id()).await, Err(Error::NotFound)));
    commit(sql.as_ref(), &[&revised, &late]).await?;
    assert!(commit(sql.as_ref(), &[&old_adoption]).await.is_err());
    assert_eq!(tasks.proposals().await?[first.id()], revised.revision());
    assert_eq!(tasks.read(first.id()).await?.details(), &details("Revised"));
    let entry = scan(json!({"search":{}})).await?;
    assert_eq!(entry["entries"][0]["revision"], 2);
    assert_eq!(entry["entries"][0]["review_only"], true);
    let peer = ScopedTasks::open(
        sql.clone(),
        Scope::new(
            OrganizationId::new("proposals")?,
            PrincipalId::new("peer")?,
            ProjectId::new("work")?,
        ),
        bytes,
    )
    .await?;
    assert!(peer.proposals().await?.is_empty());
    assert!(
        peer.stage_revision(first.id(), 2, dismiss(), 5)
            .await
            .is_err()
    );
    assert!(
        peer.stage_proposal(bind("peer")?, details("Cross scope"))
            .is_err()
    );
    let staged = tasks.stage_revision(first.id(), 2, dismiss(), 5).await?;
    tasks
        .change(&bind("first")?, 2, edit("Human edit"), 6)
        .await?;
    assert!(commit(sql.as_ref(), &[&staged]).await.is_err());
    assert!(
        tasks
            .stage_revision(first.id(), 3, dismiss(), 7)
            .await
            .is_err()
    );
    assert_eq!(
        tasks.read(first.id()).await?.details(),
        &details("Human edit")
    );
    assert_eq!(scan(suggested.clone()).await?["entries"][0]["id"], "late");
    let cancelled = tasks.stage_revision(late.id(), 1, dismiss(), 8).await?;
    commit(sql.as_ref(), &[&cancelled]).await?;
    assert!(matches!(
        tasks.read(late.id()).await?.state(),
        TaskState::Cancelled { .. }
    ));
    assert!(tasks.proposals().await?.is_empty());
    assert_eq!(scan(suggested).await?["entries"], json!([]));
    for task in tasks.list().await? {
        assert!(tasks.pending_events(task.binding()).await?.is_empty());
    }
    Box::pin(groups(sql, &tasks, &peer, &catalog, bytes)).await?;
    Box::pin(plans(tasks, bind("wait")?, bytes)).await
}

async fn plans(tasks: ScopedTasks, binding: SessionBinding, bytes: NonZeroUsize) -> Result {
    let due = 9_007_199_254_740_000_i64;
    tasks
        .create(
            binding.clone(),
            TaskDetails {
                title: "Supplier".into(),
                rationale: "Private rationale".into(),
                description: "Private description".into(),
            },
        )
        .await?;
    tasks.change(&binding, 1, TaskChange::Start {}, 10).await?;
    tasks
        .change(
            &binding,
            2,
            TaskChange::Schedule {
                id: RequestId::new("check")?,
                run_at_ms: due,
                instruction: "Private reminder".into(),
            },
            11,
        )
        .await?;
    let before = tasks.list().await?;
    let pending = tasks.pending_events(&binding).await?;
    let tools = TaskCatalog::new(
        binding.clone(),
        tasks.clone(),
        Arc::new(Factory(binding.clone())),
        NonZeroU32::new(10).unwrap(),
        bytes,
    )?
    .into_tools();
    let review = |plans: Value| {
        call(
            &tools,
            "list_tasks",
            json!({"search":{"plans":plans}}),
            "wait",
            "wait",
        )
    };
    let empty = json!({"review_only":true,"plans":[],"rejected":[]});
    assert_eq!(review(json!([])).await?["plan_review"], empty);
    let plan = |ops: Value| json!({"title":"Prepare handoff","detail":"Draft a handoff for the renewal review.","ops":ops});
    let add = json!({"kind":"create","tasks":[{"id":"wait","revision":3}],"title":"Prepare renewal review"});
    let rename = json!({"kind":"revise","tasks":[{"id":"first","revision":3}],"title":"Review updated terms"});
    let reschedule =
        json!({"kind":"reschedule","tasks":[{"id":"wait","revision":3}],"at_ms":due+1});
    let clear = json!({"kind":"clear_schedule","tasks":[{"id":"wait","revision":3}]});
    let dismiss = json!({"kind":"dismiss","tasks":[{"id":"other","revision":1}]});
    let mixed = plan(json!([add, rename, reschedule, dismiss]));
    let checked = review(json!([mixed, plan(json!([clear])), mixed])).await?;
    assert_eq!(
        checked["plan_review"]["plans"],
        json!([mixed, plan(json!([clear]))])
    );
    assert_eq!(
        checked["plan_review"]["rejected"],
        json!([{"plan":3,"reason":"duplicate plan"}])
    );
    assert!(!checked.to_string().contains("Private"));
    for bad in [
        json!({"kind":"dismiss","tasks":[{"id":"elsewhere","revision":1}]}),
        json!({"kind":"dismiss","tasks":[{"id":"invented","revision":1}]}),
        json!({"kind":"dismiss","tasks":[{"id":"first","revision":2}]}),
        json!({"kind":"dismiss","tasks":[{"id":"late","revision":2}]}),
        json!({"kind":"archive","tasks":[{"id":"owner","revision":1}]}),
        json!({"kind":"create","tasks":[{"id":"wait","revision":3}],"title":"Another","label_ids":["private"]}),
        json!({"kind":"create","tasks":[{"id":"wait","revision":3}],"title":"Another","project_id":"private"}),
        json!({"kind":"create","tasks":[{"id":"wait","revision":3}],"title":"Another","source":"private"}),
        json!({"kind":"reschedule","tasks":[{"id":"wait","revision":3}],"at_ms":0}),
        json!({"kind":"reschedule","tasks":[{"id":"wait","revision":3}],"at_ms":due}),
        json!({"kind":"clear_schedule","tasks":[{"id":"wait","revision":3}],"at_ms":due}),
    ] {
        let failed = review(json!([plan(json!([add, bad]))])).await?;
        assert_eq!(failed["plan_review"]["plans"], json!([]));
        assert_eq!(failed["plan_review"]["rejected"][0]["operation"], 2);
        assert!(!failed.to_string().contains("private"));
    }
    let invalid = review(json!([
        plan(json!([dismiss, rename])),
        plan(json!([rename, rename])),
        plan(json!([]))
    ]))
    .await?;
    assert_eq!(
        invalid["plan_review"]["rejected"].as_array().unwrap().len(),
        3
    );
    assert!(review(json!([mixed, mixed, mixed, mixed])).await.is_err());
    let limited = call(
        &tools,
        "list_tasks",
        json!({"search":{"limit":1,"plans":[plan(json!([dismiss]))]}}),
        "wait",
        "wait",
    )
    .await?;
    assert_eq!(
        limited["plan_review"]["rejected"][0]["reason"],
        "task outside current page"
    );
    assert_eq!(before, tasks.list().await?);
    assert_eq!(pending, tasks.pending_events(&binding).await?);
    Ok(())
}

async fn groups(
    sql: Arc<dyn Sql + Send + Sync>,
    tasks: &ScopedTasks,
    peer: &ScopedTasks,
    catalog: &[FunctionTool],
    bytes: NonZeroUsize,
) -> Result {
    let group = |op| call(catalog, "task_groups", op, "review", "review");
    let query = |id: Value| {
        call(
            catalog,
            "list_tasks",
            json!({"search":{"group_id":id}}),
            "review",
            "review",
        )
    };
    let before = tasks.list().await?;
    let create = json!({"op":"create","name":"Launch"});
    assert!(
        call(catalog, "task_groups", create.clone(), "review", "foreign")
            .await
            .is_err()
    );
    assert!(group(json!({"op":"create","name":" "})).await.is_err());
    assert!(
        tasks
            .group_command(
                &AccountId::new("imports")?,
                serde_json::from_value(create.clone())?,
                NonZeroUsize::MIN
            )
            .await
            .is_err()
    );
    let first = group(create.clone()).await?;
    let id = &first["id"];
    assert_eq!(group(json!({"op":"list"})).await?[0]["id"], *id);
    assert!(group(json!({"op":"create","name":"LAUNCH"})).await.is_err());
    let other = group(json!({"op":"create","name":"Calendar"})).await?;
    let rename = |name: &str| group(json!({"op":"rename","id":id,"revision":1,"name":name}));
    assert!(rename("Calendar").await.is_err());
    let current = rename("Release").await?;
    assert_eq!(current, json!({"id":id,"revision":2}));
    assert!(rename("Stale").await.is_err());
    let assign = |task: &str, revision: u64, expected: u64, g: &Value| {
        group(
            json!({"op":"assign","task":task,"task_revision":revision,"expected":expected,"group":g}),
        )
    };
    assert!(assign("owner", 1, 0, &first).await.is_err());
    assert!(assign("owner", 2, 0, &current).await.is_err());
    assert!(assign("elsewhere", 1, 0, &current).await.is_err());
    assert!(
        group(json!({"op":"read","task":"elsewhere"}))
            .await
            .is_err()
    );
    assert!(
        peer.groups(&AccountId::new("imports")?, true)
            .await?
            .is_empty()
    );
    assert!(
        tasks
            .groups(&AccountId::new("personal")?, true)
            .await?
            .is_empty()
    );
    let task = json!({"op":"read","task":"owner"});
    assert_eq!(group(task.clone()).await?["assignment_revision"], 0);
    assert_eq!(
        assign("owner", 1, 0, &current).await?["assignment_revision"],
        1
    );
    assert!(assign("owner", 1, 0, &other).await.is_err());
    let review = |g: &Value, expected: u64| {
        call(
            catalog,
            "list_tasks",
            json!({"search":{"group_id":id,"plans":[{
            "title":"File release work","detail":"Review only","ops":[
                {"kind":"create","title":"Prepare date review","tasks":[{"id":"owner","revision":1}],"group":g},
                {"kind":"assign_group","tasks":[{"id":"owner","revision":1,"assignment_revision":expected}],"group":g}
            ]}]}}),
            "review",
            "review",
        )
    };
    let filed = review(&other, 1).await?;
    assert_eq!(filed["plan_review"]["review_only"], true);
    assert_eq!(filed["plan_review"]["plans"][0]["ops"][1]["group"], other);
    assert_eq!(group(task.clone()).await?["group_id"], *id);
    assert_eq!(
        review(&other, 0).await?["plan_review"]["rejected"][0]["operation"],
        2
    );
    assert_eq!(
        review(&current, 1).await?["plan_review"]["rejected"][0]["operation"],
        2
    );
    assert_eq!(
        review(&first, 1).await?["plan_review"]["rejected"][0]["operation"],
        1
    );
    let archived = group(json!({"op":"archive","id":id,"revision":2})).await?;
    assert_eq!(
        review(&archived, 1).await?["plan_review"]["rejected"][0]["operation"],
        1
    );
    assert_eq!(
        group(json!({"op":"list"})).await?.as_array().unwrap().len(),
        1
    );
    assert_eq!(
        group(json!({"op":"list","include_archived":true})).await?[1]["archived"],
        true
    );
    assert!(
        group(json!({"op":"create","name":"Release"}))
            .await
            .is_err()
    );
    assert!(assign("other", 1, 0, &archived).await.is_err());
    assert!(assign("other", 1, 0, &current).await.is_err());
    let heading = query(id.clone()).await?["entries"][0].clone();
    assert_eq!(heading["id"], "owner");
    assert_eq!(heading["assignment_revision"], 1);
    let reopened = ScopedTasks::open(sql, tasks.scope().clone(), bytes).await?;
    let assignment = reopened
        .group_command(
            &AccountId::new("imports")?,
            serde_json::from_value(task.clone())?,
            bytes,
        )
        .await?;
    assert_eq!(assignment["group_id"], *id);
    let restored = group(json!({"op":"restore","id":id,"revision":3})).await?;
    assert_eq!(
        assign("owner", 1, 1, &other).await?["assignment_revision"],
        2
    );
    assert_eq!(query(id.clone()).await?["entries"], json!([]));
    assert_eq!(
        assign("owner", 1, 2, &restored).await?["assignment_revision"],
        3
    );
    let clear = |expected: u64| {
        group(json!({"op":"clear","task":"owner","task_revision":1,"expected":expected}))
    };
    assert!(clear(1).await.is_err());
    assert_eq!(clear(3).await?["assignment_revision"], 4);
    assert!(assign("owner", 1, 0, &restored).await.is_err());
    let unassigned = group(task).await?;
    assert_eq!(unassigned["assignment_revision"], 4);
    assert!(unassigned["group_id"].is_null());
    assert_eq!(before, tasks.list().await?);
    assert!(tasks.proposals().await?.is_empty());
    Ok(())
}
