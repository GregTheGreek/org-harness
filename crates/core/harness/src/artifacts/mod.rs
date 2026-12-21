mod store;
pub use store::ScopedArtifacts;

use crate::{AccountId, ArtifactId, Error, Scope, SessionId, TaskId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Text,
    Markdown,
    Csv,
    Json,
}
impl ArtifactKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Markdown => "md",
            Self::Csv => "csv",
            Self::Json => "json",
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
                "deliverables require a title, summary, UTF-8 body, evidence and uncertainty"
                    .into(),
            ));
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
    fn validate(&self) -> Result<(), Error> {
        self.document.validate()?;
        let info = &self.info;
        if info.format != 1
            || info.revision == 0
            || info.at_ms < 0
            || info.title != self.document.title
            || info.summary != self.document.summary
            || info.kind != self.document.kind
            || info.bytes != self.document.body.len()
            || info.body_digest
                != nanocode_digest::blake3(self.document.body.as_bytes())
                    .to_hex()
                    .as_str()
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArtifactPage {
    pub entries: Vec<ArtifactInfo>,
    pub next: Option<ArtifactId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactWrite {
    pub id: ArtifactId,
    pub expected: Option<u64>,
    pub document: ArtifactDocument,
}
