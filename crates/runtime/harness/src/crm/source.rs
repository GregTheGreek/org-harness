use super::{Service, collection, now};
use crate::{Error, RequestId};
use nanocode_tool_host::embedded::HostFuture;
pub use org_harness_core::crm::collection::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub trait Transport: Send + Sync {
    fn authorize<'a>(&'a self, policy: &'a collection::Policy)
    -> HostFuture<'a, Result<(), Error>>;
    fn request<'a>(&'a self, args: Vec<String>) -> HostFuture<'a, Result<Value, Error>>;
}
#[derive(Clone)]
pub(super) struct Collector {
    pub policy: collection::Policy,
    pub transport: Arc<dyn Transport>,
}
impl Service {
    pub fn with_sources(
        mut self,
        policy: collection::Policy,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, Error> {
        policy.validate()?;
        self.sources = Some(Collector { policy, transport });
        Ok(self)
    }
    fn collector(&self) -> Result<&Collector, Error> {
        self.sources.as_ref().ok_or_else(||Error::InvalidInput("live sources are not configured; the host must select a reviewed existing session and exact peer/company mappings".into()))
    }
    pub async fn source_list(&self, after: &str) -> Result<Value, Error> {
        self.authorize(false).await?;
        let value = self.store.sources(after, self.policy.page_items).await?;
        self.authorize(false).await?;
        Ok(value)
    }
    pub async fn source_targets(&self) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector = self.collector()?;
        collector.transport.authorize(&collector.policy).await?;
        let value = json!({"policy":collector.policy,"coverage":COVERAGE});
        self.budget(&value)?;
        Ok(value)
    }
    async fn source_request(&self, args: Vec<String>) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector = self.collector()?;
        collector.transport.authorize(&collector.policy).await?;
        let value = collector.transport.request(args).await?;
        self.authorize(false).await?;
        collector.transport.authorize(&collector.policy).await?;
        self.budget(&value)?;
        Ok(value)
    }
    async fn source_folder(&self, target: &Target) -> Result<(), Error> {
        let value = self
            .source_request(vec!["chats".into(), "folder".into(), target.folder.clone()])
            .await?;
        target.in_folder(&value)
    }
    pub async fn source_read(&self, id: &RequestId) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector = self.collector()?;
        collector.transport.authorize(&collector.policy).await?;
        let receipt = self.store.source(id).await?;
        let context = self.context().await?;
        receipt.validate(
            &self.scope,
            &collector.policy,
            context["digest"].as_str().ok_or(Error::InvalidRecord)?,
            now()?,
        )?;
        self.source_folder(collector.policy.target(&receipt.scan.request.target)?)
            .await?;
        if context != self.context().await? {
            return Err(Error::RevisionConflict);
        }
        collector.transport.authorize(&collector.policy).await?;
        receipt.validate(
            &self.scope,
            &collector.policy,
            context["digest"].as_str().ok_or(Error::InvalidRecord)?,
            now()?,
        )?;
        let source = receipt.source()?;
        self.budget(&source)?;
        Ok(source)
    }
    pub async fn collect(&self, request: collection::Request) -> Result<Value, Error> {
        self.authorize(false).await?;
        let collector = self.collector()?;
        collector.transport.authorize(&collector.policy).await?;
        request.validate(now()?)?;
        let target = collector.policy.target(&request.target)?;
        let context = self.context().await?;
        if context["digest"] != request.context_digest {
            return Err(Error::RevisionConflict);
        }
        match self.store.source(&request.id).await {
            Ok(receipt) if receipt.scan.request == request => {
                return self.source_read(&request.id).await;
            }
            Ok(_) => return Err(Error::RequestConflict),
            Err(Error::NotFound) => (),
            Err(error) => return Err(error),
        }
        self.source_folder(target).await?;
        let mut scan = Scan::new(request, now()?)?;
        while matches!(scan.progress, Progress::Reading { .. }) {
            let response = self.source_request(scan.args(&collector.policy)?).await?;
            scan.page(&collector.policy, response)?;
            self.budget(&scan)?;
        }
        self.source_folder(target).await?;
        if context != self.context().await? {
            return Err(Error::RevisionConflict);
        }
        self.authorize(false).await?;
        collector.transport.authorize(&collector.policy).await?;
        let receipt = Receipt {
            format: 1,
            scope: self.scope.clone(),
            policy: collector.policy.clone(),
            scan,
            collected_at_ms: now()?,
        };
        let source = receipt.source()?;
        self.budget(&source)?;
        self.store.save_source(receipt).await?;
        self.authorize(false).await?;
        collector.transport.authorize(&collector.policy).await?;
        Ok(source)
    }
}
