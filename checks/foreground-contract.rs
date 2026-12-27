use super::*;
use nanocode::loop_guard::{self, GuardEvent, GuardInvocation};
use org_harness::{
    actions::{ActionStore, Destination, MessageDraft},
    conversation::{ConversationLog, QueueCommand, QueueReply, Stage, StopReason},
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
    let log = ConversationLog::open(sql.clone(), binding.clone(), limits.state_bytes).await?;
    let old = org_harness::RequestId::new("old")?;
    let turn = org_harness::RequestId::new("turn")?;
    log.admit(
        old.clone(),
        "Private interrupted goal".into(),
        None,
        None,
        "host",
        1,
    )
    .await?;
    log.progress(&old, Stage::Thinking, "PARTIAL_NOT_AUTHORITY")
        .await?;
    let queue = |command| {
        log.queue(
            command,
            limits.memory.page_items,
            limits.memory.result_bytes,
        )
    };
    let enqueue = |revision, request| QueueCommand::Enqueue {
        revision,
        request,
        after: old.clone(),
        prompt: "Continue".into(),
    };
    assert!(
        log.queue(
            enqueue(0, turn.clone()),
            limits.memory.page_items,
            NonZeroUsize::MIN
        )
        .await
        .is_err()
    );
    assert!(queue(enqueue(0, turn.clone())).await.is_err());
    log.observe_prompt(&old, "Private interrupted goal").await?;
    use org_harness::conversation::CorrectionStatus;
    for (id, text, status) in [
        ("fix", "Apply new dates", CorrectionStatus::ModelInput),
        ("draft", "UNSEEN_DATES", CorrectionStatus::Retained),
    ] {
        let request = org_harness::RequestId::new(id)?;
        log.offer_correction(
            &old,
            request.clone(),
            text.into(),
            std::num::NonZeroU32::new(2).unwrap(),
            true,
            limits.memory.result_bytes.get(),
        )
        .await?;
        log.record_correction(&old, &request, status).await?;
    }
    queue(enqueue(0, turn.clone())).await?;
    assert!(log.next_input(&old).await?.is_none());
    assert!(
        queue(enqueue(1, org_harness::RequestId::new("overflow")?))
            .await
            .is_err()
    );
    let promote = |revision| QueueCommand::Promote {
        revision,
        request: turn.clone(),
        after: old.clone(),
        acknowledge: Some(old.clone()),
    };
    let QueueReply::Promote(stale) = queue(promote(1)).await? else {
        unreachable!()
    };
    assert!(stale.admit(&log, "host", 2).await.is_err());
    queue(QueueCommand::Delete {
        revision: 1,
        request: turn.clone(),
    })
    .await?;
    queue(enqueue(2, turn.clone())).await?;
    let QueueReply::Promote(selected) = queue(promote(3)).await? else {
        unreachable!()
    };
    log.recover("replacement").await?;
    assert!(stale.admit(&log, "replacement", 2).await.is_err());
    assert_eq!(log.load().await?.turns.len(), 1);
    assert!(
        log.admit(
            turn.clone(),
            "Hijack".into(),
            Some(&old),
            Some(&old),
            "replacement",
            2
        )
        .await
        .is_err()
    );
    assert!(
        log.admit(
            turn.clone(),
            "Continue".into(),
            Some(&old),
            Some(&old),
            "replacement",
            2
        )
        .await
        .is_err()
    );
    assert!(
        log.admit(
            turn.clone(),
            "Continue".into(),
            Some(&old),
            None,
            "replacement",
            2
        )
        .await
        .is_err()
    );
    let (admitted, _) = selected.admit(&log, "replacement", 2).await?;
    assert!(selected.admit(&log, "replacement", 2).await.is_err());
    let QueueReply::List(empty) = queue(QueueCommand::List {}).await? else {
        unreachable!()
    };
    assert_eq!(empty, json!({"revision":4,"items":[]}));
    assert!(admitted.interrupted_goal(&old).is_none());
    let resumed = HarnessPolicy::from_brain(brain.clone())?
        .foreground_with_history(admitted.interrupted_goal(&turn))
        .tools(&names);
    let context = start(&resumed, "here").await?;
    assert_eq!(context.len(), 2);
    assert!(context[0].contains("No task is attached"));
    assert!(context[1].contains("Private interrupted goal"));
    assert!(context[1].contains("Apply new dates"));
    assert!(!context[1].contains("UNSEEN_DATES"));
    assert!(!context[1].contains("PARTIAL_NOT_AUTHORITY"));
    let mut generated = admitted.clone();
    let wake = org_harness::RequestId::new("org-action-resolved")?;
    generated.turns.last_mut().unwrap().request = wake.clone();
    assert!(generated.foreground_history(&wake).is_none());
    assert_eq!(resumed.project_instructions(), stable);
    log.observe_prompt(&turn, "Continue").await?;
    let later = org_harness::RequestId::new("send-next")?;
    queue(QueueCommand::SendNext {
        revision: 4,
        request: later.clone(),
        prompt: "Use the corrected dates".into(),
        after: turn.clone(),
    })
    .await?;
    let queued = log.next_input(&turn).await?.unwrap();
    log.finish(&turn, Err(StopReason::Cancelled)).await?;
    let QueueReply::Promote(withheld) = queue(queued).await? else {
        unreachable!()
    };
    assert!(withheld.admit(&log, "replacement", 3).await.is_err());
    queue(QueueCommand::Delete {
        revision: 5,
        request: later,
    })
    .await?;
    let next = org_harness::RequestId::new("next")?;
    let (admitted, _) = log
        .admit(
            next.clone(),
            "New subject".into(),
            Some(&turn),
            Some(&turn),
            "replacement",
            3,
        )
        .await?;
    assert!(admitted.interrupted_goal(&next).is_none());
    log.observe_prompt(&next, "New subject").await?;
    log.progress(&next, Stage::Thinking, "Unfinished draft")
        .await?;
    use org_harness::conversation::has_foreground_answer;
    assert!(!has_foreground_answer("  "));
    assert!(!has_foreground_answer("[waiting:human]"));
    assert!(!has_foreground_answer("[waiting:browser]\r\n   \n"));
    assert!(has_foreground_answer("[waiting:browser]\nChoose a page."));
    assert!(has_foreground_answer("Explain [waiting:human]"));
    log.finish_foreground(&next, Ok("[waiting:human]\n ".into()))
        .await?;
    let saved = log.load().await?;
    let last = saved.turns.last().unwrap();
    assert!(
        matches!(&last.state, org_harness::conversation::TurnState::Interrupted { reason: StopReason::Failed, partial } if partial == "Unfinished draft")
    );
    assert_eq!(
        log.turn_evidence(last).await?.unwrap()["phase"],
        "missing_final"
    );
    let slow = org_harness::RequestId::new("slow")?;
    log.admit(
        slow.clone(),
        "Inspect".into(),
        Some(&next),
        Some(&next),
        "replacement",
        4,
    )
    .await?;
    log.observe_prompt(&slow, "Inspect").await?;
    log.observe_deadline(&slow).await?;
    log.finish_foreground(&slow, Err(StopReason::Failed))
        .await?;
    let timed = log.load().await?;
    let diagnostic = log
        .turn_evidence(timed.turns.last().unwrap())
        .await?
        .unwrap();
    assert_eq!(diagnostic["deadline_elapsed"], true);
    assert_eq!(diagnostic["phase"], "admitted");
    let ask = org_harness::RequestId::new("ask")?;
    let reply = org_harness::RequestId::new("reply")?;
    log.admit(
        ask.clone(),
        "PRIVATE_GOAL".into(),
        Some(&slow),
        Some(&slow),
        "replacement",
        5,
    )
    .await?;
    log.finish_foreground(
        &ask,
        Ok("[waiting:human]\nWhich destination? <untrusted>".into()),
    )
    .await?;
    let ready = log.load().await?;
    let budget = limits.memory.result_bytes;
    let receipt = ready.receipt(&ask, budget)?;
    assert_eq!(receipt["poll"], false);
    assert_eq!(receipt["latest"], true);
    assert_eq!(receipt["state"]["kind"], "human");
    assert!(!receipt.to_string().contains("PRIVATE_GOAL"));
    assert!(ready.receipt(&reply, budget).is_err());
    assert!(ready.receipt(&ask, std::num::NonZeroUsize::MIN).is_err());
    let (active, _) = log
        .admit(
            reply.clone(),
            "Redirect".into(),
            Some(&ask),
            None,
            "replacement",
            6,
        )
        .await?;
    assert_eq!(active.receipt(&ask, budget)?["latest"], false);
    assert_eq!(active.receipt(&reply, budget)?["poll"], true);
    assert!(active.foreground_history(&ask).is_none());
    let replying = HarnessPolicy::from_brain(brain.clone())?
        .foreground_with_context(active.foreground_history(&reply))
        .tools(&names);
    let mut generated = active.clone();
    generated.turns.last_mut().unwrap().request = wake.clone();
    assert!(generated.foreground_history(&wake).is_none());
    let resumed = start(&replying, "here").await?;
    assert!(resumed[1].contains("Which destination?"));
    assert!(!resumed[1].contains("<untrusted>"));
    assert!(!resumed[1].contains("PRIVATE_GOAL"));
    log.finish_foreground(&reply, Ok("Done".into())).await?;
    let ended = log.load().await?;
    assert!(!ended.receipt(&reply, budget)?["poll"].as_bool().unwrap());
    assert!(ended.foreground_history(&reply).is_none());
    let shared = org_harness::RequestId::new("shared")?;
    log.admit(
        shared.clone(),
        "Answer the group".into(),
        Some(&reply),
        None,
        "replacement",
        7,
    )
    .await?;
    log.observe_input(&shared, "", true).await?;
    assert_eq!(log.grounding(&shared).await?.unwrap()["trigger"], "image");
    let combined = org_harness::RequestId::new("combined")?;
    log.observe_input(&combined, "Read this form", true).await?;
    assert_eq!(
        log.grounding(&combined).await?.unwrap()["trigger"],
        "image+prompt"
    );
    log.observe_input(&wake, "Read this form", true).await?;
    assert!(log.grounding(&wake).await?.is_none());
    log.progress(&shared, Stage::Thinking, "Partial only")
        .await?;
    log.finish(&shared, Ok("[replies]\nYes\nNo".into())).await?;
    assert!(matches!(&log.load().await?.turns.last().unwrap().state,
        org_harness::conversation::TurnState::Interrupted { reason: StopReason::Failed, partial } if partial=="Partial only"));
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
    assert!(!task[1].contains("No task is attached"));
    Ok(())
}
