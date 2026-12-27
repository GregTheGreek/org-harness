use super::*;
use nanocode::loop_guard::{GuardDecision, GuardEvent, GuardInvocation, LoopGuard};
use org_harness::{actions::*, prompt::confirms_resolutions};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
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
