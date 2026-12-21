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
    tool: Arc<dyn Tool>,
}

impl Hand {
    pub fn new(workbench: Workbench) -> Result<Self, Error> {
        let binding = workbench.binding.clone();
        Ok(Self {
            binding,
            tool: Arc::new(workbench.into_tool()?),
        })
    }
}
impl HandHost for Hand {
    fn definitions(&self) -> HostFuture<'_, Vec<ToolDefinition>> {
        Box::pin(async { vec![self.tool.definition()] })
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
        if excluded
            .iter()
            .any(|name| name == self.tool.definition().name())
        {
            return Err(CodeModeHostError::new("workbench is not selected"));
        }
        Ok(Arc::new(Session(self.tool.clone())))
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
struct Session(Arc<dyn Tool>);
impl HandSession for Session {
    fn execute<'a>(
        &'a self,
        _: &'a str,
        _: OwnedToolContext,
        _: &'a mut dyn CodeModeObserver,
    ) -> HostFuture<'a, Result<CodeModeExecution, CodeModeHostError>> {
        Box::pin(async {
            Err(CodeModeHostError::new(
                "this hand supports only workbench_run",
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
            if name != self.0.definition().name() {
                return ToolOutput::error("tool not installed on this hand");
            }
            let input = match serde_json::value::to_raw_value(&input) {
                Ok(input) => input,
                Err(error) => return ToolOutput::error(error.to_string()),
            };
            self.0
                .execute(ToolInput::Function(input), context.as_context())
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
