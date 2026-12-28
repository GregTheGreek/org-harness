#![cfg(not(target_family = "wasm"))]
#[path = "../../../checks/task-attempts-contract.rs"]
mod task_attempts_contract;
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{tasks::*, *};
use std::{num::NonZeroUsize, sync::Arc};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn limit() -> NonZeroUsize {
    NonZeroUsize::new(1_000_000).unwrap()
}
fn scope(user: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(user).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn binding(user: &str) -> SessionBinding {
    SessionBinding::new(
        SessionId::new("session").unwrap(),
        ContextSnapshot::new(
            scope(user),
            TaskId::new("task").unwrap(),
            AccountId::new("account").unwrap(),
            Revision::new("v1").unwrap(),
            vec![],
            "Operating policy".into(),
        )
        .unwrap(),
    )
}
fn details() -> TaskDetails {
    TaskDetails {
        title: "Review release".into(),
        rationale: "Resolve uncertainty".into(),
        description: "Investigate evidence and prepare a reviewable outcome".into(),
    }
}
fn sql() -> Result<Arc<Sqlite>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/tasks")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&path)?;
    Ok(Arc::new(Sqlite::open(
        &path.join("state.sqlite"),
        Synchronous::Full,
    )?))
}

#[test]
fn task_attempt_finish_recovers_only_the_exact_committed_outcome() -> Result {
    runtime()?.block_on(async {
        task_attempts_contract::verify(sql()?).await?;
        Ok(())
    })
}

#[test]
fn task_questions_followups_and_review_have_exact_lifecycles() -> Result {
    runtime()?.block_on(async {
        let tasks = ScopedTasks::open(sql()?, scope("alice"), limit()).await?;
        let binding = binding("alice");
        let mut task = tasks.create(binding.clone(), details()).await?;
        assert!(matches!(task.state(), TaskState::Recorded {}));
        assert!(tasks.pending_events(&binding).await?.is_empty());
        task = tasks.change(&binding, task.revision(), TaskChange::Start {}, 1).await?;
        assert_eq!(tasks.pending_events(&binding).await?.len(), 1);
        let request = RequestId::new("question")?;
        task = tasks.change(&binding, task.revision(), TaskChange::RequestInput { request: request.clone(), message: "Which scope?".into() }, 2).await?;
        let prior = tasks.pending_events(&binding).await?.len();
        task = tasks.change_by(&binding, task.revision(), TaskChange::Followup { message: "Also include coverage".into() }, Some(PrincipalId::new("colleague")?), 2).await?;
        assert!(matches!(task.state(), TaskState::WaitingForInput { request: q, .. } if *q == request));
        assert!(task.details().description.contains("Also include coverage"));
        assert_eq!(tasks.pending_events(&binding).await?.len(), prior);
        let stale = task.revision();
        task = tasks.change(&binding, stale, TaskChange::RequestInput { request: request.clone(), message: "Which release and scope?".into() }, 3).await?;
        assert!(matches!(tasks.change(&binding, stale, TaskChange::Answer { request: request.clone(), answer: "old answer".into() }, 4).await, Err(Error::RevisionConflict)));
        assert!(tasks.change(&binding, task.revision(), TaskChange::Answer { request: RequestId::new("foreign")?, answer: "wrong".into() }, 4).await.is_err());
        assert!(tasks.change(&binding, task.revision(), TaskChange::Outcome { summary: "bypass question".into() }, 4).await.is_err());
        task = tasks.change(&binding, task.revision(), TaskChange::Answer { request: request.clone(), answer: "Release A, public scope".into() }, 4).await?;
        assert!(matches!(task.state(), TaskState::Running { cause: ResumeCause::InputAnswered { question, answer, .. } } if question == "Which release and scope?" && answer == "Release A, public scope"));
        assert!(tasks.change(&binding, task.revision(), TaskChange::DeleteInput { request }, 5).await.is_err());
        let followup = RequestId::new("followup")?;
        task = tasks.change(&binding, task.revision(), TaskChange::Schedule { id: followup.clone(), run_at_ms: 20, instruction: "Check release. If absent, report the missing evidence; if present, verify it.".into() }, 5).await?;
        assert!(tasks.change(&binding, task.revision(), TaskChange::Due {}, 19).await.is_err());
        task = tasks.change(&binding, task.revision(), TaskChange::Schedule { id: followup, run_at_ms: 30, instruction: "Check corrected date and both outcomes".into() }, 6).await?;
        assert!(tasks.change(&binding, task.revision(), TaskChange::Due {}, 20).await.is_err());
        task = tasks.change(&binding, task.revision(), TaskChange::Due {}, 30).await?;
        assert!(tasks.change(&binding, task.revision(), TaskChange::Due {}, 31).await.is_err());
        task = tasks.change(&binding, task.revision(), TaskChange::Outcome { summary: "Review the verified evidence. No external write occurred.".into() }, 31).await?;
        assert!(matches!(task.state(), TaskState::Reviewable { .. }));
        assert!(!task.state().terminal());
        task = tasks.change(&binding, task.revision(), TaskChange::Accept {}, 32).await?;
        assert!(matches!(task.state(), TaskState::Completed { .. }));
        assert!(tasks.change(&binding, task.revision(), TaskChange::Start {}, 33).await.is_err());
        assert_eq!(tasks.pending_events(&binding).await?.len(), 3);
        Ok(())
    })
}

#[test]
fn task_boundaries_and_budgets_fail_without_mutation() -> Result {
    runtime()?.block_on(async {
        let sql = sql()?;
        let tasks = ScopedTasks::open(sql.clone(), scope("alice"), limit()).await?;
        let binding = binding("alice");
        let created = tasks.create(binding.clone(), details()).await?;
        assert!(tasks.create(binding.clone(), details()).await.is_err());
        let foreign = ScopedTasks::open(sql.clone(), scope("bob"), limit()).await?;
        assert!(foreign.list().await?.is_empty());
        assert!(foreign.read(binding.context().task()).await.is_err());
        assert!(
            foreign
                .change(&binding, 1, TaskChange::Start {}, 1)
                .await
                .is_err()
        );
        let changed_binding =
            SessionBinding::new(SessionId::new("other-session")?, binding.context().clone());
        assert!(
            tasks
                .change(&changed_binding, 1, TaskChange::Start {}, 1)
                .await
                .is_err()
        );
        let small = ScopedTasks::open(sql, scope("alice"), NonZeroUsize::new(1).unwrap()).await?;
        assert!(matches!(
            small.change(&binding, 1, TaskChange::Start {}, 1).await,
            Err(Error::BudgetExceeded { .. })
        ));
        assert_eq!(tasks.read(binding.context().task()).await?, created);
        assert!(tasks.pending_events(&binding).await?.is_empty());
        assert!(
            tasks
                .change(&binding, 1, TaskChange::Start {}, -1)
                .await
                .is_err()
        );
        let mut malformed = serde_json::to_value(&created)?;
        malformed["format"] = serde_json::json!(2);
        let malformed: Task = serde_json::from_value(malformed)?;
        assert!(malformed.authorize(&binding).is_err());
        Ok(())
    })
}

struct Fault {
    sql: Arc<Sqlite>,
}
impl Sql for Fault {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.sql.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            if operation == "tasks.transition" && statements.len() == 2 {
                let mut broken = statements.to_vec();
                broken[1] = SqlStatement {
                    sql: "INSERT INTO missing_task_outbox VALUES (1)",
                    params: vec![],
                };
                self.sql.transaction(operation, &broken).await
            } else {
                self.sql.transaction(operation, statements).await
            }
        })
    }
}
#[test]
fn answer_and_wakeup_rollback_when_outbox_fails() -> Result {
    runtime()?.block_on(async {
        let sql = sql()?;
        let tasks = ScopedTasks::open(sql.clone(), scope("alice"), limit()).await?;
        let binding = binding("alice");
        tasks.create(binding.clone(), details()).await?;
        let broken = ScopedTasks::open(
            Arc::new(Fault { sql: sql.clone() }),
            scope("alice"),
            limit(),
        )
        .await?;
        assert!(
            broken
                .change(&binding, 1, TaskChange::Start {}, 1)
                .await
                .is_err()
        );
        assert!(matches!(
            tasks.read(binding.context().task()).await?.state(),
            TaskState::Recorded {}
        ));
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let request = RequestId::new("question")?;
        let waiting = tasks
            .change(
                &binding,
                2,
                TaskChange::RequestInput {
                    request: request.clone(),
                    message: "Which release?".into(),
                },
                2,
            )
            .await?;
        assert!(
            broken
                .change(
                    &binding,
                    3,
                    TaskChange::Answer {
                        request,
                        answer: "A".into()
                    },
                    3
                )
                .await
                .is_err()
        );
        assert_eq!(tasks.read(binding.context().task()).await?, waiting);
        assert_eq!(tasks.pending_events(&binding).await?.len(), 1);
        Ok(())
    })
}

#[test]
fn task_tools_reject_foreign_identity_and_small_results_before_writes() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    runtime()?.block_on(async {
        let tasks = ScopedTasks::open(sql()?, scope("alice"), limit()).await?;
        let binding = binding("alice");
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let tools = TaskTools::new(binding.clone(), tasks.clone(), limit())?.into_tools();
        for (session, input) in [
            (
                "session",
                json!({"revision":2,"message":"question","task_id":"other"}),
            ),
            (
                "session",
                json!({"revision":2,"message":"question","answer":"injected answer"}),
            ),
            ("foreign", json!({"revision":2,"message":"question"})),
        ] {
            let result = tools[1]
                .execute(
                    ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                    ToolContext::new("test", session, "call", &[], usize::MAX),
                )
                .await?;
            assert!(!result.success);
        }
        let tiny = TaskTools::new(
            binding.clone(),
            tasks.clone(),
            NonZeroUsize::new(1).unwrap(),
        )?
        .into_tools();
        let result = tiny[1]
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(
                    &json!({"revision":2,"message":"question"}),
                )?),
                ToolContext::new("test", "session", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        assert_eq!(tasks.read(binding.context().task()).await?.revision(), 2);
        assert!(
            tools
                .iter()
                .all(|tool| !tool.definition().name().contains("answer"))
        );
        Ok(())
    })
}

#[test]
fn task_delete_cancel_and_terminal_paths_reject_stale_ids() -> Result {
    runtime()?.block_on(async {
        let tasks = ScopedTasks::open(sql()?, scope("alice"), limit()).await?;
        let binding = binding("alice");
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let request = RequestId::new("question")?;
        tasks
            .change(
                &binding,
                2,
                TaskChange::RequestInput {
                    request: request.clone(),
                    message: "Question?".into(),
                },
                2,
            )
            .await?;
        tasks
            .change(
                &binding,
                3,
                TaskChange::DeleteInput {
                    request: request.clone(),
                },
                3,
            )
            .await?;
        assert!(
            tasks
                .change(
                    &binding,
                    4,
                    TaskChange::Answer {
                        request,
                        answer: "late".into()
                    },
                    4
                )
                .await
                .is_err()
        );
        let id = RequestId::new("followup")?;
        assert!(
            tasks
                .change(
                    &binding,
                    4,
                    TaskChange::Schedule {
                        id: id.clone(),
                        run_at_ms: 3,
                        instruction: "too late".into()
                    },
                    4
                )
                .await
                .is_err()
        );
        tasks
            .change(
                &binding,
                4,
                TaskChange::Schedule {
                    id: id.clone(),
                    run_at_ms: 10,
                    instruction: "Check event, report either outcome".into(),
                },
                4,
            )
            .await?;
        assert!(
            tasks
                .change(
                    &binding,
                    5,
                    TaskChange::CancelFollowup {
                        id: RequestId::new("other")?
                    },
                    5
                )
                .await
                .is_err()
        );
        tasks
            .change(&binding, 5, TaskChange::CancelFollowup { id }, 5)
            .await?;
        tasks
            .change(
                &binding,
                6,
                TaskChange::Cancel {
                    reason: "user stopped work".into(),
                },
                6,
            )
            .await?;
        assert!(
            tasks
                .change(&binding, 7, TaskChange::Start {}, 7)
                .await
                .is_err()
        );
        Ok(())
    })
}

#[test]
fn task_prompt_requires_real_tools_and_fails_closed_at_native_hooks() -> Result {
    use nanocode::claude::{
        ClaudeLifecycleDecision, ClaudeLifecycleEvent, ClaudeLifecycleInvocation, ClaudeToolHooks,
    };
    runtime()?.block_on(async {
        let tasks = ScopedTasks::open(sql()?, scope("alice"), limit()).await?;
        let binding = binding("alice");
        let ordinary = ClaudePrompt::new(&binding)?;
        let attached = ordinary.clone().task(tasks.clone(), limit())?;
        assert!(ordinary.check_tools(&[]).is_ok());
        assert!(attached.check_tools(&[]).is_err());
        assert!(attached.check_tools(TASK_TOOLS).is_ok());
        let mut invocation = ClaudeLifecycleInvocation {
            session_id: "session".into(),
            root_session_id: "session".into(),
            turn_id: "turn".into(),
            event_id: "event".into(),
            model: "scripted".into(),
            instruction_revision: None,
            event: ClaudeLifecycleEvent::Stop {
                stop_hook_active: false,
                last_assistant_message: "chat is not a handoff".into(),
            },
        };
        assert!(!ordinary.handles_lifecycle(&invocation.event));
        assert!(matches!(
            attached.lifecycle(&invocation).await?.decision,
            ClaudeLifecycleDecision::Block(_)
        ));
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        assert!(matches!(
            attached.lifecycle(&invocation).await?.decision,
            ClaudeLifecycleDecision::Block(_)
        ));
        invocation.event = ClaudeLifecycleEvent::UserPromptSubmit {
            prompt: "human text stays untouched".into(),
        };
        let outcome = attached.lifecycle(&invocation).await?;
        assert_eq!(outcome.additional_context.len(), 1);
        let start = outcome.additional_context[0]
            .strip_prefix("<task_start>\n")
            .unwrap()
            .split_once("\n</task_start>")
            .unwrap()
            .0;
        let summary: serde_json::Value = serde_json::from_str(start)?;
        assert_eq!(
            summary,
            serde_json::to_value(tasks.read(binding.context().task()).await?.summary())?
        );
        assert!(summary.get("binding").is_none());
        let foreground = remorse::prompt::HarnessPolicy::new(&binding)?.foreground();
        assert_eq!(
            foreground.project_instructions(),
            foreground.clone().foreground().project_instructions()
        );
        assert!(foreground.project_instructions().contains("[replies]"));
        let task_policy = foreground.task(tasks.clone(), limit())?.foreground();
        assert!(task_policy.required_hooks().turn_stop);
        assert!(
            !task_policy
                .project_instructions()
                .contains("[waiting:human]")
        );
        assert!(!task_policy.project_instructions().contains("[replies]"));
        assert!(!outcome.additional_context[0].contains("human text stays untouched"));
        invocation.root_session_id = "foreign".into();
        assert!(attached.lifecycle(&invocation).await.is_err());
        invocation.root_session_id = "session".into();
        let tiny =
            ClaudePrompt::new(&binding)?.task(tasks.clone(), NonZeroUsize::new(1).unwrap())?;
        assert!(tiny.lifecycle(&invocation).await.is_err());
        tasks
            .change(
                &binding,
                2,
                TaskChange::RequestInput {
                    request: RequestId::new("question")?,
                    message: "Which release?".into(),
                },
                2,
            )
            .await?;
        assert!(matches!(
            attached.lifecycle(&invocation).await?.decision,
            ClaudeLifecycleDecision::Block(_)
        ));
        invocation.event = ClaudeLifecycleEvent::Stop {
            stop_hook_active: false,
            last_assistant_message: "Question recorded".into(),
        };
        assert!(matches!(
            attached.lifecycle(&invocation).await?.decision,
            ClaudeLifecycleDecision::Continue
        ));
        Ok(())
    })
}

#[test]
fn task_timestamp_numbers_remain_exact_through_code_mode_shapes() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    runtime()?.block_on(async {
        let tasks = ScopedTasks::open(sql()?, scope("alice"), limit()).await?;
        let binding = binding("alice");
        tasks.create(binding.clone(), details()).await?;
        tasks.change(&binding, 1, TaskChange::Start {}, 1).await?;
        let tools = TaskTools::new(binding.clone(), tasks.clone(), limit())?.into_tools();
        for run_at_ms in [json!(1.5), json!(-1), json!(9_007_199_254_740_992_u64), json!("tomorrow")] {
            let input = json!({"revision":2,"run_at_ms":run_at_ms,"instruction":"Check and report either outcome"});
            let result = tools[3].execute(ToolInput::Function(serde_json::value::to_raw_value(&input)?), ToolContext::new("test","session","call", &[], usize::MAX)).await?;
            assert!(!result.success);
            assert_eq!(tasks.read(binding.context().task()).await?.revision(), 2);
        }
        let run_at_ms = 2_000_000_000_000_i64;
        let input = json!({"revision":2,"run_at_ms":2_000_000_000_000.0,"instruction":"Check and report either outcome"});
        let result = tools[3].execute(ToolInput::Function(serde_json::value::to_raw_value(&input)?), ToolContext::new("test","session","call", &[], usize::MAX)).await?;
        assert!(result.success);
        assert!(matches!(tasks.read(binding.context().task()).await?.state(), TaskState::WaitingForFollowup { run_at_ms: stored, .. } if *stored == run_at_ms));
        Ok(())
    })
}
