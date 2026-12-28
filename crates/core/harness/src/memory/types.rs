use crate::{
    AccountId, Error, MemoryId, OrganizationId, PrincipalId, ProjectId, RequestId, Scope, SessionId,
};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Personal,
    Project,
    #[default]
    Organization,
}

impl Audience {
    pub fn resolve(self, scope: &Scope) -> MemoryScope {
        match self {
            Self::Personal => MemoryScope::personal(scope),
            Self::Project => MemoryScope::project(scope),
            Self::Organization => MemoryScope::organization(scope),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "visibility", rename_all = "snake_case", deny_unknown_fields)]
pub enum MemoryScope {
    Personal {
        organization: OrganizationId,
        principal: PrincipalId,
    },
    Project {
        organization: OrganizationId,
        project: ProjectId,
    },
    Organization {
        organization: OrganizationId,
    },
}

impl MemoryScope {
    pub fn personal(scope: &Scope) -> Self {
        Self::Personal {
            organization: scope.organization().clone(),
            principal: scope.principal().clone(),
        }
    }
    pub fn project(scope: &Scope) -> Self {
        Self::Project {
            organization: scope.organization().clone(),
            project: scope.project().clone(),
        }
    }
    pub fn organization(scope: &Scope) -> Self {
        Self::Organization {
            organization: scope.organization().clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Write,
}

#[derive(Clone)]
pub struct MemoryAccess {
    scope: Scope,
    personal: bool,
    project: Option<Access>,
    organization: Option<Access>,
}

impl MemoryAccess {
    pub fn personal(scope: Scope) -> Self {
        Self {
            scope,
            personal: true,
            project: None,
            organization: None,
        }
    }
    /// Access for a shared space session: no personal memory, because every space
    /// member can read the session. Add project and organization grants explicitly.
    pub fn shared(scope: Scope) -> Self {
        Self {
            personal: false,
            ..Self::personal(scope)
        }
    }
    pub fn with_project(mut self, access: Access) -> Self {
        self.project = Some(access);
        self
    }
    pub fn with_organization(mut self, access: Access) -> Self {
        self.organization = Some(access);
        self
    }
    pub(crate) fn intersect(&self, current: &Self) -> Result<Self, Error> {
        if self.scope != current.scope {
            return Err(Error::AccessDenied);
        }
        let narrow = |a, b| match (a, b) {
            (Some(Access::Write), Some(Access::Write)) => Some(Access::Write),
            (Some(_), Some(_)) => Some(Access::Read),
            _ => None,
        };
        Ok(Self {
            scope: self.scope.clone(),
            personal: self.personal && current.personal,
            project: narrow(self.project, current.project),
            organization: narrow(self.organization, current.organization),
        })
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn check(&self, space: &MemoryScope, write: bool) -> Result<(), Error> {
        let grant = if space == &MemoryScope::personal(&self.scope) {
            self.personal.then_some(Access::Write)
        } else if space == &MemoryScope::project(&self.scope) {
            self.project
        } else if space == &MemoryScope::organization(&self.scope) {
            self.organization
        } else {
            None
        };
        match (grant, write) {
            (Some(Access::Write), _) | (Some(Access::Read), false) => Ok(()),
            _ => Err(if write {
                Error::AccessDenied
            } else {
                Error::NotFound
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteRevision(NonZeroU64);

impl NoteRevision {
    pub fn new(value: u64) -> Result<Self, Error> {
        NonZeroU64::new(value)
            .map(Self)
            .ok_or_else(|| Error::InvalidInput("revision must be positive".into()))
    }
    pub fn get(self) -> u64 {
        self.0.get()
    }
    pub(crate) fn after(base: Option<Self>) -> Result<Self, Error> {
        Self::new(
            base.map_or(0, Self::get)
                .checked_add(1)
                .ok_or_else(|| Error::InvalidInput("revision overflow".into()))?,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Preference,
    Feedback,
    Procedure,
    Reference,
    Observation,
    Unspecified,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceReference {
    pub account: AccountId,
    pub reference: String,
    pub observed_at_ms: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedReview {
    pub evidence: String,
    pub uncertainty: String,
}

impl SharedReview {
    pub fn provenance(self, scope: &Scope, request: &RequestId) -> Provenance {
        Provenance::MemberReview {
            principal: scope.principal().clone(),
            request: request.clone(),
            evidence: self.evidence,
            uncertainty: self.uncertainty,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Provenance {
    Unknown,
    MemberReview {
        principal: PrincipalId,
        request: RequestId,
        evidence: String,
        uncertainty: String,
    },
    UserStatement {
        session: SessionId,
        request: RequestId,
    },
    SourceObservation {
        sources: Vec<SourceReference>,
    },
    Inference {
        sources: Vec<SourceReference>,
        uncertainty: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub title: String,
    pub summary: String,
    pub kind: MemoryKind,
    pub document: String,
    pub provenance: Provenance,
}

impl Note {
    pub fn validate(&self) -> Result<(), Error> {
        if self.title.trim().is_empty() || self.summary.trim().is_empty() {
            return Err(Error::InvalidInput(
                "memory title and summary are required".into(),
            ));
        }
        let sources = match &self.provenance {
            Provenance::MemberReview {
                evidence,
                uncertainty,
                ..
            } => {
                if evidence.trim().is_empty() || uncertainty.trim().is_empty() {
                    return Err(Error::InvalidInput(
                        "shared review needs evidence and uncertainty".into(),
                    ));
                }
                return Ok(());
            }
            Provenance::SourceObservation { sources } => {
                if sources.is_empty() {
                    return Err(Error::InvalidInput(
                        "an observation needs source evidence".into(),
                    ));
                }
                sources
            }
            Provenance::Inference {
                sources,
                uncertainty,
            } => {
                if uncertainty.trim().is_empty() {
                    return Err(Error::InvalidInput(
                        "an inference must state its uncertainty".into(),
                    ));
                }
                sources
            }
            _ => return Ok(()),
        };
        if sources
            .iter()
            .any(|source| source.reference.trim().is_empty())
        {
            return Err(Error::InvalidInput(
                "source reference cannot be empty".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum NoteState {
    Active { note: Note },
    Forgotten,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryRecord {
    pub format: u32,
    pub space: MemoryScope,
    pub id: MemoryId,
    pub revision: NoteRevision,
    pub modified_at_ms: i64,
    pub state: NoteState,
}

impl MemoryRecord {
    pub fn note(&self) -> Result<&Note, Error> {
        match &self.state {
            NoteState::Active { note } => Ok(note),
            NoteState::Forgotten => Err(Error::NotFound),
        }
    }
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.format != 1 {
            return Err(Error::InvalidRecord);
        }
        if let NoteState::Active { note } = &self.state {
            note.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryMutation {
    pub space: MemoryScope,
    pub id: MemoryId,
    pub expected: Option<NoteRevision>,
    pub request: RequestId,
    pub at_ms: i64,
    pub replacement: NoteState,
}

impl MemoryMutation {
    pub fn receipt(&self) -> Result<MemoryReceipt, Error> {
        Ok(MemoryReceipt {
            space: self.space.clone(),
            id: self.id.clone(),
            revision: NoteRevision::after(self.expected)?,
            request: self.request.clone(),
            mutation_digest: nanocode_digest::blake3(&serde_json::to_vec(self)?)
                .to_hex()
                .to_string(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MemoryReceipt {
    pub space: MemoryScope,
    pub id: MemoryId,
    pub revision: NoteRevision,
    pub request: RequestId,
    pub mutation_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: MemoryId,
    pub revision: NoteRevision,
    pub title: String,
    pub summary: String,
    pub kind: MemoryKind,
    pub provenance: Provenance,
    pub modified_at_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MemoryHint {
    pub id: MemoryId,
    pub revision: NoteRevision,
    pub title: String,
    pub summary: String,
    pub kind: MemoryKind,
    pub modified_at_ms: i64,
}

impl From<MemoryEntry> for MemoryHint {
    fn from(entry: MemoryEntry) -> Self {
        Self {
            id: entry.id,
            revision: entry.revision,
            title: entry.title,
            summary: entry.summary,
            kind: entry.kind,
            modified_at_ms: entry.modified_at_ms,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryPage {
    pub space: MemoryScope,
    pub entries: Vec<MemoryEntry>,
    pub next: Option<MemoryId>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreviewEntry {
    #[serde(flatten)]
    pub hint: MemoryHint,
    pub preview: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreviewPage {
    pub space: MemoryScope,
    pub entries: Vec<PreviewEntry>,
    pub next: Option<String>,
}

#[derive(Clone, Copy)]
pub struct MemoryLimits {
    pub page_items: NonZeroU32,
    pub result_bytes: NonZeroUsize,
}

impl MemoryLimits {
    pub fn check_result(&self, value: &impl Serialize) -> Result<(), Error> {
        check_bytes(value, self.result_bytes)
    }
}

pub(crate) fn check_bytes(value: &impl Serialize, limit: NonZeroUsize) -> Result<(), Error> {
    let required = serde_json::to_vec(value)?.len();
    if required > limit.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: limit.get(),
        });
    }
    Ok(())
}
