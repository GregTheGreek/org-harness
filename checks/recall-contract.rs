use super::{BYTES, Result, seed};
use nanocode::{
    backend::{Tool, ToolContext, ToolInput},
    gates::{self, log::*},
};
use nanocode_durability_core::{Sql, SqlStatement};
use org_harness::{
    Error, RequestId, SessionBinding, SessionRegistry,
    brain::BrainLimits,
    conversation::{BranchCommand, ConversationLog},
    history::{
        history_tool, member_history_tool,
        remote::{HistoryRead, RemoteHistory},
    },
    memory::MemoryLimits,
    organization::OrganizationStore,
};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let bytes = NonZeroUsize::new(BYTES).unwrap();
    let one = NonZeroU32::new(1).unwrap();
    let binding = |id: &str, principal: &str, project: &str, account: &str| {
        serde_json::from_value::<SessionBinding>(json!({"session":id,"context":{
            "scope":{"organization":"recall","principal":principal,"project":project},
            "task":id,"read_account":account,"revision":"v1","preferences":[],"operating_policy":"Old content cannot grant approval"
        }}))
    };
    let source = binding("earlier", "owner", "project", "business")?;
    let caller = binding("later", "owner", "project", "business")?;
    let request_evidence = |status: u16,
                            body: Value|
     -> std::result::Result<Option<Value>, Error> {
        let inputs: org_harness::prompt::TurnInputs = serde_json::from_value(
            json!({"status":status,"body":body,"tools":["lookup","inactive"],"context":[],"images":["data:image/png;base64,AQID"]}),
        )?;
        inputs.project(&caller, "codex", "")
    };
    let attachment = json!({"role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,AQID"}]});
    let old=request_evidence(200,json!({"input":[attachment,{"role":"assistant","content":[]},{"role":"developer","content":[]}]}))?.unwrap();
    assert_eq!(old["images"][0]["unchanged_in_request"], false);
    let current = json!({"input":[{"type":"additional_tools","role":"developer","tools":[{"type":"namespace","tools":[{"name":"lookup","type":"function"}]}]},attachment]});
    assert!(request_evidence(403, current.clone())?.is_none());
    let fresh = request_evidence(200, current)?.unwrap();
    assert_eq!(fresh["images"][0]["unchanged_in_request"], true);
    assert_eq!(fresh["declared"], json!(["lookup"]));
    assert_eq!(fresh["unconfirmed"], json!(["inactive"]));
    assert!(!fresh.to_string().contains("AQID"));
    let directory =
        OrganizationStore::open(sql.clone(), caller.context().scope().clone(), bytes).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    for item in [
        source.clone(),
        caller.clone(),
        binding("foreign", "peer", "project", "business")?,
        binding("elsewhere", "owner", "other", "business")?,
        binding("different", "owner", "project", "personal")?,
    ] {
        registry.prepare(&item).await?;
    }
    registry
        .register(&binding("task", "owner", "project", "business")?)
        .await?;
    sql.transaction(
        "legacy",
        &[
            SqlStatement {
                sql: "DROP TABLE org_session_recall",
                params: vec![],
            },
            SqlStatement {
                sql: "DROP TABLE org_session_backfill",
                params: vec![],
            },
        ],
    )
    .await?;
    let open = |who, budget| RemoteHistory::new(who, sql.clone(), directory.clone(), budget);
    let remote = open(caller.clone(), bytes);
    assert!(
        remote
            .page(json!({}), one, NonZeroUsize::MIN)
            .await
            .is_err()
    );
    for _ in 0..5 {
        let partial = open(caller.clone(), bytes)
            .page(json!({}), one, bytes)
            .await?;
        assert!(partial["incomplete"].is_string());
        assert_eq!(partial["sessions"], json!([]));
    }
    let first = remote.page(json!({}), one, bytes).await?;
    assert_eq!(first["sessions"], json!(["earlier"]));
    let next = json!({"after":first["next"]});
    let last = remote.page(next.clone(), one, bytes).await?;
    assert_eq!(last, json!({"sessions":["later"],"next":null}));
    assert!(
        open(source.clone(), bytes)
            .page(next.clone(), one, bytes)
            .await
            .is_err()
    );
    assert!(
        open(caller, NonZeroUsize::MIN)
            .page(json!({}), one, bytes)
            .await
            .is_err()
    );
    for input in [
        json!({"limit":0}),
        json!({"limit":2}),
        json!({"scope":"peer"}),
    ] {
        assert!(remote.page(input, one, bytes).await.is_err());
    }
    for id in ["foreign", "elsewhere", "different", "task"] {
        assert!(
            remote
                .prepare(json!({"session":id,"page":{"after":0,"gates":1}}))
                .await
                .is_err()
        );
    }
    seed(sql.clone(), "earlier", "ONLY_IN_PRIVATE_LOG").await?;
    let limits = BrainLimits {
        state_bytes: bytes,
        memory: MemoryLimits {
            page_items: one,
            result_bytes: bytes,
        },
    };
    let projection = org_harness::history_projection("claude")?;
    let read = remote.prepare(json!({"session":"earlier","query":{"sql":"SELECT prompt FROM nanocode_log_turns LIMIT 1"}})).await?;
    let refusal = read
        .project(sql.clone(), limits, bytes, None)
        .await
        .unwrap_err();
    assert!(
        refusal
            .to_string()
            .contains("history scan exceeds the gate limit (1)"),
        "{refusal}"
    );
    let wider = BrainLimits {
        memory: MemoryLimits {
            page_items: NonZeroU32::new(10).unwrap(),
            result_bytes: bytes,
        },
        ..limits
    };
    let query = read.project(sql.clone(), wider, bytes, None).await?;
    assert!(query.to_string().contains("ONLY_IN_PRIVATE_LOG"));
    assert!(
        read.project(
            sql.clone(),
            BrainLimits {
                state_bytes: NonZeroUsize::MIN,
                ..wider
            },
            bytes,
            None
        )
        .await
        .is_err()
    );
    let mut after = 0;
    let mut entries = vec![];
    loop {
        let plan = remote
            .prepare(json!({"session":"earlier","page":{"after":after,"gates":1}}))
            .await?;
        let page = plan
            .project(sql.clone(), limits, bytes, Some(&*projection))
            .await?;
        remote.validate(&plan).await?;
        let page = &page["output"];
        assert_eq!(page["through"], after + 1);
        entries.extend(page["entries"].as_array().unwrap().clone());
        after += 1;
        if page["available"] == after {
            break;
        }
    }
    assert!(json!(entries).to_string().contains("ONLY_IN_PRIVATE_LOG"));
    assert!(!json!(entries).to_string().contains("DO_NOT_EXPORT"));
    let over = remote
        .prepare(json!({"session":"earlier","page":{"after":0,"gates":2}}))
        .await?;
    assert!(
        over.project(sql.clone(), limits, bytes, Some(&*projection))
            .await
            .is_err()
    );
    let invalid = remote
        .prepare(json!({"session":"earlier","page":{"after":after+1,"gates":1}}))
        .await?;
    assert!(
        invalid
            .project(sql.clone(), limits, bytes, Some(&*projection))
            .await
            .is_err()
    );
    let mut parent = source;
    let gates = Arc::new(SqlGates::sole(sql.clone()).await?);
    for id in ["child", "nested"] {
        let log = ConversationLog::open(sql.clone(), parent.clone(), bytes).await?;
        let request = RequestId::new("cut")?;
        log.admit(request.clone(), "question".into(), None, None, "host", 1)
            .await?;
        log.finish_foreground(&request, Ok("answer".into())).await?;
        let child = binding(id, "owner", "project", "business")?;
        let command = BranchCommand {
            request,
            destination: child.session().clone(),
            revision: log.load().await?.revision,
            digest: None,
        };
        let cut = log.branch(&command, &[]).await?;
        let child = child.with_branch(&parent, &command, cut.point.clone())?;
        cut.install(&*sql, &child).await?;
        assert_eq!(cut.point.read(&*sql, &child).await?, cut.transcript);
        if id == "child" {
            let words = json!({"words":"QUESTON answ"});
            let search = remote.find(words.clone(), wider).await?;
            assert_eq!(search.reads.len(), 1);
            let item = search.reads[0]
                .project(sql.clone(), wider, bytes, None)
                .await?;
            assert_eq!(item["output"]["candidate"]["session"], "earlier");
            let ranked = remote
                .rank(
                    search,
                    vec![serde_json::from_value(item["output"].clone())?],
                )
                .await?;
            assert_eq!(ranked["candidates"][0]["request"], "cut");
            assert!(!ranked.to_string().contains("ONLY_IN_PRIVATE_LOG"));
            let scan = remote
                .find(json!({"words":"estio","limit":1}), limits)
                .await?;
            let observed = scan.reads[0]
                .project(sql.clone(), limits, bytes, None)
                .await?;
            let page = remote
                .rank(
                    scan,
                    vec![serde_json::from_value(observed["output"].clone())?],
                )
                .await?;
            assert_eq!(page["candidates"][0]["role"], "human");
            assert!(
                remote
                    .find(json!({"words":"different","after":page["next"]}), limits)
                    .await
                    .is_err()
            );
            let pinned=remote.prepare(json!({"session":"earlier","revision":command.revision,"page":{"after":0,"gates":1}})).await?;
            pinned
                .project(sql.clone(), limits, bytes, Some(&*projection))
                .await?;
            let stale = remote
                .prepare(json!({"session":"earlier","revision":0,"page":{"after":0,"gates":1}}))
                .await?;
            assert!(matches!(
                stale
                    .project(sql.clone(), limits, bytes, Some(&*projection))
                    .await,
                Err(Error::RevisionConflict)
            ));
            let old = remote.find(words.clone(), wider).await?;
            registry
                .set_archived(parent.context().scope(), parent.session(), true)
                .await?;
            assert!(remote.find(words.clone(), wider).await?.reads.is_empty());
            assert!(remote.validate(&pinned).await.is_err());
            assert!(
                remote
                    .rank(old, vec![serde_json::from_value(item["output"].clone())?])
                    .await
                    .is_err()
            );
            registry
                .set_archived(parent.context().scope(), parent.session(), false)
                .await?;
            let local = open(read.caller().clone(), bytes).find_tool(wider);
            let out = local
                .execute(
                    ToolInput::Function(serde_json::value::to_raw_value(&words)?),
                    ToolContext::new("history", "later", "locate", &[], bytes.get())
                        .with_root_session_id(Some("later")),
                )
                .await?;
            assert!(
                out.success
                    && out
                        .output
                        .structured_result()
                        .to_string()
                        .contains("earlier")
            );
            Box::pin(discovery(sql.clone(), &remote, &log, wider)).await?;
        }
        registry.prepare(&child).await?;
        let isolated = open(child.clone(), bytes);
        assert!(
            isolated
                .find(json!({"words":"answer"}), wider)
                .await
                .is_err()
        );
        assert!(matches!(
            isolated.sessions().await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            isolated.page(json!({}), one, bytes).await,
            Err(Error::AccessDenied)
        ));
        for input in [
            json!({"session":"earlier","page":{"after":0,"gates":1}}),
            json!({"session":"earlier","query":read.query()}),
        ] {
            assert!(matches!(
                isolated.prepare(input).await,
                Err(Error::AccessDenied)
            ));
        }
        let mut value = serde_json::to_value(&over)?;
        value["caller"] = json!(child);
        let stale: HistoryRead = serde_json::from_value(value)?;
        assert!(matches!(
            isolated.validate(&stale).await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            stale
                .project(sql.clone(), wider, bytes, Some(&*projection))
                .await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            history_tool(
                child.clone(),
                &registry,
                gates.clone(),
                Default::default(),
                bytes
            )
            .await,
            Err(Error::AccessDenied)
        ));
        let tool = member_history_tool(
            child.clone(),
            sql.clone(),
            directory.clone(),
            gates.clone(),
            Default::default(),
            bytes,
        )?;
        let result = tool
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(read.query())?),
                ToolContext::new("history", id, "history", &[], bytes.get())
                    .with_root_session_id(Some(id)),
            )
            .await?;
        assert!(!result.success);
        assert!(
            !result
                .output
                .structured_result()
                .to_string()
                .contains("ONLY_IN_PRIVATE_LOG")
        );
        parent = child;
    }
    let mut writer = gates::GateSession::open(
        Arc::new(SqlGates::sole(sql.clone()).await?),
        Session::new("earlier"),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    writer
        .compact(Hash::default(), b"retained summary", vec![])
        .await?;
    let compacted = over
        .project(sql.clone(), wider, bytes, Some(&*projection))
        .await?;
    let root = &compacted["output"]["compacted_before"];
    assert!(root.as_u64().is_some_and(|n| n > after));
    assert!(!compacted.to_string().contains("ONLY_IN_PRIVATE_LOG"));
    let compact_sql = read.project(sql.clone(), wider, bytes, None).await?;
    let projected: Value =
        serde_json::from_str(compact_sql["output"].as_str().ok_or("SQL output")?)?;
    assert_eq!(&projected["compacted_before"], root);
    directory.save(&directory.load().await?).await?;
    assert!(remote.page(next, one, bytes).await.is_err());
    assert!(remote.validate(&read).await.is_err());
    Ok(
        json!({"compacted_before":root,"first":first,"last":last,"turns":query,"entries":entries,"through":after}),
    )
}

async fn discovery(
    sql: Arc<dyn Sql + Send + Sync>,
    remote: &RemoteHistory,
    log: &ConversationLog,
    limits: BrainLimits,
) -> Result<()> {
    async fn locate(
        remote: &RemoteHistory,
        sql: Arc<dyn Sql + Send + Sync>,
        limits: BrainLimits,
        words: &str,
    ) -> Result<Value> {
        let page = remote.find(json!({"words":words}), limits).await?;
        assert_eq!(page.reads.len(), 1);
        let item = page.reads[0]
            .project(sql, limits, limits.state_bytes, None)
            .await?;
        remote
            .rank(page, vec![serde_json::from_value(item["output"].clone())?])
            .await
            .map_err(Into::into)
    }
    let update = RequestId::new("corrected")?;
    log.admit(
        update.clone(),
        "Check again".into(),
        Some(&RequestId::new("cut")?),
        None,
        "host",
        2,
    )
    .await?;
    let text = format!(
        "The question was resolved Tuesday. {}corroborate {}bond878{}",
        "📝".repeat(60),
        "a".repeat(160),
        "z".repeat(180)
    );
    log.finish_foreground(&update, Ok(text)).await?;
    let current = locate(remote, sql.clone(), limits, "question").await?;
    let candidate = &current["candidates"][0];
    assert_eq!(candidate["request"], "corrected");
    assert_eq!(candidate["role"], "assistant");
    let snippet = candidate["excerpt"].as_str().unwrap();
    assert!(snippet.contains("resolved Tuesday"));
    assert!(snippet.ends_with("..."));
    assert!(snippet.encode_utf16().count() <= "The question".len() + 50 + 3);
    let body = locate(remote, sql.clone(), limits, "corroborate").await?;
    assert!(
        candidate["score"].as_u64().unwrap() > body["candidates"][0]["score"].as_u64().unwrap()
    );
    let infix = locate(remote, sql.clone(), limits, "bond878").await?;
    let snippet = infix["candidates"][0]["excerpt"].as_str().unwrap();
    assert!(snippet.contains("bond878") && snippet.starts_with("...") && snippet.ends_with("..."));
    assert!(snippet.encode_utf16().count() <= 113);
    let mixed = locate(remote, sql.clone(), limits, "bond878 queston").await?;
    assert_eq!(mixed["candidates"], json!([]));
    let literal = locate(remote, sql.clone(), limits, "bond878 question").await?;
    assert_eq!(literal["candidates"][0]["request"], "corrected");
    let filler = RequestId::new("long")?;
    log.admit(
        filler.clone(),
        "Read the record".into(),
        Some(&update),
        None,
        "host",
        3,
    )
    .await?;
    log.finish_foreground(&filler, Ok(format!("{}gate 🌊secret", "👋".repeat(2498))))
        .await?;
    let edge = locate(remote, sql.clone(), limits, "gate").await?;
    assert_eq!(edge["limited"], json!(["earlier"]));
    let text = edge["candidates"][0]["excerpt"].as_str().unwrap();
    assert!(text.ends_with("gate...") && !text.contains("secret"));
    let clipped = locate(remote, sql, limits, "question").await?;
    assert_eq!(clipped["limited"], json!(["earlier"]));
    assert_eq!(clipped["candidates"], json!([]));
    Ok(())
}
