use super::*;
use org_harness::{conversation::Turn as RecordedTurn, routing::Flow};
use std::collections::VecDeque;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct History {
    rows: VecDeque<(RequestId, Signal)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_response: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) last_attachment: Option<RequestId>,
}

#[derive(Deserialize, Serialize)]
enum Signal {
    Call {
        key: Option<String>,
        tool: String,
    },
    Result {
        key: Option<String>,
        failed: bool,
        incomplete: bool,
        flow: Flow,
    },
    Commentary(Flow),
    WindowExceeded,
}

fn key(data: &Value) -> Option<String> {
    let id = data["call_id"].as_str().filter(|id| !id.is_empty())?;
    Some(nanocode_digest::blake3(id.as_bytes()).to_hex().to_string())
}

impl History {
    fn push(&mut self, request: &RequestId, signal: Signal) {
        if self.rows.len() == routing::PRIOR {
            self.rows.pop_front();
        }
        self.rows.push_back((request.clone(), signal));
    }

    pub(super) fn import(&mut self, request: &RequestId, names: Vec<String>, failed: bool) {
        for tool in names {
            self.push(request, Signal::Call { key: None, tool });
        }
        if failed {
            self.push(
                request,
                Signal::Result {
                    key: None,
                    failed,
                    incomplete: false,
                    flow: Flow::default(),
                },
            );
        }
    }

    pub(super) fn observe(&mut self, request: &RequestId, event: &Value) -> bool {
        let data = &event["payload"];
        match event["type"].as_str() {
            Some("tool.call") => {
                let (Some(key), Some(tool)) =
                    (key(data), data["tool"].as_str().filter(|s| !s.is_empty()))
                else {
                    return false;
                };
                let mut names = std::collections::BTreeSet::from([tool]);
                for (id, signal) in &self.rows {
                    if id == request
                        && let Signal::Call {
                            key: seen,
                            tool: name,
                        } = signal
                    {
                        if seen.as_ref() == Some(&key) {
                            return name == tool;
                        }
                        names.insert(name.as_str());
                    }
                }
                let complete = names.len() <= routing::ASSISTANT_TOOLS;
                self.push(
                    request,
                    Signal::Call {
                        key: Some(key),
                        tool: tool.to_owned(),
                    },
                );
                return complete;
            }
            Some("tool.result") => {
                let Some(key) = key(data) else { return false };
                let failed = data["status"] != "completed"
                    || data["structured_result"]["isError"] == true
                    || data["structured_result"]["is_error"] == true;
                let incomplete =
                    data["truncated"] == true || data["structured_result_truncated"] == true;
                let mut flow = Flow::default();
                let result = &data["result"];
                if let Some(text) = result.as_str().or_else(|| result["text"].as_str()) {
                    flow.observe(text);
                } else if let Some(items) = result
                    .as_array()
                    .or_else(|| result["content_blocks"].as_array())
                {
                    let text = items
                        .iter()
                        .filter_map(|item| item["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    flow.observe(&text);
                }
                for (id, signal) in &mut self.rows {
                    if id == request
                        && let Signal::Result {
                            key: seen,
                            failed: prior,
                            incomplete: partial,
                            flow: saved,
                        } = signal
                        && seen.as_ref() == Some(&key)
                    {
                        *prior |= failed;
                        *partial |= incomplete;
                        saved.include(flow);
                        return !*prior;
                    }
                }
                self.push(
                    request,
                    Signal::Result {
                        key: Some(key),
                        failed,
                        incomplete,
                        flow,
                    },
                );
                return !failed;
            }
            Some("assistant.message")
                if data["phase"] == "commentary"
                    || data["phase"].is_null()
                        && self
                            .tool_response
                            .is_some_and(|index| data["model_call_index"] == index) =>
            {
                if let Some(text) = data["text"].as_str().filter(|s| !s.trim().is_empty()) {
                    let mut flow = Flow::default();
                    flow.observe(text);
                    self.push(request, Signal::Commentary(flow));
                }
            }
            Some("model.call.completed") => {
                self.tool_response = if data["status"] == "tool_use" {
                    data["call_index"].as_u64()
                } else {
                    None
                };
                if data["status"] == "model_context_window_exceeded" {
                    self.push(request, Signal::WindowExceeded);
                }
            }
            Some("model.call.failed" | "run.error")
                if [&data["code"], &data["error"], &data["message"]]
                    .iter()
                    .filter_map(|v| v.as_str())
                    .any(|s| {
                        s.contains("context_window_exceeded")
                            || s.contains("context_length_exceeded")
                            || s.contains("Responses input exceeded the model context window")
                    }) =>
            {
                self.push(request, Signal::WindowExceeded);
            }
            _ => {}
        }
        true
    }

    pub(super) fn collect(&mut self, previous: &[RecordedTurn], turn: &mut Turn) -> Flow {
        self.tool_response = None;
        let mut flow = Flow::default();
        let mut attachment = self.last_attachment.take();
        let mut rows = self.rows.iter().rev().peekable();
        let mut used = 0;
        let mut left = routing::PRIOR;
        for (index, old) in previous.iter().rev().enumerate() {
            if left == 0 {
                break;
            }
            if attachment.as_ref() == Some(&old.request) {
                flow.mark_history_limited();
                self.last_attachment = attachment.take();
            }
            left -= 1;
            if let TurnState::Completed { answer, .. } = &old.state {
                if turn.entries.len() < routing::RECENT - 1 {
                    turn.entries.push(Entry::Assistant {
                        text: answer.clone(),
                        tools: vec![],
                    });
                } else {
                    flow.observe(answer);
                }
            } else if index < routing::RECENT / 2 {
                turn.incomplete = true;
            }
            while left > 0
                && let Some((_, signal)) = rows.next_if(|(id, _)| *id == old.request)
            {
                used += 1;
                left -= 1;
                match signal {
                    Signal::Call { tool, .. } => turn.entries.push(Entry::Assistant {
                        text: String::new(),
                        tools: vec![tool.clone()],
                    }),
                    Signal::Result {
                        failed,
                        incomplete,
                        flow: hints,
                        ..
                    } => {
                        turn.incomplete |= *incomplete;
                        flow.include(*hints);
                        turn.entries.push(Entry::Tool {
                            text: String::new(),
                            failed: *failed,
                        });
                    }
                    Signal::Commentary(hints) => flow.include(*hints),
                    Signal::WindowExceeded => turn.entries.push(Entry::Error {
                        code: "context_window_exceeded".into(),
                        text: String::new(),
                    }),
                }
            }
            if left > 0 {
                left -= 1;
                if old.programmatic() {
                    flow.mark_history_limited();
                } else if turn.entries.len() < routing::RECENT - 1 {
                    turn.entries.push(Entry::User {
                        text: old.prompt.clone(),
                    });
                }
            }
        }
        if turn.entries.len() < routing::PRIOR - left {
            flow.mark_history_limited();
        }
        self.rows.drain(..self.rows.len() - used);
        turn.entries.reverse();
        flow
    }
}

#[cfg(test)]
mod checks;
