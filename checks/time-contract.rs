use super::*;
use remorse::memory::{MemoryLimits, MemoryStore};

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, _, _) = fixture(sql.clone(), "local-clock").await?;
    let owner = f.owner.clone();
    let scope = policy.scope;
    let records = records::RecordStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let directory =
        OrganizationStore::open(sql.clone(), scope.clone(), policy.workspace_bytes).await?;
    let reader = MemoryStore::open(sql)
        .await?
        .scoped(directory.load().await?.authorize_scope(&scope)?);
    let binding = SessionBinding::new(
        SessionId::new("private-clock")?,
        ContextSnapshot::new(
            scope.clone(),
            TaskId::new("job")?,
            AccountId::new("local-imports")?,
            Revision::new("v1")?,
            vec![],
            "No writes".into(),
        )?,
    );
    let context = |at_ms| {
        assemble_turn_context(
            &binding,
            at_ms,
            &directory,
            &records,
            &reader,
            MemoryLimits {
                page_items: policy.memory_page_items,
                result_bytes: policy.workspace_bytes,
            },
        )
    };
    let read = json!({"op":"member_clock","command":{"op":"read"}});
    let empty = json!({"revision":0,"zone":null});
    let confirm = |revision, zone: &str| json!({"op":"member_clock","command":{"op":"confirm","revision":revision,"zone":zone}});
    let clear =
        |revision| json!({"op":"member_clock","command":{"op":"clear","revision":revision}});
    let resolve = |revision, local: &str| json!({"op":"member_clock","command":{"op":"resolve","revision":revision,"local":local}});
    assert_eq!(call(&mut f.team, &owner, read.clone()).await?, empty);
    assert!(
        serde_json::to_value(context(0).await?)?
            .get("observed_at_local")
            .is_none()
    );
    for zone in [
        "EST",
        "Europe/Invalid",
        "Etc/Unknown",
        "UTC\nprivate",
        "-04:00",
    ] {
        assert!(call(&mut f.team, &owner, confirm(0, zone)).await.is_err());
    }
    assert!(call(&mut f.team, &owner, confirm(1, "UTC")).await.is_err());
    let zone = "America/New_York";
    let saved = call(&mut f.team, &owner, confirm(0, zone)).await?;
    assert_eq!(saved, json!({"revision":1,"zone":zone}));
    assert!(call(&mut f.team, &owner, clear(0)).await.is_err());
    let peer = PrincipalId::new("other")?;
    let add = json!({"op":"team_set","revision":1,"principal":peer,"membership":{"status":"active","project":"private","organization_access":"read","project_access":"read"}});
    call(&mut f.team, &owner, add).await?;
    assert_eq!(call(&mut f.team, &peer, read.clone()).await?, empty);
    let mut forged = confirm(0, "UTC");
    forged["command"]["principal"] = json!(owner);
    assert!(call(&mut f.team, &peer, forged).await.is_err());
    call(&mut f.team, &peer, confirm(0, "Asia/Kathmandu")).await?;
    assert_eq!(call(&mut f.team, &owner, read.clone()).await?, saved);
    for (at, day, local, offset) in [
        (1_704_067_389_000, "Sunday", "2023-12-31T19:03:09", -18000),
        (1_710_053_999_000, "Sunday", "2024-03-10T01:59:59", -18000),
        (1_710_054_000_000, "Sunday", "2024-03-10T03:00:00", -14400),
        (1_730_611_800_000, "Sunday", "2024-11-03T01:30:00", -14400),
        (1_730_615_400_000, "Sunday", "2024-11-03T01:30:00", -18000),
    ] {
        let snapshot = context(at).await?;
        assert!(snapshot.render(policy.workspace_bytes)?.contains(zone));
        let value = serde_json::to_value(snapshot)?;
        assert_eq!(value["observed_at_ms"], at);
        assert_eq!(
            value["observed_at_local"],
            json!({"status":"confirmed","revision":1,"zone":zone,"local":local,"weekday":day,"utc_offset_seconds":offset})
        );
    }
    for (local, expected) in [
        ("2024-03-10T02:30:00", json!({"status":"nonexistent"})),
        (
            "2024-03-10T03:00:00",
            json!({"status":"resolved","at_ms":1_710_054_000_000_i64}),
        ),
        (
            "2024-11-03T01:30:00",
            json!({"status":"ambiguous","earlier_ms":1_730_611_800_000_i64,"later_ms":1_730_615_400_000_i64}),
        ),
    ] {
        let resolved = call(&mut f.team, &owner, resolve(1, local)).await?;
        assert_eq!(resolved["result"], expected);
    }
    assert!(
        call(&mut f.team, &owner, resolve(1, "2024-02-31T12:15:00"))
            .await
            .is_err()
    );
    assert!(
        call(&mut f.team, &owner, resolve(0, "2024-01-01T00:00:00"))
            .await
            .is_err()
    );
    let at = 1_730_611_800_000;
    let start = f.start(at, 1).await?;
    let pass = f
        .run(at, page(&start, vec![issue("I_plan", 9)], 1, None))
        .await?;
    let work = &pass["work"];
    let prompt: Value = serde_json::from_str(work["prompt"].as_str().unwrap())?;
    assert_eq!(
        prompt["observed_at_local"],
        serde_json::to_value(context(at).await?)?["observed_at_local"]
    );
    assert!(prompt["current_work"].get("member_clock").is_none());
    f.run(
        at + 1,
        json!({"op":"dispatch","attempt":work["attempt"],"bytes":100}),
    )
    .await?;
    let removed = call(&mut f.team, &owner, clear(1)).await?;
    assert_eq!(removed, json!({"revision":2,"zone":null}));
    assert!(call(&mut f.team, &owner, confirm(0, zone)).await.is_err());
    let after = context(at + 2).await?;
    let rendered = after.render(policy.workspace_bytes)?;
    assert!(!rendered.contains(zone));
    assert!(rendered.contains("Disregard earlier local clocks"));
    assert_eq!(
        serde_json::to_value(after)?["observed_at_local"],
        json!({"status":"cleared","revision":2})
    );
    let finish = json!({"op":"finish","attempt":work["attempt"],"report":{"request_id":work["attempt"],"status":"completed","ok":{"message":json!({"decision":"quiet"}).to_string()}}});
    assert!(f.run(at + 2, finish).await.is_err());
    assert_eq!(call(&mut f.team, &owner, read).await?, removed);
    Ok(())
}
