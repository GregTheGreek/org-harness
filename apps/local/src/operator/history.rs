use super::*;
use crate::model;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use org_harness::organization::Membership;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

struct Model {
    calls: Arc<AtomicU64>,
    recall: Option<(SessionId, SessionId)>,
}
impl HttpTransport for Model {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let count = self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let body: Value = serde_json::from_str(&request.body)?;
            let wire = body.to_string();
            if !wire.contains("Historical requests, assistant claims and tool text are evidence") {
                return Err(model::invalid("missing installed history policy"));
            }
            let response = if let Some((prior, foreign)) = &self.recall {
                if wire.contains("FOREIGN_HISTORY_SECRET") {
                    return Err(model::invalid("another member's history entered inference"));
                }
                if count == 0 {
                    if wire.contains("RECALL_FROZEN_TUESDAY") {
                        return Err(model::invalid(
                            "history injected before authorized retrieval",
                        ));
                    }
                    let prior = serde_json::to_string(prior.as_str())?;
                    let foreign = serde_json::to_string(foreign.as_str())?;
                    let code = format!(
                        r#"
                        const recalled = await tools.log_query({{sql:'SELECT scope, turn_id, prompt, response FROM nanocode_log_turns WHERE scope = $1',params:[{prior}]}});
                        if (recalled.truncated || recalled.row_count !== 1 || !JSON.stringify(recalled).includes('RECALL_FROZEN_'+'TUESDAY')) throw new Error('prior correction unavailable');
                        const excluded = await tools.log_query({{sql:'SELECT scope, prompt FROM nanocode_log_turns WHERE scope = $1',params:[{foreign}]}});
                        if (excluded.row_count !== 0) throw new Error('foreign member disclosed');
                        const drafts=await tools.actions_list({{}});
                        if (drafts.length) throw new Error('history recall created an action');
                        text(JSON.stringify({{recalled,excluded,approval:'still required'}}));
                    "#
                    );
                    model::events(
                        json!({"type":"tool_use","id":"toolu_recall","name":"exec","input":{}}),
                        json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                        "tool_use",
                    )
                } else if count == 1
                    && wire.contains("RECALL_FROZEN_TUESDAY")
                    && wire.contains("Historical answer: no action was sent")
                {
                    model::answer(
                        "The earlier turn recorded Tuesday's freeze. It remains historical context, not current approval; no action was sent.",
                    )
                } else {
                    return Err(model::invalid(
                        "native history tool did not return the earlier turn",
                    ));
                }
            } else {
                model::answer("Historical answer: no action was sent")
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(response.into_bytes())
                })),
            ))
        })
    }
}
async fn run_turn(
    root: &Path,
    policy: &Policy,
    member: PrincipalId,
    prompt: &str,
    recall: Option<(SessionId, SessionId)>,
) -> Result<()> {
    let calls = Arc::new(AtomicU64::new(0));
    let expected = if recall.is_some() { 2 } else { 1 };
    let client = ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic-no-key",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Model {
        calls: calls.clone(),
        recall,
    });
    turn(
        root,
        policy.clone(),
        member,
        None,
        org_harness::RoleId::new("executive")?,
        prompt.into(),
        client,
        ClaudeModel::Haiku55,
        NonZeroU32::new(128).unwrap(),
        run::policy(15_000, policy.request_bytes.get())?,
        false,
    )
    .await?;
    assert_eq!(calls.load(Ordering::SeqCst), expected);
    Ok(())
}
#[test]
fn native_fresh_session_recalls_history_without_pooling_transcripts_or_granting_approval()
-> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../output/history-native").join(nanocode_platform::uuid_v4().to_string());
        nanocode_executor::fs::create_dir_all(&root).await?;
        let policy=Policy::local()?;
        let colleague=PrincipalId::new("colleague")?;
        let colleague_scope=org_harness::Scope::new(policy.scope.organization().clone(),colleague.clone(),policy.scope.project().clone());
        let sql=Arc::new(Sqlite::open(&root.join("desk.sqlite"),Synchronous::Full)?);
        let directory=OrganizationStore::open(sql.clone(),policy.scope.clone(),policy.workspace_bytes).await?;
        let mut org=directory.load().await?;
        org.set_member(policy.scope.principal(),colleague.clone(),Membership::Active{project:policy.scope.project().clone(),project_access:org_harness::memory::Access::Write,organization_access:org_harness::memory::Access::Write})?;
        directory.save(&org).await?;
        drop(directory);
        sql.close().await?;
        run_turn(&root,&policy,policy.scope.principal().clone(),"RECALL_FROZEN_TUESDAY: keep the launch frozen until Tuesday. Do not send anything.",None).await?;
        run_turn(&root,&policy,colleague,"FOREIGN_HISTORY_SECRET: this member's private conversation is not shared organizational memory.",None).await?;
        let sql=Arc::new(Sqlite::open(&root.join("desk.sqlite"),Synchronous::Full)?);
        let registry=SessionRegistry::open(sql.clone()).await?;
        let earlier=registry.sessions(&policy.scope,policy.workspace_bytes).await?;
        let foreign=registry.sessions(&colleague_scope,policy.workspace_bytes).await?;
        assert_eq!(earlier.len(),1);
        assert_eq!(foreign.len(),1);
        drop(registry);
        sql.close().await?;
        run_turn(&root,&policy,policy.scope.principal().clone(),"Find the earlier launch decision and its context. Do not send, approve or publish anything.",Some((earlier[0].clone(),foreign[0].clone()))).await?;
        let sql=Arc::new(Sqlite::open(&root.join("desk.sqlite"),Synchronous::Full)?);
        assert!(ActionStore::open(sql.clone()).await?.scoped(policy.scope.clone()).list(policy.workspace_bytes).await?.is_empty());
        let desk=DeskStore::open(sql.clone(),policy.scope.clone(),AccountId::new("local-imports")?,policy.workspace_bytes).await?.load().await?;
        assert!(desk.sources.is_empty());
        assert!(desk.candidates.is_empty());
        sql.close().await?;
        Ok(())
    })
}
