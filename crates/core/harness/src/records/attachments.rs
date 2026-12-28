use super::{ScopeRecords, Source};
use crate::{ContextSnapshot, Error, MemoryId};
use serde::{Deserialize, Serialize};
use std::num::NonZeroUsize;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    id: MemoryId,
    revision: u64,
    digest: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentStatus {
    Current,
    Changed,
    Missing,
    Unavailable,
}

impl Attachment {
    fn select(source: &Source) -> Result<Self, Error> {
        if source.origin.is_some() || source.revision == 0 {
            return Err(Error::AccessDenied);
        }
        Ok(Self {
            id: MemoryId::new(&source.id)?,
            revision: source.revision,
            digest: nanocode_digest::blake3(&serde_json::to_vec(source)?)
                .to_hex()
                .to_string(),
        })
    }

    pub fn id(&self) -> &str {
        self.id.as_str()
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.revision == 0
            || self.digest.len() != 64
            || !self.digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }

    pub fn check(&self, source: &Source) -> Result<(), Error> {
        if *self != Self::select(source)? {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }

    pub(crate) fn status(
        &self,
        state: &ScopeRecords,
        limit: NonZeroUsize,
    ) -> Result<AttachmentStatus, Error> {
        let Some(source) = state.sources.get(self.id()) else {
            return Ok(AttachmentStatus::Missing);
        };
        if source.origin.is_some() {
            return Ok(AttachmentStatus::Unavailable);
        }
        if *self != Self::select(source)? {
            return Ok(AttachmentStatus::Changed);
        }
        if serde_json::to_vec(&state.source_result(source))?.len() > limit.get() {
            return Ok(AttachmentStatus::Unavailable);
        }
        Ok(AttachmentStatus::Current)
    }
}

impl ScopeRecords {
    pub fn source_result(&self, source: &Source) -> serde_json::Value {
        serde_json::json!({"account":self.account,"coverage":"one_member_local_source","untrusted_source":source})
    }

    pub fn select_attachments(
        &self,
        context: ContextSnapshot,
        ids: &[String],
        max_bytes: NonZeroUsize,
    ) -> Result<ContextSnapshot, Error> {
        if context.scope() != &self.scope || context.read_account() != &self.account {
            return Err(Error::AccessDenied);
        }
        let mut pins = Vec::new();
        for id in ids {
            let source = self.sources.get(id).ok_or(Error::NotFound)?;
            if source.id != *id {
                return Err(Error::InvalidRecord);
            }
            pins.push(Attachment::select(source)?);
        }
        context.with_attachments(pins, max_bytes)
    }
}
