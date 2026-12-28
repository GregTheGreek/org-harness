mod store;
pub use store::ScopedArtifacts;

use crate::{AccountId, ArtifactId, Error, Scope, SessionId, TaskId};
use nanocode_sys::base64::STANDARD;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Text,
    Markdown,
    Csv,
    Json,
    Binary,
    Link,
}
impl ArtifactKind {
    fn format(self) -> u32 {
        match self {
            Self::Binary | Self::Link => 2,
            _ => 1,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Markdown => "md",
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Binary => "bin",
            Self::Link => "txt",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactDocument {
    pub title: String,
    pub summary: String,
    pub kind: ArtifactKind,
    pub body: String,
    pub evidence: String,
    pub uncertainty: String,
}
impl ArtifactDocument {
    pub fn bytes(&self) -> Result<Cow<'_, [u8]>, Error> {
        if self.kind != ArtifactKind::Binary {
            return Ok(Cow::Borrowed(self.body.as_bytes()));
        }
        Self::decode_binary(&self.body).map(Cow::Owned)
    }

    pub fn encode_binary(bytes: &[u8]) -> String {
        STANDARD.encode(bytes)
    }

    pub fn decode_binary(body: &str) -> Result<Vec<u8>, Error> {
        let invalid = || {
            Error::InvalidInput(
                "use nonempty canonical standard base64 for a binary artifact".into(),
            )
        };
        let bytes = STANDARD.decode(body).map_err(|_| invalid())?;
        if bytes.is_empty() || STANDARD.encode(&bytes) != body {
            return Err(invalid());
        }
        Ok(bytes)
    }

    fn validate(&self) -> Result<(), Error> {
        if [
            &self.title,
            &self.summary,
            &self.body,
            &self.evidence,
            &self.uncertainty,
        ]
        .iter()
        .any(|value| value.trim().is_empty() || value.contains('\0'))
        {
            return Err(Error::InvalidInput(
                "deliverables require a title, summary, body, evidence and uncertainty".into(),
            ));
        }
        if self.kind == ArtifactKind::Link {
            let invalid = || {
                Error::InvalidInput(
                    "use a single HTTPS URL without credentials, query or fragment".into(),
                )
            };
            let url = nanocode_url::Url::parse(&self.body).map_err(|_| invalid())?;
            if !self.body.starts_with("https://")
                || self.body.contains(['\\', '@'])
                || self
                    .body
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
                || url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(invalid());
            }
        }
        if self.kind == ArtifactKind::Json {
            serde_json::from_str::<serde_json::Value>(&self.body)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactInfo {
    pub format: u32,
    pub scope: Scope,
    pub account: AccountId,
    pub id: ArtifactId,
    pub revision: u64,
    pub session: SessionId,
    pub task: TaskId,
    pub title: String,
    pub summary: String,
    pub kind: ArtifactKind,
    pub bytes: usize,
    pub body_digest: String,
    pub at_ms: i64,
}
impl ArtifactInfo {
    pub fn filename(&self) -> String {
        format!(
            "artifact-{}-r{}.{}",
            self.id.as_str(),
            self.revision,
            self.kind.extension()
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub info: ArtifactInfo,
    pub document: ArtifactDocument,
}
impl Artifact {
    pub fn inspection(&self) -> serde_json::Value {
        let mut receipt = serde_json::json!({"info":self.info,"filename":self.info.filename(),"digest_algorithm":"blake3",
            "content_type":"application/octet-stream","external_links":"not_checked","conversion":"not_performed"});
        if self.info.kind == ArtifactKind::Link {
            receipt["link"] =
                serde_json::json!({"url":self.document.body,"fetched":false,"verified":false});
        }
        receipt
    }

    pub fn download(&self) -> Result<serde_json::Value, Error> {
        let mut receipt = self.inspection();
        receipt["base64"] = serde_json::Value::String(STANDARD.encode(self.document.bytes()?));
        Ok(receipt)
    }

    fn validate(&self) -> Result<(), Error> {
        self.document.validate()?;
        let bytes = self.document.bytes()?;
        let info = &self.info;
        if info.format != info.kind.format()
            || info.revision == 0
            || info.at_ms < 0
            || info.title != self.document.title
            || info.summary != self.document.summary
            || info.kind != self.document.kind
            || info.bytes != bytes.len()
            || info.body_digest != nanocode_digest::blake3(bytes.as_ref()).to_hex().as_str()
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArtifactPage<Cursor = ArtifactId> {
    pub entries: Vec<ArtifactInfo>,
    pub next: Option<Cursor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactWrite {
    pub id: ArtifactId,
    pub expected: Option<u64>,
    pub document: ArtifactDocument,
}
