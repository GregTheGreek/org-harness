use super::{MessageContent, Page};
use crate::{
    RequestId,
    actions::ActionEvent,
    tasks::{ResumeCause, TaskEvent},
};
use nanocode_agent_core::input::{Prompt, PromptInput, UserInput};
use nanocode_durability_core::{COMPLETION_REQUEST_PREFIX, InputKind, pending_after};
use nanocode_gatelog::{self as log, ClientId, InputClass};
use std::collections::BTreeSet;

impl MessageContent {
    pub fn human(&self) -> Option<(&str, &str)> {
        match self {
            Self::Human { request, text }
            | Self::Steer { request, text, .. }
            | Self::Edit { request, text, .. } => Some((request, text)),
            _ => None,
        }
    }

    pub(crate) fn receipt(&self) -> Option<(&str, &str)> {
        match self {
            Self::Edit { parent, text, .. } => Some((parent, text)),
            _ => self.human(),
        }
    }

    fn omitted(kind: &str) -> Self {
        Self::Omitted { kind: kind.into() }
    }

    pub(super) fn input(class: InputClass, id: ClientId, bytes: &[u8]) -> Self {
        classify(class, id, bytes).unwrap_or_else(|| Self::omitted("unsupported_human_input"))
    }
}

fn reserved(request: &str) -> Option<&'static str> {
    if request.starts_with("org-machine-") {
        return Some("machine_event");
    }
    if request.starts_with(COMPLETION_REQUEST_PREFIX) {
        return Some("subagent_completion");
    }
    for (prefix, kind) in [("org-task-", "task_event"), ("org-action-", "action_event")] {
        if request.strip_prefix(prefix).is_some_and(|s| {
            s.len() == nanocode_durability_core::DIGEST_BYTES * 2
                && s.bytes().all(|b| b.is_ascii_hexdigit())
        }) {
            return Some(kind);
        }
    }
    None
}

// The pinned SDK exposes prompt_id but keeps the single-key steer/edit IDs private.
fn keyed(class: InputClass, request: &str, id: ClientId) -> bool {
    let mut key = vec![class.byte()];
    log::put_var(&mut key, request.len() as u64);
    key.extend_from_slice(request.as_bytes());
    log::hash(&key)[..log::ID_BYTES] == id
}

fn classify(class: InputClass, id: ClientId, bytes: &[u8]) -> Option<MessageContent> {
    let (input, _) = nanocode_gates::unframed(class, bytes).ok()?;
    let parent = input.turn;
    if class == InputClass::Prompt && id != nanocode_gates::prompt_id(&parent) {
        return None;
    }
    let metadata = input.metadata.get();
    if let Ok(event) = serde_json::from_str::<TaskEvent>(metadata) {
        return Some(MessageContent::omitted(match event.cause {
            ResumeCause::FollowupDue { .. } | ResumeCause::ReplyExpired { .. } => "timer_event",
            _ => "task_event",
        }));
    }
    if serde_json::from_str::<ActionEvent>(metadata).is_ok() {
        return Some(MessageContent::omitted("action_event"));
    }
    if let Some(kind) = reserved(&parent) {
        return Some(MessageContent::omitted(kind));
    }
    if class == InputClass::Steer && pending_after(&input.metadata).is_some() {
        return Some(MessageContent::omitted("pending_steer"));
    }
    let meta: serde_json::Value = serde_json::from_str(metadata).ok()?;
    if !(meta.is_null() || meta.as_object().is_some_and(|m| m.is_empty())) {
        return None;
    }
    RequestId::new(&parent).ok()?;
    let prompt: Prompt = serde_json::from_str(input.value.get()).ok()?;
    if !prompt.transcript().is_empty() {
        return None;
    }
    let text = match prompt.instruction {
        PromptInput::Text(text) => text,
        PromptInput::Content(mut items) if items.len() == 1 => match items.pop()? {
            UserInput::Text { text } => text,
            _ => return None,
        },
        _ => return None,
    };
    if text.trim().is_empty() {
        return None;
    }
    let (request, edit) = match input.kind {
        InputKind::Prompt => {
            return Some(MessageContent::Human {
                request: parent,
                text,
            });
        }
        InputKind::Steer {
            message_id: Some(request),
        } => (request, false),
        InputKind::Edit { edit_id } => (edit_id, true),
        _ => return None,
    };
    if let Some(kind) = reserved(&request) {
        return Some(MessageContent::omitted(kind));
    }
    RequestId::new(&request).ok()?;
    if !keyed(class, &request, id) {
        return None;
    }
    Some(if edit {
        MessageContent::Edit {
            request,
            parent,
            text,
        }
    } else {
        MessageContent::Steer {
            request,
            parent,
            text,
        }
    })
}

impl Page {
    pub(super) fn resolve(&mut self) {
        let mut active = None;
        let mut editable = false;
        let mut seen = BTreeSet::new();
        for index in 0..self.entries.len() {
            let (previous, current) = self.entries.split_at_mut(index);
            let message = &mut current[0];
            if let Some((id, _)) = message.content.human()
                && !seen.insert(id.to_owned())
            {
                message.content = MessageContent::omitted("unsupported_human_input");
                active = None;
                continue;
            }
            match &message.content {
                MessageContent::Human { request, .. } => {
                    active = Some((message.turn, request.clone(), index));
                    editable = true;
                }
                MessageContent::Edit { parent, .. } | MessageContent::Steer { parent, .. } => {
                    let edit = matches!(message.content, MessageContent::Edit { .. });
                    let Some((_, _, prior)) = active.as_mut().filter(|(turn, id, _)| {
                        *turn == message.turn && id == parent && (!edit || editable)
                    }) else {
                        message.content = MessageContent::omitted("unsupported_human_input");
                        continue;
                    };
                    if edit {
                        previous[*prior].content = MessageContent::omitted("superseded_input");
                        *prior = index;
                    } else {
                        editable = false;
                    }
                }
                MessageContent::Omitted { kind } if kind == "pending_steer" => (),
                _ => editable = false,
            }
        }
    }
}
