use crate::Result;
use nanocode::{ClaudeClient, ClaudeModel};
use nanocode_http::layer::{BoxFuture, Error, Layer, Next, Request, Response};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub struct LiveConfig {
    pub model: ClaudeModel,
    pub max_requests: NonZeroU64,
    pub max_output_tokens: NonZeroU32,
    pub max_request_bytes: NonZeroUsize,
    key: String,
}

impl LiveConfig {
    pub fn from_env() -> Result<Self> {
        if std::env::var("LIVE_AUTHORIZE").as_deref() != Ok("synthetic-memory") {
            return Err("set LIVE_AUTHORIZE=synthetic-memory to authorize sending the synthetic memory scenario to Anthropic; normal demos never use live inference".into());
        }
        let key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| "configure ANTHROPIC_API_KEY locally, not in chat")?;
        if key.trim().is_empty() {
            return Err("ANTHROPIC_API_KEY is empty".into());
        }
        Ok(Self {
            model: std::env::var("LIVE_MODEL")?
                .parse()
                .map_err(|error: &str| format!("LIVE_MODEL: {error}"))?,
            max_requests: std::env::var("LIVE_MAX_REQUESTS_PER_PHASE")?.parse()?,
            max_output_tokens: std::env::var("LIVE_MAX_OUTPUT_TOKENS")?.parse()?,
            max_request_bytes: std::env::var("LIVE_MAX_REQUEST_BYTES")?.parse()?,
            key,
        })
    }
    pub fn metadata(&self) -> serde_json::Value {
        serde_json::json!({"model":self.model.as_str(),"max_requests_per_phase":self.max_requests,"max_output_tokens_per_request":self.max_output_tokens,"max_request_bytes":self.max_request_bytes,"provider":"anthropic","synthetic_data_only":true,"dollar_cap":false})
    }
    pub fn client(&self, timeout: Duration, requests: Arc<AtomicU64>) -> Result<ClaudeClient> {
        Ok(ClaudeClient::messages_api(
            "https://api.anthropic.com/v1",
            self.key.clone(),
            timeout,
            timeout,
        )?
        .with_request_gzip(false)
        .with_http_layer(RequestBudget {
            requests,
            limit: self.max_requests,
            bytes: self.max_request_bytes,
            output_tokens: self.max_output_tokens,
            model: Some(self.model.as_str().to_owned()),
        }))
    }
}

pub struct RequestBudget {
    pub requests: Arc<AtomicU64>,
    pub limit: NonZeroU64,
    pub bytes: NonZeroUsize,
    pub output_tokens: NonZeroU32,
    pub model: Option<String>,
}

impl Layer for RequestBudget {
    fn send<'a>(
        &'a self,
        mut request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        Box::pin(async move {
            if request.url != "https://api.anthropic.com/v1/messages"
                || request.method != nanocode_http::types::Method::POST
            {
                return Err(Error::new(
                    "live scenario refuses a different provider endpoint or method",
                )
                .unsent(true));
            }
            let body = request.body.collect().await?;
            if body.len() > self.bytes.get() {
                return Err(
                    Error::new("live model request exceeds caller byte budget").unsent(true)
                );
            }
            let value: serde_json::Value = serde_json::from_slice(&body)
                .map_err(|_| Error::new("model request is not a JSON object").unsent(true))?;
            if self
                .model
                .as_deref()
                .is_some_and(|model| value["model"].as_str() != Some(model))
            {
                return Err(Error::new(
                    "model request differs from the caller's explicitly selected model",
                )
                .unsent(true));
            }
            if value["max_tokens"].as_u64() != Some(u64::from(self.output_tokens.get())) {
                return Err(Error::new(
                    "model request does not carry the exact caller output-token limit",
                )
                .unsent(true));
            }
            request.body = body.into();
            self.requests
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                    if n < self.limit.get() {
                        n.checked_add(1)
                    } else {
                        None
                    }
                })
                .map_err(|_| {
                    Error::new("live model request limit reached; no further request dispatched")
                        .unsent(true)
                })?;
            next.send(request).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanocode_http::{
        layer::Sender,
        types::{HeaderMap, Method},
    };
    struct FailingSender(AtomicU64);
    impl Sender for FailingSender {
        fn send(&self, _request: Request) -> BoxFuture<'_, std::result::Result<Response, Error>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err(Error::new("injected provider failure")) })
        }
    }
    fn request(url: &str, body: &str) -> Request {
        Request {
            method: Method::POST,
            url: url.into(),
            headers: HeaderMap::new(),
            body: body.to_owned().into(),
        }
    }
    #[test]
    fn budget_counts_failed_dispatches_and_blocks_wrong_egress_and_oversize() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let sender = FailingSender(AtomicU64::new(0));
                let counts = Arc::new(AtomicU64::new(0));
                let budget = RequestBudget {
                    requests: counts.clone(),
                    limit: NonZeroU64::new(2).unwrap(),
                    bytes: NonZeroUsize::new(r#"{"max_tokens":1}"#.len()).unwrap(),
                    output_tokens: NonZeroU32::new(1).unwrap(),
                    model: None,
                };
                for (url, body) in [
                    ("https://other.invalid", "{}"),
                    (
                        "https://api.anthropic.com/v1/messages",
                        "larger than the allowed body",
                    ),
                    (
                        "https://api.anthropic.com/v1/messages",
                        r#"{"max_tokens":2}"#,
                    ),
                ] {
                    assert!(
                        budget
                            .send(request(url, body), Next::new(&sender))
                            .await
                            .is_err()
                    );
                }
                assert_eq!(counts.load(Ordering::SeqCst), 0);
                for _ in 0..3 {
                    assert!(
                        budget
                            .send(
                                request(
                                    "https://api.anthropic.com/v1/messages",
                                    r#"{"max_tokens":1}"#
                                ),
                                Next::new(&sender)
                            )
                            .await
                            .is_err()
                    );
                }
                assert_eq!(counts.load(Ordering::SeqCst), 2);
                assert_eq!(sender.0.load(Ordering::SeqCst), 2);
                Ok(())
            })
    }

    #[test]
    fn caller_model_is_checked_before_dispatch() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let sender = FailingSender(AtomicU64::new(0));
                let counts = Arc::new(AtomicU64::new(0));
                let budget = RequestBudget {
                    requests: counts.clone(),
                    limit: NonZeroU64::new(1).unwrap(),
                    bytes: NonZeroUsize::new(1000).unwrap(),
                    output_tokens: NonZeroU32::new(1).unwrap(),
                    model: Some("selected".into()),
                };
                for body in [
                    r#"{"max_tokens":1,"model":"other"}"#,
                    r#"{"max_tokens":1,"model":"selected"}"#,
                ] {
                    assert!(
                        budget
                            .send(
                                request("https://api.anthropic.com/v1/messages", body),
                                Next::new(&sender)
                            )
                            .await
                            .is_err()
                    );
                }
                assert_eq!(counts.load(Ordering::SeqCst), 1);
                assert_eq!(sender.0.load(Ordering::SeqCst), 1);
                Ok(())
            })
    }

    #[test]
    fn reported_configuration_never_contains_credentials() {
        let config = LiveConfig {
            model: ClaudeModel::Haiku55,
            max_requests: NonZeroU64::new(1).unwrap(),
            max_output_tokens: NonZeroU32::new(1).unwrap(),
            max_request_bytes: NonZeroUsize::new(1).unwrap(),
            key: "synthetic-test-secret".into(),
        };
        assert!(
            !config
                .metadata()
                .to_string()
                .contains("synthetic-test-secret")
        );
    }
}
