//! The full desk's operation handler for a hosted organization.
//!
//! The handler is the portable Rust `Team`, shared with the local host, over the organization's SQL. The host
//! authenticates the member and sends the principal; `Team` then checks current membership on every operation.
//! Conversation and settings operations are the host's: it serves them with its own chat and sign-in.
use nanocode_durability_core::Sql;
use org_harness::{Error, PrincipalId, SessionId};
use org_harness_desk::{Operation, Policy, Team};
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
    },
    /// The binding of a foreground session. The host runs that conversation in its own session object.
    Binding {
        session: SessionId,
    },
    /// Admits at most one runnable task for a host-run turn.
    TaskAdmit {},
    TaskActive {},
    TaskPass {
        stale_ms: std::num::NonZeroU32,
    },
    /// Records how an admitted task turn ended.
    TaskFinish {
        binding: Box<org_harness::SessionBinding>,
        attempt: Box<org_harness::tasks::TaskAttempt>,
        error: Option<String>,
    },
}

thread_local! {
    // One open desk for this module instance, with the policy it was opened under.
    static TEAM: RefCell<Option<(String, Team)>> = const { RefCell::new(None) };
}

/// Runs one desk operation. A refusal is a value, not an error: `denied` separates lost access from a refused request.
pub async fn execute(sql: Arc<dyn Sql + Send + Sync>, command: Command) -> Result<Value, Error> {
    let key = serde_json::to_string(&command.policy)?;
    let mut team = match TEAM.with_borrow_mut(Option::take) {
        Some((opened, team)) if opened == key => team,
        _ => {
            // The host never uses desk tokens, so this one is random and discarded.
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
        Request::Operation { operation } => {
            snapshot = matches!(*operation, Operation::Snapshot {});
            team.handle(&command.principal, *operation).await
        }
        Request::Binding { session } => team
            .foreground_binding(&command.principal, &session)
            .await
            .and_then(|binding| Ok(serde_json::to_value(binding)?)),
        Request::TaskAdmit {} => team.task_admit(&command.principal).await,
        Request::TaskActive {} => team
            .task_active(&command.principal)
            .await
            .map(|session| json!(session)),
        Request::TaskPass { stale_ms } => Ok(team
            .task_pass(
                &command.principal,
                org_harness_desk::desk::now().map_err(|_| Error::InvalidRecord)?,
                stale_ms,
            )
            .await
            .map_err(|error| Error::InvalidInput(error.to_string()))?),
        Request::TaskFinish {
            binding,
            attempt,
            error,
        } => {
            team.task_finish(&command.principal, &binding, &attempt, error)
                .await
        }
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
