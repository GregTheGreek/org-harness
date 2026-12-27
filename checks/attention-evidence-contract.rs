use super::*;

fn observation(id: &str) -> Value {
    json!({"id":"source","reference":"work:record","revision":"v1","summary":"PRIVATE_OBSERVATION delivery confirmed for Thursday","at_ms":3,
        "event":{"kind":"observation","subject":{"id":id,"thread":"delivery","account":"mail"}}})
}

fn draft(basis: Value) -> Value {
    json!({"decision":"review","items":[{"kind":"draft","ref":1,"body":"Delivery is confirmed for Thursday.","intent":"answer","basis":basis}]})
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, store, mut catalog) = fixture(sql.clone(), "checked").await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    let actions = actions::ActionStore::open(sql.clone())
        .await?
        .scoped(policy.scope.clone());
    Box::pin(super::briefing::verify(&f)).await?;
    let msg = message("m", "peer", None);
    let prior_requests = f.read().await?["requests"].clone();
    for (field, bad) in [
        ("account", "foreign"),
        ("thread", "elsewhere"),
        ("id", "missing"),
    ] {
        let mut mismatch = observation("m");
        mismatch["event"]["subject"][field] = json!(bad);
        let closed = collect(
            &f,
            &start(&f, true, false, 2).await?,
            vec![msg.clone()],
            vec![mismatch],
        )
        .await?;
        assert_eq!(closed["status"], "incomplete");
        assert_eq!(closed["requests"], prior_requests);
    }
    async fn read(f: &Fixture, id: &str) -> Result<Value> {
        collect(
            f,
            &start(f, true, false, 2).await?,
            vec![message(id, "peer", None)],
            vec![observation(id)],
        )
        .await
    }
    let ready = read(&f, "m").await?;
    let mut newer = observation("m");
    newer["revision"] = json!("v2");
    let changed = verify_again(&f, &ready["work"], vec![msg.clone()], vec![newer]).await?;
    assert_eq!(changed["last"]["reason"], "source_changed_during_review");
    assert!(actions.list(policy.workspace_bytes).await?.is_empty());
    for id in ["one", "two", "three", "four", "withdrawn", "settings"] {
        let ready = read(&f, id).await?;
        let input = prompt(&ready)?;
        assert_eq!(input["changes"].as_array().unwrap().len(), 1);
        let observed = &input["changes"][0]["summary"]["observations"][0];
        assert_eq!(observed["account"], "tasks");
        assert_eq!(observed["index"], 1);
        assert_eq!(observed["reference"], "work:record");
        assert!(
            observed["summary"]
                .as_str()
                .unwrap()
                .contains("PRIVATE_OBSERVATION")
        );
        assert_eq!(input["coverage"]["records"], 2);
        let work = &ready["work"];
        let mail = vec![message(id, "peer", None)];
        verify_again(&f, work, mail.clone(), vec![observation(id)]).await?;
        assert!(
            !work["instructions"]
                .as_str()
                .unwrap()
                .contains("decision\":\"propose")
        );
        let attempted = json!({"decision":"propose","source_id":input["changes"][0]["id"],
            "details":{"title":"Private finding","rationale":"Issue","description":"Resolve privately"}});
        assert!(f.run(14, finish(work, attempted)).await.is_err());
        for bad in [
            Value::Null,
            json!({"kind":"record","index":0}),
            json!({"kind":"record","index":2}),
            json!({"kind":"record","index":1,"reference":"forged"}),
            json!({"kind":"report","ref":2}),
        ] {
            assert!(f.run(14, finish(work, draft(bad))).await.is_err());
        }
        let result = f
            .run(15, finish(work, draft(json!({"kind":"record","index":1}))))
            .await?;
        assert_eq!(
            result["last"]["review"][0]["basis"]["record"]["revision"],
            "v1"
        );
        assert_eq!(result["last"]["send_authorized"], false);
        assert!(!f.read().await?.to_string().contains("PRIVATE_OBSERVATION"));
        let action: ActionId = serde_json::from_value(result["last"]["action"].clone())?;
        if id == "two" {
            f.team
                .handle(
                    &f.owner,
                    Operation::ReviseReply {
                        id: action.clone(),
                        revision: 1,
                        body: "Edited by a person".into(),
                    },
                )
                .await?;
        } else if id == "three" {
            f.team
                .handle(
                    &f.owner,
                    Operation::Endorse {
                        id: action.clone(),
                        revision: 1,
                    },
                )
                .await?;
        }
        let unchanged = read(&f, id).await?;
        assert!(unchanged["work"].is_null());
        assert_eq!(actions.read(&action).await?.state.label(), "pending_review");
        let mut edited = observation(id);
        edited["summary"] = json!("New evidence");
        let next = collect(
            &f,
            &start(&f, id != "settings", false, 2).await?,
            if id == "withdrawn" { vec![] } else { mail },
            if matches!(id, "four" | "withdrawn") {
                vec![]
            } else {
                vec![edited]
            },
        )
        .await?;
        assert!(next["work"].is_null());
        let row = actions.read(&action).await?;
        if id == "two" || id == "three" {
            assert_eq!(row.state.label(), "pending_review");
            if id == "two" {
                assert_eq!(row.message.body, "Edited by a person");
            }
        } else {
            assert_eq!(row.state.label(), "expired");
        }
    }
    let group = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":5,"request_bytes":4200,
        "feeds":{"accounts":[{"account":"mail","drafts":true},{"account":"tasks"}],
          "links":[{"primary":{"account":"mail","thread":"delivery","id":"primary"},"other":{"account":"tasks","thread":"delivery","id":"secondary"}}]}});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":group}})).await?;
    let first = f.run(11, json!({"op":"poll"})).await?;
    let mut linked = observation("secondary");
    linked["event"]["subject"]["account"] = json!("tasks");
    linked["id"] = json!("different");
    let mail = vec![message("primary", "peer", None)];
    let other = vec![message("secondary", "peer", None), linked];
    let pass = collect(&f, &first["work"], mail.clone(), other.clone()).await?;
    let input = prompt(&pass)?;
    assert_eq!(
        input["changes"][0]["linked"]["summary"]["observations"][0]["source_id"],
        "different"
    );
    let work = &pass["work"];
    verify_again(&f, work, mail, other).await?;
    assert!(f.run(14, finish(work, draft(Value::Null))).await.is_err());
    assert!(
        f.run(14, finish(work, draft(json!({"kind":"record","index":1}))))
            .await
            .is_err()
    );
    let result = f
        .run(
            15,
            finish(work, draft(json!({"kind":"linked_record","index":1}))),
        )
        .await?;
    let pointer = &result["last"]["review"][0]["basis"];
    assert_eq!(pointer["kind"], "linked_record");
    assert_eq!(pointer["record"]["source_id"], "different");
    let prior: ActionId = serde_json::from_value(result["last"]["action"].clone())?;
    let mut second = observation("choice");
    second["id"] = json!("second");
    second["summary"] = json!("Another reading");
    let mail = vec![message("choice", "peer", None)];
    let records = vec![observation("choice"), second];
    let pass = collect(
        &f,
        &start(&f, true, false, 2).await?,
        mail.clone(),
        records.clone(),
    )
    .await?;
    let work = &pass["work"];
    verify_again(&f, work, mail, records).await?;
    let private = f.run(15, finish(work,json!({"decision":"review","items":[{"kind":"attention","ref":1,"reason":"decision"}]}))).await?;
    assert_eq!(private["last"]["outcome"], "needs_attention");
    assert_eq!(private["inbox"].as_object().unwrap().len(), 1);
    assert!(!private.to_string().contains("PRIVATE_OBSERVATION"));
    assert!(
        org_harness::tasks::ScopedTasks::open(sql, policy.scope.clone(), policy.workspace_bytes)
            .await?
            .list()
            .await?
            .is_empty()
    );
    let mut report = message("report", "source", None);
    report["event"]["thread"] = json!("team");
    let pass = collect(
        &f,
        &start(&f, true, false, 2).await?,
        vec![msg.clone()],
        vec![report.clone()],
    )
    .await?;
    assert_eq!(actions.read(&prior).await?.state.label(), "expired");
    let input = prompt(&pass)?;
    let number = |id| {
        input["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["summary"]["source_id"] == id)
            .unwrap()["ref"]
            .clone()
    };
    let work = &pass["work"];
    verify_again(&f, work, vec![msg.clone()], vec![report.clone()]).await?;
    let mut review = json!({"decision":"review","items":[{"kind":"draft","ref":number("m"),"intent":"answer","body":"The team reported a date. Can you confirm?","basis":{"kind":"record","index":1}},{"kind":"quiet","ref":number("report"),"reason":"no_reply"}]});
    assert!(f.run(14, finish(work, review.clone())).await.is_err());
    review["items"][0]["basis"] = json!({"kind":"report","ref":number("report")});
    let result = f.run(15, finish(work, review)).await?;
    let action: ActionId = serde_json::from_value(result["last"]["action"].clone())?;
    report["revision"] = json!("v2");
    let _pass = collect(
        &f,
        &start(&f, true, false, 2).await?,
        vec![msg],
        vec![report],
    )
    .await?;
    assert_eq!(actions.read(&action).await?.state.label(), "expired");
    Ok(())
}
