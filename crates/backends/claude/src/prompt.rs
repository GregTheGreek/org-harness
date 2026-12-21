use nanocode::claude::{
    ClaudeBuilder, ClaudeEnvironment, ClaudeHookFuture, ClaudeLifecycleDecision,
    ClaudeLifecycleEvent, ClaudeLifecycleInvocation, ClaudeLifecycleOutcome, ClaudeToolDecision,
    ClaudeToolHooks, ClaudeToolInvocation,
};
use org_harness_core::{Error, SessionBinding, tasks::ScopedTasks};
use org_harness_runtime::{
    brain::Brain,
    prompt::{
        HarnessPolicy, PolicyDecision, PolicyEvent, PolicyInvocation, TurnAuthorization,
        TurnContextSource,
    },
};
use serde_json::Value;
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone)]
pub struct ClaudePrompt(HarnessPolicy);

impl From<HarnessPolicy> for ClaudePrompt {
    fn from(policy: HarnessPolicy) -> Self {
        Self(policy)
    }
}

impl ClaudePrompt {
    pub fn new(binding: &SessionBinding) -> Result<Self, Error> {
        Ok(Self(HarnessPolicy::new(binding)?))
    }

    pub fn from_brain(brain: Arc<Brain>) -> Result<Self, Error> {
        Ok(Self(HarnessPolicy::from_brain(brain)?))
    }

    pub fn turn_context(
        mut self,
        source: Arc<dyn TurnContextSource>,
        max_bytes: NonZeroUsize,
    ) -> Self {
        self.0 = self.0.turn_context(source, max_bytes);
        self
    }

    pub fn authorization(mut self, authorization: Arc<dyn TurnAuthorization>) -> Self {
        self.0 = self.0.authorization(authorization);
        self
    }

    pub fn task(mut self, tasks: ScopedTasks, max_bytes: NonZeroUsize) -> Result<Self, Error> {
        self.0 = self.0.task(tasks, max_bytes)?;
        Ok(self)
    }

    pub fn check_tools(&self, names: &[&str]) -> Result<(), Error> {
        self.0.check_tools(names)
    }

    pub fn configure(&self, builder: ClaudeBuilder) -> ClaudeBuilder {
        builder
            .environment(ClaudeEnvironment::new().project_instructions(self.project_instructions()))
            .tool_hooks(Arc::new(self.clone()))
    }

    pub fn project_instructions(&self) -> String {
        self.0.project_instructions()
    }

    pub fn tools(mut self, names: &[&str]) -> Self {
        self.0 = self.0.tools(names);
        self
    }

    pub fn binding(&self) -> &SessionBinding {
        self.0.binding()
    }
}

impl ClaudeToolHooks for ClaudePrompt {
    fn handles_lifecycle(&self, event: &ClaudeLifecycleEvent) -> bool {
        matches!(event, ClaudeLifecycleEvent::UserPromptSubmit { .. })
            || (self.0.required_hooks().turn_stop
                && matches!(event, ClaudeLifecycleEvent::Stop { .. }))
    }

    fn lifecycle<'a>(
        &'a self,
        invocation: &'a ClaudeLifecycleInvocation,
    ) -> ClaudeHookFuture<'a, Result<ClaudeLifecycleOutcome, String>> {
        Box::pin(async move {
            let event = match invocation.event {
                ClaudeLifecycleEvent::UserPromptSubmit { .. } => PolicyEvent::TurnStart,
                ClaudeLifecycleEvent::Stop { .. } => PolicyEvent::TurnStop,
                _ => return Ok(ClaudeLifecycleOutcome::default()),
            };
            let outcome = self
                .0
                .lifecycle(&PolicyInvocation {
                    session_id: invocation.session_id.clone(),
                    root_session_id: invocation.root_session_id.clone(),
                    event,
                })
                .await?;
            Ok(ClaudeLifecycleOutcome {
                decision: match outcome.decision {
                    PolicyDecision::Continue => ClaudeLifecycleDecision::Continue,
                    PolicyDecision::Block(reason) => ClaudeLifecycleDecision::Block(reason),
                },
                additional_context: outcome.additional_context,
                diagnostics: outcome.diagnostics,
            })
        })
    }

    fn before<'a>(
        &'a self,
        _name: &'a str,
        _input: &'a Value,
        invocation: &'a ClaudeToolInvocation,
    ) -> ClaudeHookFuture<'a, Result<ClaudeToolDecision, String>> {
        Box::pin(async move {
            let decision = self
                .0
                .before(&invocation.session_id, &invocation.root_session_id)
                .await?;
            Ok(match decision {
                PolicyDecision::Continue => ClaudeToolDecision::Allow,
                PolicyDecision::Block(reason) => ClaudeToolDecision::Deny(reason),
            })
        })
    }
}
