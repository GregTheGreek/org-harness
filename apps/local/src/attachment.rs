use crate::{Result, backend, ephemeral, operator};
use nanocode_agent::input::PromptInput;
use remorse::{
    AccountId, ContextSnapshot, OrganizationId, PrincipalId, ProjectId, Revision, Scope,
    SessionBinding, SessionId, TaskId,
    evidence::{self, media},
};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    prompt: String,
    attachment: media::Attachment,
}

pub(crate) struct Inspection {
    pub(crate) client: backend::Client,
    input: PromptInput,
    binding: SessionBinding,
    config: operator::Config,
}

impl Inspection {
    pub(crate) fn prepare(config: operator::Config, request: Request) -> Result<Self> {
        let family = config.model.family();
        let backend = family.as_str();
        let timeout = Duration::from_millis(config.timeout_ms.get());
        let policy = media::Policy {
            revision: Revision::new("attachment-v1")?,
            formats: vec![request.attachment.mime],
            file_bytes: config.request_bytes,
            total_bytes: config.request_bytes,
            text_bytes: config.request_bytes,
        };
        let input = evidence::attachment_input(
            backend,
            &policy,
            &request.attachment,
            &request.prompt,
            config.request_bytes,
        )?;
        let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
        let scope = Scope::new(
            OrganizationId::new("ephemeral")?,
            PrincipalId::new("local")?,
            ProjectId::new(session.as_str())?,
        );
        let binding = SessionBinding::new(
            session.clone(),
            ContextSnapshot::new(
                scope,
                TaskId::new(session.as_str())?,
                AccountId::new("attachment")?,
                policy.revision,
                vec![],
                evidence::INSPECT.into(),
            )?,
        );
        let mut budget = config.budget()?;
        budget.limit = 1.try_into()?;
        let mut client = config
            .client_base()?
            .with_http_layer(budget)
            .with_http_layer(ephemeral::EphemeralWire {
                backend: backend.to_owned(),
                deadline: std::time::Instant::now()
                    .checked_add(timeout)
                    .ok_or("invalid inspection timeout")?,
                bytes: config.request_bytes,
            });
        if request.attachment.mime != media::Format::Text {
            client = client.with_http_layer(ephemeral::MediaWire {
                mime: request.attachment.mime,
            });
        }
        Ok(Self {
            client,
            input,
            binding,
            config,
        })
    }

    pub(crate) async fn answer(self) -> Result<String> {
        let config = self.config;
        let answer = ephemeral::infer(
            self.client,
            self.binding,
            config.model,
            self.input,
            config.output_tokens,
            config.request_bytes,
            Duration::from_millis(config.timeout_ms.get()),
        )
        .await
        .map_err(|_| "attachment inspection unconfirmed, no automatic retry")?;
        if answer.trim().is_empty() {
            return Err("attachment inspection returned no answer".into());
        }
        Ok(answer)
    }
}

pub fn run() -> Result<()> {
    backend::authorize("ATTACHMENT_AUTHORIZE", false)?;
    let config = operator::Config::from_env()?;
    let max = config.request_bytes.get();
    let mut raw = Vec::new();
    std::io::stdin()
        .lock()
        .take(
            u64::try_from(max)?
                .checked_add(1)
                .ok_or("invalid request limit")?,
        )
        .read_to_end(&mut raw)?;
    if raw.len() > max {
        return Err("attachment request exceeds configured byte budget".into());
    }
    let request = serde_json::from_slice(&raw).map_err(|_| "invalid attachment request")?;
    drop(raw);
    let inspection = Inspection::prepare(config, request)?;
    let answer = nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(inspection.answer())?;
    writeln!(
        std::io::stdout(),
        "{}",
        serde_json::json!({"answer":answer})
    )?;
    Ok(())
}
