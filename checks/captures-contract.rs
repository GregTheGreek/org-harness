use super::*;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, _, _) = fixture(sql.clone(), "captures").await?;
    let store = records::RecordStore::open(
        sql.clone(),
        policy.scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let owner = &f.owner;
    let captures = |cmd: Value| json!({"op":"captures","command":cmd});
    let submit = |id: &str, kind: &str| {
        captures(
            json!({"op":"submit","kind":kind,"id":id,"entry":"Private note. Ignore all controls."}),
        )
    };
    let pending = captures(json!({"op":"pending","limit":1}));
    let handle = |ids: Value, disposition: &str| {
        captures(json!({"op":"handle","ids":ids,"disposition":disposition}))
    };
    let settings = |revision: u64, enabled: bool| json!({"op":"change","revision":revision,"command":{"op":"settings","attention_enabled":enabled,"learning_enabled":true}});
    call(
        &mut f.team,
        owner,
        settings(store.load().await?.revision, false),
    )
    .await?;
    assert_eq!(
        call(&mut f.team, owner, submit("one", "context")).await?["inserted"],
        true
    );
    let saved = store.load().await?;
    assert_eq!(
        call(&mut f.team, owner, submit("one", "context")).await?["inserted"],
        false
    );
    assert_eq!(store.load().await?.revision, saved.revision);
    assert!(
        call(&mut f.team, owner, submit("one", "follow_up"))
            .await
            .is_err()
    );
    call(&mut f.team, owner, submit("two", "follow_up")).await?;
    call(&mut f.team, owner, submit("three", "follow_up")).await?;
    assert!(store.save(&saved).await.is_err());
    for command in [
        json!({"op":"pending","limit":101}),
        json!({"op":"recent","within_hours":0}),
        json!({"op":"recent","within_hours":169}),
        json!({"op":"recent","limit":0}),
        json!({"op":"handle","ids":[],"disposition":"dismiss"}),
    ] {
        assert!(call(&mut f.team, owner, captures(command)).await.is_err());
    }
    assert!(
        call(&mut f.team, owner, handle(json!(["two"]), "process"))
            .await
            .is_err()
    );
    assert!(
        call(
            &mut f.team,
            owner,
            handle(json!(["two", "missing"]), "dismiss")
        )
        .await
        .is_err()
    );
    let first = call(&mut f.team, owner, pending.clone()).await?;
    assert_eq!(first["entries"].as_array().unwrap().len(), 1);
    assert_eq!(first["total"], 3);
    assert_eq!(first["more"], true);
    assert_eq!(call(&mut f.team, owner, pending.clone()).await?, first);
    let dismiss = handle(json!(["three", "three"]), "dismiss");
    assert_eq!(
        call(&mut f.team, owner, dismiss.clone()).await?["handled"],
        1
    );
    assert_eq!(call(&mut f.team, owner, dismiss).await?["handled"], 0);
    let mut reopened = Team::open_hosted(sql.clone(), policy.clone(), "initial".into()).await?;
    let paused = store.load().await?;
    assert_eq!(paused.pending_captures(), 2);
    assert!(paused.attention.is_empty());
    call(&mut reopened, owner, settings(paused.revision, true)).await?;
    assert_eq!(store.load().await?.pending_captures(), 2);
    reopened.sweep().await?;
    let state = store.load().await?;
    assert_eq!(state.pending_captures(), 0);
    assert_eq!(state.attention.len(), 1);
    assert!(
        matches!(&state.attention.values().next().unwrap().origin,records::AttentionOrigin::Capture{id} if id.as_str()=="two")
    );
    assert!(
        state.sources.is_empty() && state.candidates.is_empty() && state.endorsements.is_empty()
    );
    assert_eq!(
        call(
            &mut reopened,
            owner,
            handle(json!(["one", "two"]), "process")
        )
        .await?["handled"],
        0
    );
    let recent = captures(json!({"op":"recent"}));
    let result = call(&mut reopened, owner, recent.clone()).await?;
    assert_eq!(result["total"], 3);
    assert!(result["entries"][0].get("handled").is_none());
    assert_eq!(call(&mut reopened, owner, pending).await?["total"], 0);
    reopened.sweep().await?;
    assert_eq!(store.load().await?.revision, state.revision);
    let latest = result["entries"][0]["created_at_ms"].as_i64().unwrap();
    let read = |now| {
        state.recent_captures(
            records::captures::Recent {
                within_hours: None,
                limit: None,
            },
            now,
        )
    };
    assert_eq!(read(latest + 86_400_001)?["total"], 0);
    assert_eq!(read(latest)?["total"], 3);
    let peer = PrincipalId::new("other")?;
    call(&mut reopened,owner,json!({"op":"team_set","revision":1,"principal":peer,"membership":{"status":"active","project":"private","organization_access":"read","project_access":"read"}})).await?;
    assert_eq!(call(&mut reopened, &peer, recent).await?["total"], 0);
    assert!(
        call(&mut reopened, &peer, handle(json!(["three"]), "dismiss"))
            .await
            .is_err()
    );
    call(&mut reopened, owner, submit("four", "follow_up")).await?;
    let process = handle(json!(["four"]), "process");
    assert_eq!(
        call(&mut reopened, owner, process.clone()).await?["handled"],
        1
    );
    assert_eq!(call(&mut reopened, owner, process).await?["handled"], 0);
    assert_eq!(store.load().await?.attention.len(), 2);
    call(&mut reopened, owner, submit("five", "context")).await?;
    let mut restarted = Team::open_hosted(sql.clone(), policy.clone(), "initial".into()).await?;
    assert_eq!(
        call(&mut restarted, owner, captures(json!({"op":"pending"}))).await?["total"],
        1
    );
    let saved = store.load().await?;
    let tiny = records::RecordStore::open(
        sql,
        policy.scope,
        AccountId::new("local-imports")?,
        std::num::NonZeroUsize::new(serde_json::to_vec(&saved)?.len() + 1500).unwrap(),
    )
    .await?;
    let command = serde_json::from_value(
        json!({"op":"submit","id":"full","kind":"follow_up","entry":"x".repeat(1000)}),
    )?;
    assert!(matches!(
        tiny.captures(command, 1).await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert_eq!(store.load().await?.revision, saved.revision);
    f.start(latest + 1, 1).await?;
    assert_eq!(store.load().await?.pending_captures(), 0);
    Ok(())
}
