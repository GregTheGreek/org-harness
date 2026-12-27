use super::*;
use org_harness::conversation::{ConversationLog, StopReason};
use org_harness_desk::desk::attention::recent::{Target, compose};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let (mut f, policy, _, _) = fixture(sql.clone(), "recent").await?;
    let ids = [
        "01a29970-b4fd-7569-bbcb-214eb1e7e612",
        "01a29970-b4fd-7569-bbcb-214eb1e7e613",
    ];
    let mut logs = Vec::new();
    for session in ids {
        let review = call(
            &mut f.team,
            &f.owner,
            json!({"op":"session_review","session":session,"role":"executive","previous":null}),
        )
        .await?;
        call(&mut f.team, &f.owner, json!({"op":"session_create","session":session,"role":"executive","previous":null,"digest":review["digest"]})).await?;
        let binding = f
            .team
            .foreground_binding(&f.owner, &SessionId::new(session)?)
            .await?;
        logs.push(ConversationLog::open(sql.clone(), binding, policy.workspace_bytes).await?);
    }
    let grant = json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,
        "policy":{"attempts":1,"pages":1,"interval_ms":2000,"timeout_ms":5000,"page_items":1,"request_bytes":4200,"recent_sessions":ids}}});
    let mut oversized = grant.clone();
    oversized["control"]["policy"]["recent_sessions"] = json!(vec![ids[0]; 11]);
    assert!(
        f.run(1, oversized)
            .await
            .unwrap_err()
            .to_string()
            .contains("at most 10")
    );
    f.run(1, grant).await?;
    let read = f.run(2, json!({"op":"poll"})).await?;
    let ready = f
        .run(
            3,
            page(&read["work"], vec![issue("I_changed", 17)], 1, None),
        )
        .await?;
    let work = &ready["work"];
    let targets: Vec<Target> = serde_json::from_value(work["targets"].clone())?;
    let target = &targets[0];
    let check = json!({"op":"check","attempt":work["attempt"],"target":target});
    assert_eq!(f.run(4, check.clone()).await?["authorized"], true);
    let mut forged = check.clone();
    forged["target"]["binding"] = json!("other");
    assert!(f.run(4, forged).await.is_err());
    let first = &logs[0];
    let second = &logs[1];
    assert!(target.clone().project(&second.load().await?, None).is_err());
    let id = RequestId::new("draft")?;
    let (running, _) = first
        .admit(id.clone(), "never disclose".into(), None, None, "host", 5)
        .await?;
    assert!(target.clone().project(&running, None).is_err());
    first.finish(&id, Err(StopReason::Cancelled)).await?;
    let next = RequestId::new("review")?;
    first
        .admit(
            next.clone(),
            "a".repeat(97),
            Some(&id),
            Some(&id),
            "host",
            6,
        )
        .await?;
    first.finish(&next, Ok("b".into())).await?;
    let short = first.load().await?;
    let skipped = target.clone().project(&short, None)?;
    assert_eq!(skipped["receipt"]["included"], false);
    assert!(skipped["excerpt"].is_null());
    let wait = RequestId::new("wait")?;
    first
        .admit(
            wait.clone(),
            "reviewed".into(),
            Some(&next),
            None,
            "host",
            7,
        )
        .await?;
    let correction = RequestId::new("fix-time")?;
    first
        .offer_correction(
            &wait,
            correction.clone(),
            "Time changed".into(),
            policy.memory_page_items,
            true,
            policy.workspace_bytes.get(),
        )
        .await?;
    first
        .record_correction(
            &wait,
            &correction,
            org_harness::conversation::CorrectionStatus::ModelInput,
        )
        .await?;
    first
        .offer_correction(
            &wait,
            RequestId::new("not-received")?,
            "do not disclose".into(),
            policy.memory_page_items,
            false,
            policy.workspace_bytes.get(),
        )
        .await?;
    first
        .finish_foreground(&wait, Ok("[waiting:human]\nWhich day?".into()))
        .await?;
    let settled = first.load().await?;
    assert!(
        target
            .clone()
            .project(&settled, Some(short.revision))
            .is_err()
    );
    assert_eq!(
        target.clone().project(&settled, Some(settled.revision))?,
        json!({"verified":true})
    );
    let older = target.clone().project(&settled, None)?;
    assert_eq!(older["receipt"]["interrupted"], 1);
    assert_eq!(
        older["excerpt"],
        format!("{}\nb\nreviewed\nTime changed\nWhich day?", "a".repeat(97))
    );
    second
        .admit(id.clone(), "outside window".into(), None, None, "host", 8)
        .await?;
    second.finish(&id, Ok("🚀".repeat(2500))).await?;
    let newer = targets[1].clone().project(&second.load().await?, None)?;
    assert_eq!(newer["excerpt"], format!("{}…", "🚀".repeat(2000)));
    let prompt = work["prompt"].as_str().unwrap();
    assert!(
        compose(
            prompt,
            &targets,
            serde_json::from_value(json!([newer, older]))?
        )
        .is_err()
    );
    let input = compose(
        prompt,
        &targets,
        serde_json::from_value(json!([older, newer]))?,
    )?;
    let parsed: Value = serde_json::from_str(input["prompt"].as_str().unwrap())?;
    let entries = &parsed["recent_sessions"]["entries"];
    assert_eq!(entries[0]["session"], ids[1]);
    assert_eq!(entries[1]["session"], ids[0]);
    let mut dispatch = json!({"op":"dispatch","attempt":work["attempt"],"bytes":100});
    assert!(f.run(9, dispatch.clone()).await.is_err());
    dispatch["recent"] = input["recent"].clone();
    f.run(9, dispatch).await?;
    let done = f.run(10,json!({"op":"finish","attempt":work["attempt"],"report":{
        "request_id":work["attempt"],"status":"completed","ok":{"message":json!({"decision":"quiet"}).to_string()}}})).await?;
    assert_eq!(done["last"]["recent_sessions"], input["recent"]);
    assert!(!done.to_string().contains("Which day?"));
    assert!(f.run(11, check).await.is_err());
    let read = f.start(12, 1).await?;
    let plain = f
        .run(13, page(&read, vec![issue("I_next", 18)], 1, None))
        .await?;
    assert_eq!(plain["work"]["kind"], "infer");
    assert!(!plain["work"].to_string().contains(ids[0]));
    Ok(json!({"short":skipped,"receipt":done["last"]["recent_sessions"],"older":older["excerpt"]}))
}
