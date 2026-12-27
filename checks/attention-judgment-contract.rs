use super::*;
use nanocode_durability_core::SqlStatement;

async fn begin(f: &Fixture, limit: u32) -> Result<Value> {
    let policy = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":10,"request_bytes":4200,
        "feeds":{"accounts":[{"account":"mail","drafts":true},{"account":"tasks","drafts":true}],"draft_limit":limit}});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await?;
    Ok(f.run(11, json!({"op":"poll"})).await?["work"].clone())
}

fn change<'a>(input: &'a Value, id: &str) -> &'a Value {
    input["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["summary"]["source_id"] == id)
        .unwrap()
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, store, mut catalog) = fixture(sql.clone(), "judgment").await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    assert!(begin(&f, 0).await.is_err());
    let mut mail = vec![
        message("one", "peer", None),
        message("two", "peer", None),
        message("low", "peer", None),
    ];
    mail[2]["event"]["thread"] = json!("digest");
    let mut queue = vec![
        message("due", "operator", None),
        message("echo", "peer", None),
        message("next", "peer", None),
    ];
    queue[1]["event"]["thread"] = json!("external");
    queue[2]["event"]["thread"] = json!("later");
    let pass = collect(&f, &begin(&f, 2).await?, mail.clone(), queue.clone()).await?;
    let work = &pass["work"];
    let input = prompt(&pass)?;
    assert_eq!(input["draft_limit"], 2);
    let number = |id| change(&input, id)["ref"].as_u64().unwrap();
    let review = json!({"decision":"review","items":[
        {"kind":"draft","ref":number("due"),"intent":"follow_up","body":"Can we revisit our agreement?"},
        {"kind":"draft","ref":number("one"),"intent":"answer","body":"What day works?"},
        {"kind":"covered","ref":number("two"),"by":number("one")},
        {"kind":"covered","ref":number("echo"),"by":number("one")},
        {"kind":"quiet","ref":number("low"),"reason":"noise"},
        {"kind":"later","ref":number("next")}
    ]});
    verify_again(&f, work, mail.clone(), queue.clone()).await?;
    let reject = async |candidate: Value| {
        assert!(f.run(14, finish(work, candidate)).await.is_err());
    };
    reject(json!({"decision":"quiet"})).await;
    let mut short = review.clone();
    short["items"].as_array_mut().unwrap().pop();
    reject(short).await;
    for (index, key, value) in [
        (0, "intent", json!("answer")),
        (1, "recipient", json!("other")),
        (1, "ref", json!(0)),
        (3, "by", json!(number("echo"))),
        (3, "by", json!(number("two"))),
        (3, "by", json!(99)),
        (3, "by", json!(number("low"))),
        (4, "ref", json!(number("one"))),
        (4, "reason", json!("unknown")),
    ] {
        let mut bad = review.clone();
        bad["items"][index][key] = value;
        reject(bad).await;
    }
    let mut excess = review.clone();
    excess["items"][5] =
        json!({"kind":"draft","ref":number("next"),"intent":"answer","body":"More"});
    reject(excess).await;
    let mut same = review.clone();
    same["items"][0] = json!({"kind":"quiet","ref":number("due"),"reason":"no_reply"});
    reject(same.clone()).await;
    same["items"][2] = json!({"kind":"draft","ref":number("two"),"intent":"answer","body":"Again"});
    reject(same).await;
    let actions = actions::ActionStore::open(sql.clone())
        .await?
        .scoped(policy.scope.clone());
    let key = serde_json::to_string(&policy.scope)?;
    let id = format!(
        "attention-{}",
        change(&input, "one")["id"].as_str().unwrap()
    );
    let before = f.read().await?;
    sql.transaction("fixture.inject",&[SqlStatement {
        sql:"INSERT INTO org_action_outbox(scope,id,revision,event,delivered) VALUES ($1,$2,'1','{}','no')",params:vec![&key,&id]
    }]).await?;
    reject(review.clone()).await;
    assert!(actions.list(policy.workspace_bytes).await?.is_empty());
    assert_eq!(f.read().await?, before);
    sql.transaction(
        "fixture.repair",
        &[SqlStatement {
            sql: "DELETE FROM org_action_outbox WHERE scope=$1 AND id=$2",
            params: vec![&key, &id],
        }],
    )
    .await?;
    let result = f.run(15, finish(work, review)).await?;
    let last = &result["last"];
    assert_eq!(last["review"].as_array().unwrap().len(), 6);
    assert_eq!(last["actions"][1], id);
    assert_eq!(last["actions"][0], last["action"]);
    assert_eq!(last["send_authorized"], false);
    assert!(!result.to_string().contains("day works"));
    assert!(!result.to_string().contains("delivery window"));
    assert_eq!(actions.list(policy.workspace_bytes).await?.len(), 2);
    actions
        .dismiss(&ActionId::new(id)?, 1, "Resolved".into())
        .await?;
    let current = &f.read().await?["execution"]["actions"];
    assert_eq!(current[0]["status"], "pending_review");
    assert_eq!(current[1]["status"], "dismissed");
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let page = directory
        .work_page(
            &policy.scope,
            None,
            None,
            memory::MemoryLimits {
                page_items: policy.memory_page_items,
                result_bytes: policy.workspace_bytes,
            },
        )
        .await?;
    assert_eq!(
        serde_json::to_value(page)?,
        json!({"entries":[],"next":null,"attention":[{"revision":result["revision"],"at_ms":15,"outcome":"drafted","drafts":2,"waiting":0}],"next_before":null})
    );
    let next = collect(&f, &begin(&f, 2).await?, mail.clone(), queue.clone()).await?;
    let input = prompt(&next)?;
    assert_eq!(input["changes"].as_array().unwrap().len(), 1);
    assert!(change(&input, "next").get("prior_review").is_none());
    let earlier = input["other_context"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["source_id"] == "one")
        .unwrap();
    assert_eq!(earlier["action_statuses"], json!(["dismissed"]));
    assert!(!input.to_string().contains("day works"));
    let review = json!({"decision":"review","items":[{"kind":"covered","ref":change(&input,"next")["ref"],"by":earlier["ref"]}]});
    verify_again(&f, &next["work"], mail.clone(), queue.clone()).await?;
    let mut bad = review.clone();
    bad["items"][0]["ref"] = earlier["ref"].clone();
    assert!(f.run(14, finish(&next["work"], bad)).await.is_err());
    f.run(14, finish(&next["work"], review)).await?;
    let quiet = collect(&f, &begin(&f, 2).await?, mail.clone(), queue.clone()).await?;
    assert_eq!(quiet["last"]["outcome"], "quiet");
    assert!(quiet["work"].is_null());
    mail[0]["revision"] = json!("v2");
    let revised = collect(&f, &begin(&f, 2).await?, mail.clone(), queue.clone()).await?;
    let changed = prompt(&revised)?;
    assert_eq!(changed["changes"].as_array().unwrap().len(), 3);
    for id in ["two", "echo", "next"] {
        let prior = &change(&changed, id)["prior_review"];
        assert_eq!(
            prior,
            &json!({"kind":"covered","reviewed_ms":if id == "next" {14} else {15}})
        );
    }
    verify_again(&f, &revised["work"], mail, queue).await?;
    let anchor = &change(&changed, "two")["ref"];
    let items = json!([
        {"kind":"quiet","ref":anchor,"reason":"no_reply"},
        {"kind":"covered","ref":change(&changed,"echo")["ref"],"by":anchor},
        {"kind":"quiet","ref":change(&changed,"next")["ref"],"reason":"unclear"}
    ]);
    f.run(
        15,
        finish(&revised["work"], json!({"decision":"review","items":items})),
    )
    .await?;
    let limits = memory::MemoryLimits {
        page_items: std::num::NonZeroU32::MIN,
        result_bytes: policy.workspace_bytes,
    };
    let page = serde_json::to_value(
        directory
            .work_page(&policy.scope, None, None, limits)
            .await?,
    )?;
    let before = page["next_before"].as_u64().unwrap();
    let older = serde_json::to_value(
        directory
            .work_page(&policy.scope, None, Some(before), limits)
            .await?,
    )?;
    assert!(older["attention"][0]["revision"].as_u64().unwrap() < before);
    Ok(())
}
