use super::TurnAuthorization;
use crate::SessionBinding;
use nanocode_http::layer::{BoxFuture, Error, Layer, Next, Request, Response};
use std::sync::Arc;

pub struct AuthorizedRequests<L> {
    binding: SessionBinding,
    authorization: Arc<dyn TurnAuthorization>,
    inner: L,
}
impl<L: Layer> AuthorizedRequests<L> {
    pub fn new(
        binding: SessionBinding,
        authorization: Arc<dyn TurnAuthorization>,
        inner: L,
    ) -> Self {
        Self {
            binding,
            authorization,
            inner,
        }
    }
}
impl<L: Layer> Layer for AuthorizedRequests<L> {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, Result<Response, Error>> {
        Box::pin(async move {
            self.authorization.check(&self.binding).await.map_err(|_| {
                Error::new("turn authorization changed; no further request dispatched").unsent(true)
            })?;
            self.inner.send(request, next).await
        })
    }
}

pub fn authorize_requests(
    binding: SessionBinding,
    authorization: Arc<dyn TurnAuthorization>,
) -> impl Layer {
    AuthorizedRequests::new(binding, authorization, Forward)
}
struct Forward;
impl Layer for Forward {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, Result<Response, Error>> {
        next.send(request)
    }
}

pub fn guard_requests(
    remaining: u64,
    event: &nanocode_agent_core::loop_guard::GuardEvent,
    mut decision: nanocode_agent_core::loop_guard::GuardDecision,
) -> nanocode_agent_core::loop_guard::GuardDecision {
    use nanocode_agent_core::loop_guard::{GuardDecision, GuardEvent};
    if let GuardDecision::Continue { context } = &mut decision {
        match event {
            GuardEvent::TurnStart => {
                context.push(format!("Model requests available this turn including this one: {}. Each tool round needs another request. Reserve the last for a final answer without tools. Prioritize required evidence and verification. If short, report confirmed progress, gaps and the next safe step.", remaining));
            }
            GuardEvent::BeforeTool { .. } if remaining == 0 => {
                return GuardDecision::Block {
                    reason: "No request remains to review a tool result. Tool was not run.".into(),
                };
            }
            _ => {}
        }
    }
    decision
}
