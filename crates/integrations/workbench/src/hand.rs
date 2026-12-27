use crate::Workbench;
use nanocode_code_mode::remote::{DetachedObservers, HandBrain, HandHost, HandSession};
use nanocode_tool_host::{
    Tool, ToolDefinition, ToolInput, ToolOutput,
    embedded::{
        CodeModeExecution, CodeModeHostError, CodeModeObserver, HostFuture, OwnedToolContext,
    },
};
use org_harness_runtime::{Error, SessionBinding};
use serde_json::Value;
use std::sync::Arc;

pub struct Hand {
    binding: SessionBinding,
    tools: Vec<Arc<dyn Tool>>,
}

impl Hand {
    pub fn new(workbench: Workbench) -> Result<Self, Error> {
        if workbench.store.is_some() {
            return Err(Error::AccessDenied);
        }
        let binding = workbench.binding.clone();
        Ok(Self {
            binding,
            tools: vec![Arc::new(workbench.into_tool()?)],
        })
    }

    /// Adds the development shell tools after the workbench, in catalog order.
    #[must_use]
    pub fn development(mut self, tools: Vec<nanocode_tool_host::FunctionTool>) -> Self {
        self.tools.extend(
            tools
                .into_iter()
                .map(|tool| Arc::new(tool) as Arc<dyn Tool>),
        );
        self
    }
}
impl HandHost for Hand {
    fn definitions(&self) -> HostFuture<'_, Vec<ToolDefinition>> {
        Box::pin(async { self.tools.iter().map(|tool| tool.definition()).collect() })
    }
    fn workspace(&self) -> Option<String> {
        None
    }
    fn selects_tools(&self) -> bool {
        true
    }
    fn runs_cells(&self) -> bool {
        false
    }
    fn open(
        &self,
        session: &str,
        excluded: Vec<String>,
        _: HandBrain,
    ) -> Result<Arc<dyn HandSession>, CodeModeHostError> {
        self.binding
            .check_call(session)
            .map_err(|error| CodeModeHostError::new(error.to_string()))?;
        let tools: Vec<_> = self
            .tools
            .iter()
            .filter(|tool| !excluded.iter().any(|name| name == tool.definition().name()))
            .cloned()
            .collect();
        if tools.is_empty() {
            return Err(CodeModeHostError::new("no hand tool is selected"));
        }
        Ok(Arc::new(Session(tools)))
    }
    fn end_turn<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> HostFuture<'a, ()> {
        Box::pin(async {})
    }
    fn spawn(&self, task: HostFuture<'static, ()>) {
        #[cfg(not(target_family = "wasm"))]
        nanocode_platform::spawn_task(task);
        #[cfg(target_family = "wasm")]
        nanocode_platform::spawn_local(task);
    }
}
struct Session(Vec<Arc<dyn Tool>>);
impl HandSession for Session {
    fn execute<'a>(
        &'a self,
        _: &'a str,
        _: OwnedToolContext,
        _: &'a mut dyn CodeModeObserver,
    ) -> HostFuture<'a, Result<CodeModeExecution, CodeModeHostError>> {
        Box::pin(async {
            Err(CodeModeHostError::new(
                "this hand runs only its installed tools, not cells",
            ))
        })
    }
    fn wait<'a>(
        &'a self,
        _: &'a str,
        _: OwnedToolContext,
        _: &'a mut dyn CodeModeObserver,
    ) -> HostFuture<'a, Result<CodeModeExecution, CodeModeHostError>> {
        Box::pin(async { Err(CodeModeHostError::new("this hand has no cells")) })
    }
    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
        context: OwnedToolContext,
    ) -> HostFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(tool) = self.0.iter().find(|tool| tool.definition().name() == name) else {
                return ToolOutput::error("tool not installed on this hand");
            };
            let input = match serde_json::value::to_raw_value(&input) {
                Ok(input) => input,
                Err(error) => return ToolOutput::error(error.to_string()),
            };
            tool.execute(ToolInput::Function(input), context.as_context())
                .await
                .unwrap_or_else(|error| ToolOutput::error(error.to_string()))
        })
    }
    fn cancel<'a>(&'a self, _: &'a mut dyn CodeModeObserver) -> HostFuture<'a, ()> {
        Box::pin(async {})
    }
    fn cancel_turn<'a>(&'a self, _: &'a mut dyn CodeModeObserver) -> HostFuture<'a, ()> {
        Box::pin(async {})
    }
    fn detach_turn<'a>(&'a self, _: DetachedObservers<'a>) -> HostFuture<'a, ()> {
        Box::pin(async {})
    }
    fn begin_turn(&self) {}
    fn preempt(&self) -> HostFuture<'_, ()> {
        Box::pin(async {})
    }
    fn settle_preempt(&self) {}
    fn close(&self) -> HostFuture<'_, ()> {
        Box::pin(async {})
    }
}
