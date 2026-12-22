use nanocode::{ModelSelection, Nanocode, RuntimeBackend, Tools, gates::GateFacts};
mod hand;
pub mod history;

use nanocode_tool_host::{FunctionTool, Tool, ToolDefinition, embedded::CodeModeHost};
use org_harness_core::Error;
use org_harness_runtime::{context_tool, prompt::HarnessPolicy};
use std::sync::Arc;

pub async fn compose_harness<B: RuntimeBackend>(
    configure: impl FnOnce(String) -> Result<B, nanocode::NanocodeError>,
    policy: HarnessPolicy,
    model: ModelSelection,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    extra_tools: Vec<FunctionTool>,
) -> Result<Nanocode, Error> {
    compose(configure, policy, model, Some(facts), remote, extra_tools).await
}

pub async fn compose_ephemeral_harness<B: RuntimeBackend>(
    configure: impl FnOnce(String) -> Result<B, nanocode::NanocodeError>,
    policy: HarnessPolicy,
    model: ModelSelection,
) -> Result<Nanocode, Error> {
    compose(configure, policy, model, None, None, vec![]).await
}

async fn compose<B: RuntimeBackend>(
    configure: impl FnOnce(String) -> Result<B, nanocode::NanocodeError>,
    policy: HarnessPolicy,
    model: ModelSelection,
    facts: Option<Arc<GateFacts>>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    mut extra_tools: Vec<FunctionTool>,
) -> Result<Nanocode, Error> {
    if facts.is_some() {
        extra_tools.push(context_tool(policy.binding().clone()));
    }
    let remote = remote.map(Arc::new);
    let hand_definitions = remote
        .as_ref()
        .map(|host| host.tool_definitions(policy.binding().session().as_str()))
        .transpose()
        .map_err(|error| Error::InvalidInput(error.to_string()))?
        .unwrap_or_default();
    let mut definitions: Vec<_> = extra_tools.iter().map(Tool::definition).collect();
    for definition in &hand_definitions {
        if !matches!(definition, ToolDefinition::Function { .. }) {
            return Err(Error::InvalidInput(
                "this harness requires structured hand tools".into(),
            ));
        }
        if definitions
            .iter()
            .any(|installed| installed.name() == definition.name())
        {
            return Err(Error::InvalidInput(format!(
                "hand tool conflicts with a brain tool: {}",
                definition.name()
            )));
        }
        definitions.push(definition.clone());
    }
    let names: Vec<_> = definitions.iter().map(|tool| tool.name()).collect();
    policy.check_tools(&names)?;
    policy.check_installation(
        model.family().as_str(),
        model.as_str(),
        &definitions
            .iter()
            .map(org_harness_core::catalog::ToolContract::from_definition)
            .collect::<Result<Vec<_>, _>>()?,
    )?;
    let policy = Arc::new(policy.tools(&names));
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
    if let Some(host) = &remote {
        for definition in hand_definitions {
            tools = tools.tool(hand::HandTool {
                definition,
                host: host.clone(),
                policy: policy.clone(),
            });
        }
    }
    let guard: Arc<dyn nanocode::loop_guard::LoopGuard> = if facts.is_none() {
        Arc::new(EphemeralGuard(policy))
    } else {
        policy
    };
    let mut builder = Nanocode::builder()
        .harness(backend)
        .harness_model(model)
        .loop_guard(guard)
        .tools(tools.build()?)
        .thinking(nanocode::Thinking::Low);
    builder = match facts {
        Some(facts) => builder.gates(facts),
        None => builder.durability(
            nanocode::durability::MemoryStore::new()
                .map_err(|_| Error::InvalidInput("ephemeral store unavailable".into()))?,
        ),
    };
    #[cfg(not(target_family = "wasm"))]
    {
        builder = builder.without_runners();
    }
    if let Some(remote) = remote {
        builder = builder.code_mode_host(remote)?;
    }
    Ok(builder.build_async().await?)
}

struct EphemeralGuard(Arc<HarnessPolicy>);
impl nanocode::loop_guard::LoopGuard for EphemeralGuard {
    fn check<'a>(
        &'a self,
        invocation: &'a nanocode::loop_guard::GuardInvocation,
    ) -> nanocode::loop_guard::GuardFuture<'a> {
        Box::pin(async move {
            use nanocode::loop_guard::{GuardDecision, GuardEvent};
            if matches!(invocation.event, GuardEvent::BeforeTool { .. }) {
                return Ok(GuardDecision::Block {
                    reason: "ephemeral inference cannot execute tools".into(),
                });
            }
            self.0.check(invocation).await
        })
    }
}
