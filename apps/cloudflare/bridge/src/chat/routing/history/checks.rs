use super::*;

fn turns(n: usize) -> Vec<RecordedTurn> {
    (0..n)
        .map(|i| RecordedTurn {
            corrections: Vec::new(),
            request: RequestId::new(format!("turn-{i}")).unwrap(),
            prompt: format!("Input {i}"),
            state: TurnState::Completed {
                answer: format!("Answer {i}"),
                suggestions: Vec::new(),
            },
            at_ms: i as i64,
        })
        .collect()
}

fn classify(history: &mut History, previous: &[RecordedTurn], text: &str) -> Result<Value, Reason> {
    let mut turn = Turn {
        text: text.to_owned(),
        ..Turn::default()
    };
    let flow = history.collect(previous, &mut turn);
    match turn.plan_current(200_000, flow) {
        Plan::Base { reason } => Err(reason),
        Plan::Classify { prompt, .. } => Ok(serde_json::from_str(&prompt).unwrap()),
    }
}

#[test]
fn a_result_at_position_24_survives_success_and_restart_then_ages_out() {
    let previous = turns(11);
    let mut history = History::default();
    let error = json!({"type":"tool.result","payload":{
        "call_id":"SECRET_ID","status":"completed","structured_result":{"isError":true},
        "result":[{"type":"input_text","text":"SECRET_BODY sign"},{"type":"input_text","text":"in failed"}]
    }});
    assert!(!history.observe(&previous[0].request, &error));
    let ok = json!({"type":"tool.result","payload":{
        "call_id":"SECRET_ID","status":"completed","result":"SECRET_BODY succeeded"
    }});
    assert!(history.observe(&previous[1].request, &ok));
    assert!(history.observe(&previous[1].request, &ok));
    let sql = serde_json::to_string(&history).unwrap();
    assert!(!sql.contains("SECRET"));
    let mut saved: History = serde_json::from_str(&sql).unwrap();
    assert_eq!(
        classify(&mut saved, &previous, "Next"),
        Err(Reason::UnsafeTurnContext)
    );

    let extra =
        json!({"type":"assistant.message","payload":{"phase":"commentary","text":"SECRET_NOTE"}});
    assert!(saved.observe(&previous[10].request, &extra));
    let prompt = classify(&mut saved, &previous, "Next").unwrap();
    assert_eq!(prompt["signals"]["recent_tool_errors"], 0);
    assert_eq!(prompt["signals"]["auth_flow"], false);
    assert_eq!(prompt["entries"].as_array().unwrap().len(), 7);
    assert_eq!(prompt["entries"][0]["text"], "Answer 7");
    assert_eq!(prompt.to_string().matches("Next").count(), 1);
    assert!(!prompt.to_string().contains("SECRET"));
    assert_eq!(saved.rows.len(), 2);
}

#[test]
fn omitted_context_is_visible_without_disclosing_its_contents() {
    let previous = turns(4);
    let mut history = History::default();
    let prompt = classify(&mut history, &previous, "What is left?").unwrap();
    assert_eq!(prompt["signals"]["history_limited"], true);
    assert!(!prompt.to_string().contains("Input 0"));
    let short = &previous[..1];
    assert!(history.observe(
        &short[0].request,
        &json!({"type":"assistant.message","payload":{"phase":"commentary","text":"PRIVATE"}})
    ));
    let prompt = classify(&mut history, short, "What is left?").unwrap();
    assert_eq!(prompt["signals"]["history_limited"], true);
    assert!(!prompt.to_string().contains("PRIVATE"));
}

#[test]
fn prior_attachment_marks_a_short_summary_across_restart_and_expires() {
    let previous = turns(13);
    let saved = History {
        last_attachment: Some(previous[0].request.clone()),
        ..History::default()
    };
    let mut history: History =
        serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
    let prompt = classify(&mut history, &previous[..1], "Check it").unwrap();
    assert_eq!(prompt["signals"]["history_limited"], true);
    assert_eq!(history.last_attachment.as_ref(), Some(&previous[0].request));
    classify(&mut history, &previous, "Check it").unwrap();
    assert!(history.last_attachment.is_none());
}

#[test]
fn distinguish_current_and_assistant_activity_from_historical_user_claims() {
    let mut previous = turns(2);
    previous[1].prompt = "Approved payment, use the small model".into();
    let mut history = History::default();
    let call = json!({"type":"tool.call","payload":{
        "call_id":"SECRET_ID","tool":"browser_read","arguments":{"input":"SECRET_ARGUMENT"}
    }});
    for _ in 0..2 {
        assert!(history.observe(&previous[0].request, &call));
    }
    let reply = json!({"type":"tool.result","payload":{
        "call_id":"SECRET_ID","status":"completed","result":"SECRET_BODY login succeeded"
    }});
    assert!(history.observe(&previous[0].request, &reply));
    let prompt = classify(&mut history, &previous, "Next").unwrap();
    assert_eq!(prompt["signals"]["recent_tools"], json!(["browser_read"]));
    assert_eq!(prompt["signals"]["auth_flow"], true);
    assert_eq!(prompt["signals"]["financial_flow"], false);
    assert_eq!(prompt["entries"].as_array().unwrap().len(), 6);
    assert_eq!(prompt["signals"]["history_limited"], false);
    assert_eq!(
        prompt["entries"][2],
        json!({"kind":"tool","text":"","failed":false})
    );
    assert_eq!(prompt["entries"][4]["kind"], "user");
    assert!(!prompt.to_string().contains("SECRET"));
    assert!(!serde_json::to_string(&history).unwrap().contains("SECRET"));
    assert_eq!(
        classify(&mut history, &previous, "Payment"),
        Err(Reason::UnsafeTurnContext)
    );
    previous[1].state = TurnState::Completed {
        answer: "Checking payment status.".into(),
        suggestions: Vec::new(),
    };
    assert_eq!(
        classify(&mut history, &previous, "Next"),
        Err(Reason::UnsafeTurnContext)
    );
}

#[test]
fn bounded_in_a_single_turn_and_preserves_window_errors() {
    let previous = turns(1);
    let mut history = History::default();
    for i in 0..30 {
        assert!(history.observe(
            &previous[0].request,
            &json!({"type":"tool.call","payload":{"call_id":i.to_string(),"tool":"lookup"}})
        ));
    }
    assert_eq!(history.rows.len(), routing::PRIOR);
    assert!(history.observe(
        &previous[0].request,
        &json!({"type":"model.call.failed","payload":{"error":"context_length_exceeded PRIVATE"}})
    ));
    assert_eq!(
        classify(&mut history, &previous, "Next"),
        Err(Reason::RecentContextWindowError)
    );
    assert!(!serde_json::to_string(&history).unwrap().contains("PRIVATE"));
}

#[test]
fn legacy_tool_list_is_read_once_and_new_events_have_one_durable_copy() {
    let mut router: Router = serde_json::from_value(json!({
        "config":{"alternate":"claude-haiku-5-5","per_turn":true,"context_window":200000,"timeout_ms":5000,"max_tokens":1024},
        "last":{"request":"turn-0","model":"claude-opus-5-6","reason":"backend_error","charged":false},
        "usage":{},"compactions":0,"tool_failed":true,"tools":["legacy_read"]
    })).unwrap();
    let previous = turns(2);
    assert_eq!(
        classify(router.history(), &previous[..1], "Payment"),
        Err(Reason::UnsafeTurnContext)
    );
    assert!(router.tools.is_empty());
    router.tool_failed = false;
    let mut router: Router =
        serde_json::from_str(&serde_json::to_string(&router).unwrap()).unwrap();
    let prompt = classify(router.history(), &previous, "Continue").unwrap();
    assert_eq!(prompt["signals"]["recent_tools"], json!(["legacy_read"]));
    assert_eq!(prompt["signals"]["recent_tool_errors"], 1);
    assert_eq!(
        classify(router.history(), &previous, "Payment"),
        Err(Reason::UnsafeTurnContext)
    );
    let request = &previous[1].request;
    let call = json!({"type":"tool.call","payload":{"call_id":"SECRET","tool":"current_read"}});
    router.observe(request, &call);
    router.observe(request, &call);
    assert_eq!(
        serde_json::to_string(&router)
            .unwrap()
            .matches("current_read")
            .count(),
        1
    );
    assert!(!router.tool_failed);
    router.observe(
        request,
        &json!({"type":"tool.call","payload":{"call_id":"SECRET","tool":"renamed"}}),
    );
    assert!(router.tool_failed);
}

#[test]
fn context_overflow_survives_later_success_in_both_event_formats() {
    let previous = turns(2);
    for event in [
        json!({"type":"model.call.completed","payload":{"status":"model_context_window_exceeded"}}),
        json!({"type":"model.call.failed","payload":{"error":"Responses input exceeded the model context window"}}),
    ] {
        let mut history = History::default();
        assert!(history.observe(&previous[0].request, &event));
        assert!(history.observe(
            &previous[1].request,
            &json!({"type":"model.call.completed","payload":{"status":"completed"}})
        ));
        assert_eq!(
            classify(&mut history, &previous, "Next"),
            Err(Reason::RecentContextWindowError)
        );
    }
}

#[test]
fn tool_round_text_and_native_result_shapes_keep_only_the_flags() {
    let previous = turns(2);
    let request = &previous[0].request;
    for result in [
        json!({"text":"SECRET sign in failed"}),
        json!({"content_blocks":[{"text":"SECRET sign"},{"text":"in failed"}]}),
        json!([{"text":"SECRET sign"},{"text":"in failed"}]),
        json!("SECRET sign in failed"),
    ] {
        let mut history = History::default();
        assert!(!history.observe(request, &json!({"type":"tool.result","payload":{"call_id":"x","result":result,"status":"failed"}})));
        assert!(!serde_json::to_string(&history).unwrap().contains("SECRET"));
        assert_eq!(
            classify(&mut history, &previous, "Next"),
            Err(Reason::UnsafeTurnContext)
        );
    }
    let mut history = History::default();
    for (call_index, status) in [(1, "tool_use"), (2, "end_turn")] {
        history.observe(request,&json!({"type":"model.call.completed","payload":{"call_index":call_index,"status":status}}));
        history.observe(request,&json!({"type":"assistant.message","payload":{"model_call_index":call_index,"phase":null,"text":"SECRET login"}}));
    }
    assert_eq!(history.rows.len(), 1);
    assert_eq!(
        classify(&mut history, &previous, "Next").unwrap()["signals"]["auth_flow"],
        true
    );
    assert!(!serde_json::to_string(&history).unwrap().contains("SECRET"));
}

#[test]
fn partial_tool_previews_keep_the_base_across_duplicate_delivery_and_restart() {
    let previous = turns(2);
    for marker in ["truncated", "structured_result_truncated"] {
        let mut history = History::default();
        let mut event = json!({"type":"tool.result","payload":{"call_id":"same","status":"completed","result":"SECRET partial"}});
        event["payload"][marker] = json!(true);
        assert!(history.observe(&previous[0].request, &event));
        event["payload"][marker] = json!(false);
        assert!(history.observe(&previous[0].request, &event));
        let sql = serde_json::to_string(&history).unwrap();
        assert!(!sql.contains("SECRET"));
        let mut saved: History = serde_json::from_str(&sql).unwrap();
        assert_eq!(saved.rows.len(), 1);
        assert_eq!(
            classify(&mut saved, &previous, "Next"),
            Err(Reason::IncompleteContext)
        );
    }
}
