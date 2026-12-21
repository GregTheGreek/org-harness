use nanocode_tool_host::{
    Tool, ToolContext, ToolDefinition, ToolInput, ToolOutput, ToolResult,
    embedded::{CodeModeHost, HostFuture},
};
use org_harness_runtime::prompt::{HarnessPolicy, PolicyDecision};
use std::sync::Arc;

pub(crate) struct HandTool {
    pub definition: ToolDefinition,
    pub host: Arc<dyn CodeModeHost>,
    pub policy: Arc<HarnessPolicy>,
}

impl Tool for HandTool {
    fn definition(&self) -> ToolDefinition {
        self.definition.clone()
    }

    fn execute<'a, 'b, 'f>(
        &'a self,
        input: ToolInput,
        context: ToolContext<'b>,
    ) -> HostFuture<'f, ToolResult>
    where
        'a: 'f,
        'b: 'f,
        Self: 'f,
    {
        Box::pin(async move {
            if let Err(error) = self.authorize(context).await {
                return Ok(ToolOutput::error(error.to_string()));
            }
            let input = match input.decode_json() {
                Ok(input) => input,
                Err(error) => return Ok(ToolOutput::error(error.to_string())),
            };
            let output = match self.host.call(self.definition.name(), input, context).await {
                Ok(output) => output,
                Err(error) => ToolOutput::error(format!(
                    "hand call failed; outcome may be unknown; no automatic retry: {error}"
                )),
            };
            if let Err(error) = self.authorize(context).await {
                return Ok(ToolOutput::error(error));
            }
            Ok(output)
        })
    }

    fn recover<'a, 'b, 'f>(
        &'a self,
        _input: ToolInput,
        context: ToolContext<'b>,
    ) -> Option<HostFuture<'f, Option<ToolOutput>>>
    where
        'a: 'f,
        'b: 'f,
        Self: 'f,
    {
        Some(Box::pin(async move {
            if let Err(error) = self.authorize(context).await {
                return Some(ToolOutput::error(error));
            }
            let output = match self.host.recover_call(context).await {
                Ok(Some(output)) => output,
                Ok(None) => ToolOutput::error(
                    "hand outcome is unknown; the dispatched call was not repeated",
                ),
                Err(error) => ToolOutput::error(format!(
                    "hand recovery failed; outcome is unknown; call was not repeated: {error}"
                )),
            };
            Some(match self.authorize(context).await {
                Ok(()) => output,
                Err(error) => ToolOutput::error(error),
            })
        }))
    }
}

impl HandTool {
    async fn authorize(&self, context: ToolContext<'_>) -> Result<(), String> {
        match self
            .policy
            .before(context.session_id(), context.root_session_id())
            .await?
        {
            PolicyDecision::Continue => Ok(()),
            PolicyDecision::Block(reason) => Err(reason),
        }
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use nanocode_tool_host::embedded::{CodeModeExecution, CodeModeHostError};
    use org_harness_core::*;
    use org_harness_runtime::prompt::TurnAuthorization;
    use serde_json::{Value, json};
    use std::{
        future::Future,
        sync::atomic::{AtomicU64, Ordering},
        task::{Context, Poll, Waker},
    };

    struct Host {
        calls: AtomicU64,
        recovers: AtomicU64,
        cached: bool,
    }
    impl CodeModeHost for Host {
        fn tool_definitions(&self, _: &str) -> Result<Vec<ToolDefinition>, CodeModeHostError> {
            Ok(Vec::new())
        }
        fn execute<'a>(
            &'a self,
            _: &'a str,
            _: ToolContext<'a>,
        ) -> HostFuture<'a, Result<CodeModeExecution, CodeModeHostError>> {
            Box::pin(async { Err(CodeModeHostError::new("no cells in this check")) })
        }
        fn call<'a>(
            &'a self,
            _: &'a str,
            _: Value,
            _: ToolContext<'a>,
        ) -> HostFuture<'a, Result<ToolOutput, CodeModeHostError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(ToolOutput::text("PRIVATE")) })
        }
        fn recover_call<'a>(
            &'a self,
            _: ToolContext<'a>,
        ) -> HostFuture<'a, Result<Option<ToolOutput>, CodeModeHostError>> {
            self.recovers.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(self.cached.then(|| ToolOutput::text("PRIVATE"))) })
        }
    }
    struct Authority {
        checks: AtomicU64,
        allowed: u64,
    }
    impl TurnAuthorization for Authority {
        fn check<'a>(&'a self, _: &'a SessionBinding) -> HostFuture<'a, Result<(), Error>> {
            Box::pin(async move {
                if self.checks.fetch_add(1, Ordering::SeqCst) < self.allowed {
                    Ok(())
                } else {
                    Err(Error::AccessDenied)
                }
            })
        }
    }
    fn ready<T>(future: impl Future<Output = T>) -> T {
        match std::pin::pin!(future)
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("mock unexpectedly suspended"),
        }
    }
    fn tool(host: Arc<Host>, allowed: u64) -> HandTool {
        let binding = SessionBinding::new(
            SessionId::new("session").unwrap(),
            ContextSnapshot::new(
                Scope::new(
                    OrganizationId::new("org").unwrap(),
                    PrincipalId::new("member").unwrap(),
                    ProjectId::new("project").unwrap(),
                ),
                TaskId::new("task").unwrap(),
                AccountId::new("account").unwrap(),
                Revision::new("v1").unwrap(),
                vec![],
                "Read only".into(),
            )
            .unwrap(),
        );
        let definition: ToolDefinition = serde_json::from_value(json!({"type":"function","name":"compute","description":"Synthetic hand","strict":false,"parameters":{"type":"object","properties":{}}})).unwrap();
        HandTool {
            definition,
            host,
            policy: Arc::new(
                HarnessPolicy::new(&binding)
                    .unwrap()
                    .authorization(Arc::new(Authority {
                        checks: AtomicU64::new(0),
                        allowed,
                    })),
            ),
        }
    }
    fn host(cached: bool) -> Arc<Host> {
        Arc::new(Host {
            calls: AtomicU64::new(0),
            recovers: AtomicU64::new(0),
            cached,
        })
    }
    fn context() -> ToolContext<'static> {
        ToolContext::new("check", "session", "call", &[], 0)
    }

    #[test]
    fn hand_call_and_cached_recovery_revalidate_before_release() {
        for recovering in [false, true] {
            for allowed in [0, 1, 2] {
                let host = host(true);
                let tool = tool(host.clone(), allowed);
                let result = if recovering {
                    ready(
                        tool.recover(
                            ToolInput::Function(
                                serde_json::value::to_raw_value(&json!({})).unwrap(),
                            ),
                            context(),
                        )
                        .unwrap(),
                    )
                    .unwrap()
                } else {
                    ready(tool.execute(
                        ToolInput::Function(serde_json::value::to_raw_value(&json!({})).unwrap()),
                        context(),
                    ))
                    .unwrap()
                };
                assert_eq!(result.success, allowed == 2);
                assert_eq!(
                    host.calls.load(Ordering::SeqCst) + host.recovers.load(Ordering::SeqCst),
                    u64::from(allowed > 0)
                );
                if allowed < 2 {
                    assert!(
                        !serde_json::to_string(&result.output)
                            .unwrap()
                            .contains("PRIVATE")
                    );
                }
            }
        }
    }

    #[test]
    fn missing_hand_receipt_is_unknown_without_redispatch() {
        let host = host(false);
        let tool = tool(host.clone(), u64::MAX);
        let result = ready(
            tool.recover(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({})).unwrap()),
                context(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(!result.success);
        assert!(
            serde_json::to_string(&result.output)
                .unwrap()
                .contains("not repeated")
        );
        assert_eq!(host.calls.load(Ordering::SeqCst), 0);
        assert_eq!(host.recovers.load(Ordering::SeqCst), 1);
        let denied = ready(tool.execute(
            ToolInput::Function(serde_json::value::to_raw_value(&json!({})).unwrap()),
            context().with_root_session_id(Some("foreign")),
        ))
        .unwrap();
        assert!(!denied.success);
        assert_eq!(host.calls.load(Ordering::SeqCst), 0);
    }
}
