use nanocode::{
    gates::{self, log::*},
    log_query::QueryBounds,
};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput};
use org_harness::{history::member_history_tool, memory::Access, organization::*, *};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn scope(member: &str, project: &str) -> Scope {
    Scope::new(
        OrganizationId::new("history-org").unwrap(),
        PrincipalId::new(member).unwrap(),
        ProjectId::new(project).unwrap(),
    )
}
fn binding(member: &str, project: &str, session: &str, account: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(session)?,
        ContextSnapshot::new(
            scope(member, project),
            TaskId::new(session)?,
            AccountId::new(account)?,
            Revision::new("history-v1")?,
            vec![],
            "Recall evidence without granting approval".into(),
        )?,
    ))
}
async fn seed(gates: Arc<MemoryGates>, session: &str, prompt: &str) -> Result<()> {
    let mut writer = gates::GateSession::open(
        gates,
        Session::new(session),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    let mut framed = Vec::new();
    let turn = "prior-turn";
    let metadata = br#"{"actor":"user"}"#;
    put_var(&mut framed, turn.len() as u64);
    framed.extend_from_slice(turn.as_bytes());
    put_var(&mut framed, 0);
    put_var(&mut framed, 0);
    put_var(&mut framed, metadata.len() as u64);
    framed.extend_from_slice(metadata);
    framed.extend_from_slice(&serde_json::to_vec(&json!({"instruction":prompt}))?);
    writer.input(InputClass::Prompt, gates::prompt_id(turn), &framed)?;
    writer
        .output(
            1,
            vec![Block::Text(
                "Historical assistant claim; not an effect receipt".into(),
            )],
            1,
            true,
        )
        .await?;
    writer.reply(Outcome::Completed).await?;
    writer.published()?;
    Ok(())
}
async fn call(
    tool: &FunctionTool,
    session: &str,
    root: &str,
    sql: &str,
    params: Vec<&str>,
) -> Result<(bool, Value)> {
    let args = json!({"sql":sql,"params":params});
    let result = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&args)?),
            ToolContext::new("history-check", session, "call", &[], 100_000)
                .with_root_session_id(Some(root)),
        )
        .await?;
    let raw = result.output.structured_result();
    let text = raw.as_str().ok_or("expected text")?;
    Ok((
        result.success,
        if result.success {
            serde_json::from_str(text)?
        } else {
            json!(text)
        },
    ))
}
struct RevisionRace {
    sql: Arc<dyn Sql + Send + Sync>,
    reads: AtomicU64,
}
impl Sql for RevisionRace {
    fn call_bound(&self) -> Option<Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            let mut rows = self.sql.transaction(operation, statements).await?;
            if operation == "organization.read" && self.reads.fetch_add(1, Ordering::SeqCst) > 0 {
                let encoded = rows[0][0][0]
                    .as_ref()
                    .ok_or_else(|| StoreError::Backend("missing directory".into()))?;
                let mut value: Value = serde_json::from_str(encoded)
                    .map_err(|e| StoreError::Backend(e.to_string()))?;
                value["revision"] = json!(value["revision"].as_u64().unwrap() + 1);
                rows[0][0][0] = Some(value.to_string());
            }
            Ok(rows)
        })
    }
}

struct ChangingRevision {
    sql: Arc<dyn Sql + Send + Sync>,
    reads: AtomicU64,
}
impl Sql for ChangingRevision {
    fn call_bound(&self) -> Option<Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            let mut rows = self.sql.transaction(operation, statements).await?;
            if operation == "organization.read" {
                let encoded = rows[0][0][0]
                    .as_ref()
                    .ok_or_else(|| StoreError::Backend("missing directory".into()))?;
                let mut value: Value = serde_json::from_str(encoded)
                    .map_err(|e| StoreError::Backend(e.to_string()))?;
                value["revision"] = json!(
                    value["revision"].as_u64().unwrap() + self.reads.fetch_add(1, Ordering::SeqCst)
                );
                rows[0][0][0] = Some(value.to_string());
            }
            Ok(rows)
        })
    }
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let bytes = NonZeroUsize::new(100_000).unwrap();
    let bounds = QueryBounds {
        max_rows: 20,
        max_bytes: 100_000,
        ..QueryBounds::default()
    };
    let owner = scope("owner", "project");
    let directory = OrganizationStore::open(sql.clone(), owner.clone(), bytes).await?;
    let mut org = directory.load().await?;
    org.set_member(
        owner.principal(),
        PrincipalId::new("member")?,
        Membership::Active {
            project: ProjectId::new("project")?,
            project_access: Access::Write,
            organization_access: Access::Write,
        },
    )?;
    directory.save(&org).await?;
    let current = binding("member", "project", "current", "imports")?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    registry.register(&current).await?;
    let gates = Arc::new(MemoryGates::new());
    for (member, project, session, account, prompt) in [
        (
            "member",
            "project",
            "earlier",
            "imports",
            "RECALL_ALLOWED_CORRECTION",
        ),
        (
            "other-member",
            "project",
            "foreign-member",
            "imports",
            "FOREIGN_MEMBER_SECRET",
        ),
        (
            "member",
            "other-project",
            "foreign-project",
            "imports",
            "FOREIGN_PROJECT_SECRET",
        ),
        (
            "member",
            "project",
            "foreign-account",
            "other-account",
            "FOREIGN_ACCOUNT_SECRET",
        ),
    ] {
        registry
            .register(&binding(member, project, session, account)?)
            .await?;
        seed(gates.clone(), session, prompt).await?;
    }
    seed(gates.clone(), "unregistered", "UNREGISTERED_SECRET").await?;
    let tool = member_history_tool(
        current.clone(),
        sql.clone(),
        directory.clone(),
        gates.clone(),
        bounds,
        bytes,
    )?;
    let query = "SELECT scope, turn_id, prompt, response FROM nanocode_log_turns ORDER BY scope";
    let (ok, first) = call(&tool, "current", "current", query, vec![]).await?;
    assert!(ok, "{first}");
    assert_eq!(first["row_count"], 1);
    assert_eq!(first["rows"][0][0], "earlier");
    assert_eq!(first["rows"][0][1], "prior-turn");
    assert_eq!(first["rows"][0][2], "RECALL_ALLOWED_CORRECTION");
    assert!(!first.to_string().contains("SECRET"));
    for target in [
        "foreign-member",
        "foreign-project",
        "foreign-account",
        "unregistered",
    ] {
        let (ok, result) = call(
            &tool,
            "current",
            "current",
            "SELECT scope, prompt FROM nanocode_log_turns WHERE scope = $1",
            vec![target],
        )
        .await?;
        assert!(ok, "{result}");
        assert_eq!(result["row_count"], 0);
    }
    for (session, root) in [("wrong", "current"), ("current", "wrong")] {
        assert!(!call(&tool, session, root, query, vec![]).await?.0);
    }
    assert!(
        !call(
            &tool,
            "current",
            "current",
            "DELETE FROM nanocode_log_turns",
            vec![]
        )
        .await?
        .0
    );
    let later = binding("member", "project", "later", "imports")?;
    registry.register(&later).await?;
    seed(gates.clone(), "later", "RECALL_LATER_REGISTERED").await?;
    let (ok, fresh) = call(&tool, "current", "current", query, vec![]).await?;
    assert!(ok, "{fresh}");
    assert_eq!(fresh["row_count"], 2);
    let limited = member_history_tool(
        current.clone(),
        sql.clone(),
        directory.clone(),
        gates.clone(),
        QueryBounds {
            max_rows: 1,
            ..bounds
        },
        bytes,
    )?;
    let (ok, page) = call(&limited, "current", "current", query, vec![]).await?;
    assert!(ok, "{page}");
    assert_eq!(page["row_count"], 1);
    assert_eq!(page["truncated"], true);
    let tiny = member_history_tool(
        current.clone(),
        sql.clone(),
        directory.clone(),
        gates.clone(),
        bounds,
        NonZeroUsize::new(1).unwrap(),
    )?;
    assert!(!call(&tiny, "current", "current", query, vec![]).await?.0);
    let altered = binding("member", "project", "current", "other-account")?;
    let mismatched = member_history_tool(
        altered,
        sql.clone(),
        directory.clone(),
        gates.clone(),
        bounds,
        bytes,
    )?;
    assert!(
        !call(&mismatched, "current", "current", query, vec![])
            .await?
            .0
    );
    let race = Arc::new(RevisionRace {
        sql: sql.clone(),
        reads: AtomicU64::new(0),
    });
    let racing_directory = OrganizationStore::open(race, owner.clone(), bytes).await?;
    let racing = member_history_tool(
        current.clone(),
        sql.clone(),
        racing_directory,
        gates.clone(),
        bounds,
        bytes,
    )?;
    let (ok, denied) = call(&racing, "current", "current", query, vec![]).await?;
    assert!(!ok);
    assert!(!denied.to_string().contains("RECALL_ALLOWED"));
    let brain = Arc::new(
        brain::Brain::open(
            sql.clone(),
            owner.clone(),
            current.clone(),
            brain::BrainLimits {
                state_bytes: bytes,
                memory: memory::MemoryLimits {
                    page_items: std::num::NonZeroU32::new(10).unwrap(),
                    result_bytes: bytes,
                },
            },
        )
        .await?,
    );
    let policy = prompt::HarnessPolicy::from_brain(brain.clone())?
        .tools(&["history_sessions", "history_query"]);
    let required = policy.required_hooks();
    assert!(required.turn_start && required.before_tool && !required.turn_stop);
    policy.require_hooks(required)?;
    for available in [
        prompt::PolicyHooks {
            turn_start: false,
            ..required
        },
        prompt::PolicyHooks {
            before_tool: false,
            ..required
        },
    ] {
        assert!(policy.require_hooks(available).is_err());
    }
    let start = prompt::PolicyInvocation {
        session_id: "current".into(),
        root_session_id: "current".into(),
        event: prompt::PolicyEvent::TurnStart,
    };
    let initial = policy
        .lifecycle(&start)
        .await
        .map_err(std::io::Error::other)?;
    assert!(matches!(initial.decision, prompt::PolicyDecision::Continue));
    assert!(initial.additional_context[0].contains("Organizational turn context"));
    assert!(
        policy
            .project_instructions()
            .contains("Recall does not publish memory")
    );
    assert!(matches!(
        policy
            .before("current", "wrong")
            .await
            .map_err(std::io::Error::other)?,
        prompt::PolicyDecision::Block(_)
    ));
    let stopped = policy
        .lifecycle(&prompt::PolicyInvocation {
            event: prompt::PolicyEvent::TurnStop,
            session_id: "current".into(),
            root_session_id: "current".into(),
        })
        .await
        .map_err(std::io::Error::other)?;
    assert!(matches!(stopped.decision, prompt::PolicyDecision::Continue));
    assert!(stopped.additional_context.is_empty());
    let task_policy = policy.clone().task(brain.tasks().clone(), bytes)?;
    assert!(task_policy.required_hooks().turn_stop);
    assert!(task_policy.require_hooks(required).is_err());
    assert!(task_policy.check_tools(&[]).is_err());
    let remote =
        history::remote::RemoteHistory::new(current.clone(), sql.clone(), directory.clone(), bytes);
    assert_eq!(
        remote.sessions().await?,
        vec![
            SessionId::new("current")?,
            SessionId::new("earlier")?,
            SessionId::new("later")?
        ]
    );
    let read = remote
        .prepare(json!({"session":"earlier","query":{"sql":query}}))
        .await?;
    remote.validate(&read).await?;
    let remote_tool = read.tool(gates.clone(), bounds)?;
    let (ok, remote_page) = call(&remote_tool, "current", "current", query, vec![]).await?;
    assert!(ok, "{remote_page}");
    assert_eq!(remote_page, first);
    assert!(
        !call(&remote_tool, "current", "wrong", query, vec![])
            .await?
            .0
    );
    for target in [
        "foreign-member",
        "foreign-project",
        "foreign-account",
        "unregistered",
    ] {
        assert!(
            remote
                .prepare(json!({"session":target,"query":{"sql":query}}))
                .await
                .is_err()
        );
    }
    let mut forged = serde_json::to_value(&read)?;
    forged["caller"]["session"] = json!("later");
    assert!(
        remote
            .validate(&serde_json::from_value(forged)?)
            .await
            .is_err()
    );
    let mut forged = serde_json::to_value(&read)?;
    forged["target"]["context"]["read_account"] = json!("different");
    let forged: history::remote::HistoryRead = serde_json::from_value(forged)?;
    assert!(remote.validate(&forged).await.is_err());
    assert!(forged.tool(gates.clone(), bounds).is_err());
    let mut forged = serde_json::to_value(&read)?;
    forged["target"]["context"]["scope"]["principal"] = json!("other-member");
    let forged: history::remote::HistoryRead = serde_json::from_value(forged)?;
    assert!(remote.validate(&forged).await.is_err());
    assert!(forged.tool(gates.clone(), bounds).is_err());
    let tiny_remote = history::remote::RemoteHistory::new(
        current.clone(),
        sql.clone(),
        directory.clone(),
        NonZeroUsize::new(1).unwrap(),
    );
    assert!(tiny_remote.sessions().await.is_err());
    let mut org = directory.load().await?;
    directory.save(&org).await?;
    assert!(remote.validate(&read).await.is_err());
    let refreshed_read = remote
        .prepare(json!({"session":"earlier","query":{"sql":query}}))
        .await?;
    org = directory.load().await?;
    org.set_member(
        owner.principal(),
        PrincipalId::new("member")?,
        Membership::Revoked,
    )?;
    directory.save(&org).await?;
    let (ok, denied) = call(&tool, "current", "current", query, vec![]).await?;
    assert!(!ok);
    assert!(!denied.to_string().contains("RECALL_ALLOWED"));
    let revoked_policy = policy
        .lifecycle(&start)
        .await
        .map_err(std::io::Error::other)?;
    assert!(matches!(
        revoked_policy.decision,
        prompt::PolicyDecision::Block(_)
    ));
    assert!(revoked_policy.additional_context.is_empty());
    assert!(remote.sessions().await.is_err());
    assert!(remote.validate(&refreshed_read).await.is_err());
    let restored = member_history_tool(current, sql, directory, gates, bounds, bytes)?;
    assert!(
        !call(&restored, "current", "current", query, vec![])
            .await?
            .0
    );
    Ok(
        json!({"provider_neutral_policy_and_missing_hook_denial":true,"remote_target_only":remote_page,"remote_wrong_scope_account_unregistered_denied":true,"remote_forgery_and_revision_change_denied":true,"remote_revocation_denied":true,"recall":first,"fresh_catalog":fresh,"bounded_page":page,"foreign_member_project_account_and_unregistered_excluded":true,"root_and_caller_denied":true,"mutation_denied":true,"catalog_budget_fail_closed":true,"binding_mismatch_denied":true,"directory_change_drops_result":true,"revocation_survives_reconstruction":true}),
    )
}

pub async fn verify_review(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    use nanocode_tool_host::FunctionHandler;
    use org_harness::{
        desk::{Command, DeskStore, ReviewPermit},
        memory::review::ReviewTools,
    };
    let bytes = NonZeroUsize::new(100_000).unwrap();
    let owner = scope("owner", "project");
    let directory = OrganizationStore::open(sql.clone(), owner.clone(), bytes).await?;
    let mut org = directory.load().await?;
    org.set_member(
        owner.principal(),
        PrincipalId::new("member")?,
        Membership::Active {
            project: ProjectId::new("project")?,
            project_access: Access::Write,
            organization_access: Access::Write,
        },
    )?;
    directory.save(&org).await?;
    let current = binding("member", "project", "review", "imports")?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let gates = Arc::new(MemoryGates::new());
    for (member, session, account, text) in [
        (
            "member",
            "source-session",
            "imports",
            "HUMAN_CONTEXT_CORRECTION",
        ),
        ("member", "unrelated", "imports", "OTHER_SESSION_PRIVATE"),
        ("other", "foreign", "imports", "OTHER_MEMBER_PRIVATE"),
        (
            "member",
            "other-account",
            "elsewhere",
            "OTHER_ACCOUNT_PRIVATE",
        ),
    ] {
        registry
            .register(&binding(member, "project", session, account)?)
            .await?;
        seed(gates.clone(), session, text).await?;
    }
    let store = DeskStore::open(
        sql.clone(),
        current.context().scope().clone(),
        AccountId::new("imports")?,
        bytes,
    )
    .await?;
    let mut state = store.load().await?;
    for (session, request) in [
        ("source-session", "prior-turn"),
        ("foreign", "foreign-turn"),
        ("other-account", "account-turn"),
    ] {
        state.apply(
            Command::CaptureUserTurn {
                session: SessionId::new(session)?,
                request: RequestId::new(request)?,
                content: "No, keep the concise version.".into(),
            },
            1,
        )?;
    }
    state.apply(
        Command::BeginMemoryReview {
            source: "turn-prior-turn".into(),
            source_revision: 1,
            attempt: "attempt".into(),
        },
        2,
    )?;
    store.save(&state).await?;
    let control = Arc::new(ReviewTools::new(
        current.clone(),
        directory.clone(),
        store.clone(),
        ReviewPermit::new("turn-prior-turn".into(), 1, "attempt".into())?,
        bytes,
    ));
    let bounds = QueryBounds {
        max_rows: 20,
        max_bytes: 100_000,
        ..QueryBounds::default()
    };
    let tool = control.history_tool(sql.clone(), gates.clone(), bounds)?;
    let query = "SELECT scope, turn_id, prompt, response FROM nanocode_log_turns ORDER BY scope";
    assert!(!call(&tool, "review", "review", query, vec![]).await?.0);
    assert!(
        control
            .call(
                "org_review_finish",
                json!({"result":"no_durable_signal"}),
                ToolContext::new("review", "review", "call", &[], 100_000)
            )
            .await
            .is_err()
    );
    assert!(
        control
            .call(
                "org_review_source",
                json!({}),
                ToolContext::new("review", "review", "call", &[], 100_000)
                    .with_root_session_id(Some("foreign"))
            )
            .await
            .is_err()
    );
    control
        .call(
            "org_review_source",
            json!({}),
            ToolContext::new("review", "review", "call", &[], 100_000),
        )
        .await
        .map_err(std::io::Error::other)?;
    let (ok, context) = call(&tool, "review", "review", query, vec![]).await?;
    assert!(ok, "{context}");
    let text = context.to_string();
    assert!(
        text.contains("HUMAN_CONTEXT_CORRECTION") && text.contains("Historical assistant claim")
    );
    assert!(!text.contains("OTHER_"));
    assert!(!call(&tool, "review", "foreign", query, vec![]).await?.0);
    assert!(!call(&tool, "foreign", "review", query, vec![]).await?.0);
    let (_, forbidden) = call(
        &tool,
        "review",
        "review",
        "SELECT prompt FROM nanocode_log_turns WHERE scope = $1",
        vec!["unrelated"],
    )
    .await?;
    assert!(!forbidden.to_string().contains("OTHER_SESSION_PRIVATE"));
    for source in ["turn-foreign-turn", "turn-account-turn"] {
        let mut state = store.load().await?;
        state.apply(
            Command::BeginMemoryReview {
                source: source.into(),
                source_revision: 1,
                attempt: source.into(),
            },
            3,
        )?;
        store.save(&state).await?;
        let other = Arc::new(ReviewTools::new(
            current.clone(),
            directory.clone(),
            store.clone(),
            ReviewPermit::new(source.into(), 1, source.into())?,
            bytes,
        ));
        other
            .call(
                "org_review_source",
                json!({}),
                ToolContext::new("review", "review", "call", &[], 100_000),
            )
            .await
            .map_err(std::io::Error::other)?;
        let query_tool = other.history_tool(sql.clone(), gates.clone(), bounds)?;
        assert!(
            !call(&query_tool, "review", "review", query, vec![])
                .await?
                .0
        );
    }
    let race_directory = OrganizationStore::open(
        Arc::new(ChangingRevision {
            sql: sql.clone(),
            reads: AtomicU64::new(0),
        }),
        owner.clone(),
        bytes,
    )
    .await?;
    let race = Arc::new(ReviewTools::new(
        current.clone(),
        race_directory,
        store.clone(),
        ReviewPermit::new("turn-prior-turn".into(), 1, "attempt".into())?,
        bytes,
    ));
    race.call(
        "org_review_source",
        json!({}),
        ToolContext::new("review", "review", "call", &[], 100_000),
    )
    .await
    .map_err(std::io::Error::other)?;
    let race_tool = race.history_tool(sql.clone(), gates.clone(), bounds)?;
    let (ok, withheld) = call(&race_tool, "review", "review", query, vec![]).await?;
    assert!(!ok && !withheld.to_string().contains("HUMAN_CONTEXT_CORRECTION"));
    control
        .call(
            "org_review_finish",
            json!({"result":"no_durable_signal"}),
            ToolContext::new("review", "review", "call", &[], 100_000),
        )
        .await
        .map_err(std::io::Error::other)?;
    assert_eq!(control.outcome().await?, 0);
    assert!(!call(&tool, "review", "review", query, vec![]).await?.0);
    let mut state = store.load().await?;
    state.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: true,
        },
        4,
    )?;
    store.save(&state).await?;
    assert!(control.outcome().await.is_err());
    assert!(
        org_harness::prompt::TurnAuthorization::check(&*control, &current)
            .await
            .is_err()
    );
    struct NeverSend(AtomicU64);
    impl nanocode_http::layer::Sender for NeverSend {
        fn send(
            &self,
            _: nanocode_http::layer::Request,
        ) -> nanocode_http::layer::BoxFuture<
            '_,
            std::result::Result<nanocode_http::layer::Response, nanocode_http::layer::Error>,
        > {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err(nanocode_http::layer::Error::new("unexpected dispatch")) })
        }
    }
    let sender = NeverSend(AtomicU64::new(0));
    let request = nanocode_http::layer::Request {
        method: nanocode_http::types::Method::POST,
        url: "https://provider.invalid/fixture".into(),
        headers: nanocode_http::types::HeaderMap::new(),
        body: Vec::new().into(),
    };
    let egress = org_harness::memory::review::ReviewRequests(control);
    assert!(
        nanocode_http::layer::Layer::send(
            &egress,
            request,
            nanocode_http::layer::Next::new(&sender)
        )
        .await
        .is_err()
    );
    assert_eq!(sender.0.load(Ordering::SeqCst), 0);
    Ok(
        json!({"selected_source_session_only":context,"root_identity_denied":true,"foreign_account_and_member_denied":true,"finish_needs_read":true,"pause_invalidates_completion":true}),
    )
}
