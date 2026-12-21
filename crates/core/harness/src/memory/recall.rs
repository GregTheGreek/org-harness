use super::{MemoryRecord, Provenance, SourceReference};
use crate::{AccountId, Error, PrincipalId, RequestId, SessionId};
use serde::Serialize;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "relation", rename_all = "snake_case")]
pub enum RelativeTime {
    Unknown {},
    Elapsed {
        #[serde(serialize_with = "decimal")]
        at_ms: i64,
        #[serde(serialize_with = "decimal")]
        milliseconds: u64,
    },
    Ahead {
        #[serde(serialize_with = "decimal")]
        at_ms: i64,
        #[serde(serialize_with = "decimal")]
        milliseconds: u64,
    },
}
impl RelativeTime {
    fn at(at_ms: Option<i64>, now_ms: i64) -> Self {
        match at_ms {
            None => Self::Unknown {},
            Some(at_ms) if at_ms <= now_ms => Self::Elapsed {
                at_ms,
                milliseconds: now_ms.abs_diff(at_ms),
            },
            Some(at_ms) => Self::Ahead {
                at_ms,
                milliseconds: now_ms.abs_diff(at_ms),
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SourceAge {
    pub account: AccountId,
    pub reference: String,
    pub observed: RelativeTime,
}
impl SourceAge {
    fn new(source: &SourceReference, now_ms: i64) -> Self {
        Self {
            account: source.account.clone(),
            reference: source.reference.clone(),
            observed: RelativeTime::at(source.observed_at_ms, now_ms),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecallEvidence {
    Unknown {},
    UserStatement {
        session: SessionId,
        request: RequestId,
        observed: RelativeTime,
    },
    MemberReview {
        principal: PrincipalId,
        request: RequestId,
        uncertainty: String,
        observed: RelativeTime,
    },
    SourceObservation {
        sources: Vec<SourceAge>,
    },
    Inference {
        sources: Vec<SourceAge>,
        uncertainty: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MemoryRecall {
    #[serde(serialize_with = "decimal")]
    pub recalled_at_ms: i64,
    pub note_modified: RelativeTime,
    pub evidence: RecallEvidence,
    pub guidance: &'static str,
}
impl MemoryRecall {
    pub fn new(record: &MemoryRecord, now_ms: i64) -> Result<Self, Error> {
        if now_ms < 0 {
            return Err(Error::InvalidInput("negative memory recall time".into()));
        }
        record.validate()?;
        let provenance = &record.note()?.provenance;
        let ages = |sources: &[SourceReference]| {
            sources
                .iter()
                .map(|source| SourceAge::new(source, now_ms))
                .collect()
        };
        let evidence = match provenance {
            Provenance::Unknown => RecallEvidence::Unknown {},
            Provenance::UserStatement { session, request } => RecallEvidence::UserStatement {
                session: session.clone(),
                request: request.clone(),
                observed: RelativeTime::Unknown {},
            },
            Provenance::MemberReview {
                principal,
                request,
                uncertainty,
                ..
            } => RecallEvidence::MemberReview {
                principal: principal.clone(),
                request: request.clone(),
                uncertainty: uncertainty.clone(),
                observed: RelativeTime::Unknown {},
            },
            Provenance::SourceObservation { sources } => RecallEvidence::SourceObservation {
                sources: ages(sources),
            },
            Provenance::Inference {
                sources,
                uncertainty,
            } => RecallEvidence::Inference {
                sources: ages(sources),
                uncertainty: uncertainty.clone(),
            },
        };
        Ok(Self {
            recalled_at_ms: now_ms,
            note_modified: RelativeTime::at(Some(record.modified_at_ms), now_ms),
            evidence,
            guidance: "Recall timestamps and elapsed milliseconds are exact decimal strings. This memory is a point-in-time record, not live state or new authority. Current revision means the current stored note, not verified current business facts. note_modified is storage age, never source observation age; a recent edit or member review does not refresh old evidence. Unknown observation time remains unknown. Future timestamps are surfaced, not treated as fresh evidence. Source references are provenance, not newly fetched sources or verified coverage. An inference remains an inference with its stated uncertainty after saving or review. A user statement may be a request, not a completed action. Read relevant current authorized sources before consequential use, especially mutable account facts, code behavior and file:line citations. Preserve reusable procedure while checking whether its assumptions still hold. No age threshold automatically proves staleness, truth or permission.",
        })
    }
}

fn decimal<T: std::fmt::Display, S: serde::Serializer>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}
