#[path = "reply-envelope-contract.rs"]
mod reply_envelope;
use super::*;
use nanocode::loop_guard::{GuardDecision, GuardEvent, GuardInvocation, LoopGuard};
use org_harness::{actions::*, prompt::confirms_resolutions};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    Box::pin(reply_envelope::verify(sql.clone())).await?;
    Box::pin(watch_contract(sql.clone())).await?;
    let scope = Scope::new(
        OrganizationId::new("action-input")?,
        PrincipalId::new("member")?,
        ProjectId::new("project")?,
    );
    let bind = |session: &str, account: &str| -> Result<SessionBinding> {
        Ok(SessionBinding::new(
            SessionId::new(session)?,
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new("desk")?,
                AccountId::new(account)?,
                Revision::new("one")?,
                vec![],
                "Private conversation".into(),
            )?,
        ))
    };
    let binding = bind("origin", "current")?;
    let bytes = NonZeroUsize::new(16000).unwrap();
    let limits = BrainLimits {
        state_bytes: bytes,
        memory: MemoryLimits {
            page_items: NonZeroU32::MIN,
            result_bytes: bytes,
        },
    };
    let brain = Arc::new(Brain::open(sql.clone(), scope.clone(), binding.clone(), limits).await?);
    let store = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    let request = RequestId::new("next")?;
    let message = MessageDraft {
        account: AccountId::new("current")?,
        destination: Destination::NewMessage {
            recipient: "private@example.test".into(),
        },
        body: "secret body".into(),
    };
    for (id, session, task, account) in [
        ("a", "other", "desk", "current"),
        ("b", "origin", "desk", "foreign"),
        ("c", "origin", "different", "current"),
    ] {
        let row = store
            .prepare(
                ActionId::new(id)?,
                SessionId::new(session)?,
                TaskId::new(task)?,
                MessageDraft {
                    account: AccountId::new(account)?,
                    ..message.clone()
                },
            )
            .await?;
        store.dismiss(&row.id, 1, "secret reason".into()).await?;
    }
    let id = ActionId::new("d")?;
    let row = store
        .prepare(
            id.clone(),
            binding.session().clone(),
            binding.context().task().clone(),
            message.clone(),
        )
        .await?;
    assert!(brain.resolutions(request.clone()).await?.is_none());
    let auth = AccountAuthority {
        scope: scope.clone(),
        account: message.account.clone(),
        connection_revision: Revision::new("live")?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    let approved = store.approve(&id, row.revision, &auth, 2, 40).await?;
    let attempt = RequestId::new("one-dispatch")?;
    let ticket = store
        .claim(&id, approved.revision, &auth, 3, attempt.clone())
        .await?;
    let unknown = store
        .finish(ticket, ProviderOutcome::Unknown("lost response".into()))
        .await?;
    assert!(brain.resolutions(request.clone()).await?.is_none());
    let accepted = store
        .reconcile(
            &id,
            unknown.revision,
            ProviderOutcome::Accepted(ProviderReceipt {
                attempt,
                provider_id: "remote".into(),
                account: message.account.clone(),
                payload_digest: message.digest()?,
                accepted_at_ms: 4,
            }),
        )
        .await?;
    assert!(brain.resolutions(request.clone()).await?.is_none());
    store
        .verify(
            &id,
            accepted.revision,
            Readback {
                provider_id: "remote".into(),
                message: message.clone(),
                observed_at_ms: 5,
            },
        )
        .await?;
    let second = store
        .prepare(
            ActionId::new("e")?,
            binding.session().clone(),
            binding.context().task().clone(),
            message,
        )
        .await?;
    store
        .dismiss(&second.id, second.revision, "secret reason".into())
        .await?;
    let page = brain.resolutions(request.clone()).await?.unwrap();
    let verified = page.wake_event().unwrap();
    let key = org_harness::continuation::action_request(&scope, verified)?;
    assert!(key.as_str().starts_with("org-action-"));
    assert_eq!(
        key,
        org_harness::continuation::action_request(
            &scope,
            brain
                .resolutions(request.clone())
                .await?
                .unwrap()
                .wake_event()
                .unwrap()
        )?
    );
    let block = page.context()?;
    assert!(block.contains("verified") && block.contains("\"more\":true"));
    assert!(block.contains("exact payload received separate send approval"));
    assert!(!block.contains("payload_digest") && !block.contains("connection_revision"));
    assert!(!block.contains("secret") && !block.contains("private@example"));
    assert_eq!(serde_json::to_value(&page)?["events"][0]["action"], "d");
    assert!(matches!(
        store
            .resolutions(
                &binding,
                request.clone(),
                NonZeroU32::MIN,
                NonZeroUsize::new(block.len() - 1).unwrap()
            )
            .await,
        Err(Error::BudgetExceeded { .. })
    ));
    let exact = store
        .resolutions(
            &binding,
            request.clone(),
            NonZeroU32::new(2).unwrap(),
            NonZeroUsize::new(block.len()).unwrap(),
        )
        .await?
        .unwrap();
    assert_eq!(exact.context()?.len(), block.len());
    assert!(
        store
            .observe_resolutions(&bind("other", "current")?, &page)
            .await
            .is_err()
    );
    assert!(
        store
            .observe_resolutions(&bind("origin", "foreign")?, &page)
            .await
            .is_err()
    );
    let policy = HarnessPolicy::from_brain(brain.clone())?
        .foreground()
        .with_resolutions(page.clone());
    let mut turn = GuardInvocation {
        session_id: "origin".into(),
        root_session_id: "origin".into(),
        turn_id: "wrong".into(),
        event: GuardEvent::TurnStart,
    };
    assert!(matches!(
        policy.check(&turn).await?,
        GuardDecision::Block { .. }
    ));
    turn.turn_id = request.as_str().into();
    assert!(policy.check(&turn).await?.admitted()?.contains(&block));
    let wire =
        json!({"input":[{"role":"developer","content":[{"type":"input_text","text":block}]}]});
    assert!(confirms_resolutions("codex", 200, &wire, &page)?);
    assert!(!confirms_resolutions("codex", 503, &wire, &page)?);
    assert!(!confirms_resolutions("codex", 200, &wire, &exact)?);
    let mut wrong = wire.clone();
    wrong["input"][0]["role"] = json!("user");
    assert!(!confirms_resolutions("codex", 200, &wrong, &page)?);
    wrong = wire;
    wrong["input"][0]["content"][0]["text"] = json!(block.trim_end_matches('.'));
    assert!(!confirms_resolutions("codex", 200, &wrong, &page)?);
    let pending = store.pending_events(bytes).await?;
    brain.observe_resolutions(&page).await?;
    brain.observe_resolutions(&page).await?;
    let reopened = Brain::open(sql, scope.clone(), binding, limits).await?;
    let next = reopened
        .resolutions(RequestId::new("later")?)
        .await?
        .unwrap();
    assert!(next.wake_event().is_none());
    let value = serde_json::to_value(&next)?;
    assert_eq!(value["events"][0]["status"], "dismissed");
    assert_eq!(value["events"][0]["action"], "e");
    assert_eq!(value["more"], false);
    reopened.observe_resolutions(&next).await?;
    assert!(reopened.resolutions(request).await?.is_none());
    assert_eq!(pending, store.pending_events(bytes).await?);
    Ok(())
}

async fn watch_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let scope = Scope::new(
        OrganizationId::new("private-watch")?,
        PrincipalId::new("member")?,
        ProjectId::new("project")?,
    );
    let bind = |session: &str| -> Result<SessionBinding> {
        Ok(SessionBinding::new(
            SessionId::new(session)?,
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new(session)?,
                AccountId::new("current")?,
                Revision::new("one")?,
                vec![],
                "Private conversation".into(),
            )?,
        ))
    };
    let binding = bind("private-chat")?;
    let store = ActionStore::open(sql).await?.scoped(scope.clone());
    let auth = AccountAuthority {
        scope: scope.clone(),
        account: AccountId::new("current")?,
        connection_revision: Revision::new("live")?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    let route = tasks::ReadbackRoute {
        scope: scope.clone(),
        account: auth.account.clone(),
        connection_revision: auth.connection_revision.clone(),
    };
    let retired = tasks::ReadbackRoute {
        connection_revision: Revision::new("retired")?,
        ..route.clone()
    };
    let member = |command| json!({"op":"member","command":command});
    let arm = |id: &str, revision, at| {
        member(
            json!({"op":"arm","action":id,"revision":revision,"verified_revision":5,"expires_at_ms":at}),
        )
    };
    let command = |value| serde_json::from_value::<WatchStep>(value).unwrap();
    let run = |value, now| store.conversation_watch(&binding, Some(&route), command(value), now);
    let poll = || json!({"op":"poll"});
    let read = |id: &str| member(json!({"op":"read","action":id}));
    for (id, deadline) in [("first", 22), ("expired", 20), ("stale", 18)] {
        let id = ActionId::new(id)?;
        let message = MessageDraft {
            account: auth.account.clone(),
            destination: Destination::NewMessage {
                recipient: "private@example.test".into(),
            },
            body: "private outbound".into(),
        };
        store
            .prepare(
                id.clone(),
                binding.session().clone(),
                binding.context().task().clone(),
                message.clone(),
            )
            .await?;
        let step = arm(id.as_str(), 0, deadline);
        assert!(run(step.clone(), 6).await.is_err());
        let approved = store.approve(&id, 1, &auth, 2, 40).await?;
        let attempt = RequestId::new(id.as_str())?;
        let ticket = store
            .claim(&id, approved.revision, &auth, 3, attempt.clone())
            .await?;
        let provider_id = format!("private-parent-{}", id.as_str());
        let accepted = store
            .finish(
                ticket,
                ProviderOutcome::Accepted(ProviderReceipt {
                    attempt,
                    provider_id: provider_id.clone(),
                    account: auth.account.clone(),
                    payload_digest: message.digest()?,
                    accepted_at_ms: 4,
                }),
            )
            .await?;
        store
            .verify(
                &id,
                accepted.revision,
                Readback {
                    provider_id,
                    message,
                    observed_at_ms: 5,
                },
            )
            .await?;
        assert_eq!(run(read(id.as_str()), 6).await?["status"], "absent");
        assert!(
            store
                .conversation_watch(&bind("another")?, Some(&route), command(step.clone()), 6)
                .await
                .is_err()
        );
        assert!(
            store
                .conversation_watch(&binding, Some(&retired), command(step.clone()), 6)
                .await
                .is_err()
        );
        let mut stale = step.clone();
        stale["command"]["verified_revision"] = json!(4);
        assert!(run(stale, 6).await.is_err());
        assert!(run(arm(id.as_str(), 0, 6), 6).await.is_err());
        assert_eq!(run(step.clone(), 6).await?["revision"], 1);
        assert!(run(step, 6).await.is_err());
    }
    assert_eq!(run(poll(), 7).await?, json!({"due_ms":18,"pending":false}));
    let cancel = member(json!({"op":"cancel","action":"first","revision":1}));
    assert_eq!(
        store
            .conversation_watch(&binding, None, command(cancel.clone()), 7)
            .await?["status"],
        "cancelled"
    );
    assert_eq!(run(arm("first", 2, 22), 8).await?["revision"], 3);
    assert!(run(cancel, 9).await.is_err());
    let observation = json!({"task":"private-chat","session":"private-chat","revision":3,
        "action":"first","verified_revision":5,"connection_revision":"live","account":"current",
        "in_reply_to":"private-parent-first","provider_id":"private-reply","received_at_ms":9});
    let observe = |observation| json!({"op":"observe","observation":observation});
    for (field, bad) in [
        ("revision", json!(1)),
        ("verified_revision", json!(4)),
        ("session", json!("other")),
        ("task", json!("other")),
        ("account", json!("other")),
        ("connection_revision", json!("old")),
        ("provider_id", json!("private-parent-first")),
        ("in_reply_to", json!("wrong")),
        ("received_at_ms", json!(7)),
        ("received_at_ms", json!(11)),
    ] {
        let mut rejected = observation.clone();
        rejected[field] = bad;
        assert!(run(observe(rejected), 10).await.is_err(), "{field}");
    }
    assert_eq!(
        run(observe(observation.clone()), 10).await?["duplicate"],
        false
    );
    let mut other = observation.clone();
    other["provider_id"] = json!("different");
    assert!(run(observe(other), 11).await.is_err());
    assert_eq!(
        store
            .conversation_watch(&binding, Some(&retired), command(poll()), 18)
            .await?,
        json!({"due_ms":20,"pending":true})
    );
    assert_eq!(run(read("stale"), 19).await?["status"], "withdrawn");
    assert_eq!(run(read("expired"), 19).await?["status"], "waiting");
    assert_eq!(
        run(poll(), 20).await?,
        json!({"due_ms":null,"pending":true})
    );
    assert_eq!(run(read("expired"), 21).await?["status"], "reply_expired");
    assert_eq!(run(observe(observation), 23).await?["duplicate"], true);
    let request = RequestId::new("new-turn")?;
    let count = NonZeroU32::new(10).unwrap();
    let bytes = NonZeroUsize::new(16000).unwrap();
    let pending = store.pending_events(bytes).await?;
    let page = store
        .resolutions(&binding, request.clone(), count, bytes)
        .await?
        .unwrap();
    let block = page.context()?;
    assert!(
        !block.contains("private-reply")
            && !block.contains("private-parent")
            && !block.contains("private outbound")
    );
    let statuses = page
        .wake_events()
        .map(|e| e.status.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        [
            "verified",
            "reply_expired",
            "verified",
            "reply_received",
            "verified"
        ]
    );
    let requests = page
        .wake_events()
        .map(|event| org_harness::continuation::action_request(&scope, event).unwrap())
        .collect::<Vec<_>>();
    assert_ne!(requests[0], requests[1]);
    assert_ne!(requests[2], requests[3]);
    assert!(
        store
            .observe_resolutions(&bind("other")?, &page)
            .await
            .is_err()
    );
    let mut tampered = serde_json::to_value(&page)?;
    tampered["events"][1]["status"] = json!("reply_received");
    assert!(
        store
            .observe_resolutions(&binding, &serde_json::from_value(tampered)?)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .resolutions(&binding, request.clone(), count, bytes)
            .await?
            .unwrap()
            .wake_events()
            .count(),
        5
    );
    store.observe_resolutions(&binding, &page).await?;
    store.observe_resolutions(&binding, &page).await?;
    assert!(
        store
            .resolutions(&binding, request, count, bytes)
            .await?
            .is_none()
    );
    assert_eq!(
        run(poll(), 24).await?,
        json!({"due_ms":null,"pending":false})
    );
    assert_eq!(pending, store.pending_events(bytes).await?);
    Ok(())
}
