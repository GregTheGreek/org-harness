use crate::{Error, SessionBinding};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnInputs {
    pub status: u16,
    pub tools: Vec<String>,
    #[serde(default)]
    pub images: Vec<String>,
    pub context: Vec<String>,
    pub body: Value,
}

fn defined(tools: &Value) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    for tool in tools.as_array().into_iter().flatten() {
        if let Some(name) = tool["name"]
            .as_str()
            .or_else(|| tool["function"]["name"].as_str())
        {
            names.insert(name);
        }
        for key in ["functionDeclarations", "function_declarations", "tools"] {
            for item in tool[key].as_array().into_iter().flatten() {
                if let Some(name) = item["name"].as_str() {
                    names.insert(name);
                }
            }
        }
    }
    names
}

fn kind(block: &str) -> &'static str {
    if block.starts_with("## Organizational turn context\n") {
        "organization"
    } else if block.starts_with("<resolved_events>") {
        "resolution"
    } else if block.starts_with("Previous private handoff.") {
        "handoff"
    } else if block.starts_with("Interrupted private turn.") {
        "interruption"
    } else if block.starts_with("<task_start>") {
        "task"
    } else {
        "other"
    }
}

fn bytes(data: &str) -> Option<usize> {
    if !data.len().is_multiple_of(4) || data.is_empty() {
        return None;
    }
    let raw = data.trim_end_matches('=');
    let padding = data.len() - raw.len();
    if padding > 2
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return None;
    }
    (data.len() / 4 * 3).checked_sub(padding)
}

impl TurnInputs {
    pub fn project(
        mut self,
        binding: &SessionBinding,
        provider: &str,
        prompt: &str,
    ) -> Result<Option<Value>, Error> {
        if !(200..300).contains(&self.status) || self.body["compaction"]["type"] == "summarize" {
            return Ok(None);
        }
        let (messages, content) = match provider {
            "codex" | "pi" => ("input", "content"),
            "claude" => ("messages", "content"),
            "antigravity" => ("contents", "parts"),
            _ => return Ok(None),
        };
        if self.body[messages].as_array().is_none() {
            return Ok(None);
        }
        let mut images = Vec::new();
        for url in &self.images {
            let Some((mime, data)) = url
                .strip_prefix("data:")
                .and_then(|s| s.split_once(";base64,"))
            else {
                return Err(Error::InvalidRecord);
            };
            if !matches!(
                mime,
                "image/png" | "image/jpeg" | "image/webp" | "image/gif"
            ) {
                return Err(Error::InvalidRecord);
            }
            images.push((mime, data, bytes(data).ok_or(Error::InvalidRecord)?));
        }
        let mut on_wire = Vec::new();
        let mut image_only = None;
        if !images.is_empty() {
            for (index, item) in self.body[messages]
                .as_array_mut()
                .ok_or(Error::InvalidRecord)?
                .iter_mut()
                .enumerate()
                .rev()
            {
                if matches!(item["role"].as_str(), Some("system" | "developer")) {
                    continue;
                }
                if item["role"] != "user" || item.get("type").is_some_and(|t| t != "message") {
                    break;
                }
                if let Some([part]) = item[content].as_array().map(Vec::as_slice)
                    && let Some(text) = part["text"].as_str()
                    && self.context.iter().any(|c| {
                        c == text
                            || text == format!("<system-reminder>\n{c}\n</system-reminder>")
                            || text.ends_with(&format!("<SYSTEM_MESSAGE>\n{c}\n</SYSTEM_MESSAGE>"))
                    })
                {
                    continue;
                }
                if let Some(parts) = item[content].as_array_mut() {
                    parts.retain(|part| {
                        let pair = match part["type"].as_str() {
                            Some("input_image") => part["image_url"]
                                .as_str()
                                .and_then(|v| v.strip_prefix("data:")?.split_once(";base64,")),
                            Some("image") => part["source"]["media_type"]
                                .as_str()
                                .zip(part["source"]["data"].as_str()),
                            _ => part["inlineData"]["mimeType"]
                                .as_str()
                                .zip(part["inlineData"]["data"].as_str()),
                        };
                        if let Some((mime, data)) = pair {
                            let Some((expected, original, _)) = images.get(on_wire.len()) else {
                                return true;
                            };
                            on_wire.push(*expected == mime && *original == data);
                            false
                        } else {
                            true
                        }
                    });
                    if prompt.is_empty()
                        && parts.is_empty()
                        && on_wire.len() == images.len()
                        && on_wire.iter().all(|matched| *matched)
                    {
                        image_only = Some(index + 1);
                    }
                }
                break;
            }
        }
        let after = crate::tasks::after_user_input(
            provider,
            self.status,
            &self.body,
            prompt,
            &self.context,
        );
        let confirmed = after.or(image_only);
        let blocks=self.context.iter().map(|block|json!({"kind":kind(block),"observed":confirmed.is_some_and(|from|super::resolutions::confirms_context(provider,&self.body,block.clone(),from))})).collect::<Vec<_>>();
        let attachments=images.into_iter().enumerate().map(|(i,(mime,_,size))|json!({"mime":mime,"bytes":size,"unchanged_in_request":confirmed.is_some() && on_wire.get(i)==Some(&true)})).collect::<Vec<_>>();
        let configured = self
            .tools
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let mut wire = defined(&self.body["tools"]);
        if provider == "codex"
            && let Some(prefix) = self.body["input"]
                .as_array()
                .and_then(|items| items.first())
            && prefix["type"] == "additional_tools"
            && prefix["role"] == "developer"
        {
            wire.extend(defined(&prefix["tools"]));
        }
        let visible = configured.intersection(&wire).collect::<Vec<_>>();
        let missing = configured.difference(&wire).collect::<Vec<_>>();
        let context = binding.context();
        Ok(Some(json!({
            "provider":provider,"http_status":self.status,"prompt_observed":after.is_some(),
            "catalog":context.catalog(),"role_revision":context.revision(),
            "bound_files":context.attachments().len(),"images":attachments,
            "context":blocks,"declared":visible,"unconfirmed":missing
        })))
    }
}
