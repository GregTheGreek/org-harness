use super::*;
use org_harness::conversation::ConversationLog;
use org_harness_desk::desk::attention::recent::{Target, compose};

async fn control(f: &Fixture, op: &str, id: &str) -> Result<Value> {
    let cmd =
        json!({"op":"control","control":{"op":op,"revision":f.read().await?["revision"],"id":id}});
    let answer = f.run(19, cmd.clone()).await?;
    assert!(f.run(20, cmd).await.is_err());
    Ok(answer)
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, store, mut catalog) = fixture(sql.clone(), "notices").await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    let session = "01a29970-b4fd-7569-bbcb-214eb1e7e698";
    let review = call(
        &mut f.team,
        &f.owner,
        json!({"op":"session_review","session":session,"role":"executive","previous":null}),
    )
    .await?;
    call(&mut f.team,&f.owner,json!({"op":"session_create","session":session,"role":"executive","previous":null,"digest":review["digest"]})).await?;
    let binding = f
        .team
        .foreground_binding(&f.owner, &SessionId::new(session)?)
        .await?;
    let log = ConversationLog::open(sql.clone(), binding, policy.workspace_bytes).await?;
    let id = RequestId::new("request")?;
    log.admit(id.clone(),"PRIVATE_CHOICE I need to choose a time for the review. I will follow up with the team personally. Please hold off on sending anything.".into(),None,None,"host",4).await?;
    let correction = RequestId::new("changed")?;
    log.offer_correction(
        &id,
        correction.clone(),
        "The review is now on Friday.".into(),
        policy.memory_page_items,
        true,
        policy.workspace_bytes.get(),
    )
    .await?;
    log.record_correction(
        &id,
        &correction,
        org_harness::conversation::CorrectionStatus::ModelInput,
    )
    .await?;
    let pending = RequestId::new("pending")?;
    log.offer_correction(
        &id,
        pending.clone(),
        "UNDELIVERED".into(),
        policy.memory_page_items,
        true,
        policy.workspace_bytes.get(),
    )
    .await?;
    log.record_correction(
        &id,
        &pending,
        org_harness::conversation::CorrectionStatus::Accepted,
    )
    .await?;
    log.finish(&id, Ok("Understood.".into())).await?;
    let p = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":5,"request_bytes":4200,"review_sessions":true,"recent_sessions":[session],"feeds":{"accounts":[{"account":"mail"},{"account":"tasks"}]}});
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"memory_write","audience":"organization","id":"choices","request":"choices","at_ms":6,
            "kind":"reference","title":"Priorities","summary":"Choices","document":"Only interrupt for open decisions.",
            "review":{"evidence":"Reviewed","uncertainty":"Internal decisions only."}}),
    )
    .await?;
    let mut ranked = p.clone();
    ranked["priorities"] = json!({"organization":{"id":"choices","revision":1}});
    let enable = async |policy: Value| {
        f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await
    };
    let mut bad = p.clone();
    bad["recent_sessions"] = json!([]);
    assert!(enable(bad).await.is_err());
    let prepare_with = async |policy: Value| -> Result<(Value, Value)> {
        enable(policy).await?;
        let read = f.run(11, json!({"op":"poll"})).await?;
        let ready = collect(&f, &read["work"], vec![], vec![]).await?;
        let work = &ready["work"];
        let targets: Vec<Target> = serde_json::from_value(work["targets"].clone())?;
        let digest = targets[0].clone().project(&log.load().await?, None)?;
        let input = compose(
            work["prompt"].as_str().unwrap(),
            &targets,
            vec![serde_json::from_value(digest)?],
        )?;
        Ok((work.clone(), input))
    };
    let prepare = async || prepare_with(p.clone()).await;
    let (work, input) = prepare().await?;
    let prompt: Value = serde_json::from_str(input["prompt"].as_str().unwrap())?;
    assert!(
        prompt["recent_sessions"]["entries"][0]["dialogue"][0]["human"]
            .as_str()
            .unwrap()
            .ends_with("The review is now on Friday.")
    );
    assert!(!prompt.to_string().contains("UNDELIVERED"));
    assert_eq!(prompt["session_changes"], json!([session]));
    assert!(prompt.get("session_cursors").is_none() && prompt["changes"] == json!([]));
    assert_eq!(
        prompt["recent_sessions"]["entries"][0]["dialogue"][0]["assistant"],
        "Understood."
    );
    assert!(!work["instructions"].as_str().unwrap().contains("propose"));
    let attempt = &work["attempt"];
    assert!(
        f.run(
            13,
            json!({"op":"unchanged","attempt":attempt,"recent":input["recent"]})
        )
        .await
        .is_err()
    );
    f.run(
        13,
        json!({"op":"dispatch","attempt":attempt,"bytes":300,"recent":input["recent"]}),
    )
    .await?;
    let again = f.run(13, json!({"op":"recheck","attempt":attempt})).await?;
    collect(&f, &again["work"], vec![], vec![]).await?;
    let item = json!({"kind":"attention","reason":"decision","session":session});
    for invalid in [
        json!([]),
        json!([item, item]),
        json!([{"kind":"quiet","session":"wrong"}]),
        json!([{"kind":"attention","session":session,"reason":"decision","body":"arbitrary"}]),
        json!([{"kind":"draft","session":session}]),
    ] {
        assert!(
            f.run(
                14,
                finish(
                    &work,
                    json!({"decision":"review","items":[],"sessions":invalid})
                )
            )
            .await
            .is_err()
        );
        assert!(f.read().await?["last_completed_ms"].is_null());
    }
    let result = f
        .run(
            14,
            finish(
                &work,
                json!({"decision":"review","items":[],"sessions":[item]}),
            ),
        )
        .await?;
    assert_eq!(result["last"]["outcome"], "needs_attention");
    assert_eq!(result["last_completed_ms"], 14);
    assert!(!result.to_string().contains("PRIVATE_CHOICE"));
    let key = format!("session:{session}");
    assert_eq!(result["inbox"][&key]["reason"], "decision");
    let (work, input) = prepare().await?;
    assert_eq!(input["idle"], true);
    assert!(
        work["prompt"]
            .as_str()
            .unwrap()
            .contains("last_completed_ms")
    );
    assert!(control(&f, "mute", &key).await.is_err());
    assert!(
        f.run(
            15,
            json!({"op":"dispatch","attempt":work["attempt"],"bytes":300,"recent":input["recent"]})
        )
        .await
        .is_err()
    );
    let quiet = f
        .run(
            16,
            json!({"op":"unchanged","attempt":work["attempt"],"recent":input["recent"]}),
        )
        .await?;
    assert_eq!(quiet["requests"], 1);
    assert_eq!(quiet["inbox"], result["inbox"]);
    assert_eq!(control(&f, "mute", &key).await?["inbox"], json!({}));
    let newer = RequestId::new("update")?;
    log.admit(
        newer.clone(),
        format!("{} Decision made. This is resolved.", "x".repeat(2600)),
        Some(&id),
        None,
        "host",
        20,
    )
    .await?;
    log.finish(&newer, Ok(format!("{} Done.", "y".repeat(2600))))
        .await?;
    let (work, input) = prepare_with(ranked.clone()).await?;
    assert_eq!(input["idle"], true);
    assert!(!input["prompt"].as_str().unwrap().contains("Decision made"));
    let failed = f
        .run(21, json!({"op":"fail","attempt":work["attempt"]}))
        .await?;
    assert_eq!(failed["last_completed_ms"], 16);
    assert_eq!(failed["last"]["outcome"], "incomplete");
    control(&f, "restore", &key).await?;
    let (work, input) = prepare().await?;
    assert_eq!(input["idle"], false);
    let updated: Value = serde_json::from_str(input["prompt"].as_str().unwrap())?;
    let latest = &updated["recent_sessions"]["entries"][0];
    assert_eq!(latest["clipped"], true);
    assert!(
        latest["dialogue"][0]["human"]
            .as_str()
            .unwrap()
            .ends_with("This is resolved.")
    );
    assert!(
        latest["dialogue"][0]["assistant"]
            .as_str()
            .unwrap()
            .ends_with("Done.")
    );
    f.run(
        22,
        json!({"op":"dispatch","attempt":work["attempt"],"bytes":300,"recent":input["recent"]}),
    )
    .await?;
    let again = f
        .run(23, json!({"op":"recheck","attempt":work["attempt"]}))
        .await?;
    collect(&f, &again["work"], vec![], vec![]).await?;
    let final_state=f.run(24,finish(&work,json!({"decision":"review","items":[],"sessions":[{"session":session,"kind":"quiet"}]}))).await?;
    assert_eq!(final_state["inbox"], json!({}));
    assert_eq!(final_state["requests"], 2);
    let (work, input) = prepare_with(ranked).await?;
    let reconsidered: Value = serde_json::from_str(input["prompt"].as_str().unwrap())?;
    assert_eq!(reconsidered["session_changes"], json!([session]));
    assert_eq!(input["idle"], false);
    assert_eq!(
        reconsidered["interruption_priority"]["rule"],
        "Only interrupt for open decisions."
    );
    f.run(25, json!({"op":"fail","attempt":work["attempt"]}))
        .await?;
    let mut msg = message("open", "peer", None);
    let pass = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![msg.clone()],
        vec![],
    )
    .await?;
    let work = &pass["work"];
    verify_again(&f, work, vec![msg.clone()], vec![]).await?;
    let raised=f.run(27,finish(work,json!({"decision":"review","items":[{"kind":"attention","ref":1,"reason":"blocker"}]}))).await?;
    let id = raised["last"]["review"][0]["source"].as_str().unwrap();
    assert_eq!(raised["inbox"][id]["reference"], "thread:open");
    assert_eq!(control(&f, "mute", id).await?["inbox"], json!({}));
    msg["revision"] = json!("v2");
    let muted = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![msg.clone()],
        vec![],
    )
    .await?;
    assert!(muted["work"].is_null());
    control(&f, "restore", id).await?;
    let pass = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![msg.clone()],
        vec![],
    )
    .await?;
    verify_again(&f, &pass["work"], vec![msg.clone()], vec![]).await?;
    f.run(30,finish(&pass["work"],json!({"decision":"review","items":[{"kind":"attention","ref":1,"reason":"commitment"}]}))).await?;
    let existing = f.read().await?["inbox"].clone();
    let unrelated = vec![super::item("cancelled")];
    let pass = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![msg.clone()],
        unrelated.clone(),
    )
    .await?;
    verify_again(&f, &pass["work"], vec![msg.clone()], unrelated).await?;
    let unchanged=f.run(31,finish(&pass["work"],json!({"decision":"review","items":[{"kind":"attention","ref":1,"reason":"commitment"}]}))).await?;
    assert_eq!(unchanged["inbox"], existing);
    assert_eq!(unchanged["last"]["outcome"], "quiet");
    let resolved = vec![super::item("resolved")];
    let pass = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![msg.clone()],
        resolved.clone(),
    )
    .await?;
    assert_eq!(
        super::prompt(&pass)?["changes"].as_array().unwrap().len(),
        1
    );
    verify_again(&f, &pass["work"], vec![msg], resolved).await?;
    let closed = f
        .run(
            31,
            finish(
                &pass["work"],
                json!({"decision":"review","items":[{"kind":"quiet","ref":1,"reason":"handled"}]}),
            ),
        )
        .await?;
    assert_eq!(closed["inbox"], json!({}));
    let fresh = vec![message("fresh", "peer", None)];
    enable(p.clone()).await?;
    let start = f.run(32, json!({"op":"poll"})).await?;
    let next = collect(&f, &start["work"], fresh.clone(), vec![]).await?;
    let work = &next["work"];
    let targets: Vec<Target> = serde_json::from_value(work["targets"].clone())?;
    let digest = targets[0].clone().project(&log.load().await?, None)?;
    let input = compose(
        work["prompt"].as_str().unwrap(),
        &targets,
        vec![serde_json::from_value(digest)?],
    )?;
    f.run(
        33,
        json!({"op":"dispatch","attempt":work["attempt"],"bytes":300,"recent":input["recent"]}),
    )
    .await?;
    let again = f
        .run(34, json!({"op":"recheck","attempt":work["attempt"]}))
        .await?;
    collect(&f, &again["work"], fresh.clone(), vec![]).await?;
    let proposal = json!({"decision":"propose","source_id":super::prompt(&next)?["changes"][0]["id"],"details":{"title":"Private choice","rationale":"Sensitive","description":"Decide"}});
    assert!(f.run(35, finish(work, proposal)).await.is_err());
    let active=f.run(36,finish(work,json!({"decision":"review","items":[{"kind":"attention","ref":1,"reason":"decision"}],"sessions":[{"kind":"quiet","session":session}]}))).await?;
    let source = &active["last"]["review"][0]["source"];

    let resolution = "01a29970-b4fd-7569-bbcb-214eb1e7e699";
    let review = call(
        &mut f.team,
        &f.owner,
        json!({"op":"session_review","session":resolution,"role":"executive","previous":null}),
    )
    .await?;
    call(&mut f.team,&f.owner,json!({"op":"session_create","session":resolution,"role":"executive","previous":null,"digest":review["digest"]})).await?;
    let binding = f
        .team
        .foreground_binding(&f.owner, &SessionId::new(resolution)?)
        .await?;
    let done = ConversationLog::open(sql, binding, policy.workspace_bytes).await?;
    let done_id = RequestId::new("resolved")?;
    done.admit(done_id.clone(),"PRIVATE_COMPLETE I chose and confirmed the delivery window personally. There is no remaining question about that delivery.".into(),None,None,"host",37).await?;
    done.finish(&done_id, Ok("Understood.".into())).await?;
    let clipped = RequestId::new("partial")?;
    log.admit(
        clipped.clone(),
        "Is there anything else?".into(),
        Some(&newer),
        None,
        "host",
        38,
    )
    .await?;
    log.finish(&clipped, Ok("No.".into())).await?;
    let mut joined = p;
    joined["recent_sessions"] = json!([session, resolution]);
    f.run(39,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":joined}})).await?;
    let next = f.run(40, json!({"op":"poll"})).await?;
    let pass = collect(&f, &next["work"], fresh.clone(), vec![]).await?;
    let work = &pass["work"];
    let targets: Vec<Target> = serde_json::from_value(work["targets"].clone())?;
    let digests = vec![
        serde_json::from_value(targets[0].clone().project(&log.load().await?, None)?)?,
        serde_json::from_value(targets[1].clone().project(&done.load().await?, None)?)?,
    ];
    let input = compose(work["prompt"].as_str().unwrap(), &targets, digests)?;
    let prompt: Value = serde_json::from_str(input["prompt"].as_str().unwrap())?;
    assert_eq!(prompt["changes"], json!([]));
    assert_eq!(prompt["other_context"][0]["prior"], "notice");
    assert_eq!(prompt["session_changes"], json!([session, resolution]));
    assert_eq!(input["recent"][0]["clipped"], true);
    let attempt = &work["attempt"];
    f.run(
        41,
        json!({"op":"dispatch","attempt":attempt,"bytes":300,"recent":input["recent"]}),
    )
    .await?;
    let next = f.run(42, json!({"op":"recheck","attempt":attempt})).await?;
    collect(&f, &next["work"], fresh, vec![]).await?;
    let retire = |citation| {
        finish(
            work,
            json!({"decision":"review","items":[],"sessions":[
        {"kind":"quiet","session":session},{"kind":"quiet","session":resolution}
    ],"retire":[{"ref":1,"session":citation}]}),
        )
    };
    for invalid in [session, "unselected"] {
        assert!(f.run(43, retire(invalid)).await.is_err());
        assert_eq!(f.read().await?["inbox"], active["inbox"]);
    }
    let closed = f.run(44, retire(resolution)).await?;
    assert_eq!(closed["inbox"], json!({}));
    assert_eq!(closed["last"]["retired"][0]["source"], *source);
    assert_eq!(closed["last"]["retired"][0]["by"]["session"], resolution);
    assert_eq!(closed["last"]["outcome"], "quiet");
    assert!(!closed.to_string().contains("PRIVATE_COMPLETE"));
    Ok(())
}
