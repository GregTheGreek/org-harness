use crate::{ActionId, Error, SessionBinding, actions::*};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

pub struct ActionTools {
    binding: SessionBinding,
    actions: ScopedActions,
    max_bytes: NonZeroUsize,
}

impl ActionTools {
    pub fn new(binding: SessionBinding, store: &ActionStore, max_bytes: NonZeroUsize) -> Self {
        Self {
            actions: store.scoped(binding.context().scope().clone()),
            binding,
            max_bytes,
        }
    }
    pub fn into_tools(self) -> Vec<FunctionTool> {
        let this = Arc::new(self);
        vec![
            FunctionTool::new("actions_prepare","Create a durable editable message proposal for the host-bound account and task. This does not send. Reuse the same action ID when revising; after an uncertain result read that ID rather than creating a duplicate. Approval and dispatch are not model tools.",json!({"type":"object","properties":{"id":{"type":"string"},"destination":{"oneOf":[{"type":"object","properties":{"kind":{"const":"new_message"},"recipient":{"type":"string"}},"required":["kind","recipient"],"additionalProperties":false},{"type":"object","properties":{"kind":{"const":"reply"},"conversation":{"type":"string"},"parent_message":{"type":"string"}},"required":["kind","conversation","parent_message"],"additionalProperties":false}]},"body":{"type":"string"}},"required":["id","destination","body"],"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_read","Read the canonical action, revision, reviewed payload, and current outcome. Provider acceptance and verified readback are separate. An executing or unknown action must be reconciled, never blindly resent.",json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false}),this.clone()).parallel_tool_calls(true),
            FunctionTool::new("actions_list","List canonical actions in the authorized principal/project scope across sessions, not just this session. Use this before proposing repeated follow-up. Oversized results fail explicitly; no hidden truncation.",json!({"type":"object","properties":{},"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_revise","Revise the body of an existing unexecuted proposal at its exact current revision. Read it first. This invalidates prior approval and requires a new host review. The account and destination stay unchanged; dispatched or uncertain work cannot be revised.",json!({"type":"object","properties":{"id":{"type":"string"},"revision":{"type":"integer","minimum":1},"body":{"type":"string"}},"required":["id","revision","body"],"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_dismiss","Withdraw an unexecuted draft only when the user explicitly abandons it or authorizes replacing a wrong-destination draft. Read the exact current revision first. Keep unclear intent pending, not dismissed for tidiness. Dismissal is terminal; it neither unsends nor cancels dispatched or uncertain work. After an uncertain call read the same ID instead of repeating it.",json!({"type":"object","properties":{"id":{"type":"string"},"revision":{"type":"integer","minimum":1},"reason":{"type":"string","minLength":1}},"required":["id","revision","reason"],"additionalProperties":false}),this),
        ]
    }
    async fn execute(
        &self,
        name: &str,
        input: Value,
        context: ToolContext<'_>,
    ) -> Result<Value, Error> {
        self.binding.check_call(context.session_id())?;
        let value = match name {
            "actions_prepare" => {
                let args: Prepare = serde_json::from_value(input)?;
                let message = MessageDraft {
                    account: self.binding.context().read_account().clone(),
                    destination: args.destination,
                    body: args.body,
                };
                let preview = Action {
                    format: 1,
                    id: args.id.clone(),
                    scope: self.binding.context().scope().clone(),
                    origin: self.binding.session().clone(),
                    task: self.binding.context().task().clone(),
                    revision: 1,
                    message: message.clone(),
                    state: ActionState::PendingReview,
                };
                self.check(&serde_json::to_value(preview)?)?;
                serde_json::to_value(
                    self.actions
                        .prepare(
                            args.id,
                            self.binding.session().clone(),
                            self.binding.context().task().clone(),
                            message,
                        )
                        .await?,
                )?
            }
            "actions_read" => {
                let args: Read = serde_json::from_value(input)?;
                serde_json::to_value(self.actions.read(&args.id).await?)?
            }
            "actions_revise" => {
                let args: Revise = serde_json::from_value(input)?;
                let current = self.actions.read(&args.id).await?;
                if current.message.account != *self.binding.context().read_account() {
                    return Err(Error::AccessDenied);
                }
                if current.revision != args.revision {
                    return Err(Error::RevisionConflict);
                }
                let mut preview = current;
                preview.message.body = args.body;
                preview.state = ActionState::PendingReview;
                preview.revision = args
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| Error::InvalidInput("revision overflow".into()))?;
                self.check(&serde_json::to_value(&preview)?)?;
                serde_json::to_value(
                    self.actions
                        .revise(&args.id, args.revision, preview.message)
                        .await?,
                )?
            }
            "actions_list" => {
                serde_json::from_value::<Empty>(input)?;
                serde_json::to_value(self.actions.list(self.max_bytes).await?)?
            }
            "actions_dismiss" => {
                let args: Dismiss = serde_json::from_value(input)?;
                let mut current = self.actions.read(&args.id).await?;
                if current.message.account != *self.binding.context().read_account() {
                    return Err(Error::AccessDenied);
                }
                if current.revision != args.revision {
                    return Err(Error::RevisionConflict);
                }
                current.revision = args
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| Error::InvalidInput("revision overflow".into()))?;
                current.state = ActionState::Dismissed {
                    reason: args.reason.clone(),
                };
                self.check(&serde_json::to_value(current)?)?;
                serde_json::to_value(
                    self.actions
                        .dismiss(&args.id, args.revision, args.reason)
                        .await?,
                )?
            }
            _ => return Err(Error::AccessDenied),
        };
        self.check(&value)?;
        Ok(value)
    }
    fn check(&self, value: &Value) -> Result<(), Error> {
        let required = serde_json::to_vec(value)?.len();
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            });
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    id: ActionId,
    destination: Destination,
    body: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    id: ActionId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revise {
    id: ActionId,
    revision: u64,
    body: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dismiss {
    id: ActionId,
    revision: u64,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

impl FunctionHandler for ActionTools {
    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
        context: ToolContext<'a>,
    ) -> HostFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.execute(name, input, context)
                .await
                .map_err(|error| error.to_string())
        })
    }
}
