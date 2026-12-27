use super::*;
use nanocode::loop_guard::{self, GuardEvent, GuardInvocation};
use org_harness::{
    actions::{ActionStore, Destination, MessageDraft},
    prompt::{TurnContext, WorkspaceContext},
    tasks::{TaskChange, TaskDetails},
};

async fn start(policy: &HarnessPolicy, session: &str) -> Result<Vec<String>> {
    let event = GuardInvocation {
        session_id: session.into(),
        root_session_id: session.into(),
        turn_id: "turn".into(),
        event: GuardEvent::TurnStart,
    };
    Ok(loop_guard::check(Some(policy), &event).await?.admitted()?)
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>, limits: BrainLimits) -> Result {
    let scope = Scope::new(
        OrganizationId::new("foreground")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let binding = SessionBinding::new(
        SessionId::new("here")?,
        ContextSnapshot::new(
            scope.clone(),
            TaskId::new("job")?,
            AccountId::new("work")?,
            Revision::new("v1")?,
            vec![],
            "Review only".into(),
        )?,
    );
    let at = |millis| {
        TurnContext::new(
            &binding,
            millis,
            1,
            WorkspaceContext::LocalImports {
                revision: 1,
                source_count: 0,
                learning_enabled: false,
                attention_enabled: false,
            },
            vec![],
        )
    };
    assert_eq!(
        serde_json::to_value(at(0)?)?["observed_at_gmt"],
        "Thu, 01 Jan 1970 00:00:00 GMT"
    );
    assert_eq!(
        serde_json::to_value(at(1_709_164_800_000)?)?["observed_at_gmt"],
        "Thu, 29 Feb 2024 00:00:00 GMT"
    );
    assert!(at(i64::MAX).is_err());
    let brain = Arc::new(Brain::open(sql.clone(), scope.clone(), binding.clone(), limits).await?);
    let tools = brain.tools(Arc::new(Factory(binding.clone())))?;
    let definitions = tools.iter().map(Tool::definition).collect::<Vec<_>>();
    let names = definitions
        .iter()
        .map(|tool| tool.name())
        .collect::<Vec<_>>();
    let policy = HarnessPolicy::from_brain(brain.clone())?
        .foreground()
        .tools(&names);
    let stable = policy.project_instructions();
    let scope_actions = ActionStore::open(sql).await?.scoped(scope);
    for (id, session, task, account) in [
        ("a", "here", "job", "work"),
        ("b", "here", "job", "personal"),
        ("c", "other", "job", "work"),
        ("d", "here", "other", "work"),
        ("m", "here", "job", "work"),
        ("n", "here", "job", "work"),
    ] {
        scope_actions
            .prepare(
                ActionId::new(id)?,
                SessionId::new(session)?,
                TaskId::new(task)?,
                MessageDraft {
                    account: AccountId::new(account)?,
                    destination: Destination::NewMessage {
                        recipient: format!("{id}@example.test"),
                    },
                    body: "private copy".into(),
                },
            )
            .await?;
    }
    let mut state = brain.desk().load().await?;
    state.apply(
        desk::Command::Settings {
            learning_enabled: true,
            attention_enabled: false,
        },
        1,
    )?;
    let mut state = brain.desk().save(&state).await?;
    let first = start(&policy, "here").await?;
    assert_eq!(first.len(), 1);
    let first = &first[0];
    assert!(first.contains("actions_read") && first.contains("org_learning_propose"));
    assert!(first.contains("external wait"));
    assert!(!first.contains("private copy"));
    assert!(!first.contains("m@example.test"));
    let data: Value = serde_json::from_str(first.lines().last().unwrap())?;
    assert_eq!(data["account_actions"]["next"], "a");
    assert_eq!(
        data["session_work"]["off_page_actions"],
        json!({"entries":[{"id":"m","revision":1,"status":"pending_review"}],"more":true})
    );
    assert!(start(&policy, "other").await.is_err());
    scope_actions
        .dismiss(&ActionId::new("m")?, 1, "private reason".into())
        .await?;
    state.apply(
        desk::Command::Settings {
            learning_enabled: false,
            attention_enabled: false,
        },
        2,
    )?;
    brain.desk().save(&state).await?;
    let second = &start(&policy, "here").await?[0];
    assert!(!second.contains("private reason"));
    assert!(!second.contains("org_learning_propose"));
    let data: Value = serde_json::from_str(second.lines().last().unwrap())?;
    assert_eq!(
        data["session_work"]["off_page_actions"]["entries"][0],
        json!({"id":"m","revision":2,"status":"dismissed"})
    );
    assert_eq!(stable, policy.project_instructions());
    let bare = policy.clone().tools(&[]);
    let reduced = &start(&bare, "here").await?[0];
    assert!(!reduced.contains("actions_read") && !reduced.contains("external wait"));
    brain
        .tasks()
        .create(
            binding.clone(),
            TaskDetails {
                title: "Verify delivery".into(),
                description: "Consult the record".into(),
                rationale: "Confirm the recipient".into(),
            },
        )
        .await?;
    brain
        .tasks()
        .change(&binding, 1, TaskChange::Start {}, 1)
        .await?;
    let attached = policy
        .task(brain.tasks().clone(), limits.memory.result_bytes)?
        .foreground();
    let task = start(&attached, "here").await?;
    assert_eq!(task.len(), 2);
    assert!(task[0].starts_with("<task_start>"));
    assert!(!task[1].contains("Before replying"));
    Ok(())
}
