use nanocode_durability_core::Sql;
use org_harness::{
    catalog::{Catalog, CatalogRecord, ExecutionProfile},
    conversation::{ConversationLog, ProcedureUse, StopReason},
    procedures::Procedure,
    prompt::{TurnContext, WorkspaceContext, observe_procedure_input},
    *,
};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn body(provider: &str, prompt: &str, block: &str) -> Value {
    match provider {
        "claude" => json!({"messages":[
            {"role":"user","content":[{"type":"text","text":prompt}]},
            {"role":"user","content":[{"type":"text","text":block}]}
        ]}),
        "codex" => json!({"input":[
            {"role":"user","content":[{"type":"input_text","text":prompt}]},
            {"role":"developer","content":[{"type":"input_text","text":block}]}
        ]}),
        "pi" => json!({"input":[
            {"role":"user","content":[{"type":"input_text","text":prompt}]},
            {"role":"user","content":[{"type":"input_text","text":format!("<system-reminder>\n{block}\n</system-reminder>")}]}
        ]}),
        "antigravity" => json!({"contents":[
            {"role":"user","parts":[{"text":format!("<USER_REQUEST>\n{prompt}\n</USER_REQUEST>")}]},
            {"role":"user","parts":[{"text":format!("The following is a <SYSTEM_MESSAGE> instruction.\n\n<SYSTEM_MESSAGE>\n{block}\n</SYSTEM_MESSAGE>")}]}
        ]}),
        _ => unreachable!(),
    }
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let limit = NonZeroUsize::new(100_000).unwrap();
    let procedure = Procedure {
        id: ProcedureId::new("closed-period")?,
        revision: Revision::new("v1")?,
        title: "Period totals".into(),
        description: "Report closed periods".into(),
        instructions: "Summarize the last closed period only.".into(),
        required: vec![],
    };
    let mut result = json!({});
    for provider in ["codex", "claude", "pi", "antigravity"] {
        let source = format!("reuse-{provider}");
        let selected = matches!(provider, "claude" | "pi");
        let record = CatalogRecord {
            scope: Scope::new(
                OrganizationId::new("reuse")?,
                PrincipalId::new("member")?,
                ProjectId::new("private")?,
            ),
            account: AccountId::new("work")?,
            revision: 7,
            catalog: Catalog {
                execution: ExecutionProfile {
                    provider: provider.into(),
                    model: "fixture".into(),
                },
                accounts: vec![],
                capabilities: vec![],
                procedures: vec![procedure.clone()],
                selected: if selected {
                    vec![procedure.id.clone()]
                } else {
                    vec![]
                },
                writing: None,
            },
        };
        let binding = SessionBinding::new(
            SessionId::new(&source)?,
            ContextSnapshot::new(
                record.scope.clone(),
                TaskId::new(&source)?,
                record.account.clone(),
                Revision::new("v1")?,
                vec![],
                "Review only".into(),
            )?
            .with_catalog(&record, limit)?,
        );
        SessionRegistry::open(sql.clone())
            .await?
            .prepare(&binding)
            .await?;
        let log = ConversationLog::open(sql.clone(), binding.clone(), limit).await?;
        let prompt = "/CLOSED-period summarize this account";
        assert!(!log.procedure_candidate("/compact"));
        assert!(!log.procedure_candidate("Mention /closed-period"));
        let context = |input: &str| {
            TurnContext::new(
                &binding,
                1,
                1,
                WorkspaceContext::LocalImports {
                    revision: 1,
                    source_count: 0,
                    learning_enabled: false,
                    attention_enabled: false,
                },
                vec![],
            )?
            .with_catalog(&binding, Some(&record))?
            .with_invocation(&binding, &record, input)?
            .render(limit)
        };
        let block = context(prompt)?;
        let mut received = body(provider, prompt, &block);
        let mut guard = vec![block.clone()];
        let items = match provider {
            "claude" => "messages",
            "antigravity" => "contents",
            _ => "input",
        };
        if provider == "claude" {
            let budget = "Model requests available this turn including this one: 3.";
            guard.push(budget.into());
            received[items]
                .as_array_mut()
                .unwrap()
                .push(json!({"role":"user","content":[{"type":"text","text":budget}]}));
        }
        let mut after = None;
        let mut expected = vec![];
        for id in [
            "unseen",
            "org-action-generated",
            "first",
            "duplicate",
            "failed",
        ] {
            let request = RequestId::new(id)?;
            log.admit(
                request.clone(),
                prompt.to_owned(),
                after.as_ref(),
                None,
                "test",
                1,
            )
            .await?;
            log.observe_prompt(&request, prompt).await?;
            let observe =
                |code| observe_procedure_input(&log, &request, &guard, provider, code, &received);
            if id == "unseen" {
                assert!(!observe(429).await?);
                let mut shadow = received.clone();
                shadow[items]
                    .as_array_mut()
                    .unwrap()
                    .push(received[items][0].clone());
                let mut role = received.clone();
                role[items][1]["role"] = json!("assistant");
                for missing in [
                    shadow,
                    role,
                    json!({}),
                    body(provider, "other prompt", &block),
                    body(provider, prompt, "wrong context"),
                ] {
                    assert!(
                        !observe_procedure_input(&log, &request, &guard, provider, 200, &missing)
                            .await?
                    );
                }
                for other in [
                    context("/unknown")?,
                    block.replace(&source, "foreign"),
                    block.replace("member", "foreign"),
                    block.replace("work", "foreign"),
                    block.replace("\"revision\":7", "\"revision\":9"),
                ] {
                    assert_ne!(other, block);
                    let payload = body(provider, prompt, &other);
                    assert!(
                        !observe_procedure_input(&log, &request, &[other], provider, 200, &payload)
                            .await?
                    );
                }
            } else if id == "org-action-generated" {
                assert!(!observe(200).await?);
            } else {
                assert!(observe(200).await?);
                assert!(observe(200).await?);
                if id != "failed" {
                    expected.push(ProcedureUse {
                        request: request.clone(),
                        id: procedure.id.clone(),
                        revision: procedure.revision.clone(),
                    });
                }
            }
            let outcome = if id == "failed" {
                Err(StopReason::Failed)
            } else {
                Ok("Reported".into())
            };
            log.finish(&request, outcome).await?;
            assert!(observe(200).await.is_err());
            after = Some(request);
        }
        let reopened = ConversationLog::open(sql.clone(), binding, limit).await?;
        let mut turns = reopened.load().await?.turns;
        let uses = reopened.procedure_uses(&turns, &record.catalog).await?;
        assert_eq!(uses, expected);
        let mut stale = record.catalog.clone();
        stale.procedures[0].instructions = "Changed with the same ID and revision.".into();
        assert!(reopened.procedure_uses(&turns, &stale).await.is_err());
        turns.reverse();
        assert!(
            reopened
                .procedure_uses(&turns, &record.catalog)
                .await
                .is_err()
        );
        result[provider] = json!({"uses":uses, "selected":selected});
    }
    Ok(result)
}
