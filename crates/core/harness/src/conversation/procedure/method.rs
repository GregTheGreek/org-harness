use super::*;
use nanocode_agent_core::events::{AgentEvent, AgentEventKind};

#[derive(Serialize, Deserialize)]
enum Observation {
    Call {
        tool: String,
        fields: BTreeMap<String, String>,
    },
    Completed,
    Unusable,
}

#[derive(Default)]
struct Attempt {
    call: Option<(String, BTreeMap<String, String>)>,
    completed: bool,
    unusable: bool,
}

fn fingerprint(name: &str) -> String {
    nanocode_digest::blake3(name.as_bytes())
        .to_hex()
        .to_string()
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::String(_) => "string",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

impl ConversationLog {
    pub(in crate::conversation) async fn observe_method(
        &self,
        request: &RequestId,
        event: &AgentEvent,
    ) -> Result<(), Error> {
        let context = self.binding.context();
        if context.catalog().is_none()
            || context.task().as_str() != self.binding.session().as_str()
            || context.scope().principal().as_str().starts_with("space:")
        {
            return Ok(());
        }
        let data = event.decode_payload::<Value>()?;
        let (Some(tool), Some(id)) = (data["tool"].as_str(), data["call_id"].as_str()) else {
            return Ok(());
        };
        if id.is_empty() || tool.is_empty() {
            return Ok(());
        }
        let key = digest(&(tool, id))?;
        let observation = match event.kind {
            AgentEventKind::ToolCall => {
                let Some(args) = data["arguments"].as_object() else {
                    return Ok(());
                };
                Observation::Call {
                    tool: fingerprint(tool),
                    fields: args
                        .iter()
                        .map(|(k, v)| (fingerprint(k), kind(v).into()))
                        .collect(),
                }
            }
            AgentEventKind::ToolResult
                if data["status"] == "completed"
                    && data["structured_result"]["isError"] != true
                    && data["structured_result"]["is_error"] != true
                    && data["structured_result"]["success"] != false
                    && data["truncated"] != true
                    && data["structured_result_truncated"] != true =>
            {
                Observation::Completed
            }
            AgentEventKind::ToolResult => Observation::Unusable,
            _ => return Ok(()),
        };
        let item = serde_json::to_string(&(key, observation))?;
        if item.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: item.len(),
                allowed: self.max_bytes.get(),
            });
        }
        self.mark(request, "method", &item).await
    }

    pub(super) async fn methods(
        &self,
        turns: &[Turn],
        catalog: &Catalog,
        limit: NonZeroU32,
    ) -> Result<Vec<Value>, Error> {
        let available = catalog.available();
        if available.is_empty() {
            return Ok(Vec::new());
        }
        let mut examples = Vec::new();
        let max = u64::from(limit.get()) * 2;
        let count = (max + 1).to_string();
        for turn in turns {
            let result = self.sql.run(SqlAccess::Read, "procedure.methods", &[SqlStatement {
                sql: self.sql.dialect().pick(&[
                    "SELECT item FROM org_turn_observations WHERE session=$1 AND request=$2 AND signal='method' LIMIT CAST($3 AS INTEGER)",
                    "SELECT item FROM org_turn_observations WHERE session=$1 AND request=$2 AND signal='method' LIMIT $3::text::bigint",
                ]),
                params: vec![self.binding.session().as_str(),turn.request.as_str(), &count],
            }]).await?;
            let rows = result.first().ok_or(Error::InvalidRecord)?;
            if rows.len() as u64 > max {
                return Err(Error::InvalidInput(
                    "procedure example exceeds the tool observation limit".into(),
                ));
            }
            let mut attempts = BTreeMap::<String, Attempt>::new();
            for row in rows {
                let (key, observation): (String, Observation) = serde_json::from_str(
                    row.first()
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)?,
                )?;
                let attempt = attempts.entry(key).or_default();
                match observation {
                    Observation::Call { tool, fields } => {
                        if attempt.call.replace((tool, fields)).is_some() {
                            attempt.unusable = true;
                        }
                    }
                    Observation::Completed => attempt.completed = true,
                    Observation::Unusable => attempt.unusable = true,
                }
            }
            for attempt in attempts
                .into_values()
                .filter(|a| a.completed && !a.unusable)
            {
                let Some((tool, fields)) = attempt.call else {
                    continue;
                };
                let Some(cap) = catalog
                    .capabilities
                    .iter()
                    .find(|c| available.contains(&c.id) && fingerprint(&c.tool.name) == tool)
                else {
                    continue;
                };
                let mut types = BTreeMap::new();
                if let Some(props) = cap.tool.parameters["properties"].as_object() {
                    for name in props.keys() {
                        if let Some(kind) = fields.get(&fingerprint(name)) {
                            types.insert(name, kind);
                        }
                    }
                }
                if types.len() == fields.len() {
                    examples.push(
                        json!({"request":turn.request,"capability":cap.id,"argument_types":types}),
                    );
                }
            }
        }
        Ok(examples)
    }
}
