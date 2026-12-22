use super::{Service, collection, day, now, semantic};
use crate::{Error, RequestId};
use serde_json::Value;

impl Service {
    pub(super) async fn scan_day(
        &self,
        request: collection::Request,
        limit: usize,
    ) -> Result<(collection::Receipt, Vec<semantic::Body>, day::Proof), Error> {
        let (observation, mut evidence, pages) = self.day_pass(request.clone(), limit).await?;
        let (confirmation, confirmed_evidence, confirmed_pages) =
            self.day_pass(request, limit).await?;
        if observation.scan != confirmation.scan
            || pages != confirmed_pages
            || evidence != confirmed_evidence
        {
            return Err(day::rejected());
        }
        drop(confirmed_evidence);
        let collector = self.semantic.as_ref().ok_or(Error::AccessDenied)?;
        let policy = collector.media.as_ref();
        let proof = day::Proof {
            pages,
            confirmation: confirmed_pages,
            content: Some(std::mem::take(&mut evidence.records)),
            extraction: policy.cloned(),
        };
        proof.validate(&confirmation)?;
        self.budget(&proof)?;
        for (id, attachment) in evidence.attachments {
            self.media_current().await?;
            if self.context().await?["digest"] != confirmation.scan.request.context_digest {
                return Err(Error::RevisionConflict);
            }
            let policy = policy.ok_or_else(day::rejected)?;
            let text = if attachment.mime == day::media::Format::Text {
                let bytes = attachment.decode(policy)?;
                if bytes.len() > policy.text_bytes.get() {
                    return Err(day::rejected());
                }
                String::from_utf8(bytes).map_err(|_| day::rejected())?
            } else {
                let raw = collector
                    .model
                    .extract(attachment)
                    .await
                    .map_err(|_| day::rejected())?;
                day::media::extraction(&raw, policy)?
            };
            self.media_current().await?;
            let body = evidence
                .bodies
                .iter_mut()
                .find(|b| b.id == id)
                .ok_or_else(day::rejected)?;
            let caption = std::mem::take(&mut body.text);
            body.text =
                serde_json::json!({"caption":caption,"ephemeral_extraction":text}).to_string();
            body.fragments = vec![text];
            if !caption.trim().is_empty() {
                body.fragments.push(caption);
            }
            if serde_json::to_vec(&evidence.bodies)?.len() > limit {
                return Err(day::rejected());
            }
        }
        self.media_current().await?;
        Ok((confirmation, evidence.bodies, proof))
    }
    async fn day_pass(
        &self,
        request: collection::Request,
        limit: usize,
    ) -> Result<(collection::Receipt, day::content::Evidence, Vec<day::Page>), Error> {
        self.media_current().await?;
        let collector = self.collector()?;
        let media = self.semantic.as_ref().and_then(|c| c.media.as_ref());
        let mut media_bytes = 0_usize;
        let target = collector.policy.target(&request.target)?;
        let context = self.context().await?;
        if context["digest"] != request.context_digest {
            return Err(Error::RevisionConflict);
        }
        self.source_folder(target).await?;
        let mut scan = collection::Scan::new(request, now()?)?;
        let mut evidence = day::content::Evidence {
            records: Vec::new(),
            attachments: Vec::new(),
            bodies: Vec::new(),
        };
        let mut pages = Vec::new();
        while matches!(scan.progress, collection::Progress::Reading { .. }) {
            let mut args = day::args(&scan, &collector.policy)?;
            if let Some(policy) = media {
                let remaining = policy
                    .day_bytes
                    .get()
                    .checked_sub(media_bytes)
                    .ok_or_else(day::rejected)?;
                let request = day::media::Request {
                    formats: policy.formats.clone(),
                    file_bytes: policy.file_bytes,
                    budget_bytes: remaining,
                    since: scan.request.since,
                    until: scan.request.until,
                };
                request.validate(policy, now()?)?;
                args.extend(["--ephemeral-media".into(), serde_json::to_string(&request)?]);
            }
            let response = self.source_request(args).await?;
            let page = day::Page::read(&response)?;
            page.apply(&mut scan, &collector.policy)?;
            let selected = day::content::Evidence::read_with_media(&scan, &response, media)?;
            for (_, item) in &selected.attachments {
                media_bytes = media_bytes
                    .checked_add(item.bytes.get())
                    .ok_or_else(day::rejected)?;
                if media_bytes > media.ok_or_else(day::rejected)?.day_bytes.get() {
                    return Err(day::rejected());
                }
            }
            evidence.attachments.extend(selected.attachments);
            evidence.records.extend(selected.records);
            evidence.bodies.extend(selected.bodies);
            pages.push(page);
            self.budget(&scan)?;
            self.budget(&pages)?;
            self.budget(&evidence.records)?;
            if serde_json::to_vec(&evidence.bodies)?.len() > limit {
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
            evidence,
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
