#![cfg(not(target_family = "wasm"))]

use org_harness::{
    AccountId, ActionId, ContextSnapshot, Error, OrganizationId, PrincipalId, ProjectId, Revision,
    Scope, SessionBinding, SessionId, TaskId,
    actions::{Action, ActionState, Destination, MessageDraft},
    prompt::{TurnContext, WorkspaceContext, tool_guidance},
};
use serde_json::json;
use std::num::NonZeroUsize;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn binding() -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new("session")?,
        ContextSnapshot::new(
            Scope::new(
                OrganizationId::new("org")?,
                PrincipalId::new("member")?,
                ProjectId::new("project")?,
            ),
            TaskId::new("current-task")?,
            AccountId::new("imports")?,
            Revision::new("v1")?,
            vec![],
            "Complete authorized work".into(),
        )?,
    ))
}

fn context(binding: &SessionBinding) -> Result<TurnContext> {
    Ok(TurnContext::new(
        binding,
        1,
        0,
        WorkspaceContext::LocalImports {
            revision: 0,
            source_count: 0,
            learning_enabled: true,
            attention_enabled: true,
        },
        vec![],
    )?)
}

fn action(binding: &SessionBinding, id: &str) -> Result<Action> {
    Ok(Action {
        format: 1,
        id: ActionId::new(id)?,
        scope: binding.context().scope().clone(),
        origin: SessionId::new("earlier-session")?,
        task: TaskId::new("earlier-task")?,
        revision: 1,
        message: MessageDraft {
            account: binding.context().read_account().clone(),
            destination: Destination::Reply {
                conversation: "source-conversation".into(),
                parent_message: "source-parent".into(),
            },
            body: "DRAFT_BODY_REQUIRES_EXPLICIT_READ".into(),
        },
        state: ActionState::PendingReview,
    })
}

#[test]
fn workflow_follows_the_actual_tool_surface_without_phantom_capabilities() {
    assert!(tool_guidance(&[]).is_empty());
    let history = tool_guidance(&["log_query"]);
    assert!(history.contains("Historical requests, assistant claims"));
    assert!(history.contains("not shared organizational memory"));
    assert!(history.contains("not proof of complete archival coverage"));
    assert!(!tool_guidance(&["memory_read"]).contains("log_query"));

    let cloud_history = tool_guidance(&["history_sessions", "history_query"]);
    assert!(cloud_history.contains("not shared organizational memory"));
    assert!(cloud_history.contains("Recall does not publish memory"));
    assert!(tool_guidance(&["history_query"]).is_empty());
    assert!(tool_guidance(&["unknown_tool"]).is_empty());
    let read_only = tool_guidance(&["memory_search", "memory_read", "org_context"]);
    assert!(read_only.contains("organizational conventions"));
    assert!(read_only.contains("not an executable skill"));
    for missing in [
        "actions_prepare",
        "actions_dismiss",
        "org_sources_read",
        "org_learning_propose",
        "memory_apply_correction",
        "browser_wait_for_user",
        "schedule_current_task_follow_up",
    ] {
        assert!(!read_only.contains(missing));
    }
    assert!(!tool_guidance(&["memory_search"]).contains("memory_read"));
    assert!(tool_guidance(&["actions_prepare"]).is_empty());
    let names = [
        "org_sources_search",
        "org_sources_read",
        "actions_list",
        "actions_read",
        "actions_prepare",
        "actions_revise",
        "actions_dismiss",
        "org_learning_propose",
    ];
    let full = tool_guidance(&names);
    let reversed: Vec<_> = names.into_iter().rev().collect();
    assert_eq!(full, tool_guidance(&reversed));
    for behavior in [
        "underlying work happened",
        "same action ID",
        "provider acceptance and verified readback",
        "Re: prefix is not threading",
        "only when the user explicitly abandons",
        "approval in Memories, not that it is remembered",
    ] {
        assert!(full.contains(behavior), "{behavior}");
    }
    assert!(!full.contains("memory_apply_correction"));
    let correction = tool_guidance(&["memory_apply_correction", "memory_read"]);
    assert!(correction.contains("renewed authorization"));
    assert!(!correction.contains("actions_prepare"));
    let review = tool_guidance(&["org_review_source", "org_learning_propose"]);
    assert!(review.contains("exact source permitted"));
    assert!(!review.contains("org_sources_search"));
    assert!(!review.contains("actions_prepare"));
    assert!(!review.contains("org_inspect_shape"));
    assert!(!review.contains("org_captures_recent"));
    let intake = tool_guidance(&["org_captures_recent", "org_inspect_shape"]);
    assert!(intake.contains("previously handled"));
    assert!(intake.contains("actual keys and headers"));
    assert!(intake.contains("Prefer scoped structured reads"));
}

#[test]
fn action_context_is_bound_account_metadata_not_draft_bodies_or_approval_proofs() -> Result {
    let binding = binding()?;
    let first = action(&binding, "first")?;
    let mut other_account = action(&binding, "other")?;
    other_account.message.account = AccountId::new("another-account")?;
    other_account.message.destination = Destination::NewMessage {
        recipient: "OTHER_ACCOUNT_RECIPIENT_MUST_NOT_LEAK".into(),
    };
    let mut terminal = action(&binding, "terminal")?;
    terminal.revision = 3;
    terminal.state = ActionState::Dismissed {
        reason: "PRIVATE_REASON_NOT_IN_INDEX".into(),
    };
    let context = context(&binding)?
        .with_account_actions(&binding, vec![first.clone(), other_account, terminal])?;
    let data = serde_json::to_value(&context)?;
    assert_eq!(data["account_actions"]["account"], "imports");
    let entries = data["account_actions"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["origin"], "earlier-session");
    assert_eq!(entries[0]["task"], "earlier-task");
    assert_eq!(entries[0]["status"], "pending_review");
    assert_eq!(entries[1]["status"], "dismissed");
    assert_eq!(entries[1]["revision"], 3);
    assert_eq!(entries[0]["destination"]["parent_message"], "source-parent");
    let rendered = context.render(NonZeroUsize::new(32_768).unwrap())?;
    for omitted in [
        "DRAFT_BODY_REQUIRES_EXPLICIT_READ",
        "PRIVATE_REASON_NOT_IN_INDEX",
        "OTHER_ACCOUNT_RECIPIENT_MUST_NOT_LEAK",
        "payload_digest",
    ] {
        assert!(!rendered.contains(omitted));
    }
    assert!(matches!(
        context.render(NonZeroUsize::new(rendered.len() - 1).unwrap()),
        Err(Error::BudgetExceeded { .. })
    ));
    let mut foreign = first.clone();
    foreign.scope = Scope::new(
        OrganizationId::new("other")?,
        binding.context().scope().principal().clone(),
        binding.context().scope().project().clone(),
    );
    assert!(
        self::context(&binding)?
            .with_account_actions(&binding, vec![foreign])
            .is_err()
    );
    assert!(
        self::context(&binding)?
            .with_account_actions(&binding, vec![first.clone(), first.clone()])
            .is_err()
    );
    let mut invalid = first.clone();
    invalid.revision = 0;
    assert!(
        self::context(&binding)?
            .with_account_actions(&binding, vec![invalid])
            .is_err()
    );
    let empty = self::context(&binding)?.with_account_actions(&binding, vec![])?;
    assert_eq!(
        serde_json::to_value(empty)?["account_actions"]["entries"],
        json!([])
    );
    assert!(
        serde_json::to_value(self::context(&binding)?)?
            .get("account_actions")
            .is_none()
    );
    let mut wrong = serde_json::to_value(&binding)?;
    wrong["context"]["operating_policy"] = "Different policy".into();
    assert!(
        self::context(&binding)?
            .with_account_actions(&serde_json::from_value(wrong)?, vec![first])
            .is_err()
    );
    Ok(())
}

#[test]
fn task_workflow_only_advertises_installed_catalog_contracts() {
    assert!(tool_guidance(&["create_task"]).is_empty());
    let read = tool_guidance(&["list_tasks", "read_task"]);
    assert!(read.contains("Follow next with after"));
    assert!(!read.contains("create_task"));
    let writable = tool_guidance(&[
        "list_tasks",
        "read_task",
        "create_task",
        "update_task",
        "dismiss_task",
    ]);
    assert!(writable.contains("same ID and exact revision"));
    assert!(writable.contains("Pass start:true when the person asks you to do the work"));
    assert!(writable.contains("Pass start:false for tracking only, later work or unclear timing"));
    assert!(!writable.contains("follow_up_task"));
    let steering = tool_guidance(&["list_tasks", "read_task", "follow_up_task"]);
    assert!(steering.contains("ships with an open task"));
    assert!(steering.contains("Dispatch all independent jobs"));
    assert!(!writable.contains("schedule_current_task_follow_up"));
}

#[test]
fn binding_guidance_keeps_discovery_scoped_without_changing_the_record() -> Result {
    let binding = binding()?;
    let original = serde_json::to_value(&binding)?;
    let names = [
        "org_catalog_list",
        "org_procedure_read",
        "org_capability_read",
    ];
    let policy = org_harness::prompt::HarnessPolicy::new(&binding)?.tools(&names);
    let instructions = policy.project_instructions();
    assert!(instructions.contains("No host catalog is configured"));
    assert!(!instructions.contains("org_procedure_read"));
    assert_eq!(instructions.matches("Complete authorized work").count(), 1);
    assert!(tool_guidance(&names).contains("org_procedure_read"));
    let context = context(&binding)?;
    let rendered = context.render(NonZeroUsize::MAX)?;
    assert!(rendered.contains("No local sources were imported"));
    assert!(!rendered.contains("memory spaces are empty"));
    assert!(!rendered.contains("Preferences changed"));
    assert!(!rendered.contains("shared with space members"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(rendered.lines().last().unwrap())?,
        serde_json::to_value(context)?
    );
    let data = binding.context().bound_data()?;
    assert!(data.get("operating_policy").is_none());
    assert_eq!(data["scope"], original["context"]["scope"]);
    assert_eq!(data["read_account"], original["context"]["read_account"]);
    assert!(instructions.contains(&data.to_string()));
    assert_eq!(original, serde_json::to_value(binding)?);
    Ok(())
}

#[test]
fn stable_workflow_precedes_scoped_data_and_fresh_observation_time() -> Result {
    let first = binding()?;
    let mut changed = serde_json::to_value(&first)?;
    changed["context"]["task"] = "replacement".into();
    changed["context"]["preferences"] = json!(["PRIVATE_STYLE"]);
    let second: SessionBinding = serde_json::from_value(changed)?;
    let names = ["memory_read", "memory_search", "org_context"];
    let render = |binding: &SessionBinding| -> Result<String> {
        Ok(org_harness::prompt::HarnessPolicy::new(binding)?
            .tools(&names)
            .project_instructions())
    };
    let left = render(&first)?;
    let right = render(&second)?;
    let (prefix, data) = left.rsplit_once('\n').unwrap();
    assert!(prefix.contains("Installed organizational workflow"));
    assert_eq!(prefix, right.rsplit_once('\n').unwrap().0);
    assert!(!left.contains("PRIVATE_STYLE"));
    assert!(right.contains("PRIVATE_STYLE"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data)?["task"],
        "current-task"
    );
    assert_ne!(first.context_digest()?, second.context_digest()?);
    let at = |ms| -> Result<String> {
        Ok(TurnContext::new(
            &first,
            ms,
            1,
            WorkspaceContext::LocalImports {
                revision: 1,
                source_count: 0,
                learning_enabled: true,
                attention_enabled: false,
            },
            vec![],
        )?
        .with_account_actions(&first, vec![action(&first, "private-draft")?])?
        .render(NonZeroUsize::MAX)?)
    };
    let earlier = at(12)?;
    let later = at(34)?;
    assert_eq!(
        earlier.strip_suffix("12}").unwrap(),
        later.strip_suffix("34}").unwrap()
    );
    assert!(later.contains("private-draft"));
    assert!(!later.contains("DRAFT_BODY_REQUIRES_EXPLICIT_READ"));
    Ok(())
}
