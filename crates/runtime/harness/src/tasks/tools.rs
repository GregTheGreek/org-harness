use crate::{Error, RequestId, SessionBinding};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use org_harness_core::tasks::{
    ReadbackRoute, ScopedTasks, Task, TaskChange, TaskState, milliseconds,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

fn task_result(task: &Task) -> Value {
    let binding = task.binding();
    let context = binding.context();
    let mut result = json!({
        "binding": {
            "session": binding.session(),
            "context": {
                "scope": context.scope(),
                "task": context.task(),
                "read_account": context.read_account(),
                "revision": context.revision(),
            },
        },
        "details": task.details(),
        "revision": task.revision(),
        "state": task.state(),
    });
    if let Some(message) = task.agent_message() {
        result["agent_message"] = json!(message);
    }
    result
}

pub struct TaskTools {
    readback: Option<ReadbackRoute>,
    binding: SessionBinding,
    tasks: ScopedTasks,
    max_bytes: NonZeroUsize,
}
impl TaskTools {
    const QUESTION_MAX_UTF16: usize = 4_000;

    pub fn new(
        binding: SessionBinding,
        tasks: ScopedTasks,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        binding.authorize(tasks.scope())?;
        Ok(Self {
            readback: None,
            binding,
            tasks,
            max_bytes,
        })
    }
    pub fn with_readback(mut self, route: Option<ReadbackRoute>) -> Self {
        self.readback = route.filter(|route| route.matches(&self.binding));
        self
    }

    pub fn into_tools(self) -> Vec<FunctionTool> {
        let this = Arc::new(self);
        let definitions = [
            (
                "current_task_read",
                "Refresh this task's ID, session, account, details, revision and state after a change or conflict. No identity arguments.",
                json!({}),
            ),
            (
                "request_current_task_input_from_user",
                "Ask one self-contained Markdown question only the user can resolve, then stop. Assume they have not seen the session. Start with a short checklist of progress and the context needed to decide, then ask the question. Omit request_id for a new question. To edit the pending question use its exact ID. An answer never approves an external action.",
                json!({"revision":{"type":"integer","minimum":1},"message":{"type":"string","minLength":1,"maxLength":Self::QUESTION_MAX_UTF16},"request_id":{"type":"string"}}),
            ),
            (
                "delete_current_task_input_request",
                "Withdraw a stale pending question at its exact task revision and request ID. Continue work in this turn. Cannot delete an answered question.",
                json!({"revision":{"type":"integer","minimum":1},"request_id":{"type":"string"}}),
            ),
            (
                "schedule_current_task_follow_up",
                "Schedule this task's next useful external check, then stop. Give the condition, authorized sources and plan for either outcome in instruction. Optionally pass only missing state or caveats in agent_message. Omit transcripts, secrets and approvals. run_at_ms is Unix milliseconds.",
                json!({"revision":{"type":"integer","minimum":1},"run_at_ms":{"type":"integer","minimum":0},"instruction":{"type":"string","minLength":1},"agent_message":{"type":"string","minLength":1,"maxLength":Task::AGENT_MESSAGE_MAX_UTF16}}),
            ),
            (
                "update_current_task_follow_up",
                "Change a pending check at its exact revision and ID. Supply only changed fields. Omit agent_message to preserve the handoff, set it to null to clear it, or replace it with concise state or caveats.",
                json!({"revision":{"type":"integer","minimum":1},"id":{"type":"string"},"run_at_ms":{"type":"integer","minimum":0},"instruction":{"type":"string","minLength":1},"agent_message":{"type":["string","null"],"minLength":1,"maxLength":Task::AGENT_MESSAGE_MAX_UTF16}}),
            ),
            (
                "cancel_current_task_follow_up",
                "Withdraw this task's pending follow-up at its exact revision and ID. Continue work now; this does not cancel dispatched effects.",
                json!({"revision":{"type":"integer","minimum":1},"id":{"type":"string"}}),
            ),
            (
                "current_task_outcome",
                "Persist a self-contained reviewable outcome with result, evidence, uncertainty, existing draft/action IDs and next user decision, then stop. This is not human acceptance, sending or proof of a business outcome.",
                json!({"revision":{"type":"integer","minimum":1},"summary":{"type":"string","minLength":1}}),
            ),
            (
                "wait_for_current_task_action",
                "Only when this task explicitly depends on verified execution by a connected writer, wait on this task's exact pending action ID and revision, then stop. Never use for draft-only work or disconnected copy review. This cannot approve, send, or confirm a reply.",
                json!({"revision":{"type":"integer","minimum":1},"action":{"type":"string"},"action_revision":{"type":"integer","minimum":1}}),
            ),
        ];
        definitions.into_iter().filter(|(name, ..)| *name != "wait_for_current_task_action" || this.readback.is_some()).map(|(name, description, properties)| {
            let required: Vec<_> = properties.as_object().into_iter().flat_map(|map| map.keys()).filter(|key| match key.as_str() {
                "request_id" => name == "delete_current_task_input_request",
                "agent_message" => false,
                "run_at_ms" | "instruction" => name != "update_current_task_follow_up",
                _ => true,
            }).cloned().collect();
            FunctionTool::new(name, description, json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}), this.clone())
        }).collect()
    }
    async fn execute(
        &self,
        name: &str,
        input: Value,
        context: ToolContext<'_>,
    ) -> Result<Value, Error> {
        self.binding.check_call(context.session_id())?;
        self.binding.check_call(context.root_session_id())?;
        let task = self.tasks.read(self.binding.context().task()).await?;
        task.authorize(&self.binding)?;
        let now = i64::try_from(nanocode_platform::unix_millis())
            .map_err(|error| Error::InvalidInput(error.to_string()))?;
        let (expected, change) = match name {
            "current_task_read" => {
                serde_json::from_value::<Empty>(input)?;
                let value = task_result(&task);
                self.budget(&value)?;
                return Ok(value);
            }
            "request_current_task_input_from_user" => {
                let args: Question = serde_json::from_value(input)?;
                if args.message.encode_utf16().count() > Self::QUESTION_MAX_UTF16 {
                    return Err(Error::InvalidInput(format!(
                        "shorten the task question to {} UTF-16 units",
                        Self::QUESTION_MAX_UTF16
                    )));
                }
                let request = match (task.state(), args.request_id) {
                    (TaskState::Running { .. }, None) => self.id(args.revision, "input")?,
                    (TaskState::WaitingForInput { request, .. }, Some(id)) if request == &id => id,
                    _ => return Err(Error::InvalidInput(
                        "read current_task_read first. Only edit the pending request_id. Omit request_id for a new question on a running task".into()
                    )),
                };
                (
                    args.revision,
                    TaskChange::RequestInput {
                        request,
                        message: args.message,
                    },
                )
            }
            "delete_current_task_input_request" => {
                let args: Delete = serde_json::from_value(input)?;
                (
                    args.revision,
                    TaskChange::DeleteInput {
                        request: args.request_id,
                    },
                )
            }
            "wait_for_current_task_action" => {
                let args: Wait = serde_json::from_value(input)?;
                let next = self
                    .tasks
                    .wait_for_action(
                        &self.binding,
                        args.revision,
                        args.action,
                        args.action_revision,
                        self.readback.as_ref().ok_or(Error::AccessDenied)?,
                        self.max_bytes,
                    )
                    .await?;
                return Ok(task_result(&next));
            }
            "schedule_current_task_follow_up" => {
                let args: Schedule = serde_json::from_value(input)?;
                (
                    args.revision,
                    TaskChange::ScheduleWithHandoff {
                        id: self.id(args.revision, "followup")?,
                        run_at_ms: args.run_at_ms,
                        instruction: args.instruction,
                        agent_message: args.agent_message,
                    },
                )
            }
            "update_current_task_follow_up" => {
                let args: Update = serde_json::from_value(input)?;
                (args.revision, args.change(&task)?)
            }
            "cancel_current_task_follow_up" => {
                let args: Cancel = serde_json::from_value(input)?;
                (args.revision, TaskChange::CancelFollowup { id: args.id })
            }
            "current_task_outcome" => {
                let args: Outcome = serde_json::from_value(input)?;
                (
                    args.revision,
                    TaskChange::Outcome {
                        summary: args.summary,
                    },
                )
            }
            _ => return Err(Error::AccessDenied),
        };
        let preview = task.preview(expected, change.clone(), now)?;
        self.budget(&task_result(&preview))?;
        if let TaskState::WaitingForFollowup { run_at_ms, .. } = preview.state() {
            let wake = preview.preview(preview.revision(), TaskChange::Due {}, *run_at_ms)?;
            self.budget(&task_result(&wake))?;
            crate::prompt::task_start(&wake, self.max_bytes)?;
        }
        let next = self
            .tasks
            .change(&self.binding, expected, change, now)
            .await?;
        Ok(task_result(&next))
    }
    fn id(&self, revision: u64, kind: &str) -> Result<RequestId, Error> {
        let data = serde_json::to_vec(&(&self.binding, revision, kind))?;
        RequestId::new(format!(
            "{kind}-{}",
            nanocode_digest::blake3(&data).to_hex()
        ))
    }
    fn budget(&self, value: &Value) -> Result<(), Error> {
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
impl FunctionHandler for TaskTools {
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    revision: u64,
    message: String,
    #[serde(default, deserialize_with = "provided")]
    request_id: Option<RequestId>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    revision: u64,
    request_id: RequestId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wait {
    revision: u64,
    action: crate::ActionId,
    action_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    revision: u64,
    #[serde(deserialize_with = "milliseconds::required")]
    run_at_ms: i64,
    instruction: String,
    #[serde(default, deserialize_with = "provided")]
    agent_message: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: u64,
    id: RequestId,
    #[serde(default, deserialize_with = "milliseconds::optional")]
    run_at_ms: Option<i64>,
    #[serde(default, deserialize_with = "provided")]
    instruction: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    agent_message: Option<Option<String>>,
}

impl Update {
    fn change(self, task: &Task) -> Result<TaskChange, Error> {
        let TaskState::WaitingForFollowup {
            id,
            run_at_ms,
            instruction,
        } = task.state()
        else {
            return Err(Error::InvalidInput("no pending follow-up to update".into()));
        };
        if self.revision != task.revision() || &self.id != id {
            return Err(Error::RevisionConflict);
        }
        if self.run_at_ms.is_none() && self.instruction.is_none() && self.agent_message.is_none() {
            return Err(Error::InvalidInput(
                "supply at least one follow-up change".into(),
            ));
        }
        Ok(TaskChange::ScheduleWithHandoff {
            id: self.id,
            run_at_ms: self.run_at_ms.unwrap_or(*run_at_ms),
            instruction: self.instruction.unwrap_or_else(|| instruction.clone()),
            agent_message: self
                .agent_message
                .unwrap_or_else(|| task.agent_message().map(str::to_owned)),
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    revision: u64,
    id: RequestId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome {
    revision: u64,
    summary: String,
}

fn provided<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
