use super::*;
use org_harness::{
    AccountId, ContextSnapshot, Revision, SessionBinding, SessionId, TaskId, crm::semantic,
};
use std::num::NonZeroU32;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub policy: semantic::Policy,
    timeout_ms: NonZeroU64,
    output_tokens: NonZeroU32,
    expires_at_ms: i64,
}
#[derive(Clone)]
pub struct Model {
    settings: Settings,
    credentials: crate::backend::Credentials,
    scope: Scope,
}
impl Model {
    pub fn load(settings: Settings, scope: Scope) -> Result<Self> {
        if std::env::var("CRM_SEMANTIC_AUTHORIZE").as_deref()
            != Ok("selected-message-bodies-to-configured-model-ephemeral")
        {
            return Err("set CRM_SEMANTIC_AUTHORIZE=selected-message-bodies-to-configured-model-ephemeral only after reviewing the exact model and its independent provider retention policy; metadata authorization does not permit message disclosure".into());
        }
        settings.policy.validate()?;
        if crate::backend::selected()? != settings.policy.backend {
            return Err("semantic backend differs from enabled nanocode backend".into());
        }
        let credentials = crate::backend::Credentials::from_env()?;
        let model = Self {
            settings,
            credentials,
            scope,
        };
        model.current()?;
        model.selection().validate()?;
        model.credentials.wire(&model.selection())?;
        Ok(model)
    }
    fn selection(&self) -> nanocode::ModelSelection {
        nanocode::ModelSelection::new(
            nanocode::BackendId::new(&self.settings.policy.backend),
            self.settings.policy.model.clone(),
        )
    }
    fn current(&self) -> std::result::Result<(), Error> {
        if i64::try_from(nanocode_platform::unix_millis()).map_err(|_| Error::InvalidRecord)?
            >= self.settings.expires_at_ms
        {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }
    async fn run(&self, input: String) -> Result<String> {
        self.current()?;
        if input.len() > self.settings.policy.input_bytes.get() {
            return Err(semantic::rejected().into());
        }
        let client = self.client()?;
        self.infer(client, input).await
    }
    fn client(&self) -> Result<crate::backend::Client> {
        let selection = self.selection();
        let client = self
            .credentials
            .client(Duration::from_millis(self.settings.timeout_ms.get()))?
            .with_http_layer(crate::backend::Budget {
                wire: self.credentials.wire(&selection)?,
                requests: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                limit: 1.try_into()?,
                bytes: self.settings.policy.input_bytes,
                output_tokens: self.settings.output_tokens,
                model: selection.as_str().into(),
            })
            .with_http_layer(EphemeralWire {
                backend: self.settings.policy.backend.clone(),
                deadline: std::time::Instant::now()
                    .checked_add(Duration::from_millis(self.settings.timeout_ms.get()))
                    .ok_or("semantic timeout exceeds host clock")?,
                bytes: self.settings.policy.output_bytes,
            });
        Ok(client)
    }
    async fn infer(&self, client: crate::backend::Client, input: String) -> Result<String> {
        self.current()?;
        let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
        let binding = SessionBinding::new(
            session.clone(),
            ContextSnapshot::new(
                self.scope.clone(),
                TaskId::new(session.as_str())?,
                AccountId::new("ephemeral-source")?,
                Revision::new("semantic-v1")?,
                vec![],
                semantic::INSTRUCTIONS.into(),
            )?,
        );
        let runtime = client
            .ephemeral(
                org_harness::prompt::HarnessPolicy::new(&binding)?,
                self.selection(),
                self.settings.output_tokens,
            )
            .await?;
        let result = nanocode_platform::timeout(
            Duration::from_millis(self.settings.timeout_ms.get()),
            async {
                let (agent, _events) = runtime.spawn().session_id(session.as_str()).build().await?;
                let turn = agent.prompt(input).await?;
                let answer = turn.result().await?.into_final_message();
                if answer.len() > self.settings.policy.output_bytes.get() {
                    return Err(semantic::rejected().into());
                }
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(answer)
            },
        )
        .await;
        let shutdown = nanocode_platform::timeout(
            Duration::from_millis(self.settings.timeout_ms.get()),
            runtime.shutdown(),
        )
        .await;
        let answer = result??;
        shutdown??;
        self.current()?;
        Ok(answer)
    }
}
impl semantic::Model for Model {
    fn authorize<'a>(
        &'a self,
        policy: &'a semantic::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if policy != &self.settings.policy {
                return Err(Error::AccessDenied);
            }
            self.current()
        })
    }
    fn summarize<'a>(
        &'a self,
        input: String,
    ) -> HostFuture<'a, std::result::Result<String, Error>> {
        let model = self.clone();
        Box::pin(async move {
            nanocode_executor::spawn(async move {
                model.run(input).await.map_err(|_| semantic::rejected())
            })
            .await
            .map_err(|_| semantic::rejected())?
        })
    }
}

#[cfg(test)]
mod checks;

struct EphemeralWire {
    backend: String,
    deadline: std::time::Instant,
    bytes: NonZeroUsize,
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
