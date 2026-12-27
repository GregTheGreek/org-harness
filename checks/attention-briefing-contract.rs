use super::*;

async fn begin(f: &Fixture) -> Result<Value> {
    let policy = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":5,"request_bytes":4200,
        "feeds":{"accounts":[{"account":"mail"},{"account":"tasks"}],"briefing":true}});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await?;
    Ok(f.run(11, json!({"op":"poll"})).await?["work"].clone())
}

pub(super) async fn verify(f: &Fixture) -> Result<()> {
    let mail = vec![
        message("choose", "peer", None),
        message("revisit", "me", None),
    ];
    let mut note = item("open");
    note["summary"] = json!("PRIVATE_NOTE Additional evening capacity");
    let queue = vec![note];
    let pass = collect(f, &begin(f).await?, mail.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    let number = |id| {
        input["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["summary"]["source_id"] == id)
            .unwrap()["ref"]
            .clone()
    };
    let work = &pass["work"];
    assert!(work["instructions"].as_str().unwrap().contains("heads_up"));
    verify_again(f, work, mail.clone(), queue.clone()).await?;
    let mut review = json!({"decision":"review","items":[
        {"kind":"finding","ref":number("x")},
        {"kind":"revisit","ref":number("revisit"),"at_ms":90000},
        {"kind":"attention","ref":number("choose"),"reason":"decision"}
    ]});
    let reject = async |bad: Value| {
        assert!(f.run(14, finish(work, bad)).await.is_err());
    };
    reject(review.clone()).await;
    reject(json!({"decision":"propose","source_id":input["changes"][0]["id"],"details":{"title":"Private matter","description":"Check it","rationale":"Triage"}})).await;
    let lines = json!([
        {"section":"heads_up","refs":[number("x")],"text":"Evening space has opened."},
        {"section":"watching","refs":[number("revisit")],"text":"A delivery update is due later."},
        {"section":"hot","refs":[number("choose")],"text":"The drop-off time needs a decision."}
    ]);
    for (field, value) in [
        ("refs", json!([0])),
        ("refs", json!([number("choose")])),
        ("refs", json!([number("x"), number("x")])),
        ("section", json!("hot")),
        ("text", json!("PRIVATE\n## Another section")),
        ("text", json!("https://private.invalid")),
        ("text", json!("🚚".repeat(500))),
        ("text", json!("The drop-off time needs a decision.")),
    ] {
        let mut bad = review.clone();
        bad["briefing"] = lines.clone();
        bad["briefing"][0][field] = value;
        reject(bad).await;
    }
    review["briefing"] = json!([]);
    reject(review.clone()).await;
    review["briefing"] = json!([lines[1], lines[2]]);
    reject(review.clone()).await;
    review["briefing"] = lines;
    let result = f.run(15, finish(work, review)).await?;
    assert_eq!(result["last"]["outcome"], "needs_attention");
    assert_eq!(
        result["last"]["briefing"]["markdown"],
        "## What's hot\n- The drop-off time needs a decision.\n\n## Watching\n- A delivery update is due later.\n\n## Heads-up\n- Evening space has opened."
    );
    let id = result["last"]["review"][0]["source"].as_str().unwrap();
    assert_eq!(
        result["last"]["briefing"]["lines"][2]["sources"],
        json!([id])
    );
    assert_eq!(result["findings"][id]["reference"], "queue:x");
    assert_eq!(result["inbox"].as_object().unwrap().len(), 1);
    assert!(!result.to_string().contains("PRIVATE_NOTE"));
    assert_eq!(f.read().await?["findings"], result["findings"]);
    let stale = json!({"op":"control","control":{"op":"dismiss_finding","revision":0,"id":id}});
    assert!(f.run(16, stale).await.is_err());
    let repeated = collect(f, &begin(f).await?, mail.clone(), queue).await?;
    assert_eq!(repeated["findings"], result["findings"]);
    assert_eq!(repeated["requests"], result["requests"]);
    let gone = collect(f, &begin(f).await?, vec![], vec![]).await?;
    assert_eq!(gone["findings"], json!({}));
    assert_eq!(gone["inbox"], json!({}));
    Ok(())
}
