use super::*;
use org_harness::tasks::*;

fn providers(scope: &Scope, event: &TaskEvent) -> Result<()> {
    let mut long = event.clone();
    long.cause = ResumeCause::UserFollowup {
        message: format!("{} End of the actual event.", "Review. ".repeat(2_100)),
        followed_by: None,
    };
    let (_, prompt) = task_event_turn(scope, &long)?;
    let (_, other) = task_event_turn(scope, event)?;
    for (provider, list, parts, kind) in [
        ("claude", "messages", "content", "text"),
        ("codex", "input", "content", "input_text"),
        ("pi", "input", "content", "input_text"),
        ("antigravity", "contents", "parts", ""),
    ] {
        let user = |text: &str| {
            if provider == "antigravity" {
                json!({"role":"user","parts":[{"text":format!("<USER_REQUEST>\n{text}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nclock")} ]})
            } else {
                json!({"role":"user","content":[{"type":kind,"text":text}]})
            }
        };
        let confirm = |status, body: Value| confirms_task_input(provider, status, &body, &prompt);
        let exact = user(&prompt);
        let good = json!({list:[user(&other),{"role":"assistant"},exact]});
        assert!(confirm(200, good.clone()), "{provider}");
        assert!(!confirm(429, good.clone()));
        assert!(!confirm(503, good.clone()));
        assert!(!confirm(200, Value::Null));
        let mut tool = exact.clone();
        tool[parts][0]["type"] = "tool_result".into();
        let mut instruction = exact.clone();
        instruction["role"] = "developer".into();
        for bad in [
            json!({list:[user(&prompt[..16_000])],"metadata":prompt}),
            json!({list:[instruction]}),
            json!({list:[tool]}),
            json!({list:[exact,{"role":"assistant"},user(&other)]}),
            json!({list:[exact,user(&other)]}),
            json!({list:[exact,{"type":"function_call_output","output":prompt}]}),
            json!({list:[user(&format!("{prompt} extra"))]}),
        ] {
            assert!(!confirm(200, bad), "{provider}");
        }
        if provider == "claude" {
            assert!(!confirm(
                200,
                json!({"compaction":{"type":"summarize"},list:[exact]})
            ));
        }
    }
    Ok(())
}

pub async fn verify(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    admitted: &Value,
) -> Result<Value> {
    let tasks =
        ScopedTasks::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let binding: SessionBinding = serde_json::from_value(admitted["binding"].clone())?;
    let event: TaskEvent = serde_json::from_value(admitted["event"].clone())?;
    let request: RequestId = serde_json::from_value(admitted["request"].clone())?;
    providers(&policy.scope, &event)?;
    let mut different = event.clone();
    different.cause = ResumeCause::Start { started_by: None };
    let wrong = task_event_turn(&policy.scope, &different)?.0;
    assert!(
        tasks
            .observe_input(&binding, &different, &wrong)
            .await
            .is_err()
    );
    assert!(tasks.observe_input(&binding, &event, &wrong).await.is_err());
    let foreign = ScopedTasks::open(
        sql.clone(),
        Scope::new(
            policy.scope.organization().clone(),
            PrincipalId::new("peer")?,
            policy.scope.project().clone(),
        ),
        policy.workspace_bytes,
    )
    .await?;
    assert!(
        foreign
            .observe_input(&binding, &event, &request)
            .await
            .is_err()
    );
    assert!(
        foreign
            .model_input(&binding, event.revision, &request)
            .await
            .is_err()
    );
    tasks.observe_response(&binding, request.as_str()).await?;
    let queued = tasks
        .model_input(&binding, event.revision, &request)
        .await?;
    assert_eq!(queued, ModelInput::Unconfirmed);
    tasks.observe_input(&binding, &event, &request).await?;
    tasks.observe_response(&binding, wrong.as_str()).await?;
    let unrelated = SessionBinding::new(SessionId::new("unrelated")?, binding.context().clone());
    assert!(
        tasks
            .observe_input(&unrelated, &event, &request)
            .await
            .is_err()
    );
    tasks.observe_response(&unrelated, request.as_str()).await?;
    assert_eq!(
        tasks
            .model_input(&unrelated, event.revision, &request)
            .await?,
        ModelInput::Unconfirmed
    );
    let reopened = ScopedTasks::open(sql, policy.scope.clone(), policy.workspace_bytes).await?;
    let success = reopened
        .model_input(&binding, event.revision, &request)
        .await?;
    assert_eq!(success, ModelInput::HttpSuccess);
    assert!(
        foreign
            .observe_response(&binding, request.as_str())
            .await
            .is_err()
    );
    reopened
        .observe_response(&binding, request.as_str())
        .await?;
    reopened.observe_input(&binding, &event, &request).await?;
    let observed = tasks
        .model_input(&binding, event.revision, &request)
        .await?;
    assert_eq!(observed, ModelInput::ModelResponded);
    Ok(json!([queued, success, observed]))
}
