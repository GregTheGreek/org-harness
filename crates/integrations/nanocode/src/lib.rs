use nanocode::{ModelSelection, Nanocode, RuntimeBackend, Tools, gates::GateFacts};
use nanocode_tool_host::{FunctionTool, Tool};
use org_harness_core::Error;
use org_harness_runtime::{context_tool, prompt::HarnessPolicy};
use std::sync::Arc;

pub async fn compose_harness<B: RuntimeBackend>(
    configure: impl FnOnce(String) -> Result<B, nanocode::NanocodeError>,
    policy: HarnessPolicy,
    model: ModelSelection,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    mut extra_tools: Vec<FunctionTool>,
) -> Result<Nanocode, Error> {
    extra_tools.push(context_tool(policy.binding().clone()));
    let definitions: Vec<_> = extra_tools.iter().map(Tool::definition).collect();
    let names: Vec<_> = definitions.iter().map(|tool| tool.name()).collect();
    policy.check_tools(&names)?;
    let policy = policy.tools(&names);
    let backend = configure(policy.project_instructions())?;
    if !backend.supports_loop_guard() {
        return Err(Error::InvalidInput(format!(
            "backend {} cannot enable this harness: native turn-start, resume, pre-tool and stop guards are required",
            backend.id()
        )));
    }
    if backend.id().as_str() != model.family().as_str() {
        return Err(Error::InvalidInput("model and backend differ".into()));
    }
    backend.validate_model(model.as_str())?;
    let mut tools = Tools::builder().without_defaults();
    for tool in extra_tools {
        tools = tools.tool(tool);
    }
    let mut builder = Nanocode::builder()
        .harness(backend)
        .harness_model(model)
        .loop_guard(Arc::new(policy))
        .tools(tools.build()?)
        .gates(facts)
        .thinking(nanocode::Thinking::Low);
    #[cfg(not(target_family = "wasm"))]
    {
        builder = builder.without_runners();
    }
    if let Some(remote) = remote {
        builder = builder.code_mode_host(remote)?;
    }
    Ok(builder.build_async().await?)
}
