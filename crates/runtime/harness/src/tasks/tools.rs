use crate::{Error, RequestId, SessionBinding};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use org_harness_core::tasks::{
    Followup, ReadbackRoute, ScopedTasks, Task, TaskChange, TaskInputKind, TaskState, milliseconds,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

const BROWSER_REQUEST: &str = "request_current_task_browser_action_from_user";
const BROWSER_DELETE: &str = "delete_current_task_browser_action_request";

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
    if !task.queued_followups().is_empty() {
        result["queued_followups"] = json!(task.queued_followups());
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
        let check = json!({
            "run_at_ms":{"type":"integer","minimum":0},
            "instruction":{"type":"string","minLength":1},
            "agent_message":{"type":"string","minLength":1,"maxLength":Task::AGENT_MESSAGE_MAX_UTF16}
        });
        let mut schedule = check.clone();
        schedule["revision"] = json!({"type":"integer","minimum":1});
        schedule["append"] = json!({"type":"boolean"});
        schedule["additional"] = json!({"type":"array","maxItems": Task::MAX_FOLLOWUPS - 1,
            "items":{"type":"object","properties":check,"required":["run_at_ms","instruction"],"additionalProperties":false}});
        let definitions = [
            (
                "current_task_read",
                "Refresh this task's ID, session, account, details, revision and state. Private reads also show recent prior answers and follow-ups, newest first. Use them for continuity only. Newer instructions supersede older ones. No prior update grants approval or proves current facts. Use current_only for a smaller response.",
                json!({"current_only":{"type":"boolean"}}),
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
                "Schedule one future external check and stop. Include up to two distinct checks in additional only if needed. Up to three can be pending, earliest first. To add to an existing wait use append=true. Edit an existing check by ID instead of duplicating it. Give the condition, authorized sources and both outcomes in instruction. Put only missing state or caveats in agent_message. Omit transcripts, secrets and approvals. run_at_ms is Unix milliseconds.",
                schedule,
            ),
            (
                "wait_for_current_task_follow_ups",
                "After verifying a check, resume waiting for this task's remaining queued_followups and stop. Preserves their original deadlines. Never schedules new work.",
                json!({"revision":{"type":"integer","minimum":1}}),
            ),
            (
                "update_current_task_follow_up",
                "Change a pending check at its exact revision and ID, then wait for the earliest check. Supply only changed fields. Omit agent_message to preserve the handoff, set it to null to clear it, or replace it with concise state or caveats.",
                json!({"revision":{"type":"integer","minimum":1},"id":{"type":"string"},"run_at_ms":{"type":"integer","minimum":0},"instruction":{"type":"string","minLength":1},"agent_message":{"type":["string","null"],"minLength":1,"maxLength":Task::AGENT_MESSAGE_MAX_UTF16}}),
            ),
            (
                "cancel_current_task_follow_up",
                "Withdraw this task's pending follow-up at its exact revision and ID. If checks remain, wait for the next one. Otherwise continue work now. This cannot cancel dispatched effects.",
                json!({"revision":{"type":"integer","minimum":1},"id":{"type":"string"}}),
            ),
            (
                "current_task_outcome",
                "Persist a self-contained reviewable outcome with result, evidence, uncertainty, existing draft/action IDs and next user decision, then stop. This retires remaining scheduled checks. This is not human acceptance, sending or proof of a business outcome.",
                json!({"revision":{"type":"integer","minimum":1},"summary":{"type":"string","minLength":1}}),
            ),
            (
                "wait_for_current_task_action",
                "Only when this task explicitly depends on verified execution by a connected writer, wait on this task's exact pending action ID and revision, then stop. Never use for draft-only work or disconnected copy review. This cannot approve, send, or confirm a reply.",
                json!({"revision":{"type":"integer","minimum":1},"action":{"type":"string"},"action_revision":{"type":"integer","minimum":1}}),
            ),
            (
                BROWSER_REQUEST,
                "When only the owner can unblock an authorized step in their browser, ask them to do it there and stop. Give one short, self-contained reason. Never request credentials, codes, screenshots, approval or external effects. Omit request_id for a new request. Use the pending ID for an edit.",
                json!({"revision":{"type":"integer","minimum":1},"reason":{"type":"string","minLength":1,"maxLength":TaskInputKind::BROWSER_REASON_MAX_UTF16},"request_id":{"type":"string"}}),
            ),
            (
                BROWSER_DELETE,
                "Withdraw only a stale browser request on this task by its exact revision and request ID. Withdrawal does not establish completion or grant access.",
                json!({"revision":{"type":"integer","minimum":1},"request_id":{"type":"string"}}),
            ),
        ];
        definitions.into_iter().filter(|(name, ..)| match *name {
            "wait_for_current_task_action" => this.readback.is_some(),
            BROWSER_REQUEST | BROWSER_DELETE => TaskInputKind::browser_available(&this.binding),
            _ => true,
        }).map(|(name, description, properties)| {
            let required: Vec<_> = properties.as_object().into_iter().flat_map(|map| map.keys()).filter(|key| match key.as_str() {
                "request_id" => matches!(name, "delete_current_task_input_request" | BROWSER_DELETE),
                "agent_message" | "current_only" | "append" | "additional" => false,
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
                let args: Read = serde_json::from_value(input)?;
                let mut value = task_result(&task);
                self.budget(&value)?;
                if !args.current_only
                    && !self
                        .tasks
                        .scope()
                        .principal()
                        .as_str()
                        .starts_with("space:")
                {
                    self.add_prior_updates(&task, &mut value).await?;
                }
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
                let request = self.request(&task, args.revision, args.request_id, "input")?;
                (
                    args.revision,
                    TaskChange::RequestInput {
                        request,
                        message: args.message,
                    },
                )
            }
            BROWSER_REQUEST => {
                let args: BrowserAction = serde_json::from_value(input)?;
                let request = self.request(&task, args.revision, args.request_id, "browser")?;
                (
                    args.revision,
                    TaskChange::RequestBrowserAction {
                        request,
                        reason: args.reason,
                    },
                )
            }
            "delete_current_task_input_request" | BROWSER_DELETE => {
                let args: Delete = serde_json::from_value(input)?;
                let request = args.request_id;
                let change = if name == BROWSER_DELETE {
                    TaskChange::DeleteBrowserAction { request }
                } else {
                    TaskChange::DeleteInput { request }
                };
                (args.revision, change)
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
                let pending = task.pending_followups();
                if task.revision() == args.revision
                    && ((!args.append
                        && matches!(task.state(), TaskState::WaitingForFollowup { .. }))
                        || pending.len() + args.additional.len() + 1 > Task::MAX_FOLLOWUPS)
                {
                    let mut receipt = json!({
                        "kind":"followup_limit_reached",
                        "created":false,
                        "revision":task.revision(),
                        "existing":task.state(),
                        "next":"Read pending checks. Use the exact ID and revision to edit or cancel. To add a distinct check to an existing wait set append=true. At most three may be pending."
                    });
                    if let Some(message) = task.agent_message() {
                        receipt["agent_message"] = json!(message);
                    }
                    if !task.queued_followups().is_empty() {
                        receipt["queued_followups"] = json!(task.queued_followups());
                    }
                    self.budget(&receipt)?;
                    return Ok(receipt);
                }
                let mut checks = vec![Followup {
                    id: self.id(args.revision, "followup")?,
                    run_at_ms: args.run_at_ms,
                    instruction: args.instruction,
                    agent_message: args.agent_message,
                }];
                for (index, item) in args.additional.into_iter().enumerate() {
                    checks.push(Followup {
                        id: self.id(args.revision, &format!("followup-{}", index + 2))?,
                        run_at_ms: item.run_at_ms,
                        instruction: item.instruction,
                        agent_message: item.agent_message,
                    });
                }
                (args.revision, TaskChange::PlanFollowups { checks })
            }
            "wait_for_current_task_follow_ups" => {
                let args: Revision = serde_json::from_value(input)?;
                (args.revision, TaskChange::WaitForFollowups {})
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
        let mut waiting = preview.clone();
        while let TaskState::WaitingForFollowup { run_at_ms, .. } = waiting.state() {
            let wake = waiting.preview(waiting.revision(), TaskChange::Due {}, *run_at_ms)?;
            self.budget(&task_result(&wake))?;
            crate::prompt::task_start(&wake, self.max_bytes)?;
            if wake.queued_followups().is_empty() {
                break;
            }
            waiting = wake.preview(wake.revision(), TaskChange::WaitForFollowups {}, *run_at_ms)?;
            self.budget(&task_result(&waiting))?;
        }
        let wake = match preview.state() {
            TaskState::WaitingForInput {
                input_kind: TaskInputKind::BrowserAction,
                request,
                ..
            } => Some((
                TaskChange::Answer {
                    request: request.clone(),
                    answer: "blocked".into(),
                },
                now,
            )),
            _ => None,
        };
        if let Some((change, at)) = wake {
            let wake = preview.preview(preview.revision(), change, at)?;
            self.budget(&task_result(&wake))?;
            crate::prompt::task_start(&wake, self.max_bytes)?;
        }
        let next = self
            .tasks
            .change(&self.binding, expected, change, now)
            .await?;
        Ok(task_result(&next))
    }
    async fn add_prior_updates(&self, task: &Task, value: &mut Value) -> Result<(), Error> {
        const WINDOW: u32 = 20;
        const MAX_UTF16: usize = 12_000;
        let mut entries = self
            .tasks
            .prior_user_updates(
                &self.binding,
                task.revision(),
                NonZeroU32::new(WINDOW + 1).unwrap(),
            )
            .await?;
        if entries.is_empty() {
            return Ok(());
        }
        let mut more = entries.len() > WINDOW as usize;
        if more {
            entries.pop();
        }
        let mut units = task.details().description.encode_utf16().count();
        value["prior_user_updates"] = json!({"entries":[],"more":false});
        let mut used = serde_json::to_vec(value)?.len();
        let mut kept = Vec::new();
        for event in entries {
            let entry = json!({"revision": event.revision, "cause": event.cause});
            let encoded = serde_json::to_string(&entry)?;
            units += encoded.encode_utf16().count();
            used += encoded.len() + usize::from(!kept.is_empty());
            if units > MAX_UTF16 || used > self.max_bytes.get() {
                more = true;
                break;
            }
            kept.push(entry);
        }
        value["prior_user_updates"] = json!({"entries":kept,"more":more});
        self.budget(value)
    }
    fn request(
        &self,
        task: &Task,
        revision: u64,
        id: Option<RequestId>,
        kind: &str,
    ) -> Result<RequestId, Error> {
        match (task.state(), id) {
            (TaskState::Running { .. }, None) => self.id(revision, kind),
            (TaskState::WaitingForInput { .. }, Some(id)) => Ok(id),
            _ => Err(Error::InvalidInput(
                "read current_task_read first. Supply request_id only to edit a pending request"
                    .into(),
            )),
        }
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
struct Read {
    #[serde(default)]
    current_only: bool,
}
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
struct BrowserAction {
    revision: u64,
    reason: String,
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
struct Revision {
    revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtraCheck {
    #[serde(deserialize_with = "milliseconds::required")]
    run_at_ms: i64,
    instruction: String,
    #[serde(default, deserialize_with = "provided")]
    agent_message: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    revision: u64,
    #[serde(default)]
    append: bool,
    #[serde(default)]
    additional: Vec<ExtraCheck>,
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
        if self.revision != task.revision()
            || !matches!(
                task.state(),
                TaskState::WaitingForFollowup { .. } | TaskState::Running { .. }
            )
        {
            return Err(Error::RevisionConflict);
        }
        let check = task
            .pending_followups()
            .into_iter()
            .find(|c| c.id == self.id)
            .ok_or(Error::RevisionConflict)?;
        if self.run_at_ms.is_none() && self.instruction.is_none() && self.agent_message.is_none() {
            return Err(Error::InvalidInput(
                "supply at least one follow-up change".into(),
            ));
        }
        Ok(TaskChange::ScheduleWithHandoff {
            id: self.id,
            run_at_ms: self.run_at_ms.unwrap_or(check.run_at_ms),
            instruction: self.instruction.unwrap_or(check.instruction),
            agent_message: self.agent_message.unwrap_or(check.agent_message),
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
