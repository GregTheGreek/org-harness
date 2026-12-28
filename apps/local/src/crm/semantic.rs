use super::*;
use crate::ephemeral::{EphemeralWire, MediaWire};
use nanocode_agent::input::PromptInput;
use remorse::{AccountId, ContextSnapshot, Revision, SessionBinding, SessionId, TaskId};
use remorse_crm::day::media;
use remorse_crm::semantic;
use std::num::NonZeroU32;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub policy: semantic::Policy,
    #[serde(default)]
    pub media: Option<media::Policy>,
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
        if let Some(policy) = &settings.media {
            if std::env::var("CRM_MEDIA_AUTHORIZE").as_deref()
                != Ok("selected-day-media-to-configured-model-ephemeral")
            {
                return Err("set CRM_MEDIA_AUTHORIZE=selected-day-media-to-configured-model-ephemeral only after reviewing media formats, budgets, exact model and provider retention; message-text consent does not authorize attachments".into());
            }
            policy.backend(&settings.policy.backend)?;
        }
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
        self.infer(client, input.into()).await
    }
    fn media_input(
        &self,
        attachment: &media::Attachment,
    ) -> std::result::Result<PromptInput, Error> {
        let policy = self.settings.media.as_ref().ok_or(Error::AccessDenied)?;
        if attachment.mime == media::Format::Text {
            return Err(semantic::rejected());
        }
        remorse::evidence::attachment_input(
            &self.settings.policy.backend,
            &policy.foundation(),
            &attachment.payload(policy)?,
            media::INSTRUCTIONS,
            self.settings.policy.input_bytes,
        )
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
    async fn infer(&self, client: crate::backend::Client, input: PromptInput) -> Result<String> {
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
                match &input {
                    PromptInput::Text(_) => semantic::INSTRUCTIONS,
                    PromptInput::Content(_) => media::INSTRUCTIONS,
                }
                .into(),
            )?,
        );
        let answer = crate::ephemeral::infer(
            client,
            binding,
            self.selection(),
            input,
            self.settings.output_tokens,
            self.settings.policy.output_bytes,
            Duration::from_millis(self.settings.timeout_ms.get()),
        )
        .await?;

        self.current()?;
        Ok(answer)
    }
}
impl semantic::Model for Model {
    fn authorize_media<'a>(
        &'a self,
        policy: &'a media::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.settings.media.as_ref() != Some(policy) {
                return Err(Error::AccessDenied);
            }
            policy.backend(&self.settings.policy.backend)?;
            self.current()
        })
    }
    fn extract<'a>(
        &'a self,
        attachment: media::Attachment,
    ) -> HostFuture<'a, std::result::Result<String, Error>> {
        let model = self.clone();
        Box::pin(async move {
            nanocode_executor::spawn(async move {
                let policy = model.settings.media.as_ref().ok_or(Error::AccessDenied)?;
                model.current()?;
                let input = model.media_input(&attachment)?;
                let client = model
                    .client()
                    .map_err(|_| semantic::rejected())?
                    .with_http_layer(MediaWire {
                        mime: attachment.mime,
                    });
                let raw = model
                    .infer(client, input)
                    .await
                    .map_err(|_| semantic::rejected())?;
                media::extraction(&raw, policy)?;
                model.current()?;
                Ok(raw)
            })
            .await
            .map_err(|_| semantic::rejected())?
        })
    }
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
