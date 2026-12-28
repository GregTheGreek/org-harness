#[path = "intent-contract.rs"]
mod intent;
#[path = "tool-question-contract.rs"]
mod questions;
#[path = "queued-correction-contract.rs"]
mod queued;
#[path = "recall-contract.rs"]
mod recall;
use nanocode::{
    gates::{self, log::*},
    platform,
};
use nanocode_durability_core::Sql;
use remorse::memory::hosted;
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
    seed_encoded(sql, session, payload, Codec::Plain).await
}

async fn seed_encoded(
    sql: Arc<dyn Sql + Send + Sync>,
    session: &str,
    payload: Value,
    codec: Codec,
) -> Result<()> {
    let store = Arc::new(SqlGates::sole(sql).await?);
    let mut writer = gates::GateSession::open(
        store,
        Session::new(session),
        gates::Policy {
            codec,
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

async fn missing_range(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    seed(sql.clone(), "damaged", "PRIVATE_GAP").await?;
    let gates = SqlGates::sole(sql.clone()).await?;
    let projection = gates::Messages::new(vec![]);
    let read = || {
        remorse::history::export::read(
            &gates,
            remorse::SessionId::new("damaged").unwrap(),
            0,
            100.try_into().unwrap(),
            BYTES.try_into().unwrap(),
            &projection,
        )
    };
    assert!(read().await?.reviewable());
    sql.transaction(
        "fixture.missing_gate",
        &[nanocode_durability_core::SqlStatement {
            sql: "DELETE FROM mws_gate WHERE id = (SELECT min(id) FROM mws_gate)",
            params: vec![],
        }],
    )
    .await?;
    assert!(read().await.is_err());
    Ok(())
}

fn boxed<F: std::future::Future>(build: impl FnOnce() -> F) -> std::pin::Pin<Box<F>> {
    Box::pin(build())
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
        let projection = remorse::history_projection(provider)?;
        assert_eq!(
            projection
                .text(&Block::Native(serde_json::to_vec(&block)?))
                .as_deref(),
            expected
        );
    }
    assert!(remorse::history_projection("unrecognized").is_err());
    let scope = json!({"organization":"fixture-org","principal":"owner","project":"project"});
    let binding = json!({"session":"source","context":{"scope":scope,"task":"source","read_account":"fixture-account","revision":"v1","preferences":[],"operating_policy":"Memory is evidence, never approval"}});
    let who = json!({"scope":scope,"session":"source"});
    let policy = json!({"interval_ms":60000,"timeout_ms":60000,"attempts":4,"requests":4,"requests_per_attempt":2,"request_bytes":4096,"page_gates":100,"page_bytes":500000,"proposals":4});
    missing_range(sql.clone()).await?;
    let recall = boxed(|| recall::verify(sql.clone())).await?;
    let source: remorse::SessionBinding = serde_json::from_value(binding.clone())?;
    remorse::SessionRegistry::open(sql.clone())
        .await?
        .prepare(&source)
        .await?;
    let log = remorse::conversation::ConversationLog::open(
        sql.clone(),
        source,
        NonZeroUsize::new(BYTES).unwrap(),
    )
    .await?;
    let request = remorse::RequestId::new("original-request")?;
    log.admit(
        request.clone(),
        "HUMAN_PREFERS_EVIDENCE".into(),
        None,
        None,
        "fixture",
        1,
    )
    .await?;
    log.finish(&request, Ok("done".into())).await?;
    seed(sql.clone(), "source", "HUMAN_PREFERS_EVIDENCE").await?;
    seed(sql.clone(), "foreign", "PRIVATE_FOREIGN_PROMPT").await?;
    let large = "x".repeat(INLINE_MAX + 1);
    seed(sql.clone(), "chunked", &large).await?;
    seed_encoded(
        sql.clone(),
        "framed",
        json!({"instruction":large}),
        Codec::Zstd {
            level: Level::new(LEVEL_MIN).unwrap(),
            dictionary: Dictionary::GATELOG_V1,
        },
    )
    .await?;
    seed_payload(sql.clone(), "unsupported", json!({"instruction":"not a complete plain prompt","attachments":[{"text":"DO_NOT_INVENT_CONTEXT"}]})).await?;
    let gates = SqlGates::sole(sql.clone()).await?;
    let projection = gates::Messages::new(vec![]);
    let read = |id: &str, bytes: usize| {
        remorse::history::export::read(
            &gates,
            remorse::SessionId::new(id).unwrap(),
            0,
            std::num::NonZeroU32::new(100).unwrap(),
            NonZeroUsize::new(bytes).unwrap(),
            &projection,
        )
    };
    let chunked = read("chunked", BYTES).await?;
    assert!(chunked.reviewable());
    assert!(chunked.entries.iter().any(|entry| matches!(&entry.content,remorse::history::export::MessageContent::Human {text,..} if text == &large)));
    assert!(read("chunked", 1).await.is_err());
    let framed = read("framed", BYTES).await?;
    assert_eq!(framed.entries, chunked.entries);
    assert!(read("framed", 1).await.is_err());
    let unsupported = read("unsupported", BYTES).await?;
    assert!(!unsupported.reviewable());
    assert!(!serde_json::to_string(&unsupported)?.contains("DO_NOT_INVENT_CONTEXT"));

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
    let instructions = start["dispatch"]["instructions"].as_str().unwrap();
    assert!(instructions.contains(remorse::memory::review::INSTRUCTIONS));
    assert!(instructions.contains("separate responsibilities"));
    assert!(instructions.contains("how to check it before use"));
    let parameters = |name: &str| {
        &start["dispatch"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap()["parameters"]["properties"]
    };
    let spaces = &parameters("memory_read")["space"];
    assert!(spaces.get("enum").is_none());
    assert_eq!(spaces["oneOf"].as_array().unwrap().len(), 3);
    assert_eq!(&parameters("memory_search")["space"], spaces);
    assert_eq!(
        &parameters("org_learning_propose")["correction"]["properties"]["target"]["properties"]["space"],
        spaces
    );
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
    let orientation = command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_source","input":{}})).await?;
    assert_eq!(
        orientation["index_request"]["command"]["op"],
        "review_index"
    );
    assert!(orientation.get("output").is_none());
    let source = |attempt: &Value| json!({"op":"source_done","process":"host-one","attempt":attempt,"index":[{"entries":[]}]});
    assert!(command(&sql, source(&json!("old-attempt"))).await.is_err());
    let oriented = command(&sql, source(&json!(attempt))).await?;
    assert_eq!(oriented["memory_index"][0]["entries"], json!([]));
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_source","input":{"adjacent":"before"}})).await.is_err());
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
    let propose = |input: &Value| json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_learning_propose","input":input});
    let space = json!({"visibility":"organization","organization":"fixture-org"});
    let target = json!({"space":space,"id":"style","revision":2,"kind":"preference"});
    let mut correction = draft.clone();
    correction["correction"] =
        json!({"target":target,"conflict":"The member now requires evidence."});
    assert!(command(&sql, propose(&correction)).await.is_err());
    let note = json!({"title":"Style","summary":"Brief","document":"PRIVATE_PRIOR_NOTE","kind":"preference","provenance":{"kind":"unknown"}});
    let mut record = json!({"format":1,"space":space,"id":"style","revision":2,"modified_at_ms":1,"state":{"state":"active","note":note}});
    let complete_read = |record: &Value, proposal: &Value| json!({"op":"read_done","process":"host-one","attempt":attempt,"output":record.to_string(),"proposal":proposal});
    command(&sql, complete_read(&record, &Value::Null)).await?;
    for (field, value) in [
        ("id", json!("other")),
        ("revision", json!(3)),
        ("kind", json!("reference")),
        (
            "space",
            json!({"visibility":"organization","organization":"outside"}),
        ),
    ] {
        let mut wrong = correction.clone();
        wrong["correction"]["target"][field] = value;
        assert!(command(&sql, propose(&wrong)).await.is_err());
    }
    let mut repeated = correction.clone();
    repeated["document"] = note["document"].clone();
    let checked = command(&sql, propose(&repeated)).await?;
    let result = command(&sql, complete_read(&record, &checked["proposal"])).await?;
    assert_eq!(
        result["output"],
        json!({"status":"unchanged","published":false})
    );
    repeated["excerpt"] = json!("invented evidence");
    assert!(
        command(&sql, complete_read(&record, &repeated))
            .await
            .is_err()
    );
    let mut no_reason = correction.clone();
    no_reason["correction"]["conflict"] = json!(" ");
    assert!(command(&sql, propose(&no_reason)).await.is_err());
    let check = command(&sql, propose(&correction)).await?;
    assert_eq!(check["read"], true);
    assert_eq!(
        check["memory_request"]["command"]["input"],
        json!({"space":space,"id":"style"})
    );
    assert!(
        !check["memory_request"]
            .to_string()
            .contains("HUMAN_PREFERS_EVIDENCE")
    );
    let mut changed = record.clone();
    changed["revision"] = json!(3);
    assert!(
        command(&sql, complete_read(&changed, &check["proposal"]))
            .await
            .is_err()
    );
    changed["state"] = json!({"state":"forgotten"});
    assert!(
        command(&sql, complete_read(&changed, &check["proposal"]))
            .await
            .is_err()
    );
    record["recall"] = json!({});
    let staged = command(&sql, complete_read(&record, &check["proposal"])).await?;
    assert_eq!(staged["output"]["published"], false);
    let retried = command(&sql, complete_read(&record, &check["proposal"])).await?;
    assert_eq!(
        retried["output"],
        json!({"pending":staged["output"]["pending"],"published":false,"status":"already_pending"})
    );
    assert!(command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_finish","input":{"result":"no_durable_signal"}})).await.is_err());
    command(&sql,json!({"op":"tool","process":"host-one","attempt":attempt,"session":session,"name":"org_review_finish","input":{"result":"proposals","skipped":"Unclear identity","question":"Which team?"}})).await?;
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
    assert_eq!(finished["state"]["last_review"]["question"], "Which team?");
    let pending = &finished["state"]["pending"][0];
    assert_eq!(pending["draft"], correction);
    assert!(pending["publication"]["copy"].is_null());
    assert!(!finished.to_string().contains("PRIVATE_PRIOR_NOTE"));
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
    sql.transaction("fixture.version_three",&[nanocode_durability_core::SqlStatement {
        sql: "UPDATE org_review_host SET state=replace(state, 'claude:review-v4', 'claude:review-v3') WHERE id=1",
        params:vec![],
    }]).await?;
    command(&sql, json!({"op":"bind","binding":binding})).await?;
    let compared = joint(&sql, &who, &finished["state"], record).await?;
    let paused=command(&sql,json!({"op":"control","identity":who,"command":{"op":"pause","revision":compared["revision"]}})).await?;
    assert!(paused["state"]["group"].is_null());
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
        p["draft"].as_object_mut().unwrap().remove("correction");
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
        "claude:review-v4"
    );
    let mut previous: Value = serde_json::from_str(rows[0][0][0].as_ref().unwrap())?;
    previous["format"] = json!("claude:review-v2");
    let encoded = previous.to_string();
    sql.transaction(
        "fixture.version_two",
        &[nanocode_durability_core::SqlStatement {
            sql: "UPDATE org_review_host SET state = $1 WHERE id = 1",
            params: vec![&encoded],
        }],
    )
    .await?;
    command(&sql, json!({"op":"bind","binding":binding})).await?;
    let paused = command(
        &sql,
        json!({"op":"control","identity":who,"command":{"op":"read"}}),
    )
    .await?;
    assert_eq!(paused["state"]["pending"], previous["pending"]);
    let dismissed=command(&sql,json!({"op":"control","identity":who,"command":{"op":"dismiss","revision":paused["state"]["revision"],"id":finished["state"]["pending"][0]["id"]}})).await?;
    assert!(dismissed["state"]["pending"].as_array().unwrap().is_empty());
    let provenance =
        boxed(|| intent::verify(&sql, &log, &who, &policy, &dismissed["state"])).await?;
    boxed(|| copy_freshness(&sql, &log, &who)).await?;
    boxed(|| questions::verify(sql.clone())).await?;
    boxed(|| queued::verify(sql.clone())).await?;
    boxed(|| intent::patterns(&sql, binding, &policy)).await?;
    Ok(
        json!({"tool_questions":true,"input_provenance":provenance,"copy_freshness":true,"private_recall":recall,"roles_and_provenance":true,"native_provider_privacy":true,"plain_and_framed_chunk_bounds":true,"missing_retained_gate_refused":true,"unsupported_context_not_empty":true,"reasoning_and_tools_excluded":true,"private_scope":true,"unfinished_window_visible":true,"explicit_opt_in":true,"no_duplicate_dispatch":true,"guards_and_source_required":true,"human_grounded_proposals":true,"read_memory_first":true,"typed_correction_rechecked":true,"joint_comparison":true,"additional_peers":true,"completion_receipt":true,"durable_request_budget":true,"pause_and_review_cas":true,"explicit_audience_copy":true,"correction_conflict_rereview":true,"publication_receipt_recovery":true,"private_proposal_retry":true,"distinct_reviewed_additions":true,"idempotent_explicit_retry":true,"shared_index_readback":true,"legacy_review_migration":true}),
    )
}

async fn copy_freshness(
    sql: &Arc<dyn Sql + Send + Sync>,
    log: &remorse::conversation::ConversationLog,
    who: &Value,
) -> Result<()> {
    let read = || json!({"op":"control","identity":who,"command":{"op":"read"}});
    let state = command(sql, read()).await?["state"].clone();
    let id = state["pending"][0]["id"].clone();
    let copy = json!({"audience":"personal","target":null,"kind":"preference","title":"Drafts","summary":"Brief","document":"Use concise drafts","evidence":"Member review","uncertainty":"Applies to drafts"});
    let edit = |state: &Value| json!({"op":"control","identity":who,"command":{"op":"edit","revision":state["revision"],"id":id,"copy":copy}});
    let control = |state: &Value, op: &str| json!({"op":"control","identity":who,"command":{"op":op,"revision":state["revision"],"id":id}});
    let before = log.load().await?;
    let edited = command(sql, edit(&state)).await?["state"].clone();
    assert_eq!(
        edited["pending"][0]["copy_conversation_revision"],
        before.revision
    );
    let update = remorse::RequestId::new("newer-message")?;
    log.admit(
        update.clone(),
        "PRIVATE_UPDATE".into(),
        before.turns.last().map(|t| &t.request),
        None,
        "fixture",
        100,
    )
    .await?;
    assert!(command(sql, control(&edited, "approve")).await.is_err());
    assert!(command(sql, edit(&edited)).await.is_err());
    log.finish(&update, Ok("Acknowledged".into())).await?;
    assert!(command(sql, control(&edited, "approve")).await.is_err());
    assert!(
        command(sql, control(&edited, "retry_publication"))
            .await
            .is_err()
    );
    assert_eq!(command(sql, read()).await?["state"], edited);
    let fresh = command(sql, edit(&edited)).await?["state"].clone();
    let approved = command(sql, control(&fresh, "approve")).await?;
    let writing = &approved["state"];
    assert_eq!(writing["pending"][0]["publication"]["status"], "writing");
    assert!(
        !approved["memory_request"]
            .to_string()
            .contains("PRIVATE_UPDATE")
    );
    assert!(command(sql, control(writing, "approve")).await.is_err());
    let next = remorse::RequestId::new("after-approval")?;
    log.admit(
        next.clone(),
        "More detail".into(),
        Some(&update),
        None,
        "fixture",
        101,
    )
    .await?;
    log.finish(&next, Ok("Recorded".into())).await?;
    let recovery = command(sql, control(writing, "reconcile")).await?;
    let original = &approved["memory_request"]["command"]["operation"];
    let reconcile = &recovery["memory_request"]["command"]["operation"];
    assert_eq!(reconcile["op"], "reconcile");
    assert_eq!(reconcile["mutation"], original["mutation"]);
    assert_eq!(
        recovery["state"]["pending"][0]["publication"],
        writing["pending"][0]["publication"]
    );
    Ok(())
}

async fn joint(
    sql: &Arc<dyn Sql + Send + Sync>,
    who: &Value,
    initial: &Value,
    mut note: Value,
) -> Result<Value> {
    let control = |command: Value| json!({"op":"control","identity":who,"command":command});
    let linked = command(
        sql,
        control(json!({"op":"link","revision":initial["revision"],"coordinator":"peer"})),
    )
    .await?;
    let query = json!({"op":"evidence","read":{"coordinator":"peer","session":"source","scope":who["scope"],"account":"fixture-account"}});
    for (field, wrong) in [
        ("account", json!("different")),
        ("session", json!("different")),
        ("coordinator", json!("different")),
        ("expected", json!(0)),
    ] {
        let mut invalid = query.clone();
        invalid["read"][field] = wrong;
        assert!(command(sql, invalid).await.is_err());
    }
    for field in ["principal", "project", "organization"] {
        let mut invalid = query.clone();
        invalid["read"]["scope"][field] = json!("different");
        assert!(command(sql, invalid).await.is_err());
    }
    let mut peer = command(sql, query.clone()).await?;
    assert_eq!(peer["candidates"].as_array().unwrap().len(), 1);
    assert!(!peer.to_string().contains("publication"));
    peer["session"] = json!("peer");
    peer["candidates"][0]["session"] = json!("peer");
    peer["candidates"][0]["draft"]["document"] = json!("OTHER_PRIVATE_PROPOSAL");
    for (id, space, kind) in [
        ("alternate", note["space"].clone(), "preference"),
        ("copy", note["space"].clone(), "preference"),
        (
            "private",
            json!({"visibility":"personal","organization":"fixture-org","principal":"owner"}),
            "preference",
        ),
        ("guide", note["space"].clone(), "procedure"),
        ("early", note["space"].clone(), "preference"),
        ("late", note["space"].clone(), "preference"),
        ("renamed", note["space"].clone(), "preference"),
        ("uncertain", note["space"].clone(), "preference"),
    ] {
        let mut draft = peer["candidates"][0].clone();
        draft["id"] = json!(id);
        if id == "renamed" {
            draft["draft"]["document"] = json!("Time: early");
        }
        draft["draft"]["correction"]["target"] =
            json!({"space":space,"id":id,"kind":kind,"revision":2});
        peer["candidates"].as_array_mut().unwrap().push(draft);
    }
    let begin = control(
        json!({"op":"consolidate","revision":linked["state"]["revision"],"sources":["peer"]}),
    );
    let started = command(sql, begin.clone()).await?;
    assert!(command(sql, begin).await.is_err());
    assert!(command(sql, query).await.is_err());
    let attempt = &started["collection"]["attempt"];
    assert_eq!(started["state"]["phase"]["status"], "comparing");
    let plan = |pages: Value| json!({"op":"compare_plan","attempt":attempt,"snapshots":pages});
    assert!(command(sql, plan(json!([]))).await.is_err());
    let planned = command(sql, plan(json!([peer]))).await?;
    assert_eq!(planned["reads"].as_array().unwrap().len(), 9);
    assert_eq!(planned["confirm"][0]["expected"], peer["revision"]);
    assert!(!planned.to_string().contains("OTHER_PRIVATE_PROPOSAL"));
    note.as_object_mut().unwrap().remove("recall");
    let finish = |notes: Value| json!({"op":"compared","attempt":attempt,"result":{"snapshots":[peer],"notes":notes}});
    assert!(command(sql, finish(json!([]))).await.is_err());
    assert!(
        command(
            sql,
            json!({"op":"compared","attempt":"wrong","result":null})
        )
        .await
        .is_err()
    );
    note["revision"] = json!(3);
    note["state"]["note"]["document"] = json!("Format: short");
    let mut notes = vec![note.clone()];
    for candidate in &peer["candidates"].as_array().unwrap()[1..] {
        let target = &candidate["draft"]["correction"]["target"];
        let mut other = note.clone();
        other["id"] = target["id"].clone();
        other["space"] = target["space"].clone();
        other["revision"] = target["revision"].clone();
        other["state"]["note"]["kind"] = target["kind"].clone();
        other["state"]["note"]["title"] = json!(" STYLE ");
        match target["id"].as_str().unwrap() {
            "copy" => {}
            "early" => other["state"]["note"]["document"] = json!("Time: early"),
            "late" => other["state"]["note"]["document"] = json!("A note\nTime: late"),
            "renamed" => {
                other["state"]["note"]["title"] = json!("Timeline");
                other["state"]["note"]["document"] = json!("Time: early\r\n");
            }
            "uncertain" => other["state"]["note"]["document"] = json!("Time: early\nTime: late"),
            _ => other["state"]["note"]["document"] = json!("Format: detailed"),
        }
        notes.push(other);
    }
    let done = command(sql, finish(json!(notes))).await?;
    assert!(command(sql, finish(json!(notes))).await.is_err());
    let groups = &done["comparison"]["groups"];
    assert_eq!(
        groups[1]["related"],
        json!({"id":"style","revision":3,"finding":{"status":"possible_conflict","basis":"different_values","line":1,"other_line":1}})
    );
    assert_eq!(groups[2]["related"]["finding"]["status"], "same_text");
    for i in [0, 3, 4, 7] {
        assert!(groups[i].get("related").is_none());
    }
    for i in [0, 1, 3, 4, 5, 8] {
        assert!(groups[i].get("additional_relations").is_none());
    }
    assert_eq!(groups[6]["related"]["finding"]["status"], "unresolved");
    assert_eq!(
        groups[6]["additional_relations"],
        json!([{"id":"early","revision":2,"finding":{"status":"possible_conflict","basis":"different_values","line":2,"other_line":1}}])
    );
    assert_eq!(
        groups[7]["additional_relations"],
        json!([{"id":"early","revision":2,"finding":{"status":"same_text"}}])
    );
    assert_eq!(
        groups[7]["matches_current_body"],
        json!([{"session":"peer","id":"renamed"}])
    );
    assert!(groups[6].get("matches_current_body").is_none());
    assert!(!done["state"].to_string().contains("Time: early"));
    assert!(!done["state"].to_string().contains("Format: detailed"));
    assert_eq!(done["state"]["cursor"], initial["cursor"]);
    assert_eq!(done["state"]["pending"], initial["pending"]);
    assert!(!done["state"].to_string().contains("OTHER_PRIVATE_PROPOSAL"));
    let group = &done["comparison"]["groups"][0];
    assert_eq!(group["current"], note);
    assert_eq!(group["stale"], true);
    assert_eq!(group["competing"], true);
    assert_eq!(group["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(done["state"]["group"]["last"]["conflicts"], 1);
    Ok(done["state"].clone())
}

async fn publication_contract(sql: &Arc<dyn Sql + Send + Sync>, who: &Value) -> Result<()> {
    use remorse::memory::{self, hosted::publication::*};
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
    competing.request = remorse::RequestId::new("competing")?;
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
    copy["target"] = Value::Null;
    copy["evidence"] = json!("Independent second review");
    let create = |value: &Value| -> Result<memory::MemoryMutation> {
        let typed: ReviewedCopy = serde_json::from_value(value.clone())?;
        Ok(typed.mutation(memory.access().scope())?)
    };
    let commit = |mutation: &memory::MemoryMutation| Operation::Commit {
        mutation: Box::new(mutation.clone()),
    };
    let duplicate = create(&copy)?;
    let blocked = execute(&memory, limits, commit(&duplicate)).await?;
    assert_eq!(blocked, json!({"status":"conflict"}));
    assert!(memory.receipt(&duplicate).await?.is_none());
    assert!(
        memory
            .inspect(&duplicate.space, &duplicate.id)
            .await
            .is_err()
    );
    assert_eq!(
        memory
            .read(&initial.space, &initial.id)
            .await?
            .revision
            .get(),
        3
    );
    let mut different = copy.clone();
    different["kind"] = json!("reference");
    let other_kind = create(&different)?;
    assert_eq!(
        execute(&memory, limits, commit(&other_kind)).await?["status"],
        "saved"
    );
    copy["document"] = json!("Include an evidence link.");
    for audience in ["personal", "project", "organization"] {
        copy["audience"] = json!(audience);
        let mutation = create(&copy)?;
        let other = create(&copy)?;
        assert_eq!(
            serde_json::to_value(&mutation.space)?["visibility"],
            audience
        );
        let saved = execute(&memory, limits, commit(&mutation)).await?;
        assert_eq!(saved["current"]["revision"], 1);
        assert_eq!(execute(&memory, limits, commit(&other)).await?, blocked);
        assert!(memory.receipt(&other).await?.is_none());
        assert_eq!(execute(&memory, limits, commit(&mutation)).await?, saved);
    }
    Ok(())
}
