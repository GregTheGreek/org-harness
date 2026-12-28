use super::*;

async fn begin(f: &Fixture, rules: Value) -> Result<Value> {
    let control = json!({"op":"enable","revision":f.read().await?["revision"],"pin":f.pin,
        "policy":{"attempts":1,"pages":1,"interval_ms":2000,"timeout_ms":5000,"page_items":1,"request_bytes":4200,"priorities":rules}});
    f.run(10, json!({"op":"control","control":control})).await?;
    let read = f.run(11, json!({"op":"poll"})).await?;
    Ok(
        f.run(12, page(&read["work"], vec![issue("I_plan", 9)], 1, None))
            .await?["work"]
            .clone(),
    )
}

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, _, _, _) = fixture(sql, "priorities").await?;
    let mut rules = json!({"organization":{"id":"threshold","revision":1}});
    let mut note = json!({"op":"memory_write","audience":"personal","id":"threshold","request":"private","at_ms":1,
        "kind":"reference","title":"Release reviews","summary":"Escalation rule","document":"PERSONAL_ONLY"});
    call(&mut f.team, &f.owner, note.clone()).await?;
    assert!(begin(&f, rules.clone()).await.is_err());
    assert!(begin(&f, json!({})).await.is_err());
    for (revision, instruction) in [(1, "DEFER"), (2, "ESCALATE")] {
        let audience = "organization";
        note["audience"] = json!(audience);
        note["review"] =
            json!({"evidence":"HIDDEN_REVIEW","uncertainty":"Only for planned releases."});
        note["request"] = json!(instruction);
        if revision > 1 { note["expected"] = json!(revision - 1); }
        note["document"] = json!(instruction);
        call(&mut f.team, &f.owner, note.clone()).await?;
        rules[audience] = json!({"id":"threshold","revision":revision});
        let work = begin(&f, rules.clone()).await?;
        let prompt: Value = serde_json::from_str(work["prompt"].as_str().unwrap())?;
        assert_eq!(prompt["interruption_priority"]["rule"], note["document"]);
        assert!(
            !work.to_string().contains("HIDDEN_REVIEW")
                && !work.to_string().contains("PERSONAL_ONLY")
        );
        if revision == 2 {
            assert!(!work.to_string().contains("DEFER"));
        }
        f.run(
            13,
            json!({"op":"dispatch","attempt":work["attempt"],"bytes":300}),
        )
        .await?;
        let decision = if revision == 1 {
            json!({"decision":"quiet"})
        } else {
            json!({"decision":"propose","source_id":"I_plan","details":{"title":"Review","rationale":"Release deadline","description":"Verify schedule"}})
        };
        let done=f.run(14,json!({"op":"finish","attempt":work["attempt"],"report":{
            "request_id":work["attempt"],"status":"completed","ok":{"message":decision.to_string()}}})).await?;
        assert_eq!(
            done["last"]["priority"],
            json!({"audience":audience,"id":"threshold","revision":revision})
        );
    }
    call(&mut f.team,&f.owner,json!({"op":"memory_forget","audience":"organization","id":"threshold","expected":2,"request":"forget","at_ms":15})).await?;
    assert!(begin(&f, rules).await.is_err());
    let state = call(&mut f.team, &f.owner, json!({"op":"snapshot"})).await?;
    assert_eq!(state["tasks"][0]["state"]["status"], "recorded");
    assert_eq!(state["task_attempts"], json!([]));
    let completed = f.read().await?;
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"tasks","command":{"command":"change","id":completed["last"]["task"],
            "revision":1,"change":{"command":"cancel","reason":"Handled"}}}),
    )
    .await?;
    let changed = json!({"organization":{"id":"threshold","revision":1}});
    assert!(begin(&f, changed).await.is_err());
    Ok(())
}
