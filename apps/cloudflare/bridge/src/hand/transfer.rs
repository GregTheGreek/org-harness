use super::*;
use nanocode_code_mode::remote::{encode_output, output_from_wire};
use nanocode_tool_host::ToolOutput;
use remorse::brain::Brain;
use remorse_workbench::artifacts::{self, Save};

#[derive(Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum Transfer {
    Stage { frame: String },
    Finish { intent: String, frame: String },
}

#[derive(Serialize, Deserialize)]
struct Intent {
    id: u64,
    save: Save,
}

pub(super) fn route(state: &State, lease: &Lease) -> Value {
    let mut route = authorization(&state.binding);
    route["command"]["op"] = json!("hand_artifact");
    route["command"]["workbench"] = json!(lease.workbench);
    route["command"]["expires_at_ms"] = json!(lease.expires_at_ms);
    route
}

pub async fn execute(
    brain: &Brain,
    limits: Limits,
    workbench: WorkbenchLimits,
    transfer: Transfer,
) -> Result<Value, Error> {
    let binding = brain.binding();
    let store = brain.artifacts();
    match transfer {
        Transfer::Stage { frame } => {
            let mut frame =
                RemoteFrame::decode(&frame, limits.state_bytes.get()).map_err(wire_error)?;
            let RemoteFrame::Request {
                id,
                operation:
                    RemoteOperation::Call {
                        name,
                        input,
                        context: call,
                        ..
                    },
                ..
            } = &mut frame
            else {
                return Err(Error::AccessDenied);
            };
            if name != "workbench_run" {
                return Err(Error::AccessDenied);
            }
            context(binding, call)?;
            let (expanded, save) =
                artifacts::stage(store, binding, workbench, input.take()).await?;
            *input = expanded;
            let intent = save
                .map(|save| serde_json::to_string(&Intent { id: *id, save }))
                .transpose()?;
            Ok(
                json!({"frame":frame.encode(limits.state_bytes.get()).map_err(wire_error)?,"intent":intent}),
            )
        }
        Transfer::Finish { intent, frame } => {
            let intent: Intent = serde_json::from_str(&intent)?;
            let max = limits.result_bytes.get();
            let mut frame = RemoteFrame::decode(&frame, max).map_err(wire_error)?;
            let RemoteFrame::Reply { id, result } = &mut frame else {
                return Err(Error::AccessDenied);
            };
            if *id != intent.id {
                return Err(Error::RevisionConflict);
            }
            if let Ok(Some(value)) = result {
                let output = output_from_wire(value.take()).map_err(wire_error)?;
                let output = if output.success {
                    let raw = output.structured_result();
                    let raw = match raw {
                        Value::String(text) => serde_json::from_str(&text)?,
                        value => value,
                    };
                    match intent.save.finish(store, binding, workbench, raw).await {
                        Ok(receipt) => ToolOutput::json(&receipt),
                        Err(error) => ToolOutput::error(format!(
                            "{error}. Check the private destination before any retry."
                        )),
                    }
                } else {
                    output
                };
                *value = encode_output(output).map_err(wire_error)?;
            }
            Ok(json!({"frame":frame.encode(max).map_err(wire_error)?}))
        }
    }
}
