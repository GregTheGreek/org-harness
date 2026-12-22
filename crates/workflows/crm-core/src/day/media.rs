use super::{Error, content::Kind, rejected};
pub use foundation::{Format, INSTRUCTIONS};
use org_harness_core::Revision;
use org_harness_core::evidence::media as foundation;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::num::NonZeroUsize;

pub const COVERAGE: &str = "Complete traversal of the selected completed UTC chat-day in the attached account's available history. Text, link-preview text and full regular polls remain evidence; linked pages were not opened. Membership events count in traversal, not business activity. Unsupported media or service events block the day. Deleted/hidden history and later edits cannot be ruled out; not account-wide, Calendar/member-DM, replies-owed, silence or stage evidence. Inline media, when present, was read twice and compared in memory before extraction. Only explicitly allowed formats were accepted; no caption-only fallback. Binary media requires a model-reported complete extraction (plain UTF-8 files are decoded locally), not independently verified OCR, transcription or document accuracy. Media, captions and intermediate extractions were not retained locally. Provider retention is independent. Human accuracy and confidentiality review is required before the separate CRM writer approval.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub revision: Revision,
    pub formats: Vec<Format>,
    pub file_bytes: NonZeroUsize,
    pub day_bytes: NonZeroUsize,
    pub text_bytes: NonZeroUsize,
}
impl Policy {
    pub fn foundation(&self) -> foundation::Policy {
        foundation::Policy {
            revision: self.revision.clone(),
            formats: self.formats.clone(),
            file_bytes: self.file_bytes,
            total_bytes: self.day_bytes,
            text_bytes: self.text_bytes,
        }
    }
    pub fn validate(&self) -> Result<(), Error> {
        self.foundation().validate()
    }
    pub fn backend(&self, backend: &str) -> Result<(), Error> {
        self.validate()?;
        for format in &self.formats {
            let supported = match format {
                Format::Ogg => backend == "antigravity",
                Format::Pdf => matches!(backend, "claude" | "antigravity"),
                _ => matches!(backend, "claude" | "codex" | "pi" | "antigravity"),
            };
            if !supported {
                return Err(Error::InvalidInput(format!(
                    "ephemeral media format {} is not supported by the enabled {backend} Rust loop; remove it from the media policy or select a supported backend",
                    format.mime()
                )));
            }
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub formats: Vec<Format>,
    pub file_bytes: NonZeroUsize,
    pub budget_bytes: usize,
    pub since: i64,
    pub until: i64,
}
impl Request {
    pub fn validate(&self, policy: &Policy, now_ms: i64) -> Result<(), Error> {
        policy.validate()?;
        if self.formats != policy.formats
            || self.file_bytes != policy.file_bytes
            || self.budget_bytes > policy.day_bytes.get()
            || self.since < 0
            || self.since % 86400 != 0
            || self.until.checked_sub(self.since) != Some(86400)
            || self.until > now_ms / 1000
        {
            return Err(rejected());
        }
        Ok(())
    }
}
#[derive(Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    format: u32,
    kind: String,
    pub id: String,
    pub media_kind: Kind,
    pub mime: Format,
    pub bytes: NonZeroUsize,
    data: String,
}
impl Attachment {
    pub fn read(value: &Value, policy: &Policy) -> Result<Self, Error> {
        let item: Self = serde_json::from_value(value.clone()).map_err(|_| rejected())?;
        item.decode(policy)?;
        Ok(item)
    }
    pub fn payload(&self, policy: &Policy) -> Result<foundation::Attachment, Error> {
        policy.validate()?;
        if self.format != 1
            || self.kind != "attachment"
            || self.bytes > policy.file_bytes
            || !policy.formats.contains(&self.mime)
            || !self
                .id
                .parse::<i64>()
                .is_ok_and(|n| n != 0 && n.to_string() == self.id)
            || !matches!(
                (&self.media_kind, self.mime),
                (Kind::Photo, Format::Jpeg)
                    | (Kind::Voice, Format::Ogg)
                    | (
                        Kind::File,
                        Format::Jpeg | Format::Png | Format::Pdf | Format::Text
                    )
            )
        {
            return Err(rejected());
        }
        foundation::Attachment::new(
            self.mime,
            self.bytes,
            self.data.clone(),
            &policy.foundation(),
        )
    }
    pub fn decode(&self, policy: &Policy) -> Result<Vec<u8>, Error> {
        self.payload(policy)?.decode(&policy.foundation())
    }
    pub fn data_url(&self, policy: &Policy) -> Result<String, Error> {
        self.payload(policy)?.data_url(&policy.foundation())
    }
}
pub fn extraction(raw: &str, policy: &Policy) -> Result<String, Error> {
    foundation::extraction(raw, &policy.foundation())
}
