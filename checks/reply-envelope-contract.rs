use super::*;
use remorse::actions::*;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    for (tail, boundary) in [
        (
            "On Apr 1, 2026, Example\n<peer@example.org> wrote:\nOld",
            QuoteBoundary::DatedReply,
        ),
        (
            "From: Team\n<test@example.org>\nSent: Apr 1, 2026\nOld",
            QuoteBoundary::ForwardedHeader,
        ),
        (
            "----- Original Message -----\nFirst\nOn Apr 1, 2026, X wrote:\nOld",
            QuoteBoundary::OriginalMessage,
        ),
        ("___\nStill new", QuoteBoundary::Divider),
    ] {
        assert_eq!(
            authored_text(&format!("  Reply.\n{tail}")),
            ("Reply.", Some(boundary))
        );
    }
    let prose = "Reply.\nOn April 1 I wrote:\nNew";
    assert_eq!(authored_text(prose), (prose, None));
    let long = format!("Reply.\nOn 2026{}wrote:\nOlder", "a".repeat(201));
    assert_eq!(authored_text(&long), (long.as_str(), None));

    let scope = Scope::new(
        OrganizationId::new("envelope")?,
        PrincipalId::new("owner")?,
        ProjectId::new("team")?,
    );
    let account: Account = serde_json::from_value(
        json!({"id":"one","service":"messages","label":"Inbox","self_identity":"me@example.org","configuration":"v1","health":{"status":"available"}}),
    )?;
    let people: ReplyParticipants = serde_json::from_value(json!({
        "aliases":["also-me@example.org"],"fold_ascii":true,
        "reply_to":["records@example.org"],"to":["Me <me@example.org>","other@example.org"],
        "cc":["OTHER@example.org","records@example.org","author@example.org","Final <last@example.org>"]
    }))?;
    let mut envelope = people.envelope(
        &account,
        "author@example.org",
        "parent-1",
        Some(QuoteBoundary::DatedReply),
    )?;
    assert_eq!(envelope.to(), ["records@example.org"]);
    assert!(envelope.cc.is_empty());
    let manual = vec![
        "[More](mailto:Extra@example.org)".into(),
        "<ME@example.org>".into(),
        "ALSO-ME@example.org".into(),
    ];
    envelope.configure(true, &manual, vec![])?;
    assert_eq!(
        envelope.cc,
        ["extra@example.org", "other@example.org", "last@example.org"]
    );
    assert!(
        envelope
            .configure(true, &["fake\nBcc: other".into()], vec![])
            .is_err()
    );
    let mut self_reply = people.envelope(&account, "me@example.org", "parent-2", None)?;
    self_reply.configure(true, &["other@example.org".into()], vec![])?;
    assert_eq!(self_reply.to(), ["other@example.org"]);
    assert_eq!(self_reply.cc, ["author@example.org", "last@example.org"]);
    assert!(
        people
            .envelope(&account, "also-me@example.org", "parent-3", None)
            .is_err()
    );
    let mut plain = ReplyParticipants::default().envelope(&account, "author", "p", None)?;
    plain.configure(true, &["me@example.org".into()], vec![])?;
    assert!(plain.cc.is_empty());
    assert!(
        ReplyParticipants::default()
            .envelope(&account, "me@example.org", "p", None)
            .is_err()
    );
    let id = ActionId::new("answer")?;
    let auth = AccountAuthority {
        scope: scope.clone(),
        account: account.id.clone(),
        connection_revision: Revision::new("v1")?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    let rebound = AccountAuthority {
        connection_revision: Revision::new("v2")?,
        ..auth.clone()
    };
    let session = SessionId::new("history")?;
    let task = TaskId::new("messages")?;
    let binding = SessionBinding::new(
        session.clone(),
        ContextSnapshot::new(
            scope.clone(),
            task.clone(),
            account.id.clone(),
            Revision::new("v1")?,
            vec![],
            "Read".into(),
        )?,
    );
    let store = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    let message = |envelope| MessageDraft {
        account: account.id.clone(),
        body: "Reviewed reply".into(),
        destination: Destination::AddressedReply {
            conversation: "thread".into(),
            parent_message: "parent".into(),
            envelope: Box::new(envelope),
        },
    };
    let initial = store
        .prepare(id.clone(), session, task, message(envelope.clone()))
        .await?;
    assert_eq!(initial.format, 2);
    let bytes = NonZeroUsize::new(8192).unwrap();
    let page = store
        .search(
            &binding,
            serde_json::from_value(json!({"kind":"reply"}))?,
            None,
            NonZeroU32::MIN,
            bytes,
        )
        .await?;
    let hints = store
        .account_page(&binding, None, NonZeroU32::MIN, bytes)
        .await?;
    for value in [serde_json::to_value(page)?, serde_json::to_value(hints)?] {
        assert_eq!(value["entries"][0]["destination"]["kind"], "reply");
        assert!(!value.to_string().contains("@example.org"));
    }
    let find = |recipient: &str| {
        store.search(
            &binding,
            serde_json::from_value(json!({"kind":"reply","recipient":recipient})).unwrap(),
            None,
            NonZeroU32::MIN,
            bytes,
        )
    };
    for (needle, expected) in [
        ("THREAD", 1),
        ("RECORDS@", 1),
        ("Extra@", 1),
        ("LAST@", 1),
        ("AUTHOR@", 0),
        ("ME@", 0),
        ("reviewed", 0),
        ("parent", 0),
    ] {
        let result = serde_json::to_value(find(needle).await?)?;
        assert_eq!(result["entries"].as_array().unwrap().len(), expected);
        assert!(!result.to_string().contains("@example.org"));
    }
    let headings = remorse::work_history::WorkHistory::new(sql.clone(), scope.clone(), bytes)
        .actions()
        .await?;
    assert_eq!(headings[0].destination.thread(), Some(("thread", "parent")));
    assert!(store.writer_preview(&id, 1, &rebound, 1).await.is_err());
    assert!(store.approve(&id, 1, &auth, 1, 80).await.is_err());
    let original = store.writer_preview(&id, 1, &auth, 1).await?;
    assert_eq!(original.schema, WriterSchema::ReplyV2);
    let approved = store.approve_preview(&original, &auth, 1, 80).await?;
    let file = ReplyAttachment {
        id: ArtifactId::new("memo")?,
        revision: 1,
        account: AccountId::new("local-imports")?,
        filename: "artifact-memo-r1.txt".into(),
        body_digest: "0".repeat(64),
    };
    assert!(
        envelope
            .configure(false, &[], vec![file.clone(), file.clone()])
            .is_err()
    );
    envelope.configure(false, &[], vec![file.clone()])?;
    let mut moved = message(envelope.clone());
    if let Destination::AddressedReply { parent_message, .. } = &mut moved.destination {
        parent_message.push('x');
    }
    assert!(store.revise(&id, approved.revision, moved).await.is_err());
    let edited = store
        .revise(&id, approved.revision, message(envelope.clone()))
        .await?;
    assert!(matches!(edited.state, ActionState::PendingReview));
    assert!(
        store
            .approve_preview(&original, &auth, 2, 80)
            .await
            .is_err()
    );
    for needle in ["extra@", "last@", "other@", "memo"] {
        assert_eq!(
            serde_json::to_value(find(needle).await?)?["entries"],
            json!([])
        );
    }
    let fresh = store.writer_preview(&id, edited.revision, &auth, 2).await?;
    let mut changed = fresh.clone();
    if let Destination::AddressedReply { envelope, .. } = &mut changed.message.destination {
        envelope.attachments[0].revision += 1;
    }
    changed.payload_digest = changed.message.digest()?;
    assert!(store.approve_preview(&changed, &auth, 2, 80).await.is_err());
    let ready = store.approve_preview(&fresh, &auth, 2, 80).await?;
    let attempt = RequestId::new("send")?;
    assert!(
        store
            .claim(&id, ready.revision, &rebound, 3, attempt.clone())
            .await
            .is_err()
    );
    let store = ActionStore::open(sql).await?.scoped(scope);
    let ticket = store
        .claim(&id, ready.revision, &auth, 3, attempt.clone())
        .await?;
    assert_eq!(ticket.preview()?, fresh);
    let accepted = store
        .finish(
            ticket,
            ProviderOutcome::Accepted(ProviderReceipt {
                attempt,
                account: account.id.clone(),
                provider_id: "remote".into(),
                payload_digest: fresh.payload_digest.clone(),
                accepted_at_ms: 4,
            }),
        )
        .await?;
    let observation = |message| Readback {
        message,
        observed_at_ms: 5,
        provider_id: "remote".into(),
    };
    assert!(
        store
            .verify(&id, accepted.revision, observation(changed.message))
            .await
            .is_err()
    );
    let verified = store
        .verify(&id, accepted.revision, observation(message(envelope)))
        .await?;
    assert_eq!(verified.reviewed_preview()?, fresh);
    Ok(())
}
