use super::{Result, command};
use nanocode::gates::{self, log::*};
use nanocode_durability_core::Sql;
use org_harness::{RequestId, conversation::ConversationLog};
use serde_json::{Value, json};
use std::sync::Arc;

fn field(out: &mut Vec<u8>, s: &str) {
    put_var(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn input(
    writer: &mut gates::GateSession,
    class: InputClass,
    turn: &str,
    key: &str,
    metadata: Value,
    instruction: Value,
) -> Result {
    let mut frame = vec![];
    field(&mut frame, turn);
    put_var(&mut frame, 0);
    put_var(&mut frame, 0);
    match class {
        InputClass::Edit => field(&mut frame, key),
        InputClass::Steer => {
            put_var(
                &mut frame,
                if key.is_empty() {
                    0
                } else {
                    key.len() as u64 + 1
                },
            );
            frame.extend_from_slice(key.as_bytes());
        }
        _ => (),
    }
    field(&mut frame, &metadata.to_string());
    frame.extend_from_slice(&serde_json::to_vec(&json!({"instruction":instruction}))?);
    let mut identity = vec![class.byte()];
    field(&mut identity, key);
    if metadata["accepted_after_model_call_index"].is_number() {
        field(&mut identity, "pending");
    }
    writer.input(class, hash(&identity)[..ID_BYTES].try_into()?, &frame)?;
    Ok(())
}

async fn close(writer: &mut gates::GateSession) -> Result {
    writer.ack().await?;
    writer
        .output(1, vec![Block::Text("context only".into())], 1, true)
        .await?;
    writer.reply(Outcome::Completed).await?;
    writer.published()?;
    Ok(())
}

pub async fn verify(
    sql: &Arc<dyn Sql + Send + Sync>,
    log: &ConversationLog,
    who: &Value,
    policy: &Value,
    initial: &Value,
) -> Result<Value> {
    use InputClass::{Edit, Prompt, Steer};
    let mut writer = gates::GateSession::open(
        Arc::new(SqlGates::sole(sql.clone()).await?),
        Session::new("source"),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    let enable = |state: &Value| json!({"op":"control","identity":who,"command":{"op":"enable","revision":state["revision"],"policy":policy}});
    let alarm = json!({"op":"alarm","process":"host-two"});
    let export =
        |state: &Value| json!({"op":"export","identity":who,"after":state["cursor"],"gates":100});
    let mut previous = RequestId::new("original-request")?;
    for (request, prompt) in [
        ("parent", "Prefer concise drafts"),
        ("correction", "Actually, keep citations"),
        ("later", "Keep links too"),
        ("mismatch", "original"),
    ] {
        let id = RequestId::new(request)?;
        log.admit(
            id.clone(),
            prompt.into(),
            Some(&previous),
            None,
            "fixture",
            2,
        )
        .await?;
        log.finish(&id, Ok("done".into())).await?;
        previous = id;
    }
    for (turn, meta) in [
        (
            "task",
            json!({"task":"task","session":"source","revision":1,"cause":{"kind":"start"}}),
        ),
        (
            "timer",
            json!({"task":"task","session":"source","revision":2,"cause":{"kind":"followup_due","id":"later","scheduled_at_ms":5,"instruction":"PRIVATE_TIMER"}}),
        ),
        (
            "action",
            json!({"action":"a","task":"task","session":"source","revision":3,"status":"approved"}),
        ),
        ("subagent-completion:child", Value::Null),
        ("org-task-legacy", Value::Null),
        ("org-action-legacy", json!({})),
        ("org-machine-legacy", Value::Null),
        (&format!("org-task-{}", "a".repeat(64)), Value::Null),
        (&format!("org-action-{}", "b".repeat(64)), json!({})),
    ] {
        input(
            &mut writer,
            Prompt,
            turn,
            turn,
            meta,
            json!("PRIVATE_AUTOMATION"),
        )?;
        close(&mut writer).await?;
    }
    let generated = command(sql, export(initial)).await?;
    assert!(!generated.to_string().contains("PRIVATE_"));
    let kinds: Vec<_> = generated["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["content"]["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "task_event",
            "timer_event",
            "action_event",
            "subagent_completion",
            "task_event",
            "action_event",
            "machine_event",
            "task_event",
            "action_event"
        ]
    );

    input(
        &mut writer,
        Prompt,
        "parent",
        "parent",
        json!({}),
        json!("PRIVATE_ORIGINAL"),
    )?;
    input(
        &mut writer,
        Edit,
        "parent",
        "first-edit",
        Value::Null,
        json!("PRIVATE_OLD_EDIT"),
    )?;
    input(
        &mut writer,
        Edit,
        "parent",
        "last-edit",
        Value::Null,
        json!("Prefer concise drafts"),
    )?;
    input(
        &mut writer,
        Steer,
        "parent",
        "correction",
        json!({"accepted_after_model_call_index":0}),
        json!("PRIVATE_PENDING"),
    )?;
    input(
        &mut writer,
        Steer,
        "parent",
        "correction",
        Value::Null,
        json!([{"type":"text","text":"Actually, keep citations"}]),
    )?;
    close(&mut writer).await?;
    let mut bounded = enable(initial);
    let last = generated["through"].as_u64().unwrap();
    let cut = last - initial["cursor"].as_u64().unwrap() + 1;
    bounded["command"]["policy"]["page_gates"] = json!(cut);
    let partial = command(
        sql,
        json!({"op":"export","identity":who,"after":initial["cursor"],"gates":cut}),
    )
    .await?;
    assert_eq!(partial["through"], last + 1);
    assert_eq!(partial["ends_at_turn_boundary"], false);
    command(sql, bounded).await?;
    let skipped = command(sql, alarm.clone()).await?;
    assert!(skipped["dispatch"].is_null());
    assert_eq!(skipped["state"]["cursor"], last);
    assert_eq!(skipped["state"]["attempts"], initial["attempts"]);
    let state = &skipped["state"];
    let page = command(sql, export(state)).await?;
    assert!(!page.to_string().contains("PRIVATE_"), "{page}");
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries[0]["content"]["kind"], "superseded_input");
    assert_eq!(entries[1]["content"]["kind"], "superseded_input");
    assert_eq!(
        entries[2]["content"],
        json!({"role":"edit","parent":"parent","request":"last-edit","text":"Prefer concise drafts"})
    );
    assert_eq!(entries[3]["content"]["kind"], "pending_steer");
    assert_eq!(
        entries[4]["content"],
        json!({"role":"steer","parent":"parent","request":"correction","text":"Actually, keep citations"})
    );
    let mut limited = enable(state);
    limited["command"]["policy"]["adjacent_gates"] = json!(100);
    command(sql, limited).await?;
    let run = command(sql, alarm.clone()).await?["dispatch"].clone();
    let attempt = &run["attempt"];
    let tool = |name: &str, args: Value| json!({"op":"tool","process":"host-two","attempt":attempt,"session":run["session"],"name":name,"input":args});
    assert!(
        command(sql, tool("org_review_source", json!({"adjacent":"before"})))
            .await
            .is_err()
    );
    command(sql, tool("org_review_source", json!({}))).await?;
    command(
        sql,
        json!({"op":"source_done","process":"host-two","attempt":attempt,"index":[]}),
    )
    .await?;
    command(
        sql,
        json!({"op":"memory_done","process":"host-two","attempt":attempt}),
    )
    .await?;
    for entry in &entries[..5] {
        let text = entry["content"]["text"].as_str();
        let args = json!({"seq":entry["seq"],"entry":entry["entry"],"excerpt":text.unwrap_or("PRIVATE"),"title":"Draft style","summary":"Review draft style","document":"Preserve sources","uncertainty":"Check applicability"});
        let result = command(sql, tool("org_learning_propose", args)).await;
        assert_eq!(result.is_ok(), text.is_some());
    }
    input(
        &mut writer,
        Prompt,
        "later",
        "later",
        Value::Null,
        json!("Keep links too"),
    )?;
    close(&mut writer).await?;
    assert!(
        command(sql, tool("org_review_source", json!({"adjacent":"after"})))
            .await
            .is_err()
    );
    command(
        sql,
        tool("org_review_finish", json!({"result":"proposals"})),
    )
    .await?;
    let finish = |attempt: &Value| json!({"op":"finish","process":"host-two","attempt":attempt,"report":{"request_id":attempt,"status":"completed"}});
    let finished = command(sql, finish(attempt)).await?;
    assert!(command(sql, finish(attempt)).await.is_err());
    let state = &finished["state"];
    let pending = &state["pending"];
    assert_eq!(pending.as_array().unwrap().len(), 2);
    assert_eq!(pending[0]["change"]["edit"]["parent"], "parent");
    assert_eq!(pending[1]["change"]["steer"]["parent"], "parent");
    assert_eq!(pending[1]["request"], "correction");
    assert_eq!(state["cursor"], page["through"]);
    let later = command(sql, export(state)).await?;
    assert_eq!(later["entries"][0]["content"]["request"], "later");
    for (key, meta) in [
        ("mismatch", Value::Null),
        ("missing", json!({})),
        ("fake", json!({"actor":"user"})),
    ] {
        input(
            &mut writer,
            Prompt,
            key,
            key,
            meta,
            json!("PRIVATE_UNVERIFIED"),
        )?;
        close(&mut writer).await?;
    }
    input(
        &mut writer,
        Prompt,
        "orphan",
        "orphan",
        Value::Null,
        json!("PRIVATE_UNVERIFIED"),
    )?;
    input(
        &mut writer,
        Edit,
        "wrong-parent",
        "bad-edit",
        Value::Null,
        json!("PRIVATE_ORPHAN"),
    )?;
    input(
        &mut writer,
        Steer,
        "orphan",
        "",
        Value::Null,
        json!("PRIVATE_NO_ID"),
    )?;
    close(&mut writer).await?;
    let gate_store = SqlGates::sole(sql.clone()).await?;
    let after_later = json!({"cursor":later["through"]});
    let chat = log.load().await?;
    let inputs = org_harness::history::OperatorInputs::open(
        sql.clone(),
        chat.binding.clone(),
        std::num::NonZeroUsize::new(super::BYTES).unwrap(),
    )
    .await?;
    let mut raw = org_harness::history::export::read_inputs(
        &gate_store,
        chat.binding.session().clone(),
        after_later["cursor"].as_u64().unwrap(),
        std::num::NonZeroU32::new(100).unwrap(),
        std::num::NonZeroUsize::new(super::BYTES).unwrap(),
    )
    .await?;
    let mut before = raw.clone();
    inputs.verify(&mut before).await?;
    assert!(!serde_json::to_string(&before)?.contains("PRIVATE_"));
    for (key, text) in [
        ("missing", "PRIVATE_UNVERIFIED"),
        ("orphan", "different"),
        ("fake", "PRIVATE_UNVERIFIED"),
        ("mismatch", "PRIVATE_UNVERIFIED"),
    ] {
        inputs.record(&RequestId::new(key)?, text).await?;
    }
    assert!(
        inputs
            .record(&RequestId::new("missing")?, "replacement")
            .await
            .is_err()
    );
    inputs.verify(&mut raw).await?;
    assert_eq!(
        raw.entries
            .iter()
            .filter_map(|e| e.content.human())
            .collect::<Vec<_>>(),
        [("missing", "PRIVATE_UNVERIFIED")]
    );
    raw.session = org_harness::SessionId::new("foreign")?;
    assert!(inputs.verify(&mut raw).await.is_err());
    let gap = command(sql, export(&after_later)).await?;
    assert!(!gap.to_string().contains("PRIVATE_"));
    let omissions: Vec<_> = gap["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["content"]["kind"].as_str())
        .collect();
    assert_eq!(
        omissions,
        [
            "unverified_input",
            "unverified_input",
            "unsupported_human_input",
            "unverified_input",
            "unsupported_human_input",
            "unsupported_human_input"
        ]
    );
    command(sql, enable(state)).await?;
    let blocked = command(sql, alarm.clone()).await?;
    assert!(blocked["dispatch"].is_null());
    assert_eq!(blocked["state"]["phase"]["status"], "incomplete");
    assert_eq!(blocked["state"]["cursor"], state["cursor"]);
    assert_eq!(blocked["state"]["pending"], *pending);
    let mut retry = enable(&blocked["state"]);
    retry["command"]["op"] = json!("retry");
    retry["command"]["acknowledge"] = blocked["state"]["phase"]["attempt"].clone();
    retry["command"]["policy"]["page_gates"] =
        json!(later["through"].as_u64().unwrap() - state["cursor"].as_u64().unwrap() + 1);
    retry["command"]["policy"]["adjacent_gates"] = json!(100);
    command(sql, retry).await?;
    let dispatch = command(sql, alarm).await?["dispatch"].clone();
    let next = &dispatch["attempt"];
    let tool = |name: &str, input: Value| json!({"op":"tool","process":"host-two","attempt":next,"session":dispatch["session"],"name":name,"input":input});
    command(sql, tool("org_review_source", json!({}))).await?;
    let source = command(
        sql,
        json!({"op":"source_done","process":"host-two","attempt":next,"index":[]}),
    )
    .await?;
    let nearby = command(sql, tool("org_review_source", json!({"adjacent":"before"}))).await?;
    let prior = &nearby["output"]["untrusted_context"];
    assert_eq!(prior["entries"], page["entries"]);
    assert_eq!(prior["through"], state["cursor"]);
    assert!(!nearby.to_string().contains("PRIVATE_"));
    assert!(
        command(
            sql,
            tool(
                "org_review_source",
                json!({"adjacent":"before","session":"foreign"})
            )
        )
        .await
        .is_err()
    );
    assert!(
        command(sql, tool("org_review_source", json!({"adjacent":"after"})))
            .await
            .is_err()
    );
    let window = &source["untrusted_conversation"];
    assert_eq!(window["through"], later["through"]);
    assert_eq!(window["entries"], later["entries"]);
    assert!(window["available"].as_u64() > window["through"].as_u64());
    command(
        sql,
        json!({"op":"memory_done","process":"host-two","attempt":next}),
    )
    .await?;
    assert!(command(sql,tool("org_learning_propose",json!({"seq":entries[2]["seq"],"entry":entries[2]["entry"],"excerpt":"Prefer concise drafts","title":"Old","summary":"Old","document":"Old","uncertainty":"Confirm scope"}))).await.is_err());
    command(sql,tool("org_learning_propose",json!({"seq":window["entries"][0]["seq"],"entry":window["entries"][0]["entry"],"excerpt":"Keep links","title":"Links","summary":"Include links","document":"Keep links too","uncertainty":"Confirm scope"}))).await?;
    command(
        sql,
        tool("org_review_finish", json!({"result":"proposals"})),
    )
    .await?;
    writer
        .compact(Hash::default(), b"retained summary", vec![])
        .await?;
    let stale = command(sql, finish(next)).await?;
    assert_eq!(stale["state"]["phase"]["status"], "incomplete");
    assert_eq!(stale["state"]["cursor"], state["cursor"]);
    assert_eq!(stale["state"]["pending"], *pending);
    let compacted = command(sql, export(state)).await?;
    assert!(compacted["compacted_before"].as_u64() > window["through"].as_u64());
    assert!(!compacted.to_string().contains("Keep links"));
    use org_harness::conversation::CorrectionStatus;
    let target = RequestId::new("running")?;
    let change = RequestId::new("during")?;
    let prompt = "Use a short report";
    log.admit(
        target.clone(),
        prompt.into(),
        Some(&previous),
        None,
        "fixture",
        10,
    )
    .await?;
    let offered = log
        .offer_correction(
            &target,
            change.clone(),
            "Include sources".into(),
            std::num::NonZeroU32::new(1).unwrap(),
            true,
            super::BYTES,
        )
        .await?;
    log.record_correction(&target, &change, CorrectionStatus::Accepted)
        .await?;
    input(
        &mut writer,
        Prompt,
        target.as_str(),
        target.as_str(),
        Value::Null,
        json!(prompt),
    )?;
    input(
        &mut writer,
        Steer,
        target.as_str(),
        change.as_str(),
        Value::Null,
        json!(offered.input()),
    )?;
    close(&mut writer).await?;
    let after = json!({"cursor":compacted["available"]});
    let unconfirmed = command(sql, export(&after)).await?;
    assert_eq!(
        unconfirmed["entries"][1]["content"]["kind"],
        "unverified_input"
    );
    log.record_correction(&target, &change, CorrectionStatus::ModelInput)
        .await?;
    log.finish(&target, Ok("Revised".into())).await?;
    let confirmed = command(sql, export(&after)).await?;
    assert_eq!(
        confirmed["entries"][1]["content"],
        json!({"role":"steer","request":"during","parent":"running","text":"Include sources"})
    );
    assert!(!confirmed.to_string().contains("Member correction ("));
    Ok(
        json!({"generated":kinds,"corrections":entries,"gaps":omissions,"overlap":cut,"tail":window["through"],"compaction":compacted["compacted_before"]}),
    )
}

pub async fn patterns(
    sql: &Arc<dyn Sql + Send + Sync>,
    mut binding: Value,
    policy: &Value,
) -> Result {
    use org_harness::conversation::{CorrectionStatus, StopReason};
    use std::num::{NonZeroU32, NonZeroUsize};
    let session = "pattern-source";
    binding["session"] = json!(session);
    binding["context"]["task"] = json!(session);
    let identity = json!({"scope":binding["context"]["scope"],"session":session});
    let source = serde_json::from_value(binding.clone())?;
    org_harness::SessionRegistry::open(sql.clone())
        .await?
        .prepare(&source)
        .await?;
    let log = ConversationLog::open(
        sql.clone(),
        source,
        NonZeroUsize::new(super::BYTES).unwrap(),
    )
    .await?;
    let mut writer = gates::GateSession::open(
        Arc::new(SqlGates::sole(sql.clone()).await?),
        Session::new(session),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    let mut previous = None;
    for (id, edit, text) in [
        ("first", "edit-a", "Prefer references"),
        ("second", "edit-b", "INTERRUPTED"),
    ] {
        let request = RequestId::new(id)?;
        log.admit(
            request.clone(),
            text.into(),
            previous.as_ref(),
            None,
            "fixture",
            1,
        )
        .await?;
        input(
            &mut writer,
            InputClass::Prompt,
            id,
            id,
            Value::Null,
            json!("SUPERSEDED"),
        )?;
        input(
            &mut writer,
            InputClass::Edit,
            id,
            edit,
            Value::Null,
            json!(text),
        )?;
        if previous.is_none() {
            let steering = RequestId::new("clarify")?;
            let receipt = log
                .offer_correction(
                    &request,
                    steering.clone(),
                    "Use links".into(),
                    NonZeroU32::MIN,
                    true,
                    super::BYTES,
                )
                .await?;
            log.record_correction(&request, &steering, CorrectionStatus::Accepted)
                .await?;
            log.record_correction(&request, &steering, CorrectionStatus::ModelInput)
                .await?;
            input(
                &mut writer,
                InputClass::Steer,
                id,
                steering.as_str(),
                Value::Null,
                json!(receipt.input()),
            )?;
            log.finish(&request, Ok("Done".into())).await?;
        } else {
            log.finish(&request, Err(StopReason::Cancelled)).await?;
        }
        close(&mut writer).await?;
        previous = Some(request);
    }
    sql.transaction(
        "fixture.new_review_object",
        &[nanocode_durability_core::SqlStatement {
            sql: "DELETE FROM org_review_host WHERE id=1",
            params: vec![],
        }],
    )
    .await?;
    command(sql, json!({"op":"bind","binding":binding})).await?;
    command(sql,json!({"op":"control","identity":identity,"command":{"op":"enable","revision":0,"policy":policy}})).await?;
    let run = command(sql, json!({"op":"alarm","process":"fixture"})).await?["dispatch"].clone();
    let attempt = &run["attempt"];
    let tool = |name: &str, input: Value| json!({"op":"tool","process":"fixture","attempt":attempt,"session":run["session"],"name":name,"input":input});
    command(sql, tool("org_review_source", json!({}))).await?;
    command(
        sql,
        json!({"op":"source_done","process":"fixture","attempt":attempt,"index":[]}),
    )
    .await?;
    command(
        sql,
        json!({"op":"memory_done","process":"fixture","attempt":attempt}),
    )
    .await?;
    command(
        sql,
        tool("org_review_finish", json!({"result":"no_durable_signal"})),
    )
    .await?;
    let finished=command(sql,json!({"op":"finish","process":"fixture","attempt":attempt,"report":{"request_id":attempt,"status":"completed"}})).await?;
    let read = json!({"op":"evidence","read":{"coordinator":"other","session":session,"scope":identity["scope"],"account":binding["context"]["read_account"],"patterns":true}});
    assert!(command(sql, read.clone()).await.is_err());
    command(sql,json!({"op":"control","identity":identity,"command":{"op":"link","revision":finished["state"]["revision"],"coordinator":"other","patterns":true}})).await?;
    let signals = command(sql, read).await?;
    let human = signals["signals"]["human"].as_array().unwrap();
    assert_eq!(human.len(), 2);
    assert_eq!(
        human[0]["content"],
        json!({"role":"edit","request":"edit-a","parent":"first","text":"Prefer references"})
    );
    assert_eq!(
        human[1]["content"],
        json!({"role":"steer","request":"clarify","parent":"first","text":"Use links"})
    );
    Ok(())
}
