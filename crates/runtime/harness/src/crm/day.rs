use super::{Service, collection, day, now, semantic};
use crate::{Error, RequestId};
use serde_json::Value;

impl Service {
    pub(super) async fn scan_day(
        &self,
        request: collection::Request,
        limit: usize,
    ) -> Result<(collection::Receipt, Vec<semantic::Body>, day::Proof), Error> {
        let (observation, bodies, pages) = self.day_pass(request.clone(), limit).await?;
        let (confirmation, confirmed_bodies, confirmed_pages) =
            self.day_pass(request, limit).await?;
        if observation.scan != confirmation.scan
            || pages != confirmed_pages
            || bodies != confirmed_bodies
        {
            return Err(day::rejected());
        }
        let proof = day::Proof {
            pages,
            confirmation: confirmed_pages,
        };
        proof.validate(&confirmation)?;
        self.budget(&proof)?;
        Ok((confirmation, bodies, proof))
    }
    async fn day_pass(
        &self,
        request: collection::Request,
        limit: usize,
    ) -> Result<(collection::Receipt, Vec<semantic::Body>, Vec<day::Page>), Error> {
        let collector = self.collector()?;
        let target = collector.policy.target(&request.target)?;
        let context = self.context().await?;
        if context["digest"] != request.context_digest {
            return Err(Error::RevisionConflict);
        }
        self.source_folder(target).await?;
        let mut scan = collection::Scan::new(request, now()?)?;
        let mut bodies = Vec::new();
        let mut pages = Vec::new();
        while matches!(scan.progress, collection::Progress::Reading { .. }) {
            let response = self
                .source_request(day::args(&scan, &collector.policy)?)
                .await?;
            let page = day::Page::read(&response)?;
            page.apply(&mut scan, &collector.policy)?;
            if response["messages"]
                .as_array()
                .ok_or_else(day::rejected)?
                .iter()
                .any(|m| {
                    m["id"].as_u64().is_some_and(|id| {
                        scan.messages
                            .iter()
                            .any(|selected| u64::from(selected.id) == id)
                    }) && m["hasMedia"] != false
                })
            {
                return Err(day::rejected());
            }
            bodies.extend(semantic::bodies(&scan, &response)?);
            pages.push(page);
            self.budget(&scan)?;
            self.budget(&pages)?;
            if serde_json::to_vec(&bodies)?.len() > limit {
                return Err(day::rejected());
            }
        }
        self.source_folder(target).await?;
        if context != self.context().await? {
            return Err(Error::RevisionConflict);
        }
        self.authorize(false).await?;
        collector.transport.authorize(&collector.policy).await?;
        Ok((
            collection::Receipt {
                format: 1,
                scope: self.scope.clone(),
                policy: collector.policy.clone(),
                scan,
                collected_at_ms: now()?,
            },
            bodies,
            pages,
        ))
    }
    pub async fn fill_summary_plan(
        &self,
        id: &RequestId,
        plan: Value,
        digest: &str,
    ) -> Result<Value, Error> {
        self.budget(&plan)?;
        self.semantic_read(id).await?;
        let receipt = self.store.semantic(id).await?;
        let result = super::plan::fill(&receipt, plan, digest, now()?)?;
        self.budget(&result)?;
        self.semantic_read(id).await?;
        Ok(result)
    }
}
