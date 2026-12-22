use nanocode::{
    gates::{self, log::*},
    platform,
};
use nanocode_durability_core::Sql;
use org_harness::memory::hosted;
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const BYTES: usize = 1_000_000;
async fn command(sql: &Arc<dyn Sql + Send + Sync>, input: Value) -> Result<Value> {
    Ok(hosted::execute(
        sql.clone(),
        NonZeroUsize::new(BYTES).unwrap(),
        NonZeroUsize::new(BYTES).unwrap(),
        "claude",
        &gates::Messages::new(vec![]),
        serde_json::from_value(input)?,
    )
    .await?)
}
async fn seed(sql: Arc<dyn Sql + Send + Sync>, session: &str, prompt: &str) -> Result<()> {
    seed_payload(sql, session, json!({"instruction":prompt})).await
}
async fn seed_payload(
    sql: Arc<dyn Sql + Send + Sync>,
    session: &str,
    payload: Value,
) -> Result<()> {
    let store = Arc::new(SqlGates::sole(sql).await?);
    let mut writer = gates::GateSession::open(
        store,
        Session::new(session),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    let turn = "original-request";
    let mut framed = vec![];
    put_var(&mut framed, turn.len() as u64);
    framed.extend_from_slice(turn.as_bytes());
    put_var(&mut framed, 0);
    put_var(&mut framed, 0);
    put_var(&mut framed, 2);
    framed.extend_from_slice(b"{}");
    framed.extend_from_slice(&serde_json::to_vec(&payload)?);
    writer.input(InputClass::Prompt, gates::prompt_id(turn), &framed)?;
    writer.ack().await?;
    writer
        .output(
            1,
            vec![
                Block::Thinking {
                    text: "DO_NOT_EXPORT_REASONING".into(),
                    signature: vec![],
                },
                Block::Redacted(b"DO_NOT_EXPORT_REDACTED".to_vec()),
                Block::Text("ASSISTANT_IS_NOT_HUMAN".into()),
                Block::ToolUse {
                    id: "fixture".into(),
                    tool: 0,
                    input: b"DO_NOT_EXPORT_TOOL_INPUT".to_vec(),
                },
            ],
            1,
            true,
        )
        .await?;
    writer.reply(Outcome::Completed).await?;
    writer.published()?;
    Ok(())
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    for (provider, block, expected) in [
        (
            "codex",
            json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"VISIBLE"}]}),
            Some("VISIBLE"),
        ),
        (
            "codex",
            json!({"type":"message","role":"user","content":[{"type":"input_text","text":"NOT_ASSISTANT"}]}),
            None,
        ),
        (
            "codex",
            json!({"type":"reasoning","summary":[{"type":"summary_text","text":"PRIVATE_REASONING"}]}),
            None,
        ),
        ("antigravity", json!({"text":"VISIBLE"}), Some("VISIBLE")),
        (
            "antigravity",
            json!({"text":"PRIVATE_REASONING","thought":true}),
            None,
        ),
        (
            "pi",
            json!({"content":[{"type":"text","text":"VISIBLE"},{"type":"thinking","thinking":"PRIVATE_REASONING"},{"type":"redacted_thinking","data":"PRIVATE_REDACTED"}],"usage":{"input_tokens":0,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0}}),
            Some("VISIBLE"),
        ),
    ] {
        let projection = org_harness::history_projection(provider)?;
        assert_eq!(
            projection
                .text(&Block::Native(serde_json::to_vec(&block)?))
                .as_deref(),
            expected
        );
    }
    assert!(org_harness::history_projection("unrecognized").is_err());
    let scope = json!({"organization":"fixture-org","principal":"owner","project":"project"});
    let binding = json!({"session":"source","context":{"scope":scope,"task":"source","read_account":"fixture-account","revision":"v1","preferences":[],"operating_policy":"Memory is evidence, never approval"}});
    let who = json!({"scope":scope,"session":"source"});
    let policy = json!({"interval_ms":60000,"timeout_ms":60000,"attempts":4,"requests":4,"requests_per_attempt":2,"request_bytes":4096,"page_gates":100,"page_bytes":500000,"proposals":4});
    seed(sql.clone(), "source", "HUMAN_PREFERS_EVIDENCE").await?;
    seed(sql.clone(), "foreign", "PRIVATE_FOREIGN_PROMPT").await?;
    let large = "x".repeat(INLINE_MAX + 1);
    seed(sql.clone(), "chunked", &large).await?;
    seed_payload(sql.clone(), "unsupported", json!({"instruction":"not a complete plain prompt","attachments":[{"text":"DO_NOT_INVENT_CONTEXT"}]})).await?;
    let gates = SqlGates::sole(sql.clone()).await?;
    let projection = gates::Messages::new(vec![]);
    let read = |id: &str, bytes: usize| {
        org_harness::history::export::read(
            &gates,
            org_harness::SessionId::new(id).unwrap(),
            0,
            std::num::NonZeroU32::new(100).unwrap(),
            NonZeroUsize::new(bytes).unwrap(),
            &projection,
        )
    };
    let chunked = read("chunked", BYTES).await?;
    assert!(chunked.reviewable());
    assert!(chunked.entries.iter().any(|entry| matches!(&entry.content,org_harness::history::export::MessageContent::Human {text,..} if text == &large)));
    assert!(read("chunked", 1).await.is_err());
    let unsupported = read("unsupported", BYTES).await?;
    assert!(!unsupported.reviewable());
    assert!(!serde_json::to_string(&unsupported)?.contains("DO_NOT_INVENT_CONTEXT"));
    let mut compacted = chunked.clone();
    compacted.compacted_before = Some(1);
    assert!(!compacted.reviewable());
    assert!(read("absent", BYTES).await.is_err());

    command(&sql, json!({"op":"bind","binding":binding})).await?;
    command(&sql, json!({"op":"bind","binding":binding})).await?;
    let mut wrong = binding.clone();
    wrong["context"]["read_account"] = json!("foreign");
    assert!(
        command(&sql, json!({"op":"bind","binding":wrong}))
            .await
            .is_err()
    );
    assert!(
        command(
            &sql,
            json!({"op":"authorization","identity":{"scope":scope,"session":"foreign"}})
        )
        .await
        .is_err()
    );
    assert!(
        command(
            &sql,
            json!({"op":"control","identity":who,"command":{"op":"publish","revision":0}})
        )
        .await
        .is_err()
    );
    let page = command(
        &sql,
        json!({"op":"export","identity":who,"after":0,"gates":100}),
    )
    .await?;
    let serialized = page.to_string();
    for private in [
        "DO_NOT_EXPORT_REASONING",
        "DO_NOT_EXPORT_REDACTED",
        "DO_NOT_EXPORT_TOOL_INPUT",
        "PRIVATE_FOREIGN_PROMPT",
    ] {
        assert!(!serialized.contains(private));
    }
    let human = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["content"]["role"] == "human")
        .unwrap();
    let assistant = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["content"]["role"] == "assistant")
        .unwrap();
    assert_eq!(human["content"]["request"], "original-request");
    assert_eq!(human["content"]["text"], "HUMAN_PREFERS_EVIDENCE");
    assert_eq!(assistant["content"]["text"], "ASSISTANT_IS_NOT_HUMAN");
    assert_eq!(page["ends_at_turn_boundary"], true);
    assert!(command(&sql,json!({"op":"export","identity":who,"after":page["available"].as_u64().unwrap()+1,"gates":1})).await.is_err());
    let partial = command(
        &sql,
        json!({"op":"export","identity":who,"after":0,"gates":1}),
    )
    .await?;
    assert_eq!(partial["ends_at_turn_boundary"], false);
    let enable=command(&sql,json!({"op":"control","identity":who,"command":{"op":"enable","revision":0,"policy":policy}})).await?;
    assert_eq!(enable["state"]["phase"]["status"], "scheduled");
    let start = command(&sql, json!({"op":"alarm","process":"host-one"})).await?;
    let attempt = start["dispatch"]["attempt"].clone();
    let session = start["dispatch"]["session"].clone();
    assert_eq!(
        platform::Uuid::parse_str(session.as_str().unwrap())?.get_version_num(),
        7
    );
    assert_eq!(
        command(&sql, json!({"op":"alarm","process":"host-one"})).await?["dispatch"],
        Value::Null
    );
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_finish","input":{"result":"no_durable_signal"}})).await.is_err());
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":"foreign","name":"org_review_source","input":{}})).await.is_err());
    assert!(command(&sql,json!({"op":"guard","process":"host-one","attempt":attempt,"invocation":{"session_id":session,"root_session_id":"foreign","turn_id":attempt,"event":{"event":"turn_start"}}})).await.is_err());
    assert!(command(&sql,json!({"op":"guard","process":"host-one","attempt":attempt,"invocation":{"session_id":session,"root_session_id":session,"turn_id":attempt,"event":{"event":"before_tool","call_id":"a","name":"actions_send","input":"{}"}}})).await.is_err());
    command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_source","input":{}})).await?;
    let draft = json!({"seq":human["seq"],"entry":human["entry"],"excerpt":"HUMAN_PREFERS_EVIDENCE","title":"Preference","summary":"Prefer evidence","document":"Use evidence","uncertainty":"One historical statement"});
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_learning_propose","input":draft})).await.is_err());
    command(
        &sql,
        json!({"op":"memory_done","process":"host-one","attempt":attempt}),
    )
    .await?;
    let mut forged = draft.clone();
    forged["seq"] = assistant["seq"].clone();
    forged["entry"] = assistant["entry"].clone();
    forged["excerpt"] = json!("ASSISTANT_IS_NOT_HUMAN");
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_learning_propose","input":forged})).await.is_err());
    command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_learning_propose","input":draft})).await?;
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_finish","input":{"result":"no_durable_signal"}})).await.is_err());
    command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_finish","input":{"result":"proposals"}})).await?;
    assert!(
        command(
            &sql,
            json!({"op":"dispatch","process":"host-one","attempt":attempt,"bytes":4097})
        )
        .await
        .is_err()
    );
    command(
        &sql,
        json!({"op":"dispatch","process":"host-one","attempt":attempt,"bytes":4096}),
    )
    .await?;
    command(
        &sql,
        json!({"op":"dispatch","process":"host-one","attempt":attempt,"bytes":1}),
    )
    .await?;
    assert!(
        command(
            &sql,
            json!({"op":"dispatch","process":"host-one","attempt":attempt,"bytes":1})
        )
        .await
        .is_err()
    );
    let finished=command(&sql,json!({"op":"finish","process":"host-one","attempt":attempt,"report":{"request_id":attempt,"status":"completed"}})).await?;
    assert_eq!(finished["state"]["cursor"], page["through"]);
    assert_eq!(finished["state"]["pending"].as_array().unwrap().len(), 1);
    assert_eq!(finished["state"]["requests"], 2);
    assert!(
        command(
            &sql,
            json!({"op":"finish","process":"host-one","attempt":attempt,"report":null})
        )
        .await
        .is_err()
    );
    assert!(
        command(
            &sql,
            json!({"op":"control","identity":who,"command":{"op":"pause","revision":0}})
        )
        .await
        .is_err()
    );
    let paused=command(&sql,json!({"op":"control","identity":who,"command":{"op":"pause","revision":finished["state"]["revision"]}})).await?;
    assert_eq!(paused["state"]["alarm_ms"], Value::Null);
    assert_eq!(
        command(&sql, json!({"op":"alarm","process":"host-two"})).await?["dispatch"],
        Value::Null
    );
    let rows = sql
        .run(
            nanocode_durability_core::SqlAccess::Read,
            "fixture.legacy.read",
            &[nanocode_durability_core::SqlStatement {
                sql: "SELECT state FROM org_review_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    let mut legacy: Value = serde_json::from_str(rows[0][0][0].as_ref().unwrap())?;
    legacy["format"] = json!("claude");
    for p in legacy["pending"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("publication");
    }
    let legacy = serde_json::to_string_pretty(&legacy)?;
    sql.run(
        nanocode_durability_core::SqlAccess::Write,
        "fixture.legacy.write",
        &[nanocode_durability_core::SqlStatement {
            sql: "UPDATE org_review_host SET state = $1 WHERE id = 1",
            params: vec![&legacy],
        }],
    )
    .await?;
    publication_contract(&sql, &who).await?;
    let rows = sql
        .run(
            nanocode_durability_core::SqlAccess::Read,
            "fixture.migrated",
            &[nanocode_durability_core::SqlStatement {
                sql: "SELECT state FROM org_review_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    assert_eq!(
        serde_json::from_str::<Value>(rows[0][0][0].as_ref().unwrap())?["format"],
        "claude:review-v2"
    );
    let paused = command(
        &sql,
        json!({"op":"control","identity":who,"command":{"op":"read"}}),
    )
    .await?;
    let dismissed=command(&sql,json!({"op":"control","identity":who,"command":{"op":"dismiss","revision":paused["state"]["revision"],"id":finished["state"]["pending"][0]["id"]}})).await?;
    assert!(dismissed["state"]["pending"].as_array().unwrap().is_empty());
    Ok(
        json!({"roles_and_provenance":true,"native_provider_privacy":true,"chunked_prompt_and_byte_bounds":true,"unsupported_context_not_empty":true,"reasoning_and_tools_excluded":true,"private_scope":true,"unfinished_window_visible":true,"explicit_opt_in":true,"no_duplicate_dispatch":true,"guards_and_source_required":true,"human_grounded_proposals":true,"read_memory_first":true,"completion_receipt":true,"durable_request_budget":true,"pause_and_review_cas":true,"explicit_audience_copy":true,"correction_conflict_rereview":true,"publication_receipt_recovery":true,"idempotent_explicit_retry":true,"shared_index_readback":true,"legacy_review_migration":true}),
    )
}

async fn publication_contract(sql: &Arc<dyn Sql + Send + Sync>, who: &Value) -> Result<()> {
    use org_harness::memory::{self, hosted::publication::*};
    let scope = serde_json::from_value(who["scope"].clone())?;
    let access = memory::MemoryAccess::personal(scope)
        .with_organization(memory::Access::Write)
        .with_project(memory::Access::Write);
    let memory = memory::MemoryStore::open(sql.clone()).await?.scoped(access);
    let limits = memory::MemoryLimits {
        page_items: 10.try_into()?,
        result_bytes: BYTES.try_into()?,
    };
    let read = || json!({"op":"control","identity":who,"command":{"op":"read"}});
    let state = command(sql, read()).await?["state"].clone();
    let id = state["pending"][0]["id"].clone();
    let control = |revision: Value, op: &str, extra: Value| {
        let mut input = json!({"op":op,"revision":revision,"id":id});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"op":"control","identity":who,"command":input})
    };
    assert!(
        command(
            sql,
            control(state["revision"].clone(), "approve", json!({}))
        )
        .await
        .is_err()
    );
    let mut copy = json!({"audience":"organization","target":null,"kind":"preference","title":"Safe title","summary":"Safe summary","document":"Use concise evidence.","evidence":"Explicit member instruction; no private quotation","uncertainty":"Single observation"});
    let typed: ReviewedCopy = serde_json::from_value(copy.clone())?;
    let initial = typed.mutation(memory.access().scope())?;
    let initial_receipt = memory.commit(&initial).await?;
    copy["target"] = json!({"id":initial.id,"revision":initial_receipt.revision});
    let edit = command(
        sql,
        control(state["revision"].clone(), "edit", json!({"copy":copy})),
    )
    .await?;
    assert!(
        command(
            sql,
            control(state["revision"].clone(), "approve", json!({}))
        )
        .await
        .is_err()
    );
    let approved = command(
        sql,
        control(edit["state"]["revision"].clone(), "approve", json!({})),
    )
    .await?;
    assert!(
        !serde_json::to_string(&approved["memory_request"])?.contains("HUMAN_PREFERS_EVIDENCE")
    );
    assert!(!serde_json::to_string(&approved["memory_request"])?.contains("original-request"));
    for op in ["edit", "dismiss", "approve"] {
        let extra = if op == "edit" {
            json!({"copy":copy})
        } else {
            json!({})
        };
        assert!(
            command(
                sql,
                control(approved["state"]["revision"].clone(), op, extra)
            )
            .await
            .is_err()
        );
    }
    let done = |reply: &Value, outcome: Value| json!({"op":"publication_done","identity":who,"id":id,"request":reply["publication_done"]["request"],"outcome":outcome});
    let reconcile = command(
        sql,
        control(
            approved["state"]["revision"].clone(),
            "reconcile",
            json!({}),
        ),
    )
    .await?;
    let unknown = execute(
        &memory,
        limits,
        serde_json::from_value(reconcile["memory_request"]["command"]["operation"].clone())?,
    )
    .await?;
    assert_eq!(unknown["status"], "unknown");
    command(sql, done(&reconcile, unknown)).await?;
    let mut competing = initial.clone();
    competing.expected = Some(initial_receipt.revision);
    competing.request = org_harness::RequestId::new("competing")?;
    memory.commit(&competing).await?;
    let conflict = execute(
        &memory,
        limits,
        serde_json::from_value(approved["memory_request"]["command"]["operation"].clone())?,
    )
    .await?;
    assert_eq!(conflict["status"], "conflict");
    let conflicted = command(sql, done(&approved, conflict)).await?;
    assert_eq!(
        conflicted["state"]["pending"][0]["publication"]["conflict"],
        true
    );
    assert!(
        command(
            sql,
            control(
                conflicted["state"]["revision"].clone(),
                "approve",
                json!({})
            )
        )
        .await
        .is_err()
    );
    assert_eq!(
        conflicted["state"]["pending"][0]["publication"]["copy"],
        copy
    );
    let current = memory.read(&initial.space, &initial.id).await?;
    copy["target"]["revision"] = json!(current.revision);
    copy["summary"] = json!("Corrected index");
    let edited = command(
        sql,
        control(
            conflicted["state"]["revision"].clone(),
            "edit",
            json!({"copy":copy}),
        ),
    )
    .await?;
    let approved = command(
        sql,
        control(edited["state"]["revision"].clone(), "approve", json!({})),
    )
    .await?;
    let operation = approved["memory_request"]["command"]["operation"].clone();
    let saved = execute(&memory, limits, serde_json::from_value(operation.clone())?).await?;
    assert_eq!(saved["current"]["revision"], 3);
    assert_eq!(
        saved["current"]["state"]["note"]["summary"],
        "Corrected index"
    );
    let mut forged = saved.clone();
    forged["receipt"]["mutation_digest"] = json!("forged");
    assert!(command(sql, done(&approved, forged)).await.is_err());
    let retry = command(
        sql,
        control(
            approved["state"]["revision"].clone(),
            "retry_publication",
            json!({}),
        ),
    )
    .await?;
    assert_eq!(retry["memory_request"]["command"]["operation"], operation);
    assert_eq!(
        execute(&memory, limits, serde_json::from_value(operation)?).await?,
        saved
    );
    let reconcile = command(
        sql,
        control(retry["state"]["revision"].clone(), "reconcile", json!({})),
    )
    .await?;
    let recovered = execute(
        &memory,
        limits,
        serde_json::from_value(reconcile["memory_request"]["command"]["operation"].clone())?,
    )
    .await?;
    assert_eq!(recovered, saved);
    let result = command(sql, done(&reconcile, recovered)).await?;
    assert_eq!(
        result["state"]["pending"][0]["publication"]["status"],
        "saved"
    );
    assert_eq!(
        memory
            .search(&initial.space, "Corrected index", None, limits)
            .await?
            .entries
            .len(),
        1
    );
    let peer =
        memory::MemoryStore::open(sql.clone())
            .await?
            .scoped(memory::MemoryAccess::personal(serde_json::from_value(
                json!({"organization":"fixture-org","principal":"peer","project":"project"}),
            )?));
    let mutation = serde_json::from_value(
        approved["memory_request"]["command"]["operation"]["mutation"].clone(),
    )?;
    assert!(peer.receipt(&mutation).await.is_err());
    for audience in ["personal", "project", "organization"] {
        copy["audience"] = json!(audience);
        copy["target"] = Value::Null;
        let typed: ReviewedCopy = serde_json::from_value(copy.clone())?;
        let mutation = typed.mutation(memory.access().scope())?;
        assert_eq!(
            serde_json::to_value(&mutation.space)?["visibility"],
            audience
        );
        let saved = execute(
            &memory,
            limits,
            Operation::Commit {
                mutation: Box::new(mutation),
            },
        )
        .await?;
        assert_eq!(saved["current"]["revision"], 1);
    }
    Ok(())
}
