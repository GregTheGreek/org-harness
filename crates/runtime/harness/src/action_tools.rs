use crate::{ActionId, Error, SessionBinding, actions::*};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

pub struct ActionTools {
    page_items: Option<NonZeroU32>,
    binding: SessionBinding,
    actions: ScopedActions,
    max_bytes: NonZeroUsize,
}

impl ActionTools {
    pub fn new(binding: SessionBinding, store: &ActionStore, max_bytes: NonZeroUsize) -> Self {
        Self {
            page_items: None,
            actions: store.scoped(binding.context().scope().clone()),
            binding,
            max_bytes,
        }
    }
    pub fn with_pages(mut self, page_items: NonZeroU32) -> Self {
        self.page_items = Some(page_items);
        self
    }

    pub fn into_tools(self) -> Vec<FunctionTool> {
        let this = Arc::new(self);
        let mut tools = vec![
            FunctionTool::new("actions_prepare","Create a durable editable message proposal for the host-bound account and task. This does not send. Reuse the same action ID when revising; after an uncertain result read that ID rather than creating a duplicate. Approval and dispatch are not model tools.",json!({"type":"object","properties":{"id":{"type":"string"},"destination":{"oneOf":[{"type":"object","properties":{"kind":{"const":"new_message"},"recipient":{"type":"string"}},"required":["kind","recipient"],"additionalProperties":false},{"type":"object","properties":{"kind":{"const":"reply"},"conversation":{"type":"string"},"parent_message":{"type":"string"}},"required":["kind","conversation","parent_message"],"additionalProperties":false}]},"body":{"type":"string"}},"required":["id","destination","body"],"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_read","Read the canonical action, revision, reviewed payload, and current outcome on this bound account. Provider acceptance and verified readback are separate. An executing or unknown action must be reconciled, never blindly resent.",json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false}),this.clone()).parallel_tool_calls(true),
            FunctionTool::new("actions_list","List full actions on this bound account across sessions in this project. This can expose bodies and exceed the result budget. Prefer bounded metadata for discovery when available.",json!({"type":"object","properties":{},"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_revise","Revise the body of an existing unexecuted proposal at its exact current revision. Read it first. This invalidates prior approval and requires a new host review. The account and destination stay unchanged; dispatched or uncertain work cannot be revised.",json!({"type":"object","properties":{"id":{"type":"string"},"revision":{"type":"integer","minimum":1},"body":{"type":"string"}},"required":["id","revision","body"],"additionalProperties":false}),this.clone()),
            FunctionTool::new("actions_dismiss","Withdraw an unexecuted draft only when the user explicitly abandons it or authorizes replacing a wrong-destination draft. Read the exact current revision first. Keep unclear intent pending, not dismissed for tidiness. Dismissal is terminal; it neither unsends nor cancels dispatched or uncertain work. After an uncertain call read the same ID instead of repeating it.",json!({"type":"object","properties":{"id":{"type":"string"},"revision":{"type":"integer","minimum":1},"reason":{"type":"string","minLength":1}},"required":["id","revision","reason"],"additionalProperties":false}),this.clone()),
        ];
        if let Some(limit) = this.page_items {
            tools.push(FunctionTool::new(
                "actions_page",
                "Discover metadata on this account across sessions. Omit search for all actions in ID order. Set search to {} for outstanding work newest first, or select statuses for history. Recipient matches part of a recipient, selected copy or reply conversation, ignoring case. since_hours uses creation time and includes legacy entries with unknown time (null) last. Pass next as after with the same search until absent, even on empty pages. Pages can change. Read the canonical action by ID before relying on its contents, destination or status.",
                json!({"type":"object","properties":{
                    "after":{"type":"string"},
                    "search":{"type":"object","properties":{
                        "statuses":{"type":"array","items":{"type":"string","enum":["pending_review","approved","executing","outcome_unknown","rejected","accepted","verified","dismissed","expired"]},"minItems":1},
                        "kind":{"type":"string","enum":["new_message","reply"]},
                        "recipient":{"type":"string","minLength":1},
                        "since_hours":{"type":"integer","minimum":1},
                        "limit":{"type":"integer","minimum":1,"maximum":limit.get()}
                    },"additionalProperties":false}
                },"additionalProperties":false}),
                this,
            ));
        }
        tools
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
                if matches!(args.destination, Destination::AddressedReply { .. }) {
                    return Err(Error::AccessDenied);
                }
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
                let action = self.actions.read(&args.id).await?;
                if action.message.account != *self.binding.context().read_account() {
                    return Err(Error::NotFound);
                }
                serde_json::to_value(action)?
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
            "actions_page" => {
                let limit = self.page_items.ok_or(Error::AccessDenied)?;
                match serde_json::from_value(input)? {
                    Page::Search { search, after } => serde_json::to_value(
                        self.actions
                            .search(
                                &self.binding,
                                search,
                                after.as_deref(),
                                limit,
                                self.max_bytes,
                            )
                            .await?,
                    )?,
                    Page::All { after } => serde_json::to_value(
                        self.actions
                            .account_page(&self.binding, after.as_ref(), limit, self.max_bytes)
                            .await?,
                    )?,
                }
            }
            "actions_list" => {
                serde_json::from_value::<Empty>(input)?;
                serde_json::to_value(
                    self.actions
                        .list_bound(&self.binding, self.max_bytes)
                        .await?,
                )?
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields, untagged)]
enum Page {
    Search {
        search: ActionSearch,
        after: Option<String>,
    },
    All {
        after: Option<ActionId>,
    },
}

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
