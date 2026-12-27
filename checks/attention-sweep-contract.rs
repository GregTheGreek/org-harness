use super::*;
use nanocode_durability_core::SqlStatement;

fn feeds() -> Value {
    json!({"mode":{"kind":"tasks","limit":2,"labels":[{"id":"ops","name":"Operations"}]},"accounts":[{"account":"mail"},{"account":"tasks"}]})
}
async fn enable(f: &Fixture, feeds: Value) -> Result<Value> {
    let policy = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":10,"request_bytes":4200,"feeds":feeds});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await
}
async fn read(f: &Fixture, mail: Vec<Value>, queue: Vec<Value>) -> Result<Value> {
    enable(f, feeds()).await?;
    let start = f.run(11, json!({"op":"poll"})).await?;
    collect(f, &start["work"], mail, queue).await
}
fn change(input: &Value, id: &str) -> Value {
    input["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["summary"]["source_id"] == id)
        .unwrap()
        .clone()
}
fn task(entry: &Value, title: &str) -> Value {
    json!({"kind":"task","ref":entry["ref"],"change":{"op":"suggest","details":{"title":title,"rationale":"Deadline moved","description":"Recheck scope and draft a decision for approval."},"labels":["ops"],"checks":[]}})
}
fn check(at: i64) -> Value {
    json!({"at_ms":at,"instruction":"Check for confirmation. If missing, flag it. Otherwise review the updated dates.","agent_message":"Only consider signed changes."})
}
fn review(a: Value, b: Value) -> Value {
    json!({"decision":"review","items":[a,b],"briefing":[{"section":"hot","refs":[a["ref"]],"text":"The review window moved."}]})
}
async fn ready(sql: Arc<dyn Sql + Send + Sync>, org: &str) -> Result<(Fixture, Policy)> {
    let (mut f, policy, store, mut catalog) = fixture(sql, org).await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    Ok((f, policy))
}

async fn draft_support(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (f, _) = ready(sql, "covered-draft").await?;
    enable(&f,json!({"accounts":[{"account":"mail","drafts":true},{"account":"tasks"}],"briefing":true,"draft_limit":1})).await?;
    let work = f.run(11, json!({"op":"poll"})).await?;
    let mail = vec![message("question", "peer", None)];
    let queue = vec![message("repeat", "peer", None)];
    let pass = collect(&f, &work["work"], mail.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    let a = change(&input, "question")["ref"].clone();
    let b = change(&input, "repeat")["ref"].clone();
    let answer = json!({"decision":"review","items":[
        {"kind":"draft","ref":a,"intent":"answer","body":"Which day works?","basis":{"kind":"question"}},
        {"kind":"covered","ref":b,"by":a}
    ],"briefing":[{"section":"hot","refs":[a,b],"text":"The delivery date needs a reply."}]});
    let work = &pass["work"];
    verify_again(&f, work, mail, queue).await?;
    let result = f.run(14, finish(work, answer)).await?;
    let last = &result["last"];
    assert_eq!(last["actions"].as_array().unwrap().len(), 1);
    assert_eq!(last["send_authorized"], false);
    assert_eq!(last["review"][0]["basis"], json!({"kind":"question"}));
    assert_eq!(
        last["briefing"]["lines"][0]["sources"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    Ok(())
}

async fn supporting_sources(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (f, _) = ready(sql, "covered-sources").await?;
    let mail = vec![
        message("first", "peer", None),
        message("second", "partner", None),
    ];
    let queue = vec![item("open")];
    let pass = read(&f, mail.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    let work = &pass["work"];
    let instructions = work["instructions"].as_str().unwrap();
    assert!(instructions.contains("already sees changes in the task list"));
    assert!(instructions.contains("optional supporting evidence"));
    let a = change(&input, "first")["ref"].clone();
    let b = change(&input, "second")["ref"].clone();
    let primary = change(&input, "x");
    let c = &primary["ref"];
    let mut answer = json!({"decision":"review","items":[
        {"kind":"covered","ref":a,"by":c},
        task(&primary,"Confirm delivery"),
        {"kind":"attention","ref":b,"reason":"decision"}
    ],"briefing":[{"section":"hot","refs":[a,c],"text":"The delivery date needs confirmation."}]});
    verify_again(&f, work, mail, queue).await?;
    for refs in [json!([a]), json!([a, b]), json!([a, c, a])] {
        let mut bad = answer.clone();
        bad["briefing"][0]["refs"] = refs;
        assert!(f.run(14, finish(work, bad)).await.is_err());
    }
    let mut wrong = answer.clone();
    wrong["items"][2] = task(&change(&input, "second"), "Review other dates");
    wrong["briefing"][0]["refs"] = json!([a, b]);
    assert!(f.run(14, finish(work, wrong)).await.is_err());
    let mut split = answer.clone();
    split["briefing"] = json!([
        {"section":"hot","refs":[c],"text":"Delivery is pending."},
        {"section":"hot","refs":[b,a],"text":"The time changed."}
    ]);
    assert!(f.run(14, finish(work, split)).await.is_err());
    let mut quiet = answer.clone();
    quiet["items"][1] = json!({"kind":"quiet","ref":c,"reason":"handled"});
    assert!(f.run(14, finish(work, quiet)).await.is_err());
    answer["briefing"]
        .as_array_mut()
        .unwrap()
        .push(json!({"section":"hot","refs":[b],"text":"Another decision is pending."}));
    let saved = f.run(14, finish(work, answer)).await?;
    let last = &saved["last"];
    assert_eq!(last["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(
        last["briefing"]["lines"][0]["sources"],
        json!([last["review"][1]["source"], last["review"][0]["source"]])
    );
    assert_eq!(f.read().await?["last"], *last);
    Ok(())
}

async fn discovery(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (f, _) = ready(sql, "catalog-decline").await?;
    enable(&f, feeds()).await?;
    let first = f.raw(11, json!({"op":"poll"})).await?;
    let work = &first["work"];
    assert_eq!(work["provider"], "catalog");
    let command = json!({"op":"feed_catalog","attempt":work["attempt"],"recheck":false,"status":401,"body":"private diagnostic"});
    let stopped = f.raw(11, command.clone()).await?;
    assert!(f.raw(11, command).await.is_err());
    assert_eq!(stopped["last"]["catalog"], "access_denied");
    assert_eq!(stopped["requests"], 0);
    assert!(stopped["work"].is_null() && stopped["alarm_ms"].is_null());
    assert!(!stopped.to_string().contains("private diagnostic"));
    let active = read(&f, vec![message("new", "peer", None)], vec![]).await?;
    let attempt = &active["work"]["attempt"];
    f.run(14, json!({"op":"dispatch","attempt":attempt,"bytes":100}))
        .await?;
    let recheck = f.raw(15, json!({"op":"recheck","attempt":attempt})).await?;
    assert_eq!(recheck["work"]["recheck"], true);
    let mut decline =
        json!({"op":"feed_catalog","attempt":attempt,"status":503,"body":"","recheck":false});
    assert!(f.raw(16, decline.clone()).await.is_err());
    decline["recheck"] = json!(true);
    let result = f.raw(16, decline).await?;
    assert_eq!(result["last"]["catalog"], "unavailable");
    assert_eq!(result["requests"], 1);
    assert_eq!(active["coverage"]["records"], 1);
    assert_eq!(result["coverage"], active["coverage"]);
    assert!(result["last_completed_ms"].is_null());
    assert!(result["handoff"].is_null());
    assert!(result["work"].is_null() && result["alarm_ms"].is_null());
    assert!(
        f.run(17, finish(&active["work"], json!({"decision":"quiet"})))
            .await
            .is_err()
    );
    Ok(())
}

async fn groups(sql: Arc<dyn Sql + Send + Sync>, stale: bool) -> Result<()> {
    let (mut f, policy) = ready(
        sql.clone(),
        if stale {
            "sweep-stale-group"
        } else {
            "sweep-groups"
        },
    )
    .await?;
    let command =
        |request: Value| json!({"op":"tasks","command":{"command":"groups","request":request}});
    let add = |name: &str| command(json!({"op":"create","name":name}));
    let old = call(&mut f.team, &f.owner, add("Retired")).await?;
    let archive =
        |g: &Value| command(json!({"op":"archive","id":g["id"],"revision":g["revision"]}));
    call(&mut f.team, &f.owner, archive(&old)).await?;
    let group = call(&mut f.team, &f.owner, add("Launch")).await?;
    let mail = vec![message("first", "peer", None)];
    let queue = vec![item("open")];
    let pass = read(&f, mail.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    assert_eq!(input["task_groups"].as_array().unwrap().len(), 1);
    assert_eq!(input["task_groups"][0]["id"], group["id"]);
    let first = task(&change(&input, "first"), "Review dates");
    let mut second = task(&change(&input, "x"), "Prepare options");
    let work = &pass["work"];
    verify_again(&f, work, mail, queue).await?;
    let store = org_harness::tasks::ScopedTasks::open(
        sql.clone(),
        policy.scope.clone(),
        policy.workspace_bytes,
    )
    .await?;
    for invalid in [
        old,
        json!({"id":"unknown","revision":1}),
        json!({"id":group["id"],"revision":2}),
        json!({"op":"create","name":"Unapproved"}),
    ] {
        second["change"]["group"] = invalid;
        assert!(
            f.run(14, finish(work, review(first.clone(), second.clone())))
                .await
                .is_err()
        );
        assert!(store.list().await?.is_empty());
    }
    second["change"]["group"] = group.clone();
    let batch = finish(work, review(first, second));
    if stale {
        call(&mut f.team, &f.owner, archive(&group)).await?;
        assert!(f.run(15, batch).await.is_err());
        assert!(store.list().await?.is_empty() && store.proposals().await?.is_empty());
        assert!(f.read().await?["last"].is_null());
    } else {
        let result = f.run(15, batch).await?;
        assert_eq!(result["last"]["review"][1]["group"], group);
        let task = &result["last"]["tasks"][1];
        let mut reopened = Team::open_hosted(sql, policy, "reopened".into()).await?;
        let assignment = call(
            &mut reopened,
            &f.owner,
            command(json!({"op":"read","task":task})),
        )
        .await?;
        assert_eq!(assignment["group_id"], group["id"]);
        assert_eq!(assignment["assignment_revision"], 1);
        assert_eq!(store.proposals().await?.len(), 2);
    }
    Ok(())
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    Box::pin(groups(sql.clone(), false)).await?;
    Box::pin(groups(sql.clone(), true)).await?;
    Box::pin(discovery(sql.clone())).await?;
    Box::pin(supporting_sources(sql.clone())).await?;
    Box::pin(draft_support(sql.clone())).await?;
    let (f, policy) = ready(sql.clone(), "sweep").await?;
    let store = org_harness::tasks::ScopedTasks::open(
        sql.clone(),
        policy.scope.clone(),
        policy.workspace_bytes,
    )
    .await?;
    for (key, val) in [
        ("draft_limit", json!(1)),
        ("briefing", json!(false)),
        ("accounts", json!([{"account":"mail","drafts":true}])),
        (
            "mode",
            json!({"kind":"tasks","limit":1,"labels":["ops","ops"]}),
        ),
    ] {
        let mut bad = feeds();
        bad[key] = val;
        assert!(enable(&f, bad).await.is_err());
    }
    let mail = vec![message("first", "peer", None)];
    let queue = vec![item("open")];
    let pass = read(&f, mail.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    assert_eq!(input["task_limit"], 2);
    assert!(input.get("draft_limit").is_none());
    assert!(
        !pass["work"]["instructions"]
            .as_str()
            .unwrap()
            .contains("\"kind\":\"draft\"")
    );
    let work = &pass["work"];
    let first = change(&input, "first");
    let second = change(&input, "x");
    let mut a = task(&first, "Review dates");
    a["change"]["checks"] = json!([check(20), check(30), check(40)]);
    let b = task(&second, "Prepare options");
    verify_again(&f, work, mail.clone(), queue.clone()).await?;
    for (key, val) in [
        ("labels", json!(["other"])),
        ("checks", json!([check(10)])),
        ("checks", json!([check(21), check(21)])),
        (
            "checks",
            json!([check(20), check(30), check(40), check(50)]),
        ),
        ("start_work", json!(true)),
        ("details", a["change"]["details"].clone()),
    ] {
        let mut bad = b.clone();
        bad["change"][key] = val;
        assert!(
            f.run(14, finish(work, review(a.clone(), bad)))
                .await
                .is_err()
        );
    }
    let draft = json!({"kind":"draft","ref":second["ref"],"intent":"answer","body":"Ready"});
    assert!(
        f.run(14, finish(work, review(a.clone(), draft)))
            .await
            .is_err()
    );
    let before = f.read().await?;
    let batch = finish(work, review(a.clone(), b));
    let schema = "CREATE TRIGGER fail_second BEFORE INSERT ON org_tasks WHEN (SELECT count(*) FROM org_tasks WHERE scope=NEW.scope)>0 BEGIN SELECT RAISE(ABORT,'second'); END";
    sql.transaction(
        "fixture.inject",
        &[SqlStatement {
            sql: schema,
            params: vec![],
        }],
    )
    .await?;
    assert!(f.run(14, batch.clone()).await.is_err());
    sql.transaction(
        "fixture.repair",
        &[SqlStatement {
            sql: "DROP TRIGGER fail_second",
            params: vec![],
        }],
    )
    .await?;
    assert_eq!(f.read().await?, before);
    assert!(store.list().await?.is_empty() && store.proposals().await?.is_empty());
    let result = f.run(15, batch).await?;
    assert_eq!(result["last"]["outcome"], "proposed");
    assert_eq!(result["last"]["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(result["follow_ups"]["earliest_ms"], 20);
    let status = f.read().await?;
    assert!(
        status["execution"]["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["status"] == "recorded" && t["attempt"].is_null())
    );
    let id = &result["last"]["tasks"][0];
    let other = &result["last"]["tasks"][1];
    assert_eq!(
        read(&f, mail.clone(), queue.clone()).await?["last"]["outcome"],
        "quiet"
    );
    assert_eq!(result["follow_ups"]["waiting"], 3);
    let answered = vec![mail[0].clone(), message("answer", "me", Some("first"))];
    let answered_pass = read(&f, answered.clone(), queue.clone()).await?;
    let answered_input = prompt(&answered_pass)?;
    assert_eq!(change(&answered_input, "first")["inactive"], true);
    assert_eq!(answered_input["changes"].as_array().unwrap().len(), 3);
    assert_eq!(change(&answered_input, "x")["suggestion"]["id"], *other);
    assert!(change(&answered_input, "answer")["suggestion"].is_null());
    verify_again(&f, &answered_pass["work"], answered, queue).await?;
    f.run(15, finish(&answered_pass["work"],json!({"decision":"review","items":[{"kind":"quiet","ref":1,"reason":"handled"},{"kind":"quiet","ref":2,"reason":"handled"},{"kind":"quiet","ref":3,"reason":"handled"}],"briefing":[]}))).await?;
    let mut changed = mail;
    changed[0]["revision"] = json!("v2");
    let closed = vec![item("resolved")];
    let pass = read(&f, changed.clone(), closed.clone()).await?;
    let input = prompt(&pass)?;
    let one = change(&input, "first");
    let two = change(&input, "x");
    assert_eq!(one["suggestion"]["id"], *id);
    assert_eq!(two["inactive"], true);
    assert_eq!(one["suggestion"]["checks"].as_array().unwrap().len(), 3);
    verify_again(&f, &pass["work"], changed.clone(), closed.clone()).await?;
    let mut revised = task(&one, "Review revised dates");
    revised["change"]["op"] = json!("revise");
    revised["change"]["id"] = id.clone();
    revised["change"]["revision"] = json!(1);
    revised["change"]["checks"] = json!([check(35)]);
    let cancel = json!({"kind":"task","ref":two["ref"],"change":{"op":"dismiss","id":other,"revision":1,"reason":"Resolved at source"}});
    let mut bad = cancel.clone();
    bad["change"]["id"] = id.clone();
    assert!(
        f.run(15, finish(&pass["work"], review(revised.clone(), bad)))
            .await
            .is_err()
    );
    let done = f
        .run(15, finish(&pass["work"], review(revised, cancel)))
        .await?;
    assert_eq!(done["follow_ups"]["earliest_ms"], 35);
    assert_eq!(done["last"]["task"], *id);
    assert_eq!(store.proposals().await?.len(), 1);
    assert!(
        store
            .read(&serde_json::from_value(other.clone())?)
            .await?
            .state()
            .terminal()
    );
    changed[0]["revision"] = json!("v3");
    let before_due = read(&f, changed.clone(), closed.clone()).await?;
    verify_again(&f, &before_due["work"], changed.clone(), closed.clone()).await?;
    let near=f.run(35,finish(&before_due["work"],json!({"decision":"review","items":[{"kind":"quiet","ref":1,"reason":"unclear"}],"briefing":[]}))).await?;
    assert_eq!(near["follow_ups"]["earliest_ms"], 35);
    let mut changed_limit = feeds();
    changed_limit["mode"]["limit"] = json!(3);
    changed_limit["briefing"] = json!(true);
    enable(&f, changed_limit).await?;
    let work = f.run(35, json!({"op":"poll"})).await?;
    let page = f
        .run(
            36,
            submit(&work["work"], page_data(&work["work"], changed.clone())),
        )
        .await?;
    let due = f
        .run(
            37,
            submit(&page["work"], page_data(&page["work"], closed.clone())),
        )
        .await?;
    let input = prompt(&due)?;
    assert_eq!(
        change(&input, "first")["suggestion"]["checks"][0]["at_ms"],
        35
    );
    let pass = &due["work"];
    verify_again(&f, pass, changed, closed).await?;
    let done=f.run(38,finish(pass,json!({"decision":"review","items":[{"kind":"quiet","ref":1,"reason":"unclear"}],"briefing":[]}))).await?;
    assert_eq!(done["follow_ups"]["waiting"], 0);
    let adopt = |rev| json!({"op":"control","control":{"op":"adopt","revision":done["revision"],"id":id,"task_revision":rev}});
    assert!(f.run(39, adopt(1)).await.is_err());
    let adopted = f.run(39, adopt(2)).await?;
    assert!(adopted["suggestions"].as_object().unwrap().is_empty());
    assert_eq!(f.read().await?["execution"]["task"]["status"], "recorded");
    assert!(store.proposals().await?.is_empty());
    let mail = vec![message("private", "peer", None)];
    let private = vec![
        json!({"id":"obs","reference":"record:1","revision":"v1","summary":"Private report","at_ms":2,"event":{"kind":"observation","subject":{"id":"private","thread":"delivery","account":"mail"}}}),
    ];
    let mut other = item("open");
    other["id"] = json!("new-queue");
    let mut private = private;
    private.push(other.clone());
    let pass = read(&f, mail.clone(), private.clone()).await?;
    let input = prompt(&pass)?;
    assert!(input.get("task_limit").is_none());
    verify_again(&f, &pass["work"], mail, private).await?;
    let entry = change(&input, "new-queue");
    let hidden = change(&input, "private");
    let mut bad = review(
        task(&entry, "Leak"),
        json!({"kind":"quiet","ref":hidden["ref"],"reason":"unclear"}),
    );
    assert!(f.run(40, finish(&pass["work"], bad.clone())).await.is_err());
    bad["items"][0] = json!({"kind":"quiet","ref":entry["ref"],"reason":"unclear"});
    bad["briefing"] = json!([]);
    f.run(40, finish(&pass["work"], bad)).await?;
    let clear = read(&f, vec![], vec![other.clone()]).await?;
    assert_eq!(prompt(&clear)?["task_limit"], 2);
    verify_again(&f, &clear["work"], vec![], vec![other.clone()]).await?;
    let yes = json!({"decision":"review","items":[task(&prompt(&clear)?["changes"][0],"Check queue")],"briefing":[{"section":"hot","refs":[1],"text":"The queue needs review."}]});
    let created = f.run(41, finish(&clear["work"], yes)).await?;
    let mut confirmation = message("receipt", "peer", None);
    confirmation["summary"] = json!("The window is still under review in another conversation.");
    let alongside = read(&f, vec![confirmation.clone()], vec![other.clone()]).await?;
    let input = prompt(&alongside)?;
    let unchanged = change(&input, "new-queue");
    assert_eq!(unchanged["suggestion"]["id"], created["last"]["task"]);
    assert_eq!(unchanged["suggestion"]["checks"], json!([]));
    let receipt = change(&input, "receipt");
    verify_again(
        &f,
        &alongside["work"],
        vec![confirmation],
        vec![other.clone()],
    )
    .await?;
    let keep = json!({"decision":"review","items":[
        {"kind":"quiet","ref":unchanged["ref"],"reason":"unclear"},
        {"kind":"quiet","ref":receipt["ref"],"reason":"no_reply"}
    ],"briefing":[]});
    f.run(41, finish(&alongside["work"], keep)).await?;
    other["event"]["status"] = json!("cancelled");
    let cancelled = read(&f, vec![], vec![other.clone()]).await?;
    verify_again(&f, &cancelled["work"], vec![], vec![other]).await?;
    let dismiss = json!({"decision":"review","items":[{"kind":"task","ref":1,"change":{"op":"dismiss","id":created["last"]["task"],"revision":1,"reason":"No longer active"}}],"briefing":[]});
    let result = f.run(42, finish(&cancelled["work"], dismiss)).await?;
    assert_eq!(result["last"]["outcome"], "dismissed");
    let mut selection = feeds();
    selection["retry_unavailable"] = json!(true);
    let policy = json!({"attempts":3,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":10,"request_bytes":4200,"feeds":selection});
    f.run(45,json!({"op":"control","control":{"op":"enable","revision":result["revision"],"pin":f.pin,"policy":policy}})).await?;
    let unavailable = |w: &Value| json!({"op":"feed_page","attempt":w["attempt"],"sweep":w["sweep"],"status":503,"body":""});
    let first = f.run(50, json!({"op":"poll"})).await?;
    let failed = f.run(51, unavailable(&first["work"])).await?;
    assert_eq!(failed["status"], "scheduled");
    assert_eq!(failed["alarm_ms"], 2051);
    assert_eq!(failed["last"]["outcome"], "incomplete");
    assert_eq!(failed["last_completed_ms"], result["last_completed_ms"]);
    let retry = f.run(2051, json!({"op":"poll"})).await?;
    assert_ne!(retry["work"]["attempt"], first["work"]["attempt"]);
    assert!(f.run(2052, unavailable(&first["work"])).await.is_err());
    let stopped = f.run(2053, unavailable(&retry["work"])).await?;
    assert_eq!(stopped["status"], "incomplete");
    assert_eq!(stopped["requests"], result["requests"]);
    assert_eq!(stopped["last_completed_ms"], result["last_completed_ms"]);
    f.run(2060,json!({"op":"control","control":{"op":"enable","revision":stopped["revision"],"pin":f.pin,"policy":policy}})).await?;
    let fresh = f.run(2061, json!({"op":"poll"})).await?;
    let pass = collect(
        &f,
        &fresh["work"],
        vec![message("another", "peer", None)],
        vec![],
    )
    .await?;
    let attempt = &pass["work"]["attempt"];
    f.run(2064, json!({"op":"dispatch","attempt":attempt,"bytes":100}))
        .await?;
    let check = f
        .run(2065, json!({"op":"recheck","attempt":attempt}))
        .await?;
    let stop = f.run(2066, unavailable(&check["work"])).await?;
    assert_eq!(stop["status"], "incomplete");
    assert!(stop["alarm_ms"].is_null());
    assert!(store.proposals().await?.is_empty());
    Ok(())
}
