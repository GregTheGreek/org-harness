use crate::{Error, RequestId, SessionBinding};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use org_harness_core::tasks::{ScopedTasks, TaskChange};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

pub struct TaskTools {
    binding: SessionBinding,
    tasks: ScopedTasks,
    max_bytes: NonZeroUsize,
}
impl TaskTools {
    pub fn new(
        binding: SessionBinding,
        tasks: ScopedTasks,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        binding.authorize(tasks.scope())?;
        Ok(Self {
            binding,
            tasks,
            max_bytes,
        })
    }
    pub fn into_tools(self) -> Vec<FunctionTool> {
        let this = Arc::new(self);
        let definitions = [
            (
                "current_task_read",
                "Read this host-bound task's title, rationale, execution context, exact revision, pending question/follow-up, latest answer and durable outcome. No identity arguments.",
                json!({}),
            ),
            (
                "request_current_task_input_from_user",
                "Persist a concise self-contained Markdown question only the user can resolve, then stop. Returns immediately. Include work already done, decision context and the exact question. Omit request_id for a new question; use the pending ID to update it. Does not confer external-action approval.",
                json!({"revision":{"type":"integer","minimum":1},"message":{"type":"string","minLength":1},"request_id":{"type":"string"}}),
            ),
            (
                "delete_current_task_input_request",
                "Withdraw a stale pending question at its exact task revision and request ID. Continue work in this turn. Cannot delete an answered question.",
                json!({"revision":{"type":"integer","minimum":1},"request_id":{"type":"string"}}),
            ),
            (
                "schedule_current_task_follow_up",
                "Persist one future current-task check-in, then stop. Choose this for an external wait, not a user question or recurring automation. State the condition, authorized checks and both outcomes. run_at_ms is Unix milliseconds. No task ID.",
                json!({"revision":{"type":"integer","minimum":1},"run_at_ms":{"type":"integer","minimum":0},"instruction":{"type":"string","minLength":1}}),
            ),
            (
                "update_current_task_follow_up",
                "Replace the pending one-shot follow-up at its exact task revision and returned ID. Keep both-outcome instructions self-contained.",
                json!({"revision":{"type":"integer","minimum":1},"id":{"type":"string"},"run_at_ms":{"type":"integer","minimum":0},"instruction":{"type":"string","minLength":1}}),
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
        ];
        definitions.into_iter().map(|(name, description, properties)| {
            let required: Vec<_> = properties.as_object().into_iter().flat_map(|map| map.keys()).filter(|key| key.as_str() != "request_id" || name == "delete_current_task_input_request").cloned().collect();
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
        let task = self.tasks.read(self.binding.context().task()).await?;
        task.authorize(&self.binding)?;
        let now = i64::try_from(nanocode_platform::unix_millis())
            .map_err(|error| Error::InvalidInput(error.to_string()))?;
        let (expected, change) = match name {
            "current_task_read" => {
                serde_json::from_value::<Empty>(input)?;
                let value = serde_json::to_value(task)?;
                self.budget(&value)?;
                return Ok(value);
            }
            "request_current_task_input_from_user" => {
                let args: Question = serde_json::from_value(input)?;
                let request = args.request_id.unwrap_or(self.id(args.revision, "input")?);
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
            "schedule_current_task_follow_up" => {
                let args: Schedule = serde_json::from_value(input)?;
                (
                    args.revision,
                    TaskChange::Schedule {
                        id: self.id(args.revision, "followup")?,
                        run_at_ms: args.run_at_ms,
                        instruction: args.instruction,
                    },
                )
            }
            "update_current_task_follow_up" => {
                let args: Update = serde_json::from_value(input)?;
                (
                    args.revision,
                    TaskChange::Schedule {
                        id: args.id,
                        run_at_ms: args.run_at_ms,
                        instruction: args.instruction,
                    },
                )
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
        self.budget(&serde_json::to_value(task.preview(
            expected,
            change.clone(),
            now,
        )?)?)?;
        Ok(serde_json::to_value(
            self.tasks
                .change(&self.binding, expected, change, now)
                .await?,
        )?)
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
struct Schedule {
    revision: u64,
    #[serde(deserialize_with = "milliseconds")]
    run_at_ms: i64,
    instruction: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: u64,
    id: RequestId,
    #[serde(deserialize_with = "milliseconds")]
    run_at_ms: i64,
    instruction: String,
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

fn milliseconds<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    let number = serde_json::Number::deserialize(deserializer)?;
    let value = number
        .as_f64()
        .ok_or_else(|| serde::de::Error::custom("run_at_ms must be a number"))?;
    const JAVASCRIPT_INTEGER_MAX: f64 = 9_007_199_254_740_991.0;
    if !value.is_finite()
        || !(0.0..=JAVASCRIPT_INTEGER_MAX).contains(&value)
        || value.fract() != 0.0
    {
        return Err(serde::de::Error::custom(
            "run_at_ms must be a nonnegative safe JavaScript integer",
        ));
    }
    value.to_string().parse().map_err(serde::de::Error::custom)
}
