use super::*;
use crate::RequestId;
use nanocode_agent::TurnRecord;
use nanocode_agent_core::input::Prompt;
use nanocode_http::layer::{BoxFuture, Error as HttpError, Layer, Next, Request, Response};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn confirms_task_input(provider: &str, status: u16, body: &Value, prompt: &str) -> bool {
    after_user_input(provider, status, body, prompt, &[]).is_some()
}

pub(crate) fn after_user_input(
    provider: &str,
    status: u16,
    body: &Value,
    prompt: &str,
    guard: &[String],
) -> Option<usize> {
    if !(200..300).contains(&status) || prompt.is_empty() {
        return None;
    }
    let (items, content, kind) = match provider {
        "claude" if body["compaction"]["type"] != "summarize" => {
            (&body["messages"], "content", "text")
        }
        "codex" | "pi" => (&body["input"], "content", "input_text"),
        "antigravity" => (&body["contents"], "parts", ""),
        _ => return None,
    };
    let items = items.as_array()?;
    for (index, message) in items.iter().enumerate().rev() {
        match message["role"].as_str() {
            Some("system" | "developer") => continue,
            Some("user") if message.get("type").is_none_or(|t| t == "message") => {}
            _ => return None,
        }
        let Some([part]) = message[content].as_array().map(Vec::as_slice) else {
            return None;
        };
        let text = part["text"].as_str()?;
        if provider == "antigravity" {
            if part.as_object().is_none_or(|fields| fields.len() != 1) {
                return None;
            }
            if text.starts_with("The following is a <SYSTEM_MESSAGE> ") {
                continue;
            }
            return text
                .strip_prefix("<USER_REQUEST>\n")
                .and_then(|t| t.strip_prefix(prompt))
                .and_then(|t| t.strip_prefix("\n</USER_REQUEST>"))
                .is_some_and(|t| t.is_empty() || t.starts_with("\n<ADDITIONAL_METADATA>"))
                .then_some(index + 1);
        }
        if part["type"] != kind {
            return None;
        }
        let context = match provider {
            "claude" => {
                guard.iter().any(|block| text == block)
                    || text.starts_with("## Organizational turn context\n\n")
                    || text.starts_with("<task_start>\n")
                    || text.starts_with("<system-reminder>\n")
            }
            "pi" => text.starts_with("<system-reminder>\n"),
            _ => false,
        };
        if !context {
            return (text == prompt).then_some(index + 1);
        }
    }
    None
}

pub struct TaskInputLayer {
    tasks: ScopedTasks,
    binding: SessionBinding,
    event: TaskEvent,
    request: RequestId,
    prompt: String,
    provider: String,
    recorded: AtomicBool,
}

impl TaskInputLayer {
    pub fn new(
        tasks: ScopedTasks,
        binding: &SessionBinding,
        queued: &TurnRecord,
        provider: &str,
    ) -> Result<Self, Error> {
        binding.authorize(tasks.scope())?;
        let event: TaskEvent = serde_json::from_str(queued.metadata.get())?;
        let (request, prompt) = task_event_turn(tasks.scope(), &event)?;
        if &event.task != binding.context().task()
            || &event.session != binding.session()
            || queued.request_id != request.as_str()
            || queued.digest != nanocode_agent::submission_digest(&Prompt::new(&prompt), None)?
            || queued.state != nanocode_agent::TurnState::Queued
        {
            return Err(Error::RequestConflict);
        }
        Ok(Self {
            tasks,
            binding: binding.clone(),
            event,
            request,
            prompt,
            provider: provider.into(),
            recorded: AtomicBool::new(false),
        })
    }
}

impl Layer for TaskInputLayer {
    fn send<'a>(
        &'a self,
        mut request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, Result<Response, HttpError>> {
        Box::pin(async move {
            if self.recorded.load(Ordering::Relaxed) {
                return next.send(request).await;
            }
            let body = request.body.collect().await?;
            request.body = body.clone().into();
            let response = next.send(request).await?;
            if serde_json::from_slice(&body).is_ok_and(|value| {
                confirms_task_input(
                    &self.provider,
                    response.status.as_u16(),
                    &value,
                    &self.prompt,
                )
            }) {
                self.tasks
                    .observe_input(&self.binding, &self.event, &self.request)
                    .await
                    .map_err(|_| {
                        HttpError::new("task request sent but input receipt unconfirmed")
                    })?;
                self.recorded.store(true, Ordering::Relaxed);
            }
            Ok(response)
        })
    }
}
