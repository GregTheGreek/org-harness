use crate::{Error, MemoryId, RequestId, Scope, memory::*};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Personal,
    Project,
    Organization,
}

impl Audience {
    pub fn space(self, scope: &Scope) -> MemorySpace {
        match self {
            Self::Personal => MemorySpace::personal(scope),
            Self::Project => MemorySpace::project(scope),
            Self::Organization => MemorySpace::organization(scope),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: MemoryId,
    pub revision: NoteRevision,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedCopy {
    pub audience: Audience,
    pub target: Option<Target>,
    pub kind: MemoryKind,
    pub title: String,
    pub summary: String,
    pub document: String,
    pub evidence: String,
    pub uncertainty: String,
}

impl ReviewedCopy {
    pub fn mutation(&self, scope: &Scope) -> Result<MemoryMutation, Error> {
        if self.document.trim().is_empty() {
            return Err(Error::InvalidInput("reviewed document is required".into()));
        }
        let request = RequestId::new(nanocode_platform::uuid_v7().to_string())?;
        let note = Note {
            title: self.title.clone(),
            summary: self.summary.clone(),
            document: self.document.clone(),
            kind: self.kind.clone(),
            provenance: Provenance::MemberReview {
                principal: scope.principal().clone(),
                request: request.clone(),
                evidence: self.evidence.clone(),
                uncertainty: format!(
                    "Model-proposed interpretation, edited and approved by the member; not independently verified. {}",
                    self.uncertainty
                ),
            },
        };
        if self.uncertainty.trim().is_empty() {
            return Err(Error::InvalidInput(
                "reviewer uncertainty is required".into(),
            ));
        }
        note.validate()?;
        Ok(MemoryMutation {
            space: self.audience.space(scope),
            id: self
                .target
                .as_ref()
                .map(|t| Ok(t.id.clone()))
                .unwrap_or_else(|| MemoryId::new(format!("review-{}", request.as_str())))?,
            expected: self.target.as_ref().map(|t| t.revision),
            request,
            at_ms: nanocode_platform::unix_millis()
                .try_into()
                .map_err(|_| Error::InvalidRecord)?,
            replacement: NoteState::Active { note },
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Publication {
    Editing {
        copy: Option<ReviewedCopy>,
        conflict: bool,
    },
    Writing {
        copy: ReviewedCopy,
        mutation: MemoryMutation,
    },
    Saved {
        receipt: MemoryReceipt,
        current: MemoryRecord,
    },
}

impl Default for Publication {
    fn default() -> Self {
        Self::Editing {
            copy: None,
            conflict: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Inspect {
        space: MemorySpace,
        id: MemoryId,
    },
    Search {
        space: MemorySpace,
        query: String,
        after: Option<MemoryId>,
    },
    Commit {
        mutation: Box<MemoryMutation>,
    },
    Reconcile {
        mutation: Box<MemoryMutation>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Saved {
        receipt: MemoryReceipt,
        current: Box<MemoryRecord>,
    },
    Conflict,
    Unknown,
}

pub async fn execute(
    memory: &ScopedMemory,
    limits: MemoryLimits,
    operation: Operation,
) -> Result<serde_json::Value, Error> {
    let value = match operation {
        Operation::Inspect { space, id } => serde_json::to_value(memory.read(&space, &id).await?)?,
        Operation::Search {
            space,
            query,
            after,
        } => serde_json::to_value(
            memory
                .search(&space, &query, after.as_ref(), limits)
                .await?,
        )?,
        Operation::Commit { mutation } => {
            let stale = if memory.receipt(&mutation).await?.is_none()
                && let Some(expected) = mutation.expected
            {
                let current = memory.inspect(&mutation.space, &mutation.id).await?;
                current.revision != expected || !matches!(current.state, NoteState::Active { .. })
            } else {
                false
            };
            let result = if stale {
                Outcome::Conflict
            } else {
                match memory.commit(&mutation).await {
                    Ok(receipt) => Outcome::Saved {
                        current: Box::new(memory.inspect(&receipt.space, &receipt.id).await?),
                        receipt,
                    },
                    Err(Error::RevisionConflict) => Outcome::Conflict,
                    Err(error) => return Err(error),
                }
            };
            serde_json::to_value(result)?
        }
        Operation::Reconcile { mutation } => {
            let result = match memory.receipt(&mutation).await? {
                Some(receipt) => Outcome::Saved {
                    current: Box::new(memory.inspect(&receipt.space, &receipt.id).await?),
                    receipt,
                },
                None => Outcome::Unknown,
            };
            serde_json::to_value(result)?
        }
    };
    limits.check_result(&value)?;
    Ok(value)
}

impl Publication {
    pub fn finish(&mut self, request: &RequestId, outcome: Outcome) -> Result<(), Error> {
        let Self::Writing { mutation, copy } = self else {
            return Err(Error::RevisionConflict);
        };
        if &mutation.request != request {
            return Err(Error::RequestConflict);
        }
        match outcome {
            Outcome::Saved { receipt, current } => {
                if receipt != mutation.receipt()?
                    || current.id != receipt.id
                    || current.space != receipt.space
                    || current.revision.get() < receipt.revision.get()
                    || (current.revision == receipt.revision
                        && current.state != mutation.replacement)
                {
                    return Err(Error::InvalidRecord);
                }
                *self = Self::Saved {
                    receipt,
                    current: *current,
                };
            }
            Outcome::Conflict => {
                *self = Self::Editing {
                    copy: Some(copy.clone()),
                    conflict: true,
                }
            }
            Outcome::Unknown => {}
        }
        Ok(())
    }
}
