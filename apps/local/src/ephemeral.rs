use crate::Result;
use nanocode_agent::input::{Prompt, PromptInput};
use remorse::{SessionBinding, evidence::media};
use serde_json::Value;
use std::{
    num::{NonZeroU32, NonZeroUsize},
    time::Duration,
};

pub(crate) async fn infer(
    client: crate::backend::Client,
    binding: SessionBinding,
    selection: nanocode::ModelSelection,
    input: PromptInput,
    output_tokens: NonZeroU32,
    output_bytes: NonZeroUsize,
    timeout: Duration,
) -> Result<String> {
    let session = binding.session();
    let runtime = client
        .ephemeral(
            remorse::prompt::HarnessPolicy::new(&binding)?,
            selection,
            output_tokens,
        )
        .await?;
    let result = nanocode_platform::timeout(timeout, async {
        let (agent, _events) = runtime.spawn().session_id(session.as_str()).build().await?;
        let mut prompt = Prompt::new("");
        prompt.instruction = input;
        let turn = agent.prompt(prompt).await?;
        let answer = turn.result().await?.into_final_message();
        if answer.len() > output_bytes.get() {
            return Err("ephemeral answer exceeded its output budget".into());
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(answer)
    })
    .await;
    let shutdown = nanocode_platform::timeout(timeout, runtime.shutdown()).await;
    let answer = result??;
    shutdown??;
    Ok(answer)
}

pub(crate) struct EphemeralWire {
    pub(crate) backend: String,
    pub(crate) deadline: std::time::Instant,
    pub(crate) bytes: NonZeroUsize,
}
impl nanocode_http::layer::Layer for EphemeralWire {
    fn send<'a>(
        &'a self,
        mut request: nanocode_http::layer::Request,
        next: nanocode_http::layer::Next<'a>,
    ) -> nanocode_http::layer::BoxFuture<
        'a,
        std::result::Result<nanocode_http::layer::Response, nanocode_http::layer::Error>,
    > {
        Box::pin(async move {
            let invalid = || {
                nanocode_http::layer::Error::new("ephemeral model request requires no tools, stored conversation or cached content").unsent(true)
            };
            let mut value: Value =
                serde_json::from_slice(&request.body.collect().await?).map_err(|_| invalid())?;
            if !value["previous_response_id"].is_null()
                || !value["conversation"].is_null()
                || value["background"] == true
                || !value["cachedContent"].is_null()
                || !(value["tools"].is_null()
                    || value["tools"].as_array().is_some_and(Vec::is_empty))
            {
                return Err(invalid());
            }
            if self.backend == "codex" || self.backend == "pi" {
                value
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .insert("store".into(), false.into());
            }
            fn strip(value: &mut Value) {
                match value {
                    Value::Object(map) => {
                        map.remove("cache_control");
                        for value in map.values_mut() {
                            strip(value);
                        }
                    }
                    Value::Array(items) => {
                        for item in items {
                            strip(item);
                        }
                    }
                    _ => (),
                }
            }
            strip(&mut value);
            request.body = serde_json::to_vec(&value).map_err(|_| invalid())?.into();
            use nanocode_sync::StreamExt;
            let failed = || {
                nanocode_http::layer::Error::new(
                    "ephemeral provider failed, timed out or exceeded its response budget",
                )
            };
            let remaining = self
                .deadline
                .checked_duration_since(std::time::Instant::now())
                .ok_or_else(|| failed().unsent(true))?;
            let mut response = nanocode_platform::timeout(remaining, next.send(request))
                .await
                .map_err(|_| failed())?
                .map_err(|_| failed())?;
            let body =
                std::mem::replace(&mut response.body, Box::pin(nanocode_sync::stream::empty()));
            let deadline = self.deadline;
            response.body = Box::pin(nanocode_sync::stream::unfold(
                Some((body, self.bytes.get())),
                move |state| async move {
                    let (mut body, left) = state?;
                    let Some(remaining) =
                        deadline.checked_duration_since(std::time::Instant::now())
                    else {
                        return Some((Err(failed()), None));
                    };
                    match nanocode_platform::timeout(remaining, body.next()).await {
                        Ok(Some(Ok(chunk))) if chunk.len() <= left => {
                            let left = left - chunk.len();
                            Some((Ok(chunk), Some((body, left))))
                        }
                        Ok(None) => None,
                        _ => Some((Err(failed()), None)),
                    }
                },
            ));
            Ok(response)
        })
    }
}

pub(crate) struct MediaWire {
    pub(crate) mime: media::Format,
}
impl nanocode_http::layer::Layer for MediaWire {
    fn send<'a>(
        &'a self,
        mut request: nanocode_http::layer::Request,
        next: nanocode_http::layer::Next<'a>,
    ) -> nanocode_http::layer::BoxFuture<
        'a,
        std::result::Result<nanocode_http::layer::Response, nanocode_http::layer::Error>,
    > {
        Box::pin(async move {
            let invalid = || {
                nanocode_http::layer::Error::new(
                    "ephemeral backend omitted or changed the required media type",
                )
                .unsent(true)
            };
            let bytes = request.body.collect().await?;
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            fn contains(value: &Value, mime: &str) -> bool {
                match value {
                    Value::Object(map) => {
                        let inline = (map
                            .get("mimeType")
                            .or_else(|| map.get("mime_type"))
                            .or_else(|| map.get("media_type")))
                        .is_some_and(|v| v == mime)
                            && map
                                .get("data")
                                .and_then(Value::as_str)
                                .is_some_and(|s| !s.is_empty());
                        inline || map.values().any(|v| contains(v, mime))
                    }
                    Value::Array(items) => items.iter().any(|v| contains(v, mime)),
                    Value::String(s) => s.starts_with(&format!("data:{mime};base64,")),
                    _ => false,
                }
            }
            if !contains(&value, self.mime.mime()) {
                return Err(invalid());
            }
            request.body = bytes.into();
            next.send(request).await
        })
    }
}
