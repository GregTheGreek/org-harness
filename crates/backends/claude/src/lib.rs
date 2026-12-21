mod prompt;
use nanocode::{
    Claude, ClaudeClient, ClaudeHarness, ClaudeModel, Nanocode, Thinking, Tools, gates::GateFacts,
};
use nanocode_tool_host::Tool;
use org_harness_core::{Error, SessionBinding};
use org_harness_runtime::context_tool;
pub use prompt::ClaudePrompt;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct ClaudeOptions {
    pub model: ClaudeModel,
    pub thinking: Thinking,
    pub max_output_tokens: Option<std::num::NonZeroU32>,
}

pub async fn compose_claude(
    binding: &SessionBinding,
    client: ClaudeClient,
    model: ClaudeModel,
    thinking: Thinking,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
) -> Result<Nanocode, Error> {
    compose_claude_with_tools(binding, client, model, thinking, facts, remote, Vec::new()).await
}

pub async fn compose_claude_with_tools(
    binding: &SessionBinding,
    client: ClaudeClient,
    model: ClaudeModel,
    thinking: Thinking,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    extra_tools: Vec<nanocode_tool_host::FunctionTool>,
) -> Result<Nanocode, Error> {
    compose_claude_configured(
        binding,
        client,
        ClaudeOptions {
            model,
            thinking,
            max_output_tokens: None,
        },
        facts,
        remote,
        extra_tools,
    )
    .await
}

pub async fn compose_claude_configured(
    binding: &SessionBinding,
    client: ClaudeClient,
    options: ClaudeOptions,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    extra_tools: Vec<nanocode_tool_host::FunctionTool>,
) -> Result<Nanocode, Error> {
    compose_claude_with_prompt(
        ClaudePrompt::new(binding)?,
        client,
        options,
        facts,
        remote,
        extra_tools,
    )
    .await
}

pub async fn compose_claude_with_prompt(
    prompt: ClaudePrompt,
    client: ClaudeClient,
    options: ClaudeOptions,
    facts: Arc<GateFacts>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    extra_tools: Vec<nanocode_tool_host::FunctionTool>,
) -> Result<Nanocode, Error> {
    let binding = prompt.binding().clone();
    let mut definitions: Vec<_> = extra_tools.iter().map(Tool::definition).collect();
    definitions.push(context_tool(binding.clone()).definition());
    let names: Vec<_> = definitions.iter().map(|tool| tool.name()).collect();
    prompt.check_tools(&names)?;
    let prompt = prompt.tools(&names);
    let harness = ClaudeHarness::new(client)
        .direct_tools_for(|_| true)
        .configure(move |builder| {
            let builder = match options.max_output_tokens {
                Some(tokens) => builder.max_tokens(tokens.get()),
                None => builder,
            };
            Ok(prompt.configure(builder))
        });
    let mut tools = Tools::builder()
        .without_defaults()
        .tool(context_tool(binding.clone()));
    for tool in extra_tools {
        tools = tools.tool(tool);
    }
    let tools = tools.build()?;
    let mut builder = Nanocode::builder()
        .claude(harness)
        .tools(tools)
        .gates(facts)
        .thinking(options.thinking);
    #[cfg(not(target_family = "wasm"))]
    {
        builder = builder.without_runners();
    }
    if let Some(host) = remote {
        builder = builder.code_mode_host(host)?;
    }
    Ok(builder
        .for_backend::<Claude>()
        .model(options.model)
        .build_async()
        .await?)
}
