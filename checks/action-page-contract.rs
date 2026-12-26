use super::*;
use nanocode_durability_core::SqlStatement;
use org_harness::actions::*;

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let scope = Scope::new(
        OrganizationId::new("action-page")?,
        PrincipalId::new("owner")?,
        ProjectId::new("work")?,
    );
    let bind = |account: &str| -> Result<SessionBinding> {
        Ok(SessionBinding::new(
            SessionId::new(account)?,
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new("work")?,
                AccountId::new(account)?,
                Revision::new("v1")?,
                vec![],
                "Review only".into(),
            )?,
        ))
    };
    let binding = bind("current")?;
    let bytes = NonZeroUsize::new(8000).unwrap();
    let limits = BrainLimits {
        state_bytes: bytes,
        memory: MemoryLimits {
            page_items: NonZeroU32::new(2).unwrap(),
            result_bytes: bytes,
        },
    };
    let brain = Brain::open(sql.clone(), scope.clone(), binding.clone(), limits).await?;
    let tools = brain.tools(Arc::new(Factory(binding.clone())))?;
    let actions = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    for (id, account) in [
        ("a", "current"),
        ("b", "old"),
        ("c", "current"),
        ("d", "current"),
    ] {
        let action = actions
            .prepare(
                ActionId::new(id)?,
                SessionId::new("earlier")?,
                TaskId::new("other")?,
                MessageDraft {
                    account: AccountId::new(account)?,
                    destination: Destination::NewMessage {
                        recipient: format!("{account}@example.test"),
                    },
                    body: "private copy ".repeat(320),
                },
            )
            .await?;
        if id != "d" {
            actions.dismiss(&action.id, 1, "obsolete".into()).await?;
        }
    }
    assert!(matches!(
        actions.list(bytes).await,
        Err(Error::BudgetExceeded { .. })
    ));
    let context = brain.load(&binding).await?;
    let first = serde_json::to_value(&context)?["account_actions"].clone();
    assert_eq!(first["entries"].as_array().unwrap().len(), 1);
    assert_eq!(first["next"], "a");
    assert!(context.render(bytes)?.contains("actions_page"));
    assert_eq!(
        first,
        call(&tools, "actions_page", json!({}), "current", "current").await?
    );
    let second = call(
        &tools,
        "actions_page",
        json!({"after":first["next"]}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(second["next"], "c");
    let last = call(
        &tools,
        "actions_page",
        json!({"after":second["next"]}),
        "current",
        "current",
    )
    .await?;
    assert!(last.get("next").is_none());
    assert_eq!(last["entries"][0]["id"], "d");
    assert_eq!(last["entries"][0]["status"], "pending_review");
    for page in [first, second, last] {
        let data = page.to_string();
        for marker in ["old@example.test", "private copy", "obsolete"] {
            assert!(!data.contains(marker));
        }
    }
    assert!(
        call(
            &tools,
            "actions_page",
            json!({"account":"old"}),
            "current",
            "current"
        )
        .await
        .is_err()
    );
    assert!(
        call(&tools, "actions_page", json!({}), "foreign", "current")
            .await
            .is_err()
    );
    let tiny = NonZeroUsize::new(1).unwrap();
    assert!(matches!(
        actions
            .account_page(&binding, None, limits.memory.page_items, tiny)
            .await,
        Err(Error::BudgetExceeded { .. })
    ));
    let large = NonZeroUsize::new(50000).unwrap();
    let page = actions
        .account_page(&binding, None, limits.memory.page_items, large)
        .await?;
    assert_eq!(page.next().map(ActionId::as_str), Some("c"));
    let other = bind("old")?;
    assert!(
        call(
            &tools,
            "actions_read",
            json!({"id":"b"}),
            "current",
            "current"
        )
        .await
        .is_err()
    );
    assert_eq!(
        call(
            &tools,
            "actions_read",
            json!({"id":"d"}),
            "current",
            "current"
        )
        .await?["id"],
        "d"
    );
    assert_eq!(actions.list(large).await?.len(), 4);
    assert_eq!(actions.list_bound(&binding, large).await?.len(), 3);
    let pending = call(
        &tools,
        "actions_page",
        json!({"search":{}}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(pending["entries"].as_array().unwrap().len(), 1);
    assert_eq!(pending["entries"][0]["id"], "d");
    let created = pending["entries"][0]["created_at_ms"]
        .as_i64()
        .ok_or("missing creation time")?;
    let mut draft = actions.read(&ActionId::new("d")?).await?.message;
    draft.body = "revised private body".into();
    actions.revise(&ActionId::new("d")?, 1, draft).await?;
    let recent = call(
        &tools,
        "actions_page",
        json!({"search":{"recipient":"RENT@EX","kind":"new_message","since_hours":1}}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(recent["entries"][0]["revision"], 2);
    assert_eq!(recent["entries"][0]["created_at_ms"], created);
    let key = serde_json::to_string(&scope)?;
    sql.transaction(
        "fixture.age",
        &[SqlStatement {
            sql: "UPDATE org_action_created SET created='1' WHERE scope=$1 AND id IN ('a','c')",
            params: vec![&key],
        }],
    )
    .await?;
    let historical = json!({"statuses":["dismissed"],"limit":1});
    let history = call(
        &tools,
        "actions_page",
        json!({"search":historical}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(history["entries"][0]["id"], "a");
    let after = history["next"].as_str().ok_or("missing search cursor")?;
    let continuation = call(
        &tools,
        "actions_page",
        json!({"search":historical,"after":after}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(continuation["entries"][0]["id"], "c");
    assert!(continuation.get("next").is_none());
    for query in [
        json!({"search":{},"after":after}),
        json!({"search":{"statuses":[]}}),
        json!({"search":{"statuses":["unknown"]}}),
        json!({"search":{"limit":3}}),
        json!({"search":{"recipient":" "}}),
        json!({"search":{"account":"old"}}),
        json!({"search":{"since_hours":0}}),
    ] {
        assert!(
            call(&tools, "actions_page", query, "current", "current")
                .await
                .is_err()
        );
    }
    assert!(
        actions
            .search(
                &other,
                serde_json::from_value(historical)?,
                Some(after),
                limits.memory.page_items,
                bytes
            )
            .await
            .is_err()
    );
    let cutoff = json!({"search":{"statuses":["dismissed"],"since_hours":1}});
    let old = call(&tools, "actions_page", cutoff.clone(), "current", "current").await?;
    assert_eq!(old["entries"], json!([]));
    sql.transaction(
        "fixture.legacy",
        &[SqlStatement {
            sql: "DELETE FROM org_action_created WHERE scope=$1 AND id='c'",
            params: vec![&key],
        }],
    )
    .await?;
    let legacy = call(&tools, "actions_page", cutoff, "current", "current").await?;
    assert_eq!(legacy["entries"][0]["id"], "c");
    assert_eq!(
        legacy["entries"][0].get("created_at_ms"),
        Some(&Value::Null)
    );
    let staged = actions.stage(
        ActionId::new("0")?,
        SessionId::new("earlier")?,
        TaskId::new("other")?,
        MessageDraft {
            account: AccountId::new("current")?,
            destination: Destination::Reply {
                conversation: "Équipe".into(),
                parent_message: "parent-only".into(),
            },
            body: "private copy ".repeat(900),
        },
    )?;
    sql.transaction("fixture.stage", &staged.indexed_statements())
        .await?;
    let resumed = brain.load(&binding).await?;
    let oversized = serde_json::to_value(resumed)?["account_actions"].clone();
    assert_eq!(oversized["entries"][0]["id"], "0");
    assert_eq!(oversized["entries"][0]["record_exceeds_budget"], true);
    assert_eq!(oversized["next"], "0");
    assert_eq!(
        call(
            &tools,
            "actions_page",
            json!({"after":oversized["next"]}),
            "current",
            "current"
        )
        .await?["entries"][0]["id"],
        "a"
    );
    let reply = call(
        &tools,
        "actions_page",
        json!({"search":{"recipient":"éQui","kind":"reply"}}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(reply["entries"][0]["id"], "0");
    assert!(reply["entries"][0]["created_at_ms"].is_number());
    let ignored = call(
        &tools,
        "actions_page",
        json!({"search":{"recipient":"parent-only"}}),
        "current",
        "current",
    )
    .await?;
    assert_eq!(ignored["entries"], json!([]));
    assert!(matches!(
        actions
            .search(
                &binding,
                ActionSearch::default(),
                None,
                limits.memory.page_items,
                tiny
            )
            .await,
        Err(Error::BudgetExceeded { .. })
    ));
    for page in [
        pending,
        recent,
        history,
        continuation,
        legacy,
        reply,
        oversized,
    ] {
        let data = page.to_string();
        for private in [
            "old@example.test",
            "private copy",
            "revised private body",
            "obsolete",
        ] {
            assert!(!data.contains(private));
        }
    }
    let other_brain = Brain::open(sql, scope, other.clone(), limits).await?;
    let other_tools = other_brain.tools(Arc::new(Factory(other.clone())))?;
    let old_list = call(&other_tools, "actions_list", json!({}), "old", "old").await?;
    assert_eq!(old_list.as_array().unwrap().len(), 1);
    assert_eq!(old_list[0]["id"], "b");
    let other_ctx = other_brain.load(&other).await?;
    assert!(other_ctx.with_action_page(&other, page).is_err());
    Ok(())
}
