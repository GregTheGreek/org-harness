use crate::{
    AccountId, MemoryId, RequestId, Scope, SessionId,
    memory::{MemoryKind, MemoryMutation, MemoryReceipt, MemoryScope, NoteRevision},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeRecords {
    pub format: u32,
    pub scope: Scope,
    pub account: AccountId,
    pub revision: u64,
    pub learning_enabled: bool,
    #[serde(default)]
    pub learning_epoch: u64,
    pub attention_enabled: bool,
    #[serde(default)]
    pub attention_epoch: u64,
    pub sources: BTreeMap<String, Source>,
    pub candidates: BTreeMap<String, LearningCandidate>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reviews: BTreeMap<String, MemoryReview>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub history: BTreeMap<SessionId, HistoryCheckpoint>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub captures: BTreeMap<RequestId, super::captures::Capture>,
    pub attention: BTreeMap<String, AttentionItem>,
    pub endorsements: BTreeMap<String, Endorsement>,
    pub last_sweep: Option<SweepReceipt>,
}

impl ScopeRecords {
    pub fn new(scope: Scope, account: AccountId) -> Self {
        Self {
            format: 1,
            scope,
            account,
            revision: 0,
            learning_enabled: true,
            learning_epoch: 0,
            attention_enabled: true,
            attention_epoch: 0,
            sources: BTreeMap::new(),
            candidates: BTreeMap::new(),
            reviews: BTreeMap::new(),
            history: BTreeMap::new(),
            captures: BTreeMap::new(),
            attention: BTreeMap::new(),
            endorsements: BTreeMap::new(),
            last_sweep: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub content: String,
    pub revision: u64,
    pub imported_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SourceOrigin>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceOrigin {
    UserTurn {
        session: SessionId,
        request: RequestId,
    },
    HistoricalUserTurn {
        session: SessionId,
        request: RequestId,
        seq: u64,
        at_ms: Option<i64>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryCheckpoint {
    pub through_seq: u64,
    pub available_through_seq: u64,
    pub compacted_before_seq: Option<u64>,
    pub scanned_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryMessage {
    pub request: RequestId,
    pub seq: u64,
    pub at_ms: Option<i64>,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LearningCandidate {
    pub id: String,
    pub source: String,
    pub source_revision: u64,
    pub title: String,
    pub excerpt: String,
    pub observed_at_ms: i64,
    pub current: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inference: Option<LearningInference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<LearningTarget>,
    pub state: LearningState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningTarget {
    pub space: MemoryScope,
    pub id: MemoryId,
    pub revision: NoteRevision,
    pub kind: MemoryKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningInference {
    pub summary: String,
    pub document: String,
    pub uncertainty: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryReview {
    pub source_revision: u64,
    pub attempt: String,
    pub started_at_ms: i64,
    pub status: MemoryReviewStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum MemoryReviewStatus {
    Running,
    Completed {
        finished_at_ms: i64,
        proposal_calls: u64,
    },
    Incomplete {
        finished_at_ms: i64,
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LearningState {
    Proposed,
    Dismissed { reason: String },
    Writing { mutation: MemoryMutation },
    Saved { receipt: MemoryReceipt },
    Blocked { reason: String },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedAudience {
    Space,
    Organization,
}

impl SharedAudience {
    pub fn resolve(self, scope: &Scope) -> Result<crate::memory::MemoryScope, crate::Error> {
        use crate::memory::Audience;
        match self {
            Self::Space => Audience::Space,
            Self::Organization => Audience::Organization,
        }
        .resolve(scope)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttentionItem {
    pub id: String,
    pub title: String,
    pub origin: AttentionOrigin,
    pub created_at_ms: i64,
    pub due_at_ms: Option<i64>,
    pub state: AttentionState,
}

impl AttentionItem {
    pub fn visible(&self, now: i64) -> bool {
        match self.state {
            AttentionState::Open => self.due_at_ms.is_none_or(|due| due <= now),
            AttentionState::Snoozed { until_ms } => until_ms <= now,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttentionOrigin {
    Source {
        source: String,
        revision: u64,
        line: usize,
    },
    Capture {
        id: RequestId,
    },
    Reminder,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AttentionState {
    Open,
    Snoozed { until_ms: i64 },
    Dismissed { reason: String },
    Resolved,
    Withdrawn,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Endorsement {
    pub revision: u64,
    pub digest: String,
    pub reviewed_at_ms: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportCoverage {
    pub learning_revision: Option<u64>,
    pub attention_revision: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SweepReceipt {
    pub completed_at_ms: i64,
    pub imported_sources: usize,
    pub source_revisions: BTreeMap<String, u64>,
    #[serde(default)]
    pub coverage: BTreeMap<String, ImportCoverage>,
    pub learning_ran: bool,
    pub attention_ran: bool,
    pub new_candidates: usize,
    pub new_attention: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Import {
        id: String,
        title: String,
        content: String,
    },
    CaptureUserTurn {
        session: SessionId,
        request: RequestId,
        content: String,
    },
    CaptureHistory {
        session: SessionId,
        after_seq: u64,
        through_seq: u64,
        available_through_seq: u64,
        compacted_before_seq: Option<u64>,
        messages: Vec<HistoryMessage>,
    },
    RemoveSource {
        id: String,
    },
    Settings {
        learning_enabled: bool,
        attention_enabled: bool,
    },
    ProposeInference {
        source: String,
        source_revision: u64,
        excerpt: String,
        title: String,
        summary: String,
        document: String,
        uncertainty: String,
    },
    ProposeCorrection {
        source: String,
        source_revision: u64,
        excerpt: String,
        title: String,
        summary: String,
        document: String,
        uncertainty: String,
        target: LearningTarget,
    },
    BeginMemoryReview {
        source: String,
        source_revision: u64,
        attempt: String,
    },
    FinishMemoryReview {
        source: String,
        attempt: String,
        proposal_calls: u64,
    },
    InterruptMemoryReview {
        source: String,
        attempt: String,
        reason: String,
    },
    ResetMemoryReview {
        source: String,
    },
    DismissLearning {
        id: String,
        reason: String,
    },
    AcceptLearning {
        id: String,
        title: String,
        summary: String,
        document: String,
    },
    AcceptSharedLearning {
        id: String,
        title: String,
        summary: String,
        document: String,
        audience: SharedAudience,
        evidence: String,
        uncertainty: String,
    },
    AcceptCorrection {
        id: String,
        title: String,
        summary: String,
        document: String,
        evidence: String,
        uncertainty: String,
    },
    AddReminder {
        id: String,
        title: String,
        due_at_ms: i64,
    },
    Attention {
        id: String,
        decision: AttentionDecision,
    },
    Endorse {
        action: String,
        revision: u64,
        digest: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttentionDecision {
    Snooze { until_ms: i64 },
    Dismiss { reason: String },
    Resolve,
    Reopen,
}
