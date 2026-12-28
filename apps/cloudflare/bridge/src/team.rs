//! The team API for a hosted organization.
//!
//! The handler is the portable Rust `Team`, shared with the local host, over the organization's SQL. The host
//! authenticates the member and sends the principal; `Team` then checks current membership on every operation.
//! Conversation and settings operations are the host's: it serves them with its own chat and sign-in.
use nanocode_durability_core::Sql;
use remorse::{Error, PrincipalId, SessionId};
use remorse_team::{Operation, Policy, Team};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub policy: Policy,
    pub principal: PrincipalId,
    /// The member whose tasks the host runs itself. That member cannot admit or tick tasks by hand.
    #[serde(default)]
    pub automatic: Option<PrincipalId>,
    pub request: Request,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Operation {
        operation: Box<Operation>,
        space_writers: Option<String>,
    },
    /// The binding of a foreground session. The host runs that conversation in its own session object.
    Binding {
        session: SessionId,
    },
    Branch {
        session: SessionId,
        command: Box<remorse::conversation::BranchCommand>,
        evidence: Box<remorse::conversation::BranchCut>,
    },
    Recovery {
        session: SessionId,
        command: Box<remorse::conversation::RecoveryCommand>,
        evidence: Box<remorse::conversation::RecoveryEvidence>,
    },
    /// One step of a space agent turn that the host runs in the space session's own object.
    SpaceAgent {
        space: remorse::SpaceId,
        command: Box<remorse_team::api::AgentCommand>,
    },
    /// Admits at most one runnable task for a host-run turn.
    TaskAdmit {},
    TaskActive {},
    /// Which of these sessions belong to an open task: started or waiting, not finished, cancelled or archived.
    TaskOpen {
        sessions: Vec<SessionId>,
    },
    ConversationWatch {
        session: SessionId,
        route: Option<Box<remorse::tasks::ReadbackRoute>>,
        step: Box<remorse::actions::WatchStep>,
    },
    ReplyObserved {
        route: Box<remorse::tasks::ReadbackRoute>,
        observation: Box<remorse::tasks::ReplyObservation>,
    },
    ActionReadback {
        action: remorse::ActionId,
        revision: u64,
        connection_revision: remorse::Revision,
        readback: Box<remorse::actions::Readback>,
        watch: Option<Box<remorse_team::api::ReadbackWatch>>,
    },
    SourceCorrection {
        host: Box<remorse_team::api::attention::Host>,
        command: Box<remorse_team::api::learning::observation::Command>,
    },
    ConnectionLearning {
        host: Box<remorse_team::api::attention::Host>,
        command: Box<remorse_team::api::learning::Command>,
    },
    StandingPlan {
        session: SessionId,
        host: Box<remorse_team::api::standing::Host>,
        plan: Box<remorse_team::api::standing::Plan>,
    },
    StandingList {
        project: remorse::ProjectId,
        page: remorse_team::api::standing::Page,
    },
    Standing {
        assignment: remorse::TaskId,
        host: Box<remorse_team::api::standing::Host>,
        command: Box<remorse_team::api::standing::Command>,
    },
    Attention {
        host: Box<remorse_team::api::attention::Host>,
        command: Box<remorse_team::api::attention::Command>,
    },
    TaskPass {
        stale_ms: std::num::NonZeroU32,
        quota: Option<String>,
        /// How many task turns may run at once, each in its own task's session. One when omitted.
        #[serde(default)]
        parallel: Option<std::num::NonZeroU32>,
    },
    TaskDispatch {
        binding: Box<remorse::SessionBinding>,
        request: remorse::RequestId,
        attempt: Box<remorse::tasks::TaskAttempt>,
        timeout_ms: std::num::NonZeroU32,
        quota: Option<String>,
    },
    /// Records how an admitted task turn ended.
    TaskFinish {
        binding: Box<remorse::SessionBinding>,
        attempt: Box<remorse::tasks::TaskAttempt>,
        error: Option<String>,
        limit: Option<remorse::tasks::TurnLimit>,
    },
    TaskContinue {
        binding: Box<remorse::SessionBinding>,
        revision: u64,
        limit: remorse::tasks::TurnLimit,
    },
}

thread_local! {
    // One open team for this module instance, with the policy it was opened under.
    static TEAM: RefCell<Option<(String, Team)>> = const { RefCell::new(None) };
}

/// Runs one records operation. A refusal is a value, not an error: `denied` separates lost access from a refused request.
pub async fn execute(sql: Arc<dyn Sql + Send + Sync>, command: Command) -> Result<Value, Error> {
    let key = serde_json::to_string(&command.policy)?;
    let mut team = match TEAM.with_borrow_mut(Option::take) {
        Some((opened, team)) if opened == key => team,
        _ => {
            // The host never uses local bearer tokens, so this one is random and discarded.
            let token = format!(
                "{}{}",
                nanocode_platform::uuid_v4().simple(),
                nanocode_platform::uuid_v4().simple()
            );
            match Team::open_hosted(sql, command.policy, token).await {
                Ok(team) => team,
                Err(error) => return Ok(json!({"error":error.to_string(),"denied":false})),
            }
        }
    };
    team.automatic_tasks(command.automatic);
    let mut snapshot = false;
    let result = match command.request {
        Request::Operation {
            operation,
            space_writers,
        } => {
            snapshot = matches!(*operation, Operation::Snapshot {});
            team.handle_with_space_writers(&command.principal, *operation, space_writers.as_deref())
                .await
        }
        Request::Branch {
            session,
            command: selection,
            evidence,
        } => {
            Box::pin(team.branch_session(&command.principal, session, *selection, *evidence)).await
        }
        Request::Recovery {
            session,
            command: selection,
            evidence,
        } => {
            Box::pin(team.recover_session(&command.principal, session, *selection, *evidence)).await
        }
        Request::Binding { session } => team
            .foreground_binding(&command.principal, &session)
            .await
            .and_then(|binding| Ok(serde_json::to_value(binding)?)),
        Request::SpaceAgent {
            space,
            command: agent,
        } => team.space_agent(&command.principal, &space, *agent).await,
        Request::SourceCorrection {
            host,
            command: correction,
        } => Ok(
            Box::pin(team.source_correction(&command.principal, *host, *correction))
                .await
                .map_err(|_| Error::AccessDenied)?,
        ),
        Request::ConnectionLearning {
            host,
            command: learning,
        } => Ok(Box::pin(team.connection_learning(
            &command.principal,
            remorse_team::api::now().map_err(|_| Error::InvalidRecord)?,
            *host,
            *learning,
        ))
        .await
        .map_err(|_| Error::AccessDenied)?),
        Request::StandingPlan {
            session,
            host,
            plan,
        } => Box::pin(team.standing_plan(&command.principal, &session, *host, *plan)).await,
        Request::StandingList { project, page } => {
            Box::pin(team.standing_list(&command.principal, &project, page)).await
        }
        Request::Standing {
            assignment,
            host,
            command: standing,
        } => {
            Box::pin(team.standing(
                &command.principal,
                assignment,
                remorse_team::api::now().map_err(|_| Error::InvalidRecord)?,
                *host,
                *standing,
            ))
            .await
        }
        Request::Attention {
            host,
            command: attention,
        } => Ok(team
            .attention(
                &command.principal,
                remorse_team::api::now().map_err(|_| Error::InvalidRecord)?,
                *host,
                *attention,
            )
            .await
            .map_err(|_| Error::AccessDenied)?),
        Request::ConversationWatch {
            session,
            route,
            step,
        } => {
            Box::pin(team.conversation_watch(&command.principal, &session, route.as_deref(), *step))
                .await
        }
        Request::ReplyObserved { route, observation } => {
            team.observe_reply(&command.principal, &route, &observation)
                .await
        }
        Request::ActionReadback {
            action,
            revision,
            connection_revision,
            readback,
            watch,
        } => {
            let mut result = team
                .action_readback(
                    &command.principal,
                    &action,
                    revision,
                    &connection_revision,
                    *readback,
                )
                .await;
            if let (Ok(receipt), Some(watch)) = (&mut result, watch) {
                let status = team
                    .enroll_readback(&command.principal, &action, receipt, *watch)
                    .await;
                receipt["watch"] = status;
            }
            result
        }
        Request::TaskAdmit {} => team.task_admit(&command.principal).await,
        Request::TaskActive {} => team
            .task_active(&command.principal)
            .await
            .map(|session| json!(session)),
        Request::TaskOpen { sessions } => team
            .task_open(&command.principal, &sessions)
            .await
            .map(|open| json!(open)),
        Request::TaskPass {
            stale_ms,
            quota,
            parallel,
        } => Ok(team
            .task_pass_parallel(
                &command.principal,
                remorse_team::api::now().map_err(|_| Error::InvalidRecord)?,
                stale_ms,
                quota.as_deref(),
                parallel.unwrap_or(std::num::NonZeroU32::MIN),
            )
            .await
            .map_err(|error| Error::InvalidInput(error.to_string()))?),
        Request::TaskDispatch {
            binding,
            request,
            attempt,
            timeout_ms,
            quota,
        } => team
            .task_dispatch(
                &command.principal,
                &binding,
                &request,
                &attempt,
                remorse_team::api::now().map_err(|_| Error::InvalidRecord)?,
                timeout_ms,
                quota.as_deref(),
            )
            .await
            .map(|()| json!({"charged":true})),
        Request::TaskFinish {
            binding,
            attempt,
            error,
            limit,
        } => {
            let error = limit.map(|limit| limit.reason().to_owned()).or(error);
            team.task_finish(&command.principal, &binding, &attempt, error)
                .await
        }
        Request::TaskContinue {
            binding,
            revision,
            limit,
        } => team
            .task_continue(&command.principal, &binding, revision, limit)
            .await
            .map(|continued| json!({"continued":continued})),
    };
    TEAM.with_borrow_mut(|slot| *slot = Some((key, team)));
    Ok(match result {
        Ok(mut value) => {
            if snapshot {
                // The native server adds these from its own chat, task worker and reviewer. A host overrides them.
                value["foreground"] = json!({"enabled":false});
                if value.get("task_worker").is_none() {
                    value["task_worker"] = json!({"enabled":false});
                }
                value["model_review"] = json!({"enabled":false});
            }
            json!({"ok":value})
        }
        Err(error) => json!({
            "error": error.to_string(),
            "denied": matches!(error.downcast_ref::<Error>(), Some(Error::AccessDenied)),
        }),
    })
}
