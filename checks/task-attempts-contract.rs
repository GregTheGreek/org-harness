use nanocode_durability_core::{Sql, SqlAccess, SqlRow, SqlStatement, StoreError, StoreFuture};
use org_harness::{tasks::*, *};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct ReplyLoss {
    sql: Arc<dyn Sql + Send + Sync>,
    lose: AtomicBool,
    rollback: bool,
}
impl Sql for ReplyLoss {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            if operation == "tasks.attempts.finish" && self.rollback {
                let mut broken = statements.to_vec();
                broken[1] = SqlStatement {
                    sql: "INSERT INTO missing_attempt_finish VALUES (1)",
                    params: vec![],
                };
                return self.sql.transaction(operation, &broken).await;
            }
            let result = self.sql.transaction(operation, statements).await?;
            if operation == "tasks.attempts.finish" && self.lose.swap(false, Ordering::SeqCst) {
                return Err(StoreError::Backend("committed finish response lost".into()));
            }
            Ok(result)
        })
    }
}

fn scope(principal: &str) -> Result<Scope> {
    Ok(Scope::new(
        OrganizationId::new("attempts-contract")?,
        PrincipalId::new(principal)?,
        ProjectId::new("project")?,
    ))
}

fn binding(principal: &str, task: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(format!("session-{task}"))?,
        ContextSnapshot::new(
            scope(principal)?,
            TaskId::new(task)?,
            AccountId::new("fixture-account")?,
            Revision::new("fixture-v1")?,
            vec![],
            "Credential-free attempt finalization check".into(),
        )?,
    ))
}

async fn start(tasks: &ScopedTasks, binding: &SessionBinding) -> Result<Task> {
    let task = tasks
        .create(
            binding.clone(),
            TaskDetails {
                title: "Inspect a durable attempt".into(),
                rationale: "A lost response must not change the outcome".into(),
                description: "No model request or external action".into(),
            },
        )
        .await?;
    Ok(tasks
        .change(binding, task.revision(), TaskChange::Start {}, 1)
        .await?)
}

async fn reject_identity_changes(
    attempts: &TaskAttempts,
    binding: &SessionBinding,
    reserved: &TaskAttempt,
) -> Result<()> {
    let mut changed = reserved.clone();
    changed.revision += 1;
    assert!(attempts.finish(binding, &changed, Ok(()), 4).await.is_err());
    changed = reserved.clone();
    changed.state = AttemptState::Reserved { started_at_ms: 3 };
    assert!(attempts.finish(binding, &changed, Ok(()), 4).await.is_err());
    changed = reserved.clone();
    changed.session = SessionId::new("foreign-session")?;
    assert!(attempts.finish(binding, &changed, Ok(()), 4).await.is_err());
    let foreign_session = SessionBinding::new(changed.session.clone(), binding.context().clone());
    assert!(
        attempts
            .finish(&foreign_session, &changed, Ok(()), 4)
            .await
            .is_err()
    );
    changed = reserved.clone();
    changed.task = TaskId::new("foreign-task")?;
    assert!(attempts.finish(binding, &changed, Ok(()), 4).await.is_err());
    let foreign_task = SessionBinding::new(
        binding.session().clone(),
        binding.context().clone().with_task(changed.task.clone()),
    );
    assert!(
        attempts
            .finish(&foreign_task, &changed, Ok(()), 4)
            .await
            .is_err()
    );
    changed = reserved.clone();
    changed.state = AttemptState::Finished { finished_at_ms: 3 };
    assert!(attempts.finish(binding, &changed, Ok(()), 4).await.is_err());
    let foreign_principal = SessionBinding::new(
        binding.session().clone(),
        ContextSnapshot::new(
            scope("foreign")?,
            reserved.task.clone(),
            AccountId::new("fixture-account")?,
            Revision::new("fixture-v1")?,
            vec![],
            "Credential-free attempt finalization check".into(),
        )?,
    );
    assert!(
        attempts
            .finish(&foreign_principal, reserved, Ok(()), 4)
            .await
            .is_err()
    );
    Ok(())
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let bytes = NonZeroUsize::new(1_000_000).unwrap();
    let tasks = ScopedTasks::open(sql.clone(), scope("owner")?, bytes).await?;
    let binding = binding("owner", "success")?;
    let task = start(&tasks, &binding).await?;
    let attempts = TaskAttempts::open(sql.clone(), scope("owner")?, bytes).await?;
    let reserved = attempts
        .reserve(&tasks, &task, 2)
        .await?
        .ok_or("not reserved")?;
    reject_identity_changes(&attempts, &binding, &reserved).await?;
    assert_eq!(attempts.list().await?, vec![reserved.clone()]);
    assert!(
        attempts
            .finish(&binding, &reserved, Ok(()), -1)
            .await
            .is_err()
    );
    assert!(
        attempts
            .finish(&binding, &reserved, Err(String::new()), 3)
            .await
            .is_err()
    );
    let lossy = TaskAttempts::open(
        Arc::new(ReplyLoss {
            sql: sql.clone(),
            lose: AtomicBool::new(true),
            rollback: false,
        }),
        scope("owner")?,
        bytes,
    )
    .await?;
    assert!(lossy.finish(&binding, &reserved, Ok(()), 3).await.is_err());
    let committed = attempts.list().await?;
    assert!(matches!(
        committed[0].state,
        AttemptState::Finished { finished_at_ms: 3 }
    ));
    drop(lossy);
    let reopened = TaskAttempts::open(sql.clone(), scope("owner")?, bytes).await?;
    reopened.finish(&binding, &reserved, Ok(()), 5).await?;
    assert_eq!(reopened.list().await?, committed);
    assert!(
        reopened
            .finish(&binding, &reserved, Err("different outcome".into()), 5)
            .await
            .is_err()
    );
    reject_identity_changes(&reopened, &binding, &reserved).await?;
    let foreign = TaskAttempts::open(sql.clone(), scope("foreign")?, bytes).await?;
    assert!(
        foreign
            .finish(&binding, &reserved, Ok(()), 5)
            .await
            .is_err()
    );
    assert!(foreign.list().await?.is_empty());

    let reviewable = tasks
        .change(
            &binding,
            task.revision(),
            TaskChange::Outcome {
                summary: "Review this result; no external effect occurred".into(),
            },
            6,
        )
        .await?;
    let next = tasks
        .change(
            &binding,
            reviewable.revision(),
            TaskChange::Followup {
                message: "Inspect a second explicitly requested attempt".into(),
            },
            7,
        )
        .await?;
    let next_reserved = attempts
        .reserve(&tasks, &next, 8)
        .await?
        .ok_or("next attempt not reserved")?;
    assert!(
        attempts
            .finish(&binding, &reserved, Ok(()), 9)
            .await
            .is_err()
    );
    let broken = TaskAttempts::open(
        Arc::new(ReplyLoss {
            sql: sql.clone(),
            lose: AtomicBool::new(false),
            rollback: true,
        }),
        scope("owner")?,
        bytes,
    )
    .await?;
    let reason = "Turn outcome uncertain; inspect before any new execution".to_owned();
    assert!(
        broken
            .finish(&binding, &next_reserved, Err(reason.clone()), 9)
            .await
            .is_err()
    );
    assert_eq!(attempts.list().await?, vec![next_reserved.clone()]);
    let key = serde_json::to_string(&scope("owner")?)?;
    let receipts = sql
        .run(
            SqlAccess::Read,
            "check.attempts.receipts",
            &[SqlStatement {
                sql: "SELECT record FROM org_task_attempt_finishes WHERE scope = $1",
                params: vec![&key],
            }],
        )
        .await?;
    assert!(receipts[0].is_empty());
    attempts
        .finish(&binding, &next_reserved, Err(reason.clone()), 9)
        .await?;
    let failed = attempts.list().await?;
    attempts
        .finish(&binding, &next_reserved, Err(reason.clone()), 10)
        .await?;
    assert_eq!(attempts.list().await?, failed);
    assert!(
        attempts
            .finish(&binding, &next_reserved, Ok(()), 10)
            .await
            .is_err()
    );
    assert!(
        attempts
            .finish(&binding, &next_reserved, Err(format!("{reason}.")), 10)
            .await
            .is_err()
    );
    sql.transaction(
        "check.attempts.legacy",
        &[SqlStatement {
            sql: "DELETE FROM org_task_attempt_finishes WHERE scope = $1",
            params: vec![&key],
        }],
    )
    .await?;
    assert!(
        attempts
            .finish(&binding, &next_reserved, Err(reason), 10)
            .await
            .is_err()
    );
    assert_eq!(attempts.list().await?, failed);
    assert!(matches!(
        failed[0].state,
        AttemptState::Failed {
            finished_at_ms: 9,
            ..
        }
    ));
    Ok(
        json!({"lost_finish_reply_recovers":true,"original_terminal_timestamp_preserved":true,"exact_reservation_identity":true,"conflicting_outcome_denied":true,"foreign_scope_denied":true,"superseded_attempt_denied":true,"receipt_and_outcome_atomic":true,"legacy_terminal_without_identity_fails_closed":true}),
    )
}
