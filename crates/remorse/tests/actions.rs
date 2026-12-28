#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{actions::*, *};
use std::{num::NonZeroUsize, sync::Arc};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct BreakOutbox {
    inner: Arc<Sqlite>,
}
impl nanocode_durability_core::Sql for BreakOutbox {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.inner.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [nanocode_durability_core::SqlStatement<'a>],
    ) -> nanocode_durability_core::StoreFuture<
        'a,
        std::result::Result<
            Vec<Vec<nanocode_durability_core::SqlRow>>,
            nanocode_durability_core::StoreError,
        >,
    > {
        Box::pin(async move {
            if operation == "actions.transition" {
                let mut broken = statements.to_vec();
                broken[1] = nanocode_durability_core::SqlStatement {
                    sql: "INSERT INTO injected_missing_table VALUES (1)",
                    params: vec![],
                };
                self.inner.transaction(operation, &broken).await
            } else {
                self.inner.transaction(operation, statements).await
            }
        })
    }
}

#[test]
fn action_and_event_commit_or_rollback_together() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let faulty = ActionStore::open(Arc::new(BreakOutbox { inner: sql.clone() }))
            .await?
            .scoped(scope("alice"));
        assert!(draft(&faulty, "a").await.is_err());
        let reopened = ActionStore::open(sql).await?.scoped(scope("alice"));
        assert!(matches!(
            reopened.read(&ActionId::new("a")?).await,
            Err(Error::NotFound)
        ));
        assert!(
            reopened
                .pending_events(NonZeroUsize::new(10_000).unwrap())
                .await?
                .is_empty()
        );
        Ok(())
    })
}
fn scope(user: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(user).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn sql() -> Result<Arc<Sqlite>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/actions")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&path)?;
    Ok(Arc::new(Sqlite::open(
        &path.join("state.sqlite"),
        Synchronous::Full,
    )?))
}
fn message(body: &str) -> MessageDraft {
    MessageDraft {
        account: AccountId::new("crm").unwrap(),
        destination: Destination::Reply {
            conversation: "thread-1".into(),
            parent_message: "message-1".into(),
        },
        body: body.into(),
    }
}
fn authority() -> AccountAuthority {
    AccountAuthority {
        scope: scope("alice"),
        account: AccountId::new("crm").unwrap(),
        connection_revision: Revision::new("credentials-v1").unwrap(),
        expires_at_ms: 1000,
        send_enabled: true,
    }
}
async fn draft(actions: &ScopedActions, id: &str) -> Result<Action> {
    Ok(actions
        .prepare(
            ActionId::new(id)?,
            SessionId::new("creator")?,
            TaskId::new("task")?,
            message("First draft"),
        )
        .await?)
}
fn receipt(ticket: &DispatchTicket) -> Result<ProviderReceipt> {
    Ok(ProviderReceipt {
        attempt: ticket.attempt().clone(),
        provider_id: "provider-message-1".into(),
        account: ticket.message().account.clone(),
        payload_digest: ticket.message().digest()?,
        accepted_at_ms: 20,
    })
}

fn binding() -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new("creator")?,
        ContextSnapshot::new(
            scope("alice"),
            TaskId::new("task")?,
            AccountId::new("crm")?,
            Revision::new("v1")?,
            vec![],
            "Review canonical outcomes, never resend.".into(),
        )?,
    ))
}

#[test]
fn durable_inbox_admission_survives_missing_outbox_ack() -> Result {
    use nanocode::session_host::{SessionLog, TurnState};
    use remorse::continuation::*;
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql.clone()).await?.scoped(scope("alice"));
        draft(&actions, "a").await?;
        let event = actions
            .pending_events(NonZeroUsize::new(10_000).unwrap())
            .await?
            .remove(0);
        let migrated = SessionLog::migrate(&*sql).await?;
        let first = SessionLog::new(sql.clone(), "creator", &migrated);
        let receipt = enqueue_action_event(&actions, &binding()?, &event, &first).await?;
        assert!(!receipt.already_admitted);
        assert_eq!(receipt.state, TurnState::Queued);
        drop(first);
        let reopened = SessionLog::new(sql, "creator", &migrated);
        let repeated = relay_action_event(&actions, &binding()?, &event, &reopened).await?;
        assert!(repeated.already_admitted);
        assert_eq!(repeated.request, receipt.request);
        assert_eq!(reopened.pending().await?.len(), 1);
        assert!(
            actions
                .pending_events(NonZeroUsize::new(10_000).unwrap())
                .await?
                .is_empty()
        );
        let again = relay_action_event(&actions, &binding()?, &event, &reopened).await?;
        assert!(again.already_admitted);
        Ok(())
    })
}

#[test]
fn event_admission_checks_canonical_event_scope_destination_and_budget() -> Result {
    use nanocode::session_host::SessionLog;
    use remorse::continuation::*;
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = ActionStore::open(sql.clone()).await?;
        let actions = store.scoped(scope("alice"));
        draft(&actions, "a").await?;
        let event = actions
            .pending_events(NonZeroUsize::new(10_000).unwrap())
            .await?
            .remove(0);
        let migrated = SessionLog::migrate(&*sql).await?;
        let other = SessionLog::new(sql.clone(), "wrong-session", &migrated);
        assert!(matches!(
            relay_action_event(&actions, &binding()?, &event, &other).await,
            Err(Error::WrongSession)
        ));
        let log = SessionLog::new(sql, "creator", &migrated).logical_limit(1);
        let mut forged = event.clone();
        forged.status = "verified".into();
        assert!(matches!(
            relay_action_event(&actions, &binding()?, &forged, &log).await,
            Err(Error::InvalidRecord)
        ));
        assert!(
            relay_action_event(&store.scoped(scope("bob")), &binding()?, &event, &log)
                .await
                .is_err()
        );
        assert!(matches!(
            relay_action_event(&actions, &binding()?, &event, &log).await,
            Err(Error::BudgetExceeded { .. })
        ));
        assert!(log.pending().await?.is_empty());
        assert_eq!(
            actions
                .pending_events(NonZeroUsize::new(10_000).unwrap())
                .await?
                .len(),
            1
        );
        Ok(())
    })
}

#[test]
fn model_tools_cannot_approve_rebind_or_write_after_budget_failure() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = ActionStore::open(sql).await?;
        let tools = ActionTools::new(binding()?, &store, NonZeroUsize::new(10_000).unwrap()).into_tools();
        assert_eq!(tools.len(),5);
        let prepare = &tools[0];
        for (session, input) in [
            ("foreign",json!({"id":"a","destination":{"kind":"new_message","recipient":"a"},"body":"x"})),
            ("creator",json!({"id":"a","destination":{"kind":"new_message","recipient":"a"},"body":"x","account":"other"})),
            ("creator",json!({"id":"a","destination":{"kind":"new_message","recipient":"a"},"body":"x","approved":true})),
        ] {
            let result = prepare.execute(ToolInput::Function(serde_json::value::to_raw_value(&input)?),ToolContext::new("test",session,"call",&[],usize::MAX)).await?;
            assert!(!result.success);
        }
        let tiny = ActionTools::new(binding()?, &store, NonZeroUsize::new(1).unwrap()).into_tools();
        let result = tiny[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&json!({"id":"a","destination":{"kind":"new_message","recipient":"a"},"body":"x"}))?),ToolContext::new("test","creator","call",&[],usize::MAX)).await?;
        assert!(!result.success);
        assert!(store.scoped(scope("alice")).list(NonZeroUsize::new(10_000).unwrap()).await?.is_empty());
        Ok(())
    })
}

#[test]
fn model_revision_keeps_destination_and_requires_fresh_review() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = ActionStore::open(sql).await?;
        let actions = store.scoped(scope("alice"));
        let original = draft(&actions, "a").await?;
        let approved = actions
            .approve(&original.id, original.revision, &authority(), 1, 50)
            .await?;
        let tools =
            ActionTools::new(binding()?, &store, NonZeroUsize::new(10_000).unwrap()).into_tools();
        let revise = &tools[3];
        let args = json!({"id":"a","revision":approved.revision,"body":"Revised wording"});
        let result = revise
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&args)?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(result.success);
        let current = actions.read(&original.id).await?;
        assert_eq!(current.message.destination, original.message.destination);
        assert_eq!(current.message.account, original.message.account);
        assert_eq!(current.message.body, "Revised wording");
        assert!(matches!(current.state, ActionState::PendingReview));
        assert!(
            actions
                .claim(
                    &current.id,
                    current.revision,
                    &authority(),
                    2,
                    RequestId::new("stale-approval")?
                )
                .await
                .is_err()
        );
        let stale = revise
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&args)?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!stale.success);
        let dismissed = actions
            .dismiss(&current.id, current.revision, "User declined".into())
            .await?;
        assert!(
            actions
                .claim(
                    &dismissed.id,
                    dismissed.revision,
                    &authority(),
                    3,
                    RequestId::new("dismissed")?
                )
                .await
                .is_err()
        );
        Ok(())
    })
}

#[test]
fn model_dismissal_is_revision_account_state_and_budget_checked() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = ActionStore::open(sql.clone()).await?;
        let actions = store.scoped(scope("alice"));
        let original = draft(&actions, "withdraw").await?;
        let tools =
            ActionTools::new(binding()?, &store, NonZeroUsize::new(10_000).unwrap()).into_tools();
        let dismiss = &tools[4];
        assert_eq!(dismiss.definition().name(), "actions_dismiss");
        for (session, input) in [
            (
                "foreign",
                json!({"id":"withdraw","revision":1,"reason":"User abandoned"}),
            ),
            (
                "creator",
                json!({"id":"withdraw","revision":2,"reason":"Stale"}),
            ),
            (
                "creator",
                json!({"id":"withdraw","revision":1,"reason":"  "}),
            ),
            (
                "creator",
                json!({"id":"withdraw","revision":1,"reason":"User abandoned","task":"override"}),
            ),
        ] {
            let result = dismiss
                .execute(
                    ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                    ToolContext::new("test", session, "call", &[], usize::MAX),
                )
                .await?;
            assert!(!result.success);
            assert_eq!(actions.read(&original.id).await?, original);
        }
        let tiny = ActionTools::new(binding()?, &store, NonZeroUsize::new(1).unwrap()).into_tools();
        let input = json!({"id":"withdraw","revision":1,"reason":"User abandoned"});
        let result = tiny[4]
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        assert_eq!(actions.read(&original.id).await?, original);
        let result = dismiss
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(result.success);
        let current = actions.read(&original.id).await?;
        assert_eq!(current.revision, 2);
        assert_eq!(current.message, original.message);
        assert!(matches!(current.state, ActionState::Dismissed { .. }));
        let repeated = dismiss
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({
                    "id":"withdraw","revision":2,"reason":"Again"
                }))?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!repeated.success);
        assert_eq!(actions.read(&original.id).await?, current);
        let mut foreign_message = message("other account draft");
        foreign_message.account = AccountId::new("other-account")?;
        let foreign = actions
            .prepare(
                ActionId::new("other-account")?,
                SessionId::new("creator")?,
                TaskId::new("task")?,
                foreign_message,
            )
            .await?;
        let foreign_result = dismiss
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({
                    "id":"other-account","revision":1,"reason":"Wrong account"
                }))?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!foreign_result.success);
        assert_eq!(actions.read(&foreign.id).await?, foreign);
        let dispatched = draft(&actions, "dispatched").await?;
        let approved = actions
            .approve(&dispatched.id, 1, &authority(), 1, 50)
            .await?;
        let ticket = actions
            .claim(
                &dispatched.id,
                approved.revision,
                &authority(),
                2,
                RequestId::new("dispatch")?,
            )
            .await?;
        let executing = actions.read(&dispatched.id).await?;
        let result = dismiss
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({
                    "id":"dispatched","revision":executing.revision,"reason":"Cannot unsend"
                }))?),
                ToolContext::new("test", "creator", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        assert_eq!(actions.read(&dispatched.id).await?, executing);
        drop(ticket);
        let reopened = ActionStore::open(sql).await?.scoped(scope("alice"));
        assert_eq!(reopened.read(&original.id).await?, current);
        Ok(())
    })
}

#[test]
fn approval_dispatch_acceptance_and_readback_are_distinct() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql).await?.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        assert!(
            actions
                .claim(
                    &first.id,
                    first.revision,
                    &authority(),
                    1,
                    RequestId::new("unapproved")?
                )
                .await
                .is_err()
        );
        let revised = actions
            .revise(
                &first.id,
                first.revision,
                message("Human-edited exact content"),
            )
            .await?;
        assert!(matches!(
            actions
                .approve(&first.id, first.revision, &authority(), 2, 100)
                .await,
            Err(Error::RevisionConflict)
        ));
        let approved = actions
            .approve(&revised.id, revised.revision, &authority(), 2, 100)
            .await?;
        let ticket = actions
            .claim(
                &approved.id,
                approved.revision,
                &authority(),
                3,
                RequestId::new("dispatch")?,
            )
            .await?;
        assert_eq!(ticket.message().body, "Human-edited exact content");
        let accepted = actions
            .finish(
                ticket,
                ProviderOutcome::Accepted(ProviderReceipt {
                    attempt: RequestId::new("dispatch")?,
                    provider_id: "p1".into(),
                    account: AccountId::new("crm")?,
                    payload_digest: revised.message.digest()?,
                    accepted_at_ms: 4,
                }),
            )
            .await?;
        assert!(matches!(accepted.state, ActionState::Accepted { .. }));
        let wrong = Readback {
            provider_id: "p1".into(),
            message: message("Different body"),
            observed_at_ms: 5,
        };
        assert!(
            actions
                .verify(&accepted.id, accepted.revision, wrong)
                .await
                .is_err()
        );
        let verified = actions
            .verify(
                &accepted.id,
                accepted.revision,
                Readback {
                    provider_id: "p1".into(),
                    message: revised.message,
                    observed_at_ms: 5,
                },
            )
            .await?;
        assert!(matches!(verified.state, ActionState::Verified { .. }));
        Ok(())
    })
}

#[test]
fn edit_after_approval_invalidates_the_grant() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql).await?.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 100)
            .await?;
        let edit = actions
            .revise(
                &approved.id,
                approved.revision,
                message("Changed after approval"),
            )
            .await?;
        assert!(matches!(edit.state, ActionState::PendingReview));
        assert!(
            actions
                .claim(
                    &edit.id,
                    edit.revision,
                    &authority(),
                    2,
                    RequestId::new("blocked")?
                )
                .await
                .is_err()
        );
        Ok(())
    })
}

#[test]
fn denied_expired_revoked_and_rebound_actions_cannot_dispatch() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql).await?.scoped(scope("alice"));
        let denied = draft(&actions, "denied").await?;
        let denied = actions
            .dismiss(&denied.id, denied.revision, "User declined".into())
            .await?;
        assert!(
            actions
                .claim(
                    &denied.id,
                    denied.revision,
                    &authority(),
                    2,
                    RequestId::new("denied")?
                )
                .await
                .is_err()
        );
        let first = draft(&actions, "expiry").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 2)
            .await?;
        assert!(
            actions
                .claim(
                    &approved.id,
                    approved.revision,
                    &authority(),
                    2,
                    RequestId::new("expired")?
                )
                .await
                .is_err()
        );
        assert!(matches!(
            actions.read(&first.id).await?.state,
            ActionState::Expired
        ));
        let first = draft(&actions, "revoked").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 100)
            .await?;
        let mut revoked = authority();
        revoked.send_enabled = false;
        assert!(matches!(
            actions
                .claim(
                    &approved.id,
                    approved.revision,
                    &revoked,
                    2,
                    RequestId::new("revoked")?
                )
                .await,
            Err(Error::AccessDenied)
        ));
        let mut rebound = authority();
        rebound.connection_revision = Revision::new("credentials-v2")?;
        assert!(matches!(
            actions
                .claim(
                    &approved.id,
                    approved.revision,
                    &rebound,
                    2,
                    RequestId::new("rebound")?
                )
                .await,
            Err(Error::AccessDenied)
        ));
        let mut wrong = authority();
        wrong.account = AccountId::new("other-account")?;
        assert!(matches!(
            actions
                .claim(
                    &approved.id,
                    approved.revision,
                    &wrong,
                    2,
                    RequestId::new("wrong-account")?
                )
                .await,
            Err(Error::AccessDenied)
        ));
        Ok(())
    })
}

#[test]
fn concurrent_claims_for_the_same_attempt_produce_one_ticket() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql).await?.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 100)
            .await?;
        let mut tasks = vec![];
        for _ in 0..2 {
            let actions = actions.clone();
            let approved = approved.clone();
            tasks.push(nanocode_executor::spawn(async move {
                actions
                    .claim(
                        &approved.id,
                        approved.revision,
                        &authority(),
                        2,
                        RequestId::new("same-attempt").unwrap(),
                    )
                    .await
            }));
        }
        let mut count = 0;
        for task in tasks {
            if task.await?.is_ok() {
                count += 1;
            }
        }
        assert_eq!(count, 1);
        Ok(())
    })
}

#[test]
fn restart_and_unknown_outcome_require_reconciliation_not_replay() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql.clone()).await?.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 100)
            .await?;
        let ticket = actions
            .claim(
                &approved.id,
                approved.revision,
                &authority(),
                2,
                RequestId::new("stable-attempt")?,
            )
            .await?;
        let provider_receipt = receipt(&ticket)?;
        drop(ticket);
        let restored = ActionStore::open(sql).await?.scoped(scope("alice"));
        let interrupted = restored.read(&first.id).await?;
        assert!(matches!(interrupted.state, ActionState::Executing { .. }));
        assert!(
            restored
                .claim(
                    &interrupted.id,
                    interrupted.revision,
                    &authority(),
                    3,
                    RequestId::new("never-retry")?
                )
                .await
                .is_err()
        );
        let unknown = restored
            .reconcile(
                &first.id,
                interrupted.revision,
                ProviderOutcome::Unknown(
                    "process stopped after claim; provider outcome unresolved".into(),
                ),
            )
            .await?;
        assert!(
            restored
                .claim(
                    &unknown.id,
                    unknown.revision,
                    &authority(),
                    4,
                    RequestId::new("never-retry")?
                )
                .await
                .is_err()
        );
        let accepted = restored
            .reconcile(
                &unknown.id,
                unknown.revision,
                ProviderOutcome::Accepted(provider_receipt),
            )
            .await?;
        assert!(matches!(accepted.state, ActionState::Accepted { .. }));
        Ok(())
    })
}

#[test]
fn receipts_must_correlate_the_attempt_account_and_payload() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let actions = ActionStore::open(sql).await?.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        let approved = actions
            .approve(&first.id, first.revision, &authority(), 1, 100)
            .await?;
        let ticket = actions
            .claim(
                &approved.id,
                approved.revision,
                &authority(),
                2,
                RequestId::new("attempt")?,
            )
            .await?;
        let mut wrong = receipt(&ticket)?;
        wrong.attempt = RequestId::new("different-attempt")?;
        assert!(
            actions
                .finish(ticket, ProviderOutcome::Accepted(wrong))
                .await
                .is_err()
        );
        assert!(matches!(
            actions.read(&first.id).await?.state,
            ActionState::Executing { .. }
        ));
        Ok(())
    })
}

#[test]
fn actions_and_outbox_are_scoped_and_survive_new_session_ownership() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = ActionStore::open(sql).await?;
        let actions = store.scoped(scope("alice"));
        let first = draft(&actions, "a").await?;
        let other = store.scoped(scope("bob"));
        assert!(matches!(other.read(&first.id).await, Err(Error::NotFound)));
        assert!(
            other
                .list(NonZeroUsize::new(10_000).unwrap())
                .await?
                .is_empty()
        );
        assert!(
            other
                .pending_events(NonZeroUsize::new(10_000).unwrap())
                .await?
                .is_empty()
        );
        let again = store.scoped(scope("alice"));
        assert_eq!(
            again.list(NonZeroUsize::new(10_000).unwrap()).await?.len(),
            1
        );
        let events = again
            .pending_events(NonZeroUsize::new(10_000).unwrap())
            .await?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].revision, first.revision);
        assert!(other.acknowledge_event(&events[0]).await.is_err());
        again.acknowledge_event(&events[0]).await?;
        again.acknowledge_event(&events[0]).await?;
        assert!(
            again
                .pending_events(NonZeroUsize::new(10_000).unwrap())
                .await?
                .is_empty()
        );
        Ok(())
    })
}

#[test]
fn reply_validation_requires_actual_parent_identifiers() -> Result {
    let mut draft = message("Re: is not a destination");
    draft.destination = Destination::Reply {
        conversation: "thread".into(),
        parent_message: "".into(),
    };
    assert!(draft.validate().is_err());
    Ok(())
}

#[test]
fn writer_preview_fences_schema_route_payload_and_revision_through_readback() -> Result {
    runtime()?.block_on(async {
        let sql = sql()?;
        let actions = ActionStore::open(sql.clone()).await?.scoped(scope("alice"));
        let original = draft(&actions, "preview").await?;
        let preview = actions
            .writer_preview(&original.id, 1, &authority(), 1)
            .await?;
        assert_eq!(preview.message, original.message);
        assert_eq!(preview.schema, WriterSchema::MessageV1);
        let mut unsupported = serde_json::to_value(&preview)?;
        unsupported["schema"] = serde_json::json!("message.v2");
        assert!(serde_json::from_value::<WriterPreview>(unsupported).is_err());
        let mut changed = preview.clone();
        changed.message.body = "altered".into();
        changed.payload_digest = changed.message.digest()?;
        let mut rebound = authority();
        rebound.connection_revision = Revision::new("other")?;
        assert!(
            actions
                .approve_preview(&preview, &rebound, 2, 50)
                .await
                .is_err()
        );
        assert!(
            actions
                .approve_preview(&original.copy_preview()?, &authority(), 2, 50)
                .await
                .is_err()
        );
        assert!(
            actions
                .approve_preview(&changed, &authority(), 2, 50)
                .await
                .is_err()
        );
        let edited = actions.revise(&original.id, 1, message("New copy")).await?;
        assert!(
            actions
                .approve_preview(&preview, &authority(), 2, 50)
                .await
                .is_err()
        );
        let preview = actions
            .writer_preview(&edited.id, 2, &authority(), 2)
            .await?;
        let approved = actions
            .approve_preview(&preview, &authority(), 2, 50)
            .await?;
        let actions = ActionStore::open(sql.clone()).await?.scoped(scope("alice"));
        assert_eq!(actions.read(&edited.id).await?.reviewed_preview()?, preview);
        let ticket = actions
            .claim(
                &edited.id,
                approved.revision,
                &authority(),
                3,
                RequestId::new("attempt")?,
            )
            .await?;
        assert_eq!(ticket.preview()?, preview);
        let receipt = receipt(&ticket)?;
        let readback = Readback {
            message: edited.message,
            observed_at_ms: 21,
            provider_id: receipt.provider_id.clone(),
        };
        let accepted = actions
            .finish(ticket, ProviderOutcome::Accepted(receipt))
            .await?;
        assert_eq!(accepted.reviewed_preview()?, preview);
        let verified = actions
            .verify(&edited.id, accepted.revision, readback)
            .await?;
        assert_eq!(verified.reviewed_preview()?, preview);
        sql.close().await?;
        Ok(())
    })
}
