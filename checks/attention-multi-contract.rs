#[path = "attention-briefing-contract.rs"]
mod briefing;
#[path = "attention-evidence-contract.rs"]
mod evidence_contract;
#[path = "attention-history-contract.rs"]
mod history;
#[path = "attention-inbox-contract.rs"]
mod inbox;
#[path = "attention-judgment-contract.rs"]
mod judgment;
#[path = "attention-preparation-contract.rs"]
mod preparation;
#[path = "attention-sweep-contract.rs"]
mod sweep;
use super::*;

fn message(id: &str, author: &str, parent: Option<&str>) -> Value {
    json!({"id":id,"revision":"v1","at_ms":if parent.is_some(){2}else{1},"reference":format!("thread:{id}"),"summary":"Can you confirm the delivery window?",
    "event":{"kind":"message","thread":"delivery","author":author,"in_reply_to":parent}})
}

fn item(status: &str) -> Value {
    json!({"id":"x","revision":"v1","at_ms":1,"reference":"queue:x","summary":"Review delivery window","event":{"kind":"work","status":status}})
}

fn page_data(work: &Value, items: Vec<Value>) -> Value {
    let query = &work["query"];
    json!({"scope":query["scope"],"account":query["account"],"after":query["after"],"snapshot":"s1","total":items.len(),"items":items,"next":null})
}
fn submit(work: &Value, page: Value) -> Value {
    assert_eq!(work["provider"], "feed");
    json!({"op":"feed_page","attempt":work["attempt"],"sweep":work["sweep"],"status":200,"body":page.to_string()})
}

async fn start(f: &Fixture, drafts: bool, links: bool, pages: u32) -> Result<Value> {
    let links = if links {
        json!([{"primary":{"account":"mail","thread":"delivery","id":"x"},"other":{"account":"tasks","id":"x"}}])
    } else {
        json!([])
    };
    let policy = json!({"attempts":1,"pages":pages,"interval_ms":2000,"timeout_ms":5000,"page_items":5,"request_bytes":4200,
        "feeds":{"accounts":[{"account":"mail","drafts":drafts},{"account":"tasks"}],"links":links}});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await?;
    Ok(f.run(11, json!({"op":"poll"})).await?["work"].clone())
}

async fn collect(f: &Fixture, work: &Value, mail: Vec<Value>, queue: Vec<Value>) -> Result<Value> {
    assert_eq!(work["query"]["account"]["id"], "mail");
    let first = f.run(12, submit(work, page_data(work, mail))).await?;
    let next = &first["work"];
    assert_eq!(next["query"]["account"]["id"], "tasks");
    f.run(13, submit(next, page_data(next, queue))).await
}
fn finish(work: &Value, decision: Value) -> Value {
    json!({"op":"finish","attempt":work["attempt"],"report":{"request_id":work["attempt"],"status":"completed","ok":{"message":decision.to_string()}}})
}
async fn verify_again(
    f: &Fixture,
    work: &Value,
    mail: Vec<Value>,
    queue: Vec<Value>,
) -> Result<Value> {
    let attempt = &work["attempt"];
    f.run(13, json!({"op":"dispatch","attempt":attempt,"bytes":300}))
        .await?;
    assert!(
        f.run(13, finish(work, json!({"decision":"quiet"})))
            .await
            .is_err()
    );
    let second = f.run(13, json!({"op":"recheck","attempt":attempt})).await?;
    collect(f, &second["work"], mail, queue).await
}
fn prompt(result: &Value) -> Result<Value> {
    assert_eq!(result["work"]["recheck"], true, "{result}");
    Ok(serde_json::from_str(
        result["work"]["prompt"].as_str().unwrap(),
    )?)
}

async fn suggest(f: &Fixture, id: &str, own: bool) -> Result<Value> {
    let mail = vec![message(id, if own { "me" } else { "peer" }, None)];
    let pass = collect(f, &start(f, true, false, 2).await?, mail.clone(), vec![]).await?;
    let change = &prompt(&pass)?["changes"][0];
    let work = &pass["work"];
    let verified = verify_again(f, work, mail, vec![]).await?;
    assert_eq!(verified["current"]["stage"], "sources_verified");
    let mut answer = json!({"decision":"draft","source_id":change["id"],"intent":if own{"answer"}else{"follow_up"},"body":"Shall we check the window?"});
    assert!(f.run(14, finish(work, answer.clone())).await.is_err());
    answer["intent"] = change["summary"]["draft"].clone();
    let mut spoof = answer.clone();
    spoof["recipient"] = json!("other");
    assert!(f.run(14, finish(work, spoof)).await.is_err());
    let result = f.run(15, finish(work, answer)).await?;
    assert_eq!(result["last"]["outcome"], "drafted");
    assert_eq!(result["last"]["send_authorized"], false);
    assert!(!result.to_string().contains("delivery window"));
    Ok(result["last"]["action"].clone())
}

async fn revisit(f: &Fixture) -> Result<()> {
    let mut promised = message("due", "me", None);
    promised["summary"] = json!("I will check back after our review");
    let earlier = message("context", "peer", None);
    let first = collect(
        f,
        &start(f, true, false, 2).await?,
        vec![earlier.clone()],
        vec![],
    )
    .await?;
    verify_again(f, &first["work"], vec![earlier.clone()], vec![]).await?;
    f.run(14, finish(&first["work"], json!({"decision":"quiet"})))
        .await?;
    let evidence = vec![earlier, promised];
    let pass = collect(
        f,
        &start(f, true, false, 2).await?,
        evidence.clone(),
        vec![],
    )
    .await?;
    let input = prompt(&pass)?;
    assert_eq!(input["changes"].as_array().unwrap().len(), 1);
    assert_eq!(input["thread_context"][0]["source_id"], "context");
    let decision = |at: i64| {
        finish(
            &pass["work"],
            json!({"decision":"revisit","source_id":input["changes"][0]["id"],"at_ms":at}),
        )
    };
    verify_again(f, &pass["work"], evidence.clone(), vec![]).await?;
    assert!(f.run(15, decision(14)).await.is_err());
    let deferred = f.run(15, decision(100)).await?;
    assert_eq!(deferred["status"], "exhausted");
    assert_eq!(deferred["follow_ups"]["earliest_ms"], 100);
    let quiet = collect(
        f,
        &start(f, true, false, 2).await?,
        evidence.clone(),
        vec![],
    )
    .await?;
    assert_eq!(quiet["requests"], deferred["requests"]);
    let work = start(f, true, false, 2).await?;
    let next = &f
        .run(100, submit(&work, page_data(&work, evidence.clone())))
        .await?["work"];
    let due = f.run(101, submit(next, page_data(next, vec![]))).await?;
    assert_eq!(prompt(&due)?["changes"][0]["revisit_ms"], 100);
    let work = &due["work"];
    let attempt = &work["attempt"];
    f.run(102, json!({"op":"dispatch","attempt":attempt,"bytes":300}))
        .await?;
    let query = &f
        .run(103, json!({"op":"recheck","attempt":attempt}))
        .await?["work"];
    let next = &f
        .run(104, submit(query, page_data(query, evidence)))
        .await?["work"];
    f.run(105, submit(next, page_data(next, vec![]))).await?;
    let accepted = f
        .run(106, finish(work, json!({"decision":"quiet"})))
        .await?;
    assert_eq!(accepted["follow_ups"]["waiting"], 0);
    Ok(())
}
pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    Box::pin(history::verify(sql.clone())).await?;
    Box::pin(sweep::verify(sql.clone())).await?;
    Box::pin(preparation::verify(sql.clone())).await?;
    Box::pin(evidence_contract::verify(sql.clone())).await?;
    Box::pin(inbox::verify(sql.clone())).await?;
    Box::pin(judgment::verify(sql.clone())).await?;
    let (mut f, policy, store, mut catalog) = fixture(sql.clone(), "joint").await?;
    f.read().await?;
    let key = serde_json::to_string(&policy.scope)?;
    for phase in ["Running", "Waiting"] {
        let old=json!({"revision":1,"attempts":0,"requests":0,"reviewed":{},"phase":{(phase):{"grant":{"policy":{"linear":{"account":"former"}}}}}}).to_string();
        sql.transaction("fixture.retired", &[nanocode_durability_core::SqlStatement {
            sql:"INSERT OR REPLACE INTO org_attention(scope,revision,record) VALUES ($1,'1',$2)",params:vec![&key,&old],
        }]).await?;
        let stopped = f.read().await?;
        assert_eq!(stopped["status"], "incomplete");
        assert_eq!(stopped["last"]["reason"], "retired_source_grant");
        assert!(f.run(2, json!({"op":"poll"})).await?["work"].is_null());
    }
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    assert!(start(&f, true, false, 2).await.is_err());
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    assert!(start(&f, true, false, 1).await.is_err());
    let inbound = message("x", "peer", None);
    for field in [
        "scope",
        "account",
        "after",
        "next",
        "snapshot",
        "duplicate",
        "total",
        "body",
        "missing_link",
    ] {
        let work = start(&f, true, true, 2).await?;
        let mut page = page_data(&work, vec![inbound.clone()]);
        match field {
            "scope" => page["scope"]["principal"] = json!("peer"),
            "account" => page["account"]["self_identity"] = json!("someone"),
            "after" => page["after"] = json!("skip"),
            "next" => {
                page.as_object_mut().unwrap().remove("next");
            }
            "snapshot" => page["snapshot"] = json!(""),
            "body" => page["items"][0]["body"] = json!("private"),
            "total" => page["total"] = json!(2),
            "duplicate" => {
                page["items"] = json!([inbound, inbound]);
                page["total"] = json!(2);
            }
            _ => {}
        }
        let mut reply = f.run(12, submit(&work, page)).await?;
        if let Some(next) = reply.get("work").filter(|w| !w.is_null()) {
            assert!(matches!(field, "duplicate" | "missing_link"));
            reply = f
                .run(
                    12,
                    submit(
                        next,
                        page_data(
                            next,
                            if field == "duplicate" {
                                vec![item("open")]
                            } else {
                                vec![]
                            },
                        ),
                    ),
                )
                .await?;
        }
        assert_eq!(reply["status"], "incomplete", "{field}");
        assert_eq!(reply["requests"], 0);
    }
    for (pages, change_snapshot) in [(2, false), (3, true), (3, false)] {
        let work = start(&f, true, true, pages).await?;
        let mut first = page_data(&work, vec![]);
        first["next"] = json!("more");
        first["total"] = json!(1);
        let next = &f.run(12, submit(&work, first)).await?["work"];
        assert_eq!(next["query"]["snapshot"], "s1");
        assert_eq!(next["query"]["after"], "more");
        let mut last = page_data(next, vec![inbound.clone()]);
        if change_snapshot {
            last["snapshot"] = json!("s2");
        }
        let result = f.run(12, submit(next, last)).await?;
        if pages == 2 || change_snapshot {
            assert_eq!(result["status"], "incomplete");
            continue;
        }
        let q = &result["work"];
        let quiet = f
            .run(13, submit(q, page_data(q, vec![item("resolved")])))
            .await?;
        assert_eq!(quiet["coverage"]["pages"], 3);
        assert_eq!(quiet["last"]["outcome"], "quiet");
        assert_eq!(quiet["requests"], 0);
    }
    let pass = collect(
        &f,
        &start(&f, true, true, 2).await?,
        vec![inbound.clone()],
        vec![item("open")],
    )
    .await?;
    assert_eq!(prompt(&pass)?["changes"].as_array().unwrap().len(), 1);
    let stale = verify_again(
        &f,
        &pass["work"],
        vec![inbound.clone()],
        vec![item("cancelled")],
    )
    .await?;
    assert_eq!(stale["last"]["reason"], "source_changed_during_review");
    let pass = collect(
        &f,
        &start(&f, false, false, 2).await?,
        vec![inbound.clone()],
        vec![],
    )
    .await?;
    let change = &prompt(&pass)?["changes"][0];
    verify_again(&f, &pass["work"], vec![inbound.clone()], vec![]).await?;
    let refused = json!({"decision":"draft","source_id":change["id"],"intent":"answer","body":"Unauthorized"});
    assert!(f.run(14, finish(&pass["work"], refused)).await.is_err());
    f.run(15, finish(&pass["work"], json!({"decision":"quiet"})))
        .await?;
    let actions = actions::ActionStore::open(sql.clone())
        .await?
        .scoped(policy.scope.clone());
    assert!(actions.list(policy.workspace_bytes).await?.is_empty());
    let prior = actions
        .prepare(
            ActionId::new("manual")?,
            SessionId::new("owner-review")?,
            TaskId::new("prior")?,
            actions::MessageDraft {
                account: AccountId::new("mail")?,
                destination: actions::Destination::Reply {
                    conversation: "delivery".into(),
                    parent_message: "manual".into(),
                },
                body: "Already handled".into(),
            },
        )
        .await?;
    actions
        .dismiss(&prior.id, prior.revision, "Handled in a meeting".into())
        .await?;
    for drafts in [false, true] {
        let quiet = collect(
            &f,
            &start(&f, drafts, false, 2).await?,
            vec![message("manual", "peer", None)],
            vec![],
        )
        .await?;
        assert_eq!(quiet["last"]["outcome"], "quiet");
        assert!(quiet["work"].is_null());
    }
    Box::pin(revisit(&f)).await?;
    let mut ids = Vec::new();
    for (index, parent) in ["x", "y", "z", "k"].iter().enumerate() {
        let own = index == 3;
        let id: ActionId = serde_json::from_value(suggest(&f, parent, own).await?)?;
        assert_eq!(
            f.read().await?["execution"]["actions"][0]["status"],
            "pending_review"
        );
        let draft = actions.read(&id).await?;
        assert_eq!(draft.message.account.as_str(), "mail");
        assert_eq!(
            json!(draft.message.destination),
            json!({"kind":"reply","conversation":"delivery","parent_message":parent})
        );
        assert_eq!(draft.state.label(), "pending_review");
        if index == 1 {
            f.team
                .handle(
                    &f.owner,
                    Operation::ReviseReply {
                        id: id.clone(),
                        revision: 1,
                        body: "My version".into(),
                    },
                )
                .await?;
        } else if index == 2 {
            f.team
                .handle(
                    &f.owner,
                    Operation::Endorse {
                        id: id.clone(),
                        revision: 1,
                    },
                )
                .await?;
        }
        let before = message(parent, if own { "me" } else { "peer" }, None);
        let mut answered = message("reply", if own { "peer" } else { "me" }, Some(parent));
        if index == 0 {
            for mut wrong in [answered.clone(), answered.clone()].into_iter().enumerate() {
                if wrong.0 == 0 {
                    wrong.1["event"]["thread"] = json!("other");
                } else {
                    wrong.1["event"]["author"] = json!("peer");
                }
                let evidence = vec![before.clone(), wrong.1];
                let pass = collect(
                    &f,
                    &start(&f, true, false, 2).await?,
                    evidence.clone(),
                    vec![],
                )
                .await?;
                assert_eq!(actions.read(&id).await?.state.label(), "pending_review");
                if pass["status"] == "running" {
                    verify_again(&f, &pass["work"], evidence, vec![]).await?;
                    f.run(15, finish(&pass["work"], json!({"decision":"quiet"})))
                        .await?;
                }
            }
        }
        answered["summary"] = json!("The window is confirmed");
        answered["id"] = json!(format!("reply-{parent}"));
        let evidence = vec![before, answered];
        let result = collect(
            &f,
            &start(&f, true, false, 2).await?,
            evidence.clone(),
            vec![],
        )
        .await?;
        assert_eq!(
            result["coverage"]["combined"]["withheld"]
                .as_object()
                .unwrap()
                .len(),
            1
        );
        let current = actions.read(&id).await?;
        if index == 1 || index == 2 {
            assert_eq!(current.state.label(), "pending_review");
            if index == 1 {
                assert_eq!(current.message.body, "My version");
            }
            assert_eq!(prompt(&result)?["changes"].as_array().unwrap().len(), 1);
            verify_again(&f, &result["work"], evidence, vec![]).await?;
            f.run(15, finish(&result["work"], json!({"decision":"quiet"})))
                .await?;
            actions
                .dismiss(&id, current.revision, "Reviewed".into())
                .await?;
        } else {
            assert_eq!(current.state.label(), "expired");
            verify_again(&f, &result["work"], evidence, vec![]).await?;
            f.run(15, finish(&result["work"], json!({"decision":"quiet"})))
                .await?;
        }
        ids.push(id);
    }
    let result = collect(
        &f,
        &start(&f, true, false, 2).await?,
        vec![message("y", "peer", None)],
        vec![],
    )
    .await?;
    assert_eq!(result["last"]["outcome"], "quiet");
    let work = start(&f, true, false, 2).await?;
    f.host["reader"] = json!("https://changed.invalid");
    assert!(
        f.run(13, submit(&work, page_data(&work, vec![])))
            .await
            .is_err()
    );
    Ok(json!({"drafts":ids,"coverage":result["coverage"],"stale":stale["last"]["reason"]}))
}
