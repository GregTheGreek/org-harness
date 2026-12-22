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
