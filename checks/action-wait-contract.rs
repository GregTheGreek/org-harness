use super::*;
use remorse::{actions::*, tasks::*};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    for case in [
        "verified",
        "reply",
        "expiry",
        "edited",
        "rebound",
        "reconnected",
        "unsettled",
        "dismissed",
        "cancelled",
        "failed",
        "revoked",
    ] {
        Box::pin(scenario(sql.clone(), case)).await?;
    }
    Ok(())
}

async fn scenario(sql: Arc<dyn Sql + Send + Sync>, case: &str) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    let member = PrincipalId::new("member")?;
    policy.scope = Scope::new(
        OrganizationId::new(format!("wait-{case}"))?,
        owner.clone(),
        ProjectId::new("personal")?,
    );
    let limit = policy.workspace_bytes;
    let mut team = Team::open(sql.clone(), policy.clone(), "owner".into()).await?;
    let directory = OrganizationStore::open(sql.clone(), policy.scope.clone(), limit).await?;
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: directory.load().await?.revision,
            principal: member.clone(),
            membership: Membership::Active {
                project: policy.scope.project().clone(),
                project_access: Access::Read,
                organization_access: Access::Read,
            },
        },
    )
    .await?;
    let created = call(&mut team,&member,json!({"op":"tasks","command":{"command":"create","id":"verify","role":"executive","details":{"title":"Verify release","description":"Check provider evidence","rationale":"Do not infer delivery"}}})).await?;
    let binding: SessionBinding = serde_json::from_value(created["binding"].clone())?;
    let scope = binding.context().scope().clone();
    let id = binding.context().task();
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), limit).await?;
    let attempts = TaskAttempts::open(sql.clone(), scope.clone(), limit).await?;
    let running = tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
    let reserved = if case == "unsettled" {
        None
    } else {
        attempts.reserve(&tasks, &running, 1).await?
    };
    let actions = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    let message = MessageDraft {
        account: binding.context().read_account().clone(),
        destination: Destination::NewMessage {
            recipient: "test@example.test".into(),
        },
        body: "Release".into(),
    };
    let action = ActionId::new("release")?;
    let route = ReadbackRoute {
        scope: scope.clone(),
        account: message.account.clone(),
        connection_revision: Revision::new("current")?,
    };
    let mut other = route.clone();
    other.account = AccountId::new("other")?;
    for (installed, visible) in [
        (None, false),
        (Some(other), false),
        (Some(route.clone()), true),
    ] {
        use nanocode_tool_host::Tool;
        let tools = TaskTools::new(binding.clone(), tasks.clone(), limit)?
            .with_readback(installed)
            .into_tools();
        assert_eq!(
            tools
                .iter()
                .any(|t| t.definition().name() == "wait_for_current_task_action"),
            visible
        );
    }
    for (key, session, task, account) in [
        (
            "wrong-session",
            SessionId::new("other")?,
            id.clone(),
            message.account.clone(),
        ),
        (
            "wrong-task",
            binding.session().clone(),
            TaskId::new("other")?,
            message.account.clone(),
        ),
        (
            "wrong-account",
            binding.session().clone(),
            id.clone(),
            AccountId::new("other")?,
        ),
    ] {
        let draft = actions
            .prepare(
                ActionId::new(key)?,
                session,
                task,
                MessageDraft {
                    account,
                    ..message.clone()
                },
            )
            .await?;
        assert!(
            tasks
                .wait_for_action(&binding, 2, draft.id, 1, &route, limit)
                .await
                .is_err()
        );
    }
    let mut draft = actions
        .prepare(
            action.clone(),
            binding.session().clone(),
            id.clone(),
            message.clone(),
        )
        .await?;
    assert!(
        tasks
            .wait_for_action(&binding, 2, action.clone(), 2, &route, limit)
            .await
            .is_err()
    );
    let waiting = tasks
        .wait_for_action(&binding, 2, action.clone(), 1, &route, limit)
        .await?;
    let log = prepare_task_inbox(sql.clone(), &tasks, &binding, limit).await?;
    assert!(log.pending().await?.is_empty());
    assert!(
        tasks
            .change(
                &binding,
                3,
                TaskChange::Notify {
                    source: RequestId::new("writer")?,
                    event: RequestId::new("verified")?
                },
                2
            )
            .await
            .is_err()
    );
    let verified = matches!(case, "verified" | "reply" | "expiry");
    if !verified && let Some(reserved) = &reserved {
        let result = if case == "failed" {
            Err("unconfirmed".into())
        } else {
            Ok(())
        };
        attempts.finish(&binding, reserved, result, 2).await?;
    }
    if case == "rebound" {
        actions
            .revise(
                &action,
                1,
                MessageDraft {
                    account: AccountId::new("replacement")?,
                    ..message
                },
            )
            .await?;
        let created = call(&mut team,&member,json!({"op":"tasks","command":{"command":"create","id":"zzz","role":"executive","details":{"title":"Separate task","description":"Check date","rationale":"Independent"}}})).await?;
        let other: SessionBinding = serde_json::from_value(created["binding"].clone())?;
        tasks.change(&other, 1, TaskChange::Start {}, 2).await?;
        tasks
            .change(
                &other,
                2,
                TaskChange::Schedule {
                    id: RequestId::new("future")?,
                    run_at_ms: 4,
                    instruction: "Check status".into(),
                },
                3,
            )
            .await?;
        advance_due_tasks(&tasks, 4).await?;
        assert_eq!(tasks.read(id).await?, waiting);
        assert!(matches!(
            tasks.read(other.context().task()).await?.state(),
            TaskState::Running {
                cause: ResumeCause::FollowupDue { .. }
            }
        ));
        return Ok(());
    }
    if case == "dismissed" {
        actions
            .dismiss(&action, 1, "No longer needed".into())
            .await?;
        advance_due_tasks(&tasks, 3).await?;
        assert_eq!(tasks.read(id).await?, waiting);
        tasks
            .change(
                &binding,
                3,
                TaskChange::Followup {
                    message: "Reconsider next step".into(),
                },
                4,
            )
            .await?;
        return Ok(());
    }
    if case == "edited" {
        draft = actions.revise(&action, 1, message.clone()).await?;
    }
    let authority = AccountAuthority {
        scope: scope.clone(),
        account: message.account.clone(),
        connection_revision: Revision::new(if case == "reconnected" {
            "other"
        } else {
            "current"
        })?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    let preview = actions
        .writer_preview(&action, draft.revision, &authority, 3)
        .await?;
    let approved = actions.approve_preview(&preview, &authority, 4, 50).await?;
    let attempt = RequestId::new("only-dispatch")?;
    let ticket = actions
        .claim(&action, approved.revision, &authority, 5, attempt.clone())
        .await?;
    let unknown = actions
        .finish(ticket, ProviderOutcome::Unknown("No response".into()))
        .await?;
    advance_due_tasks(&tasks, 6).await?;
    assert_eq!(tasks.read(id).await?, waiting);
    assert!(
        actions
            .claim(&action, unknown.revision, &authority, 6, attempt.clone())
            .await
            .is_err()
    );
    let receipt = ProviderReceipt {
        attempt,
        provider_id: "remote".into(),
        account: message.account.clone(),
        payload_digest: preview.payload_digest,
        accepted_at_ms: 7,
    };
    let accepted = actions
        .reconcile(
            &action,
            unknown.revision,
            ProviderOutcome::Accepted(receipt),
        )
        .await?;
    advance_due_tasks(&tasks, 8).await?;
    assert_eq!(tasks.read(id).await?, waiting);
    let result = Readback {
        provider_id: "remote".into(),
        message,
        observed_at_ms: 9,
    };
    let mut wrong = result.clone();
    wrong.message.body.push('!');
    let rev = accepted.revision;
    let rebound = Revision::new("post-acceptance-reconnect")?;
    assert!(
        team.action_readback(&member, &action, rev, &rebound, result.clone())
            .await
            .is_err()
    );
    assert_eq!(actions.read(&action).await?, accepted);
    assert!(
        team.action_readback(&member, &action, rev, &authority.connection_revision, wrong)
            .await
            .is_err()
    );
    assert!(
        team.action_readback(
            &owner,
            &action,
            rev,
            &authority.connection_revision,
            result.clone()
        )
        .await
        .is_err()
    );
    if case == "revoked" {
        team.handle(
            &owner,
            Operation::TeamSet {
                revision: directory.load().await?.revision,
                principal: member.clone(),
                membership: Membership::Revoked,
            },
        )
        .await?;
        assert!(
            team.action_readback(
                &member,
                &action,
                rev,
                &authority.connection_revision,
                result
            )
            .await
            .is_err()
        );
        assert!(
            call(
                &mut team,
                &member,
                json!({"op":"tasks","command":{"command":"tick"}})
            )
            .await
            .is_err()
        );
        assert_eq!(actions.read(&action).await?, accepted);
        return Ok(());
    }
    assert_eq!(
        team.action_readback(
            &member,
            &action,
            rev,
            &authority.connection_revision,
            result.clone()
        )
        .await?["duplicate"],
        false
    );
    assert_eq!(
        team.action_readback(
            &member,
            &action,
            rev,
            &authority.connection_revision,
            result
        )
        .await?["duplicate"],
        true
    );
    if case == "cancelled" {
        tasks
            .change(
                &binding,
                3,
                TaskChange::Cancel {
                    reason: "Stop".into(),
                },
                10,
            )
            .await?;
    }
    advance_due_tasks(&tasks, 11).await?;
    assert!(tasks.pending_events(&binding).await?.is_empty());
    if !verified {
        assert_eq!(
            tasks.read(id).await?.state().terminal(),
            case == "cancelled"
        );
        return Ok(());
    }
    assert_eq!(tasks.read(id).await?, waiting);
    attempts
        .finish(&binding, &reserved.unwrap(), Ok(()), 12)
        .await?;
    advance_due_tasks(&tasks, 13).await?;
    assert!(tasks.resume_verified_action(&waiting).await.is_err());
    let event = tasks.event_at(&binding, 4).await?;
    assert!(
        matches!(event.cause,ResumeCause::ActionVerified{verified_revision,..} if verified_revision==rev+1)
    );
    let enqueued = enqueue_task_event(&tasks, &binding, &event, &log).await?;
    assert!(!enqueued.already_admitted);
    assert_eq!(tasks.pending_events(&binding).await?, vec![event]);
    drop(log);
    drop(team);
    let mut restarted = Team::open(sql.clone(), policy, "restart".into()).await?;
    let tick = json!({"op":"tasks","command":{"command":"tick"}});
    let page = call(&mut restarted, &member, tick.clone()).await?;
    assert_eq!(page[0]["inbox"].as_array().unwrap().len(), 1);
    assert!(
        page[0]["inbox"]
            .to_string()
            .contains(enqueued.request.as_str())
    );
    assert_eq!(call(&mut restarted, &member, tick).await?, page);
    assert!(tasks.pending_events(&binding).await?.is_empty());
    assert!(matches!(
        tasks.read(id).await?.state(),
        TaskState::Running { .. }
    ));
    if case != "verified" {
        return Box::pin(reply_watch(
            &tasks,
            &attempts,
            &binding,
            route,
            action,
            rev + 1,
            case == "expiry",
        ))
        .await;
    }
    tasks
        .change(
            &binding,
            4,
            TaskChange::Cancel {
                reason: "Withdraw".into(),
            },
            14,
        )
        .await?;
    assert!(
        prepare_task_inbox(sql, &tasks, &binding, limit)
            .await?
            .pending()
            .await?
            .is_empty()
    );
    Ok(())
}

async fn reply_watch(
    tasks: &ScopedTasks,
    attempts: &TaskAttempts,
    binding: &SessionBinding,
    route: ReadbackRoute,
    action: ActionId,
    verified_revision: u64,
    expiry: bool,
) -> Result<()> {
    let id = binding.context().task();
    let reserved = attempts
        .reserve(tasks, &tasks.read(id).await?, 14)
        .await?
        .unwrap();
    let done = tasks
        .change(
            binding,
            4,
            TaskChange::Outcome {
                summary: "Verified".into(),
            },
            15,
        )
        .await?;
    assert!(
        tasks
            .watch_reply(id, 5, action.clone(), verified_revision, 30, 15)
            .await
            .is_err()
    );
    attempts.finish(binding, &reserved, Ok(()), 16).await?;
    for (revision, verified, until) in [
        (4, verified_revision, 30),
        (5, verified_revision + 1, 30),
        (5, verified_revision, 17),
        (5, verified_revision, 9_007_199_254_740_992),
    ] {
        assert!(
            tasks
                .watch_reply(id, revision, action.clone(), verified, until, 17)
                .await
                .is_err()
        );
    }
    let first = tasks
        .watch_reply(id, 5, action.clone(), verified_revision, 30, 17)
        .await?;
    assert_eq!(first.state().next_due_ms(), Some(30));
    let cancelled = tasks
        .change(binding, 6, TaskChange::CancelReply {}, 18)
        .await?;
    assert_eq!(cancelled.state(), done.state());
    assert!(tasks.pending_events(binding).await?.is_empty());
    let watch = tasks
        .watch_reply(id, 7, action.clone(), verified_revision, 30, 19)
        .await?;
    let receipt = ReplyObservation {
        task: id.clone(),
        session: binding.session().clone(),
        revision: watch.revision(),
        action,
        verified_revision,
        account: route.account.clone(),
        connection_revision: route.connection_revision.clone(),
        in_reply_to: "remote".into(),
        provider_id: "private-reply".into(),
        received_at_ms: 20,
    };
    let mut other = route.clone();
    other.connection_revision = Revision::new("replaced")?;
    assert!(tasks.observe_reply(&other, &receipt, 21).await.is_err());
    for wrong in [
        ReplyObservation {
            revision: 6,
            ..receipt.clone()
        },
        ReplyObservation {
            received_at_ms: 18,
            ..receipt.clone()
        },
        ReplyObservation {
            received_at_ms: 22,
            ..receipt.clone()
        },
        ReplyObservation {
            verified_revision: verified_revision + 1,
            ..receipt.clone()
        },
        ReplyObservation {
            action: ActionId::new("other")?,
            ..receipt.clone()
        },
        ReplyObservation {
            account: AccountId::new("other")?,
            ..receipt.clone()
        },
        ReplyObservation {
            in_reply_to: "thread-neighbor".into(),
            ..receipt.clone()
        },
        ReplyObservation {
            provider_id: "remote".into(),
            ..receipt.clone()
        },
    ] {
        assert!(tasks.observe_reply(&route, &wrong, 21).await.is_err());
    }
    assert!(
        tasks
            .change(binding, 8, TaskChange::Due {}, 29)
            .await
            .is_err()
    );
    advance_due_tasks(tasks, 29).await?;
    assert_eq!(tasks.read(id).await?, watch);
    if expiry {
        assert!(tasks.observe_reply(&route, &receipt, 30).await.is_err());
    } else {
        let (event, duplicate) = tasks.observe_reply(&route, &receipt, 29).await?;
        assert!(!duplicate);
        assert_eq!(event.revision, 9);
    }
    advance_due_tasks(tasks, 30).await?;
    advance_due_tasks(tasks, 31).await?;
    let event = tasks.event_at(binding, 9).await?;
    let (request, prompt) = task_event_turn(tasks.scope(), &event)?;
    assert_eq!(
        tasks.model_input(binding, event.revision, &request).await?,
        ModelInput::Unconfirmed
    );
    assert!(!prompt.contains("private-reply") && !prompt.contains("remote"));
    if expiry {
        assert!(matches!(event.cause, ResumeCause::ReplyExpired { .. }));
        assert!(prompt.contains("does not establish silence"));
        assert!(tasks.observe_reply(&route, &receipt, 31).await.is_err());
    } else {
        assert!(matches!(event.cause, ResumeCause::ReplyReceived { .. }));
        assert!(prompt.contains("Never infer agreement"));
        assert_eq!(
            tasks.observe_reply(&route, &receipt, 31).await?,
            (event.clone(), true)
        );
        let other = ReplyObservation {
            provider_id: "second".into(),
            ..receipt
        };
        assert!(tasks.observe_reply(&route, &other, 31).await.is_err());
    }
    assert_eq!(tasks.pending_events(binding).await?, vec![event]);
    Ok(())
}
