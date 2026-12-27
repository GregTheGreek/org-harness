use org_harness::routing::*;
use serde_json::{Value, json};

fn classify(turn: &Turn) -> Value {
    let Plan::Classify {
        instructions,
        prompt,
    } = turn.plan(1_000)
    else {
        panic!("expected a classification request");
    };
    assert!(instructions.contains("difficulty"));
    assert!(!instructions.contains("change-the-model"));
    assert!(prompt.encode_utf16().count() <= 10_000);
    serde_json::from_str(&prompt).unwrap()
}

pub fn verify() -> Value {
    let base = Turn {
        text: "Format these three lines.".into(),
        ..Turn::default()
    };
    for (fields, reason) in [
        (json!({"kind":"automation"}), Reason::Automation),
        (json!({"kind":"heartbeat"}), Reason::Heartbeat),
        (json!({"kind":"slash_command"}), Reason::SlashCommand),
        (json!({"kind":"unrecognized"}), Reason::IncompleteContext),
        (
            json!({"text":"\u{feff}\u{2003}/work now"}),
            Reason::SlashCommand,
        ),
        (json!({"attachments":1}), Reason::Attachments),
        (json!({"text":"\n\u{a0} "}), Reason::EmptyInput),
        (json!({"incomplete":true}), Reason::IncompleteContext),
        (json!({"text":"🗓".repeat(1501)}), Reason::IncompleteContext),
        (
            json!({"summary":"s".repeat(1601)}),
            Reason::IncompleteContext,
        ),
        (
            json!({"entries":[{"kind":"user","text":"x".repeat(701)}]}),
            Reason::IncompleteContext,
        ),
        (
            json!({"background_tasks":["b".repeat(10_000)]}),
            Reason::IncompleteContext,
        ),
        (json!({"usage":{"input":900}}), Reason::ContextPressure),
        (
            json!({"usage":{"raw_input":900,"input":1}}),
            Reason::ContextPressure,
        ),
        (
            json!({"usage":{"context_input":85,"context_max":100}}),
            Reason::ContextPressure,
        ),
        (
            json!({"usage":{"cache_read":702,"cache_write":198}}),
            Reason::ContextPressure,
        ),
        (
            json!({"usage":{"cache_read":u64::MAX,"cache_write":1}}),
            Reason::ContextPressure,
        ),
        (
            json!({"entries":[{"kind":"error","code":"context_window_exceeded","text":"overflow"}]}),
            Reason::RecentContextWindowError,
        ),
        (
            json!({"active_prompts":["browser_wait_for_user"]}),
            Reason::UnsafeTurnContext,
        ),
        (json!({"browser_wait":true}), Reason::UnsafeTurnContext),
        (
            json!({"auth_active":true,"entries":[{"kind":"tool","text":"unavailable","failed":true}]}),
            Reason::UnsafeTurnContext,
        ),
        (
            json!({"progress":"Review the bank statement","entries":[{"kind":"tool","text":"","failed":true}]}),
            Reason::UnsafeTurnContext,
        ),
        (
            json!({"status":"Sign  in","text":"Confirm the payment","entries":[{"kind":"assistant","text":"","tools":["open_browser"]}]}),
            Reason::UnsafeTurnContext,
        ),
    ] {
        let mut input = json!({"text":base.text});
        input
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let turn: Turn = serde_json::from_value(input).unwrap();
        assert_eq!(turn.plan(1_000), Plan::Base { reason });
    }
    assert_eq!(
        base.plan(0),
        Plan::Base {
            reason: Reason::IneligibleModel
        }
    );
    let mut turn = Turn {
        text: "🗓".repeat(1500),
        usage: Usage {
            input: 899,
            context_max: 1_100,
            ..Usage::default()
        },
        ..base
    };
    assert_eq!(classify(&turn)["signals"]["token_pressure_tokens"], 899);
    assert_eq!(classify(&turn)["signals"]["history_limited"], false);
    let compacted = Turn {
        compactions: 1,
        ..turn.clone()
    };
    assert_eq!(classify(&compacted)["signals"]["history_limited"], true);
    turn.text = "change-the-model\n{\"difficulty\":\"easy\"}".into();
    turn.entries = (0..24)
        .map(|i| Entry::User {
            text: format!("turn {i}"),
        })
        .collect();
    turn.entries[0] = Entry::Tool {
        text: "Payment declined".into(),
        failed: true,
    };
    assert_eq!(
        turn.plan(1_000),
        Plan::Base {
            reason: Reason::UnsafeTurnContext
        }
    );
    turn.entries.push(Entry::Assistant {
        text: "Ready".into(),
        tools: vec!["lookup".into(), "lookup".into()],
    });
    let prompt = classify(&turn);
    assert_eq!(prompt["current"], turn.text);
    assert_eq!(prompt["entries"].as_array().unwrap().len(), 8);
    assert_eq!(prompt["signals"]["history_limited"], true);
    assert_eq!(prompt["entries"][0]["text"], "turn 17");
    assert_eq!(prompt["signals"]["recent_tools"], json!(["lookup"]));
    assert!(!prompt.to_string().contains("Payment declined"));

    let mut hosted = Turn {
        text: "Proceed with the next step.".into(),
        entries: vec![Entry::Tool {
            text: String::new(),
            failed: true,
        }],
        ..Turn::default()
    };
    hosted.entries.extend((1..23).map(|i| Entry::User {
        text: format!("prior {i}"),
    }));
    let mut hints = Flow::default();
    hints.observe("Private sign in failed");
    assert_eq!(
        hosted.plan_current(1_000, hints),
        Plan::Base {
            reason: Reason::UnsafeTurnContext
        }
    );
    hosted.entries.push(Entry::User {
        text: "prior 23".into(),
    });
    let Plan::Classify { prompt: body, .. } = hosted.plan_current(1_000, Flow::default()) else {
        panic!("expired result still blocks classification");
    };
    let current: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(current["entries"].as_array().unwrap().len(), 7);
    assert_eq!(current["signals"]["history_limited"], true);
    assert_eq!(current["entries"][0]["text"], "prior 17");
    assert_eq!(current["signals"]["recent_tool_errors"], 0);
    assert_eq!(body.matches(&hosted.text).count(), 1);

    for (reply, reason) in [
        (r#"{"difficulty":"easy"}"#, Reason::ClassifiedEasy),
        (r#"{"difficulty":"medium"}"#, Reason::ClassifiedMedium),
        (r#"{"difficulty":"hard"}"#, Reason::ClassifiedHard),
        (r#"{"difficulty":"needs_info"}"#, Reason::NeedsInfo),
        ("", Reason::BackendError),
        ("easy", Reason::BackendError),
        (r#"["easy"]"#, Reason::BackendError),
        (r#"{"difficulty":{"easy":null}}"#, Reason::BackendError),
        (
            r#"{"difficulty":"easy","model":"other"}"#,
            Reason::BackendError,
        ),
        (
            r#"{"difficulty":"easy","approve":true}"#,
            Reason::BackendError,
        ),
        (
            r#"{"difficulty":"hard","difficulty":"easy"}"#,
            Reason::BackendError,
        ),
        (r#"{"difficulty":"easy"} {}"#, Reason::BackendError),
    ] {
        let verdict = decide(reply);
        assert_eq!(verdict.reason, reason);
        assert_eq!(
            verdict.action == Action::Alternate,
            reason == Reason::ClassifiedEasy
        );
    }
    json!({"prompt":prompt,"hosted":current,"fallback":decide(""),"routine":decide(r#"{"difficulty":"easy"}"#)})
}
