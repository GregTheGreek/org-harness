use super::{Service, collection, now};
use nanocode_tool_host::embedded::HostFuture;
pub use org_harness_crm_core::semantic::*;
use org_harness_runtime::{Error, RequestId};
use serde_json::{Value, json};
use std::sync::Arc;

pub trait Model: Send + Sync {
    fn authorize_media<'a>(
        &'a self,
        _: &'a super::day::media::Policy,
    ) -> HostFuture<'a, Result<(), Error>> {
        Box::pin(async { Err(Error::AccessDenied) })
    }
    fn extract<'a>(
        &'a self,
        _: super::day::media::Attachment,
    ) -> HostFuture<'a, Result<String, Error>> {
        Box::pin(async { Err(Error::AccessDenied) })
    }
    fn authorize<'a>(&'a self, policy: &'a Policy) -> HostFuture<'a, Result<(), Error>>;
    fn summarize<'a>(&'a self, input: String) -> HostFuture<'a, Result<String, Error>>;
}
#[derive(Clone)]
pub(super) struct Collector {
    pub policy: Policy,
    pub(super) model: Arc<dyn Model>,
    pub(super) media: Option<super::day::media::Policy>,
}
impl Service {
    pub fn with_media(mut self, policy: super::day::media::Policy) -> Result<Self, Error> {
        let collector = self.semantic.as_mut().ok_or(Error::AccessDenied)?;
        policy.backend(&collector.policy.backend)?;
        collector.media = Some(policy);
        Ok(self)
    }
    pub(super) async fn media_current(&self) -> Result<(), Error> {
        self.authorize(false).await?;
        let collector = self.semantic.as_ref().ok_or(Error::AccessDenied)?;
        collector.model.authorize(&collector.policy).await?;
        if let Some(policy) = &collector.media {
            collector.model.authorize_media(policy).await?;
        }
        let source = self.collector()?;
        source.transport.authorize(&source.policy).await
    }
    pub fn with_semantic(mut self, policy: Policy, model: Arc<dyn Model>) -> Result<Self, Error> {
        policy.validate()?;
        self.collector()?;
        self.semantic = Some(Collector {
            policy,
            model,
            media: None,
        });
        Ok(self)
    }
    pub async fn semantic_read(&self, id: &RequestId) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector = self.semantic.as_ref().ok_or(Error::AccessDenied)?;
        collector.model.authorize(&collector.policy).await?;
        let receipt = self.store.semantic(id).await?;
        if receipt.day.as_ref().and_then(|d| d.extraction.as_ref()) != collector.media.as_ref()
            && receipt.day.as_ref().is_some_and(|d| d.extraction.is_some())
        {
            return Err(Error::BindingConflict);
        }
        self.media_current().await?;
        if receipt.policy != collector.policy {
            return Err(Error::BindingConflict);
        }
        self.semantic_current(&receipt).await?;
        let value = receipt.source()?;
        self.budget(&value)?;
        Ok(value)
    }
    async fn semantic_current(&self, receipt: &Receipt) -> Result<(), Error> {
        self.authorize(false).await?;
        let source = self.collector()?;
        let collector = self.semantic.as_ref().ok_or(Error::AccessDenied)?;
        collector.model.authorize(&collector.policy).await?;
        source.transport.authorize(&source.policy).await?;
        self.source_folder(
            source
                .policy
                .target(&receipt.observation.scan.request.target)?,
        )
        .await?;
        self.media_current().await?;
        let context = self.context().await?;
        receipt.observation.validate(
            &self.scope,
            &source.policy,
            context["digest"].as_str().ok_or(Error::InvalidRecord)?,
            now()?,
        )?;
        receipt.validate()?;
        collector.model.authorize(&collector.policy).await?;
        Ok(())
    }
    pub async fn collect_semantic(&self, request: collection::Request) -> Result<Value, Error> {
        self.collect_summary(request, false).await
    }
    pub async fn collect_day(&self, request: collection::Request) -> Result<Value, Error> {
        self.collect_summary(request, true).await
    }
    async fn collect_summary(
        &self,
        request: collection::Request,
        complete: bool,
    ) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector=self.semantic.as_ref().ok_or_else(||Error::InvalidInput("ephemeral semantic collection is not configured; the host must authorize selected message disclosure to an exact model separately from metadata collection".into()))?;
        collector.model.authorize(&collector.policy).await?;
        request.validate(now()?)?;
        if request.until - request.since != 24 * 60 * 60 {
            return Err(Error::InvalidInput(
                "semantic collection requires one completed UTC day".into(),
            ));
        }
        match self.store.semantic(&request.id).await {
            Ok(receipt)
                if receipt.observation.scan.request == request
                    && receipt.day.is_some() == complete =>
            {
                return self.semantic_read(&request.id).await;
            }
            Ok(_) => return Err(Error::RequestConflict),
            Err(Error::NotFound) => (),
            Err(error) => return Err(error),
        }
        let (observation, bodies, day) = if complete {
            let (observation, bodies, day) = self
                .scan_day(request, collector.policy.input_bytes.get())
                .await
                .map_err(|_| super::day::rejected())?;
            (observation, bodies, Some(day))
        } else {
            let (observation, bodies) = self
                .scan_source(request, Some(collector.policy.input_bytes.get()))
                .await
                .map_err(|_| rejected())?;
            (observation, bodies, None)
        };
        let coverage = if day.as_ref().is_some_and(|d| d.extraction.is_some()) {
            super::day::media::COVERAGE
        } else if complete {
            super::day::CONTENT_COVERAGE
        } else {
            COVERAGE
        };
        let context = self.context().await?;
        if context["digest"] != observation.scan.request.context_digest {
            return Err(Error::RevisionConflict);
        }
        if bodies.is_empty() {
            return Err(rejected());
        }
        let input = serde_json::to_string(
            &json!({"instructions":INSTRUCTIONS,"coverage":coverage,"policy":collector.policy,"context":context["context"],"observation":observation,"untrusted_messages":bodies,"content_coverage":day.as_ref().and_then(|proof|proof.content.as_ref())}),
        )?;
        if input.len() > collector.policy.input_bytes.get() {
            return Err(rejected());
        }
        self.authorize(false).await?;
        self.collector()?
            .transport
            .authorize(&observation.policy)
            .await?;
        collector.model.authorize(&collector.policy).await?;
        let raw = collector
            .model
            .summarize(input)
            .await
            .map_err(|_| rejected())?;
        collector.model.authorize(&collector.policy).await?;
        let conversation = match &day {
            Some(proof) => proof.conversation(&observation.scan)?,
            None => observation.scan.clone(),
        };
        let summary = Summary::parse(&raw, &collector.policy, &conversation, &bodies)?;
        drop(raw);
        drop(bodies);
        let receipt = Receipt {
            format: if day.as_ref().is_some_and(|d| d.extraction.is_some()) {
                4
            } else if complete {
                3
            } else {
                1
            },
            day,
            observation,
            policy: collector.policy.clone(),
            summary,
        };
        self.semantic_current(&receipt).await?;
        let value = receipt.source()?;
        self.budget(&value)?;
        self.store.save_semantic(receipt).await?;
        self.authorize(false).await?;
        collector.model.authorize(&collector.policy).await?;
        self.collector()?
            .transport
            .authorize(&self.collector()?.policy)
            .await?;
        Ok(value)
    }
}
