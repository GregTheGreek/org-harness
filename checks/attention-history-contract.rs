use super::*;
use org_harness::tasks::{ScopedTasks, TaskAttempts, TaskChange, TaskDetails};
use org_harness::work_history::WorkHistory;
use std::num::NonZeroUsize;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, mut policy, store, mut catalog) = fixture(sql.clone(), "history").await?;
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","configuration":"r1","label":"Direct","service":"inbox","self_identity":"me","health":{"status":"available"}},
        {"id":"tasks","configuration":"r2","label":"Team","service":"work","self_identity":"operator","health":{"status":"available"}}
    ]))?;
    catalog.capabilities.clear();
    f.pin = json!(store.replace(Some(1), catalog).await?.pin()?);
    let bytes = NonZeroUsize::new(8192).unwrap();
    policy.workspace_bytes = bytes;
    let scope = policy.scope.clone();
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let attempts = TaskAttempts::open(sql.clone(), scope.clone(), bytes).await?;
    let actions = actions::ActionStore::open(sql.clone())
        .await?
        .scoped(scope.clone());
    let hidden = "HIDDEN_BODY".repeat(400);
    for key in ["old", "recent", "third"] {
        let id = TaskId::new(key)?;
        let session = SessionId::new(format!("session-{key}"))?;
        let account = AccountId::new("mail")?;
        let binding = SessionBinding::new(
            session.clone(),
            ContextSnapshot::new(
                scope.clone(),
                id.clone(),
                account.clone(),
                Revision::new("baseline")?,
                vec![],
                "internal".into(),
            )?,
        );
        tasks
            .create(
                binding.clone(),
                TaskDetails {
                    title: format!("Review {key} – Δ"),
                    rationale: "Check the report".into(),
                    description: hidden.clone(),
                },
            )
            .await?;
        let task = tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let attempt = attempts.reserve(&tasks, &task, 1).await?.unwrap();
        attempts
            .finish(&binding, &attempt, Err(hidden.clone()), 2)
            .await?;
        if key == "old" {
            tasks
                .change(
                    &binding,
                    2,
                    TaskChange::Cancel {
                        reason: "Closed".into(),
                    },
                    3,
                )
                .await?;
        }
        let action = actions
            .prepare(
                ActionId::new(key)?,
                session,
                id,
                actions::MessageDraft {
                    account,
                    destination: actions::Destination::Reply {
                        conversation: "delivery".into(),
                        parent_message: key.into(),
                    },
                    body: hidden.clone(),
                },
            )
            .await?;
        if key == "third" {
            actions.dismiss(&action.id, 1, "Withdrawn".into()).await?;
        }
    }
    assert!(matches!(
        tasks.list().await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert!(matches!(
        attempts.list().await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert!(matches!(
        actions.list(bytes).await,
        Err(Error::BudgetExceeded { .. })
    ));
    let too_small = WorkHistory::new(sql.clone(), scope.clone(), NonZeroUsize::new(128).unwrap());
    assert!(matches!(
        too_small.tasks().await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert!(matches!(
        too_small.actions().await,
        Err(Error::BudgetExceeded { .. })
    ));
    let other = Scope::new(
        scope.organization().clone(),
        PrincipalId::new("other")?,
        scope.project().clone(),
    );
    let foreign = WorkHistory::new(sql.clone(), other, bytes);
    assert!(foreign.tasks().await?.is_empty());
    assert!(foreign.actions().await?.is_empty());
    let history = WorkHistory::new(sql.clone(), scope, bytes);
    let headings = history.tasks().await?;
    assert_eq!(headings.len(), 3);
    assert!(headings[0].terminal);
    assert!(!headings[1].terminal);
    assert_eq!(headings[2].title, "Review third – Δ");
    assert_eq!(
        json!(headings)[2]["attempt"],
        json!({"status":"failed","at_ms":2,"revision":2})
    );
    let mut prior = history.actions().await?;
    assert_eq!(prior.len(), 3);
    assert_eq!(prior[2].status, "dismissed");
    assert_eq!(
        json!(prior)[0],
        json!({"id":"old","task":"old","status":"pending_review","revision":1})
    );
    let old = actions
        .expire_suggestion(&prior[0].id, &prior[0].origin)
        .await?;
    prior[0].refresh(old.clone())?;
    assert_eq!(prior[0].status, "expired");
    assert!(prior[0].refresh(old).is_err());
    f.team = Team::open_hosted(sql.clone(), policy.clone(), "restart".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    let mail = vec![message("third", "peer", None), message("new", "peer", None)];
    let first = collect(&f, &start(&f, true, false, 2).await?, mail.clone(), vec![]).await?;
    let input = prompt(&first)?;
    assert!(!input.to_string().contains("HIDDEN_BODY"));
    assert_eq!(input["current_work"]["tasks"], json!(headings));
    assert_eq!(
        input["current_work"]["actions"].as_array().unwrap().len(),
        3
    );
    assert_eq!(input["changes"].as_array().unwrap().len(), 1);
    assert_eq!(input["changes"][0]["summary"]["source_id"], "new");
    let work = &first["work"];
    verify_again(&f, work, mail, vec![]).await?;
    actions
        .dismiss(&prior[1].id, 1, "New decision".into())
        .await?;
    assert!(
        f.run(14, finish(work, json!({"decision":"quiet"})))
            .await
            .is_err()
    );
    let stopped = f
        .run(15, json!({"op":"fail","attempt":work["attempt"]}))
        .await?;
    assert_eq!(stopped["status"], "incomplete");
    assert!(stopped["last_completed_ms"].is_null());
    Ok(())
}
