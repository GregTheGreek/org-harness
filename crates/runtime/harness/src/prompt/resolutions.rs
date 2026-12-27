use crate::{Error, RequestId, actions::Resolutions, brain::Brain};
use nanocode_http::layer::{BoxFuture, Error as HttpError, Layer, Next, Request, Response};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

impl Brain {
    async fn private_actions(&self) -> Result<crate::actions::ScopedActions, Error> {
        self.authorize().await?;
        match self.tasks().read(self.binding().context().task()).await {
            Err(Error::NotFound) => Ok(self.actions()),
            Ok(_) => Err(Error::AccessDenied),
            Err(error) => Err(error),
        }
    }

    pub async fn resolutions(&self, request: RequestId) -> Result<Option<Resolutions>, Error> {
        let limits = self.limits().memory;
        self.private_actions()
            .await?
            .resolutions(
                self.binding(),
                request,
                limits.page_items,
                limits.result_bytes,
            )
            .await
    }

    pub async fn observe_resolutions(&self, page: &Resolutions) -> Result<(), Error> {
        self.private_actions()
            .await?
            .observe_resolutions(self.binding(), page)
            .await
    }
}

pub fn confirms_resolutions(
    provider: &str,
    status: u16,
    body: &Value,
    page: &Resolutions,
) -> Result<bool, Error> {
    if !(200..300).contains(&status) {
        return Ok(false);
    }
    let block = page.context()?;
    let (items, role, content, kind, expected) = match provider {
        "claude" if body["compaction"]["type"] != "summarize" => {
            (&body["messages"], "user", "content", "text", block)
        }
        "codex" => (&body["input"], "developer", "content", "input_text", block),
        "pi" => (
            &body["input"],
            "user",
            "content",
            "input_text",
            format!("<system-reminder>\n{block}\n</system-reminder>"),
        ),
        "antigravity" => (
            &body["contents"],
            "user",
            "parts",
            "",
            format!("\n\n<SYSTEM_MESSAGE>\n{block}\n</SYSTEM_MESSAGE>"),
        ),
        _ => return Ok(false),
    };
    Ok(items.as_array().is_some_and(|items| {
        items.iter().rev().any(|item| {
            if item["role"] != role || item.get("type").is_some_and(|kind| kind != "message") {
                return false;
            }
            let Some([part]) = item[content].as_array().map(Vec::as_slice) else {
                return false;
            };
            let Some(text) = part["text"].as_str() else {
                return false;
            };
            if provider == "antigravity" {
                return part.as_object().is_some_and(|fields| fields.len() == 1)
                    && text.starts_with("The following is a <SYSTEM_MESSAGE> ")
                    && text.ends_with(&expected);
            }
            part["type"] == kind && text == expected
        })
    }))
}

pub struct ResolutionInput {
    brain: Arc<Brain>,
    page: Resolutions,
    provider: String,
    recorded: AtomicBool,
}

impl ResolutionInput {
    pub fn new(brain: Arc<Brain>, page: Resolutions, provider: &str) -> Self {
        Self {
            brain,
            page,
            provider: provider.into(),
            recorded: AtomicBool::new(false),
        }
    }
}

impl Layer for ResolutionInput {
    fn send<'a>(
        &'a self,
        mut request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, Result<Response, HttpError>> {
        Box::pin(async move {
            if self.recorded.load(Ordering::Relaxed) {
                return next.send(request).await;
            }
            let body = request.body.collect().await?;
            request.body = body.clone().into();
            let response = next.send(request).await?;
            if let Ok(value) = serde_json::from_slice(&body)
                && confirms_resolutions(
                    &self.provider,
                    response.status.as_u16(),
                    &value,
                    &self.page,
                )
                .map_err(|_| HttpError::new("invalid action input"))?
            {
                self.brain
                    .observe_resolutions(&self.page)
                    .await
                    .map_err(|_| HttpError::new("action input receipt unconfirmed"))?;
                self.recorded.store(true, Ordering::Relaxed);
            }
            Ok(response)
        })
    }
}
