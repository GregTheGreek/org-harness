use nanocode_durability_core::{Sql, SqlAccess, SqlRow, SqlStatement, StoreError, StoreFuture};
use remorse::{planning::*, tasks::*, *};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Rollback(Arc<dyn Sql + Send + Sync>);
impl Sql for Rollback {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.0.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        op: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            if op != "tasks.delegate" {
                return self.0.transaction(op, statements).await;
            }
            let mut statements = statements
                .iter()
                .map(|s| SqlStatement {
                    sql: s.sql,
                    params: s.params.clone(),
                })
                .collect::<Vec<_>>();
            statements.push(SqlStatement {
                sql: "INSERT INTO missing_fixture_table VALUES (1)",
                params: vec![],
            });
            self.0.transaction(op, &statements).await
        })
    }
}
pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let bytes = NonZeroUsize::new(1_000_000).unwrap();
    let scope = Scope::new(
        OrganizationId::new("planning-parity")?,
        PrincipalId::new("owner")?,
        ProjectId::new("work")?,
    );
    let store = PlanningStore::open(sql.clone(), &scope, bytes).await?;
    assert!(
        PlanningStore::open(
            sql.clone(),
            &Scope::space(
                scope.organization().clone(),
                &SpaceId::new("shared-planning")?
            ),
            bytes,
        )
        .await
        .is_err()
    );
    let account = AccountId::new("local")?;
    let records = records::RecordStore::open(sql.clone(), scope.clone(), account.clone(), bytes)
        .await?
        .load()
        .await?;
    let inputs = Inputs {
        tasks: &[],
        actions: &[],
        records: &records,
        now_ms: 1,
    };
    for invalid in [
        "2025-02-29",
        "2026-04-31",
        "2026-00-01",
        "0000-01-01",
        "2026-1-01",
    ] {
        assert!(valid_date(invalid).is_err(), "{invalid}");
    }
    valid_date("2024-02-29")?;
    valid_date("2000-02-29")?;
    for text in [
        "Στείλε την πρόταση",
        "完成提案",
        "إرسال الاقتراح",
        "Ship it",
        "Send the email",
    ] {
        assert!(check(Kind::OneThing, text).ok);
        assert!(check(Kind::Goal, text).ok);
    }
    assert!(!check(Kind::Goal, " ").ok);
    assert!(!check(Kind::Goal, &"x".repeat(MAX_TEXT + 1)).ok);
    let original = store.load().await?;
    let saved = apply(
        &store,
        &inputs,
        Command::Commit {
            date: "2026-12-23".into(),
            revision: 0,
            focus: CommitFocus::Typed {
                text: "Στείλε την πρόταση".into(),
                goal: true,
            },
            priorities: vec![],
        },
    )
    .await?;
    assert_eq!(saved["revision"], 1);
    assert_eq!(saved["plan"]["focus"]["text"], "Στείλε την πρόταση");
    assert!(store.save(&original).await.is_err());
    assert!(
        apply(
            &store,
            &inputs,
            Command::Commit {
                date: "2026-12-23".into(),
                revision: 0,
                focus: CommitFocus::Light {},
                priorities: vec![]
            }
        )
        .await
        .is_err()
    );
    let mut state = store.load().await?;
    for year in 1900..1992 {
        state.days.insert(
            format!("{year}-01-01"),
            DayPlan {
                focus: Focus::Light {},
                priorities: vec![],
                committed_at_ms: 1,
            },
        );
    }
    let state = store.save(&state).await?;
    assert_eq!(state.days.len(), 93, "no silent 90-day deletion");
    assert_eq!(
        PlanningStore::open(sql.clone(), &scope, bytes)
            .await?
            .load()
            .await?,
        state
    );
    assert!(
        PlanningStore::open(sql.clone(), &scope, NonZeroUsize::new(1).unwrap())
            .await?
            .load()
            .await
            .is_err()
    );
    let mut invalid = state.clone();
    invalid.goals[0].created_at_ms = -1;
    assert!(store.save(&invalid).await.is_err());
    for other in [
        Scope::new(
            scope.organization().clone(),
            PrincipalId::new("peer")?,
            scope.project().clone(),
        ),
        Scope::new(
            OrganizationId::new("other-planning-org")?,
            scope.principal().clone(),
            scope.project().clone(),
        ),
    ] {
        let other_store = PlanningStore::open(sql.clone(), &other, bytes).await?;
        assert_eq!(other_store.load().await?, Planning::default());
        assert!(
            apply(
                &other_store,
                &inputs,
                Command::Today {
                    date: "2026-12-23".into()
                }
            )
            .await
            .is_err()
        );
    }
    let moved = Scope::new(
        scope.organization().clone(),
        scope.principal().clone(),
        ProjectId::new("new-project")?,
    );
    assert_eq!(
        PlanningStore::open(sql.clone(), &moved, bytes)
            .await?
            .load()
            .await?,
        state
    );
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let intent = TaskDelegation {
        role: RoleId::new("executive")?,
        details: TaskDetails {
            title: "Inspect evidence".into(),
            rationale: "Explicit delegation".into(),
            description: "Read only; do not send or publish memory".into(),
        },
    };
    let binding = |id: &str, session: &str| -> Result<SessionBinding> {
        Ok(SessionBinding::new(
            SessionId::new(session)?,
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new(id)?,
                account.clone(),
                Revision::new("fixture")?,
                vec![],
                "No effects without approval".into(),
            )?,
        ))
    };
    let faulted = ScopedTasks::open(Arc::new(Rollback(sql.clone())), scope.clone(), bytes).await?;
    let failed = binding("rollback", "rollback-session")?;
    assert!(faulted.delegate(failed.clone(), &intent, 1).await.is_err());
    assert!(tasks.read(failed.context().task()).await.is_err());
    assert!(
        tasks
            .delegated(failed.context().task(), &intent)
            .await?
            .is_none()
    );
    let bound = binding("stable-request", "first-session")?;
    let first = tasks.delegate(bound.clone(), &intent, 1).await?;
    assert!(matches!(first.state(), TaskState::Running { .. }));
    assert_eq!(first.revision(), 2);
    let retry = tasks
        .delegate(binding("stable-request", "different-session")?, &intent, 2)
        .await?;
    assert_eq!(retry.binding(), &bound);
    let mut changed = intent.clone();
    changed.details.description = "Different intent".into();
    assert!(tasks.delegate(bound.clone(), &changed, 3).await.is_err());
    assert!(
        tasks
            .delegated(bound.context().task(), &changed)
            .await
            .is_err()
    );
    let waiting = tasks
        .change(
            &bound,
            2,
            TaskChange::RequestInput {
                request: RequestId::new("question")?,
                message: "Which evidence?".into(),
            },
            3,
        )
        .await?;
    let current = [waiting.clone()];
    let current_inputs = Inputs {
        tasks: &current,
        ..inputs
    };
    let suggestions = apply(
        &store,
        &current_inputs,
        Command::Today {
            date: "2026-12-23".into(),
        },
    )
    .await?;
    let suggested = suggestions["suggestions"][0]["id"]
        .as_str()
        .ok_or("missing suggestion")?
        .to_string();
    let cancelled = tasks
        .change(
            &bound,
            waiting.revision(),
            TaskChange::Cancel {
                reason: "No longer needed".into(),
            },
            4,
        )
        .await?;
    let newer = [cancelled];
    assert!(
        apply(
            &store,
            &Inputs {
                tasks: &newer,
                ..current_inputs
            },
            Command::Commit {
                date: "2026-12-23".into(),
                revision: state.revision,
                focus: CommitFocus::Suggestion { id: suggested },
                priorities: vec![]
            }
        )
        .await
        .is_err()
    );
    let reopened = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    assert!(
        reopened
            .delegate(binding("stable-request", "third-session")?, &intent, 5)
            .await?
            .state()
            .terminal()
    );
    let encoded_scope = serde_json::to_string(&scope)?;
    let rows = sql
        .run(
            SqlAccess::Read,
            "planning.outbox_count",
            &[SqlStatement {
                sql: "SELECT COUNT(*) FROM org_task_outbox WHERE scope=$1 AND id=$2",
                params: vec![&encoded_scope, "stable-request"],
            }],
        )
        .await?;
    assert_eq!(rows[0][0][0].as_deref(), Some("1"));
    let private = Scope::new(
        scope.organization().clone(),
        PrincipalId::new("peer")?,
        scope.project().clone(),
    );
    assert!(
        ScopedTasks::open(sql.clone(), private, bytes)
            .await?
            .read(bound.context().task())
            .await
            .is_err()
    );
    let actions = actions::ActionStore::open(sql.clone())
        .await?
        .scoped(scope.clone());
    assert!(actions.list(bytes).await?.is_empty());
    assert_eq!(
        store.load().await?,
        state,
        "planning does not implicitly change after tasks"
    );
    Box::pin(attention(
        sql.clone(),
        &store,
        &current_inputs,
        &moved,
        bytes,
    ))
    .await?;
    Ok(
        json!({"calendar_and_unicode":true,"planning_cas":true,"reopen_and_budget":true,"no_silent_retention":true,"member_org_and_input_scope_isolation":true,"shared_person_across_projects":true,"atomic_delegation_rollback":true,"stable_intent_and_session":true,"changed_intent_rejected":true,"terminal_retry_no_replay":true,"single_start_event":true,"stale_suggestions_rejected":true,"no_external_approval_or_effect":true}),
    )
}

async fn attention(
    sql: Arc<dyn Sql + Send + Sync>,
    store: &PlanningStore,
    inputs: &Inputs<'_>,
    moved: &Scope,
    bytes: NonZeroUsize,
) -> Result {
    let date = "2026-12-23";
    let today = || Command::Today { date: date.into() };
    let scope = store.scope();
    let mut draft = actions::Action {
        format: 1,
        id: ActionId::new("proposal")?,
        scope: scope.clone(),
        origin: SessionId::new("first-session")?,
        task: TaskId::new("stable-request")?,
        revision: 1,
        message: actions::MessageDraft {
            account: inputs.records.account.clone(),
            destination: actions::Destination::NewMessage {
                recipient: "reviewer".into(),
            },
            body: "Check the date".into(),
        },
        state: actions::ActionState::PendingReview,
    };
    let drafts = [draft.clone()];
    let context = Inputs {
        actions: &drafts,
        ..*inputs
    };
    let list = apply(store, &context, today()).await?;
    let revision = list["revision"].as_u64().unwrap();
    let id = |i: usize| list["suggestions"][i]["id"].as_str().unwrap().to_string();
    let dismiss = |rev| Command::Suppress {
        revision: rev,
        id: id(0),
        decision: Suppression::Dismissed {
            reason: "Handled elsewhere".into(),
        },
    };
    let snooze = |until_ms| Command::Suppress {
        revision: revision + 1,
        id: id(1),
        decision: Suppression::Snoozed {
            reason: "Awaiting input".into(),
            until_ms,
        },
    };
    apply(store, &context, dismiss(revision)).await?;
    assert!(apply(store, &context, dismiss(revision)).await.is_err());
    assert!(apply(store, &context, snooze(1)).await.is_err());
    apply(store, &context, snooze(10)).await?;
    let reopened = PlanningStore::open(sql.clone(), scope, bytes).await?;
    let quiet = apply(&reopened, &context, today()).await?;
    assert_eq!(quiet["suggestions"], json!([]));
    assert_eq!(quiet["overnight"]["needs_you"], 0);
    assert_eq!(quiet["suppressed"][id(0)]["reason"], "Handled elsewhere");
    assert_eq!(quiet["suppressed"][id(1)]["until_ms"], 10);
    assert!(
        apply(
            &reopened,
            &context,
            Command::Commit {
                revision: revision + 2,
                date: date.into(),
                focus: CommitFocus::Suggestion { id: id(1) },
                priorities: vec![]
            }
        )
        .await
        .is_err()
    );
    let awake = apply(
        store,
        &Inputs {
            now_ms: 10,
            ..context
        },
        today(),
    )
    .await?;
    assert_eq!(awake["suggestions"].as_array().unwrap().len(), 1);
    draft.revision = 2;
    draft.message.body = "Updated date".into();
    let updated = [draft.clone()];
    let changed = Inputs {
        actions: &updated,
        ..context
    };
    let next = apply(store, &changed, today()).await?;
    assert_eq!(next["suggestions"][0]["id"], "draft:proposal:2");
    assert!(
        apply(
            store,
            &changed,
            Command::Restore {
                revision: revision + 2,
                id: id(1)
            }
        )
        .await
        .is_err()
    );
    let mut other = inputs.records.clone();
    other.scope = moved.clone();
    let other_store = PlanningStore::open(sql, moved, bytes).await?;
    let mut unrelated = drafts[0].clone();
    unrelated.scope = moved.clone();
    let other = apply(
        &other_store,
        &Inputs {
            actions: &[unrelated],
            tasks: &[],
            records: &other,
            now_ms: 2,
        },
        today(),
    )
    .await?;
    assert_eq!(other["suggestions"][0]["id"], id(1));
    assert_eq!(other["suppressed"], json!({}));
    apply(
        store,
        &changed,
        Command::Restore {
            revision: revision + 2,
            id: id(0),
        },
    )
    .await?;
    assert_eq!(
        apply(store, &changed, today()).await?["suggestions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(draft.state, actions::ActionState::PendingReview);
    Ok(())
}
