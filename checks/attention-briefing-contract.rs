use super::*;

async fn begin(f: &Fixture) -> Result<Value> {
    let policy = json!({"attempts":1,"pages":2,"interval_ms":2000,"timeout_ms":5000,"page_items":5,"request_bytes":4200,
        "feeds":{"accounts":[{"account":"mail"},{"account":"tasks"}],"briefing":true}});
    f.run(10,json!({"op":"control","control":{"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,"policy":policy}})).await?;
    Ok(f.run(11, json!({"op":"poll"})).await?["work"].clone())
}

async fn batch(f: &Fixture) -> Result<()> {
    let mut a = item("open");
    let mut b = a.clone();
    a["id"] = json!("delivery");
    b["id"] = json!("location");
    b["reference"] = json!("queue:location");
    let rows = vec![a, b];
    let pass = collect(f, &begin(f).await?, vec![], rows.clone()).await?;
    let work = &pass["work"];
    verify_again(f, work, vec![], rows.clone()).await?;
    let review = json!({"decision":"review","items":[{"kind":"finding","ref":1},{"kind":"finding","ref":2}],
        "briefing":[{"section":"heads_up","refs":[1],"text":"A new time was confirmed."},{"section":"heads_up","refs":[2],"text":"A new location was added."}]});
    let initial = f.run(20, finish(work, review)).await?;
    let keys: Vec<_> = initial["findings"].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 2);
    let dismiss = |ids: Value| json!({"op":"control","control":{"op":"dismiss_findings","revision":initial["revision"],"ids":ids}});
    for invalid in [
        json!([]),
        json!([keys[0], "no-such-finding"]),
        json!([keys[1], keys[1]]),
    ] {
        assert!(f.run(21, dismiss(invalid)).await.is_err());
        assert_eq!(f.read().await?["findings"], initial["findings"]);
    }
    let command = dismiss(json!(keys));
    let closed = f.run(22, command.clone()).await?;
    assert_eq!(closed["findings"], json!({}));
    assert_eq!(closed["last"], initial["last"]);
    assert!(f.run(23, command).await.is_err());
    let repeat = collect(f, &begin(f).await?, vec![], rows).await?;
    assert_eq!(repeat["requests"], closed["requests"]);
    assert_eq!(repeat["findings"], json!({}));
    Ok(())
}

pub(super) async fn verify(f: &Fixture) -> Result<()> {
    Box::pin(batch(f)).await?;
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
    let result = f.run(15, finish(work, review.clone())).await?;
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
    let repeated = collect(f, &begin(f).await?, mail.clone(), queue.clone()).await?;
    assert_eq!(repeated["findings"], result["findings"]);
    assert_eq!(repeated["requests"], result["requests"]);
    let gone = collect(f, &begin(f).await?, vec![], vec![]).await?;
    assert_eq!(gone["findings"], json!({}));
    assert_eq!(gone["inbox"], json!({}));
    let repeat = collect(f, &begin(f).await?, mail.clone(), queue.clone()).await?;
    verify_again(f, &repeat["work"], mail.clone(), queue.clone()).await?;
    f.run(15, finish(&repeat["work"], review)).await?;
    let mut updated = mail.clone();
    let mut later = message("superseding", "peer", None);
    later["at_ms"] = json!(2);
    later["summary"] = json!("Evening capacity is no longer available.");
    updated.push(later);
    let pass = collect(f, &begin(f).await?, updated.clone(), queue.clone()).await?;
    let input = prompt(&pass)?;
    assert!(!input.to_string().contains("Evening space has opened."));
    let old = &input["other_context"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["prior"] == "finding")
        .unwrap()["ref"];
    let change = |key| {
        input["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["summary"]["source_id"] == key)
            .unwrap()["ref"]
            .clone()
    };
    let by = change("superseding");
    let same_time = change("choose");
    let work = &pass["work"];
    verify_again(f, work, updated.clone(), queue.clone()).await?;
    let retire = json!({"ref":old,"by":by});
    let review = json!({"decision":"review","items":[
        {"kind":"quiet","ref":by,"reason":"no_reply"},
        {"kind":"quiet","ref":same_time,"reason":"handled"}
    ],"retire":[retire],"briefing":[]});
    for invalid in [
        json!([{"ref":old,"by":same_time}]),
        json!([{"ref":old,"by":old}]),
        json!([{"ref":same_time,"by":by}]),
        json!([{"ref":old,"by":by,"body":"injected"}]),
        json!([retire, retire]),
    ] {
        let mut bad = review.clone();
        bad["retire"] = invalid;
        assert!(f.run(16, finish(work, bad)).await.is_err());
    }
    let mut unclear = review.clone();
    unclear["items"][0]["reason"] = json!("unclear");
    assert!(f.run(16, finish(work, unclear)).await.is_err());
    assert_eq!(f.read().await?["findings"], result["findings"]);
    let resolved = f.run(16, finish(work, review)).await?;
    assert_eq!(resolved["findings"], json!({}));
    assert_eq!(resolved["last"]["retired"][0]["source"], id);
    assert_eq!(resolved["last"]["retired"][0]["kind"], "finding");
    assert_eq!(resolved["last"]["outcome"], "quiet");
    let repeated = collect(f, &begin(f).await?, updated, queue.clone()).await?;
    assert_eq!(repeated["requests"], resolved["requests"]);
    assert_eq!(repeated["findings"], json!({}));
    let original = queue;
    let withdrawn = collect(f, &begin(f).await?, mail.clone(), original.clone()).await?;
    let check = prompt(&withdrawn)?;
    assert_eq!(check["changes"][0]["id"], id);
    assert!(!check.to_string().contains("retired"));
    verify_again(f, &withdrawn["work"], mail, original).await?;
    f.run(17,finish(&withdrawn["work"],json!({"decision":"review","items":[{"kind":"quiet","ref":1,"reason":"unclear"}],"briefing":[]}))).await?;
    Ok(())
}
