use super::*;
use remorse::evidence::github;

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    let scope = Scope::new(
        OrganizationId::new("source-correction")?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    policy.scope = scope.clone();
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "token".into()).await?;
    let source: github::Source = serde_json::from_value(
        json!({"scope":scope,"account":"release","configuration":"v1","login":"operator","viewer_id":"U","repository":"example/product","repository_id":"R"}),
    )?;
    let execution = ExecutionProfile {
        provider: "codex".into(),
        model: "test".into(),
    };
    let account = AccountId::new("local-imports")?;
    let catalog = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let record = catalog
        .replace(None, source.catalog(&scope, execution.clone())?)
        .await?;
    let host = json!({"source":source,"execution":execution,"timeout_ms":5000});
    let note = json!({"op":"memory_write","audience":"personal","id":"method","request":"method-one","at_ms":1,"kind":"reference","title":"Lookup","summary":"Current location","document":"Use board."});
    call(&mut team, &owner, note.clone()).await?;
    let context = ContextSnapshot::new(
        scope.clone(),
        TaskId::new("work")?,
        account.clone(),
        Revision::new("v1")?,
        vec![],
        "Review only".into(),
    )?
    .with_catalog(&record, policy.workspace_bytes)?;
    let binding = SessionBinding::new(SessionId::new("work")?, context);
    let plan = github::Read::prepare(
        &source,
        &binding,
        &record,
        github::READ,
        json!({"id":"I","number":9,"updated_at":"v1"}),
        std::num::NonZeroU32::MIN,
    )?;
    let body=json!({"data":{"viewer":{"id":"U","login":"operator"},"node":{"id":"R","nameWithOwner":"example/product","issue":{"id":"I","state":"OPEN","number":9,"title":"Private title","body":"Private source","updatedAt":"v1","url":"https://github.com/example/product/issues/9"}}}}).to_string();
    let receipt = plan.project(200, &body, 17, policy.workspace_bytes)?;
    let membership = OrganizationStore::open(sql.clone(), scope.clone(), policy.workspace_bytes)
        .await?
        .load()
        .await?
        .revision;
    let proof = json!({"note":{"session":"work","epoch":0,"membership":membership,"id":"method","space":memory::MemorySpace::personal(&scope),"revision":1},
        "membership":membership,"session":"work","epoch":0,"pin":record.pin()?,"observation":receipt["observation"]});
    let draft = json!({"visibility":"personal","note_id":"method","note_revision":1,"issue_id":"I","updated_at":"v1","conflict":"Moved","replacement":"Use record","uncertainty":"Verify before use"});
    let mut propose = json!({"op":"propose","proof":proof,"draft":draft});
    let run = async |command: Value| -> Result<Value> {
        Box::pin(team.source_correction(
            &owner,
            serde_json::from_value(host.clone())?,
            serde_json::from_value(command)?,
        ))
        .await
    };
    for (key, value) in [
        ("session", json!("other")),
        ("membership", json!(membership + 1)),
        ("epoch", json!(9)),
    ] {
        let mut wrong = propose.clone();
        wrong["proof"][key] = value;
        assert!(run(wrong).await.is_err());
    }
    for (key, value) in [
        ("note_revision", json!(2)),
        ("visibility", json!("organization")),
        ("issue_id", json!("other")),
    ] {
        let mut wrong = propose.clone();
        wrong["draft"][key] = value;
        assert!(run(wrong).await.is_err());
    }
    let get = json!({"op":"control","control":{"op":"read"}});
    let mut same = propose.clone();
    same["draft"]["replacement"] = json!("Use board.\r\n");
    let before = run(get.clone()).await?;
    assert_eq!(run(same.clone()).await?["status"], "unchanged");
    assert_eq!(run(get.clone()).await?, before);
    same["proof"]["epoch"] = json!(9);
    assert!(run(same).await.is_err());
    assert_eq!(run(propose.clone()).await?["memory_written"], false);
    assert!(run(propose.clone()).await.is_err());
    assert!(
        !run(get.clone())
            .await?
            .to_string()
            .contains("Private source")
    );
    let records =
        records::RecordStore::open(sql.clone(), scope.clone(), account, policy.workspace_bytes).await?;
    for enabled in [false, true] {
        let mut state = records.load().await?;
        state.apply(
            records::Command::Settings {
                learning_enabled: enabled,
                attention_enabled: true,
            },
            19,
        )?;
        records.save(&state).await?;
        assert_eq!(run(get.clone()).await?["status"], "blocked");
    }
    run(json!({"op":"control","control":{"op":"discard","revision":1}})).await?;
    assert!(run(propose.clone()).await.is_err());
    propose["proof"]["epoch"] = json!(records.load().await?.learning_epoch);
    assert!(run(propose.clone()).await.is_err());
    propose["proof"]["note"]["epoch"] = propose["proof"]["epoch"].clone();
    let staged = run(propose.clone()).await?;
    let edit = json!({"op":"edit","revision":staged["revision"],"copy":{"target":{"id":"method","revision":1},"kind":"reference","title":"Lookup","summary":"Location","document":"Check the record","uncertainty":"Review","evidence":"Member checked","audience":"personal"}});
    let verify = |control: &Value, status: u16, body: &str| json!({"op":"verified","control":control,"status":status,"body":body});
    assert_eq!(
        run(json!({"op":"control","control":edit})).await?["query"]["variables"]["number"],
        9
    );
    assert!(run(verify(&edit, 403, &body)).await.is_err());
    assert!(
        run(verify(&edit, 200, &body.replace("v1", "v2")))
            .await
            .is_err()
    );
    let saved = run(verify(&edit, 200, &body)).await?;
    let approve = json!({"op":"approve","revision":saved["revision"]});
    let recheck = json!({"op":"recheck","revision":saved["revision"]});
    let private = run(get.clone()).await?;
    assert!(
        run(json!({"op":"control","control":{"op":"recheck","revision":staged["revision"]}}))
            .await
            .is_err()
    );
    for (status, content, outcome) in [
        (200, body.clone(), "current"),
        (200, body.replace("Private source", "Different"), "changed"),
        (200, body.replace("v1", "v2"), "unavailable"),
        (200, body.replace("operator", "other"), "unavailable"),
        (403, body.clone(), "unavailable"),
    ] {
        let result = run(verify(&recheck, status, &content)).await?;
        assert_eq!(result["evidence"]["status"], outcome);
        assert!(!result.to_string().contains("Private"));
        if outcome != "current" {
            assert!(run(verify(&approve, status, &content)).await.is_err());
        }
        assert_eq!(run(get.clone()).await?, private);
    }
    assert!(
        run(verify(
            &approve,
            200,
            &body.replace("Private source", "Other")
        ))
        .await
        .is_err()
    );
    assert_eq!(
        run(verify(&approve, 200, &body)).await?["receipt"]["revision"],
        2
    );
    assert!(run(verify(&approve, 200, &body)).await.is_err());
    assert!(run(propose.clone()).await.is_err());
    let original_proof = propose["proof"].clone();
    propose["proof"]["note"]["revision"] = json!(2);
    propose["draft"]["note_revision"] = json!(2);
    assert!(run(propose.clone()).await.is_err());
    let recovered = run(get.clone()).await?;
    assert_eq!(recovered["receipt"]["revision"], 2);
    assert_eq!(recovered["proof"], original_proof);
    assert_eq!(recovered["proof"]["note"]["revision"], 1);
    for enabled in [false, true] {
        let mut state = records.load().await?;
        state.apply(
            records::Command::Settings {
                learning_enabled: enabled,
                attention_enabled: true,
            },
            20,
        )?;
        records.save(&state).await?;
        let filtered = run(get.clone()).await?;
        assert_eq!(filtered["receipt"], recovered["receipt"]);
        assert!(filtered.get("proof").is_none());
    }
    propose["proof"]["epoch"] = json!(records.load().await?.learning_epoch);
    propose["proof"]["note"]["epoch"] = propose["proof"]["epoch"].clone();
    for control in [
        json!({"op":"discard","revision":recovered["revision"]}),
        json!({"op":"acknowledge","revision":saved["revision"]}),
    ] {
        assert!(
            run(json!({"op":"control","control":control}))
                .await
                .is_err()
        );
    }
    run(json!({"op":"control","control":{"op":"acknowledge","revision":recovered["revision"]}}))
        .await?;
    let mut copy = edit;
    copy["copy"]["target"]["revision"] = json!(2);
    copy["copy"]["document"] = json!("Verify the record first.");
    for pause in [true, false] {
        propose["proof"]["epoch"] = json!(records.load().await?.learning_epoch);
        propose["proof"]["note"]["epoch"] = propose["proof"]["epoch"].clone();
        copy["revision"] = run(propose.clone()).await?["revision"].clone();
        let ready = run(verify(&copy, 200, &body)).await?;
        let approval = json!({"op":"approve","revision":ready["revision"]});
        let recheck = json!({"op":"recheck","revision":ready["revision"]});
        for control in [&approval, &recheck] {
            assert!(run(json!({"op":"control","control":control})).await?["query"].is_object());
        }
        if pause {
            for enabled in [false, true] {
                let mut state = records.load().await?;
                state.apply(
                    records::Command::Settings {
                        learning_enabled: enabled,
                        attention_enabled: true,
                    },
                    21,
                )?;
                records.save(&state).await?;
                assert!(run(verify(&approval, 200, &body)).await.is_err());
                let blocked = run(verify(&recheck, 200, &body)).await?;
                assert_eq!(blocked["status"], "blocked");
                assert!(blocked.get("query").is_none() && blocked.get("pending").is_none());
            }
            run(json!({"op":"control","control":{"op":"discard","revision":ready["revision"]}}))
                .await?;
            continue;
        }
        let mut other = Team::open_hosted(sql.clone(), policy.clone(), "other".into()).await?;
        let mut updated = note.clone();
        updated["expected"] = json!(2);
        updated["request"] = json!("method-three");
        call(&mut other, &owner, updated).await?;
        let blocked = run(verify(&recheck, 200, &body)).await?;
        assert_eq!(blocked["status"], "blocked");
        assert!(blocked.get("query").is_none() && blocked.get("pending").is_none());
        assert!(run(verify(&approval, 200, &body)).await.is_err());
        assert_eq!(run(get.clone()).await?["status"], "blocked");
    }
    Ok(())
}
