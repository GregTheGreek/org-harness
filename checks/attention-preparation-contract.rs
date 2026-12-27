use super::*;

fn feeds() -> Value {
    json!({
        "accounts":[{"account":"mail"},{"account":"tasks"}],
        "mode":{"kind":"preparation","commitments":[{
            "work":{"account":"tasks","id":"x"},"revision":"v1",
            "messages_since_ms":3, "prepare_at_ms":13, "starts_at_ms":20,
            "correspondents":[{"account":"mail","thread":"delivery","author":"peer"}],
            "memory":[{"id":"rule","revision":1}]
        }]}
    })
}

async fn enable(f: &Fixture, selection: Value) -> Result<Value> {
    let policy = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,
        "page_items":10,"request_bytes":4200,"feeds":selection});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await
}

async fn start(
    f: &Fixture,
    selection: Value,
    messages: Vec<Value>,
    work: Vec<Value>,
) -> Result<Value> {
    enable(f, selection).await?;
    let claim = f.run(11, json!({"op":"poll"})).await?;
    collect(f, &claim["work"], messages, work).await
}

async fn second_read(
    f: &Fixture,
    work: &Value,
    mail: Vec<Value>,
    queue: Vec<Value>,
) -> Result<Value> {
    let attempt = &work["attempt"];
    f.run(13, json!({"op":"dispatch","attempt":attempt,"bytes":300}))
        .await?;
    let second = f.run(13, json!({"op":"recheck","attempt":attempt})).await?;
    let read = &second["work"];
    let first = f.run(14, submit(read, page_data(read, mail))).await?;
    let next = &first["work"];
    f.run(14, submit(next, page_data(next, queue))).await
}

fn inbound(id: &str, ms: i64, text: &str) -> Value {
    let mut row = message(id, "peer", None);
    row["at_ms"] = json!(ms);
    row["summary"] = json!(text);
    row
}

fn result(work: &Value) -> Value {
    finish(
        work,
        json!({"decision":"review","items":[{"kind":"finding","ref":1}],
        "briefing":[{"section":"heads_up","refs":[1],"text":"The new loading window changes the review options."}]}),
    )
}

async fn record(f: &mut Fixture, note: Value) -> Result<Value> {
    call(&mut f.team, &f.owner, note).await
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, store, mut catalog) = fixture(sql.clone(), "preparation").await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    let mut note = json!({"op":"memory_write","audience":"personal","id":"rule","request":"private","at_ms":1,
        "kind":"reference","title":"Cutoff","summary":"Delivery","document":"PRIVATE_NOTE"});
    record(&mut f, note.clone()).await?;
    assert!(enable(&f, feeds()).await.is_err());
    note["audience"] = json!("organization");
    note["review"] =
        json!({"evidence":"REVIEW_EVIDENCE","uncertainty":"Only applies after signing."});
    note["document"] = json!("CURRENT_RULE");
    note["request"] = json!("approved");
    record(&mut f, note.clone()).await?;
    let mut invalid = feeds();
    invalid["accounts"][0]["drafts"] = json!(true);
    assert!(enable(&f, invalid).await.is_err());
    let mut invalid = feeds();
    invalid["mode"]["commitments"][0]["correspondents"][0]["account"] = json!("not-selected");
    assert!(enable(&f, invalid).await.is_err());
    let mut invalid = feeds();
    let mut other = invalid["mode"]["commitments"][0].clone();
    other["work"]["id"] = json!("y");
    invalid["mode"]["commitments"]
        .as_array_mut()
        .unwrap()
        .push(other);
    assert!(enable(&f, invalid).await.is_err());
    let work = item("open");
    let message = inbound("in", 3, "CURRENT_MESSAGE");
    let mut namesake = inbound("namesake", 3, "WRONG_ACTOR");
    namesake["event"]["author"] = json!("similar");
    let mut unrelated = inbound("else", 4, "WRONG_THREAD");
    unrelated["event"]["thread"] = json!("another");
    let wrong_mail = vec![namesake, unrelated, inbound("old", 2, "TOO_OLD")];
    let queue = vec![work.clone(), inbound("wrong", 4, "WRONG_ACCOUNT")];
    let none = start(&f, feeds(), wrong_mail.clone(), queue.clone()).await?;
    assert!(none["work"].is_null());
    let mut early = feeds();
    early["mode"]["commitments"][0]["prepare_at_ms"] = json!(14);
    let mut late = feeds();
    late["mode"]["commitments"][0]["starts_at_ms"] = json!(13);
    late["mode"]["commitments"][0]["prepare_at_ms"] = json!(10);
    for selection in [early, late] {
        let skipped = start(&f, selection, vec![message.clone()], queue.clone()).await?;
        assert!(skipped["work"].is_null());
    }
    let mut revised = work.clone();
    revised["revision"] = json!("v2");
    let changed = start(&f, feeds(), vec![message.clone()], vec![revised]).await?;
    assert_eq!(changed["status"], "incomplete");
    let mut all = wrong_mail;
    all.push(message.clone());
    let pass = start(&f, feeds(), all.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    let body = input.to_string();
    assert!(
        body.contains("CURRENT_MESSAGE")
            && body.contains("CURRENT_RULE")
            && body.contains("Only applies after signing.")
    );
    for absent in [
        "PRIVATE_NOTE",
        "REVIEW_EVIDENCE",
        "WRONG_ACCOUNT",
        "WRONG_THREAD",
        "WRONG_ACTOR",
        "TOO_OLD",
        "draft_limit",
        "task_limit",
    ] {
        assert!(!body.contains(absent));
    }
    assert_eq!(input["changes"].as_array().unwrap().len(), 1);
    let ready = second_read(&f, &pass["work"], all.clone(), queue.clone()).await?;
    assert_eq!(ready["current"]["stage"], "sources_verified");
    for kind in [
        json!({"kind":"revisit","ref":1,"at_ms":25}),
        json!({"kind":"draft","ref":1,"intent":"answer","body":"no"}),
        json!({"kind":"task","ref":1,"change":{"op":"suggest","details":{"title":"No","rationale":"No","description":"No"}}}),
    ] {
        let report = finish(
            &pass["work"],
            json!({"decision":"review","items":[kind],"briefing":[]}),
        );
        assert!(f.run(14, report).await.is_err());
    }
    let prior = f.read().await?;
    sql.transaction("fixture.drift", &[nanocode_durability_core::SqlStatement {
        sql:"CREATE TRIGGER change_memory BEFORE INSERT ON org_attention BEGIN UPDATE org_memory SET revision='2' WHERE id='rule'; END",
        params:vec![],
    }]).await?;
    assert!(f.run(15, result(&pass["work"])).await.is_err());
    sql.transaction(
        "fixture.restore",
        &[nanocode_durability_core::SqlStatement {
            sql: "DROP TRIGGER change_memory",
            params: vec![],
        }],
    )
    .await?;
    assert_eq!(f.read().await?, prior);
    let done = f.run(15, result(&pass["work"])).await?;
    let proof = &done["last"]["review"][0]["preparation"];
    assert_eq!(proof["messages"][0]["revision"], "v1");
    assert_eq!(proof["messages"][0]["thread"], "delivery");
    assert_eq!(proof["messages"][0]["author"], "peer");
    assert_eq!(proof["memory"][0]["revision"], 1);
    assert_eq!(proof["work"]["account"], "tasks");
    assert_eq!(done["last"]["outcome"], "briefed");
    assert!(!done.to_string().contains("CURRENT_"));
    f.team = Team::open_hosted(sql.clone(), policy.clone(), "restart".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    let read = |now| f.run(now, json!({"op":"control","control":{"op":"read"}}));
    assert_eq!(read(16).await?["last"]["review"], done["last"]["review"]);
    let expired = read(20).await?;
    assert!(expired["last"]["briefing"].is_null());
    assert!(expired["findings"].as_object().unwrap().is_empty());
    let quiet = start(&f, feeds(), all.clone(), queue.clone()).await?;
    assert_eq!(quiet["last"]["outcome"], "quiet");
    let newer = vec![inbound("new", 4, "Different window")];
    let pass = start(&f, feeds(), newer.clone(), queue.clone()).await?;
    let drift = second_read(&f, &pass["work"], all, queue.clone()).await?;
    assert_eq!(drift["last"]["reason"], "source_changed_during_review");
    let pass = start(&f, feeds(), newer.clone(), queue.clone()).await?;
    second_read(&f, &pass["work"], newer.clone(), queue.clone()).await?;
    assert!(f.run(20, result(&pass["work"])).await.is_err());
    record(&mut f,json!({"op":"memory_forget","audience":"organization","id":"rule","expected":1,"request":"forget","at_ms":14})).await?;
    assert!(f.run(15, result(&pass["work"])).await.is_err());
    f.run(16, json!({"op":"fail","attempt":pass["work"]["attempt"]}))
        .await?;
    assert!(enable(&f, feeds()).await.is_err());
    let snapshot = record(&mut f, json!({"op":"snapshot"})).await?;
    assert_eq!(snapshot["tasks"], json!([]));
    assert_eq!(snapshot["actions"], json!([]));
    Ok(())
}
