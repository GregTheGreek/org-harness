use super::*;
use org_harness::conversation::{ConversationLog, Stage, StopReason};
use org_harness::{artifacts::*, desk::Command};

async fn call(team: &mut Team, owner: &PrincipalId, op: Value) -> Result<Value> {
    Box::pin(team.handle(owner, serde_json::from_value(op)?)).await
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let scope = Scope::new(
        OrganizationId::new("oversize")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let owner = scope.principal();
    let mut policy = Policy::local()?;
    policy.scope = scope.clone();
    let account = AccountId::new("local-imports")?;
    let docs = desk::DeskStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let mut state = docs.load().await?;
    let import = |id: &str, content: &str| Command::Import {
        id: id.into(),
        title: "Plan".into(),
        content: content.into(),
    };
    for id in ["brief", "notes", "unselected"] {
        state.apply(import(id, "FILE_BODY"), 1)?;
    }
    docs.save(&state).await?;
    let max_bytes = policy.workspace_bytes;
    let corrections = policy.memory_page_items;
    let mut team = Team::open(sql.clone(), policy, "test".into()).await?;
    let session = "019eef00-4049-74cb-b5eb-6e81b2afdf09";
    let destination = "019eef00-4049-74cb-b5eb-6e81b2afdf08";
    let other = "019eef00-4049-74cb-b5eb-6e81b2afdf07";
    let mut create = json!({"op":"session_files","session":session,"role":"executive","attachments":["brief","notes"]});
    create["digest"] = call(&mut team, owner, create.clone()).await?["digest"].clone();
    call(&mut team, owner, create).await?;
    let binding = team
        .foreground_binding(owner, &SessionId::new(session)?)
        .await?;
    let log = ConversationLog::open(sql.clone(), binding.clone(), max_bytes).await?;
    let files = ScopedArtifacts::open(sql.clone(), scope.clone(), account, max_bytes).await?;
    let write = |expected| ArtifactWrite {
        id: ArtifactId::new("plan").unwrap(),
        expected,
        document: ArtifactDocument {
            title: "Report".into(),
            summary: "Draft".into(),
            kind: ArtifactKind::Text,
            body: "PRIVATE_BODY".into(),
            evidence: "Inspection".into(),
            uncertainty: "Review".into(),
        },
    };
    files.write(&binding, write(None), 1).await?;
    let mut last = None;
    for (n, prompt) in [
        "OMIT_GOAL".into(),
        "OLD\n  GOAL".into(),
        "λ".repeat(510),
        "Inspect <plan>".into(),
    ]
    .into_iter()
    .enumerate()
    {
        let id = RequestId::new(format!("r{n}"))?;
        log.admit(id.clone(), prompt, last.as_ref(), None, "host", n as i64)
            .await?;
        assert!(log.recovery_evidence().await.is_err());
        if n == 3 {
            log.progress(&id, Stage::Thinking, "OMIT_PARTIAL").await?;
            use org_harness::conversation::CorrectionStatus;
            for (key, text, status) in [
                ("a", "Include dates", CorrectionStatus::ModelInput),
                ("b", "Exclude dates", CorrectionStatus::ModelInput),
                ("c", "OMIT_QUEUED", CorrectionStatus::Accepted),
            ] {
                let request = RequestId::new(key)?;
                log.offer_correction(
                    &id,
                    request.clone(),
                    text.into(),
                    corrections,
                    true,
                    max_bytes.get(),
                )
                .await?;
                log.record_correction(&id, &request, status).await?;
            }
            log.finish_foreground(&id, Err(StopReason::RequestTooLarge))
                .await?;
        } else {
            log.finish_foreground(&id, Ok("OMIT_ANSWER".into())).await?;
            assert!(log.recovery_evidence().await.is_err());
        }
        last = Some(id);
    }
    let revision = log.load().await?.revision;
    let mut op = json!({"op":"conversation_recovery","session":session,"command":{"request":"r3","revision":revision,"destination":destination,"attachments":["brief","notes"],"artifacts":[{"id":"plan","revision":1}]}});
    for (key, value) in [
        ("revision", json!(revision - 1)),
        ("request", json!("r2")),
        ("attachments", json!(["unselected"])),
        ("destination", json!(session)),
        (
            "artifacts",
            json!([{"id":"plan","revision":1},{"id":"plan","revision":1}]),
        ),
        ("artifacts", json!([{"id":"plan","revision":2}])),
    ] {
        let mut wrong = op.clone();
        wrong["command"][key] = value;
        assert!(call(&mut team, owner, wrong).await.is_err());
    }
    let preview = call(&mut team, owner, op.clone()).await?;
    let evidence = &preview["recovery"]["evidence"];
    assert_eq!(evidence["omitted_turns"], 1);
    assert_eq!(
        evidence["recent"][2]["text"],
        "Latest correction: Exclude dates Earlier correction: Include dates Original request: Inspect <plan>"
    );
    assert_eq!(evidence["recent"][0]["text"], "OLD GOAL");
    assert_eq!(evidence["recent"][1]["omitted_chars"], 13);
    assert_eq!(
        evidence["recent"][1]["text"],
        format!("{}...", "λ".repeat(497))
    );
    for banned in ["OMIT_", "PRIVATE_BODY", "FILE_BODY"] {
        assert!(!preview.to_string().contains(banned));
    }
    op["command"]["digest"] = preview["digest"].clone();
    files.write(&binding, write(Some(1)), 2).await?;
    assert!(call(&mut team, owner, op.clone()).await.is_err());
    op["command"]["artifacts"][0]["revision"] = json!(2);
    assert!(call(&mut team, owner, op.clone()).await.is_err());
    op["command"]["digest"] = Value::Null;
    op["command"]["digest"] = call(&mut team, owner, op.clone()).await?["digest"].clone();
    let mut state = docs.load().await?;
    state.apply(import("brief", "UPDATED"), 2)?;
    docs.save(&state).await?;
    assert!(call(&mut team, owner, op.clone()).await.is_err());
    op["command"]["attachments"] = json!(["notes"]);
    op["command"]["digest"] = Value::Null;
    let preview = call(&mut team, owner, op.clone()).await?;
    assert_eq!(preview["recovery"]["omitted_attachments"], 1);
    let mut fork = op.clone();
    fork["command"]["destination"] = json!(other);
    fork["command"]["digest"] = call(&mut team, owner, fork.clone()).await?["digest"].clone();
    op["command"]["digest"] = preview["digest"].clone();
    assert_eq!(call(&mut team, owner, op.clone()).await?["created"], true);
    assert_eq!(call(&mut team, owner, op).await?["created"], true);
    assert!(call(&mut team, owner, fork).await.is_err());
    assert!(
        team.foreground_binding(owner, &SessionId::new(other)?)
            .await
            .is_err()
    );
    let clean = team
        .foreground_binding(owner, &SessionId::new(destination)?)
        .await?;
    assert!(!clean.context().instructions()?.contains("OLD GOAL"));
    assert_eq!(clean.context().attachments()[0].id(), "notes");
    files.write(&binding, write(Some(2)), 3).await?;
    let mut state = docs.load().await?;
    state.apply(import("notes", "CHANGED_AFTER_CONFIRMATION"), 3)?;
    let state = docs.save(&state).await?;
    assert!(
        clean.context().attachments()[0]
            .check(&state.sources["notes"])
            .is_err()
    );
    let continued = ConversationLog::open(sql, clean, max_bytes).await?;
    assert!(continued.load().await?.turns.is_empty());
    let fresh = RequestId::new("fresh")?;
    let (turn, _) = continued
        .admit(fresh.clone(), "New task".into(), None, None, "host", 5)
        .await?;
    let history = turn.foreground_history(&fresh).unwrap().context();
    assert!(
        history.contains("OLD GOAL")
            && history.contains("Latest correction: Exclude dates")
            && !history.contains("OMIT_QUEUED")
            && history.contains(r#""selected_artifacts":[{"id":"plan","revision":2}]"#)
            && !history.contains("PRIVATE_BODY")
            && !history.contains("CHANGED_AFTER_CONFIRMATION")
            && !history.contains("<plan>")
    );
    continued
        .finish_foreground(&fresh, Err(StopReason::RequestTooLarge))
        .await?;
    assert!(continued.recovery_evidence().await.is_err());
    assert_eq!(log.load().await?.revision, revision);
    Ok(())
}
