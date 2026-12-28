use super::*;
use crate::RequestId;
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_memory_guidance (
    space TEXT NOT NULL, id TEXT NOT NULL, pack TEXT NOT NULL, source TEXT, review TEXT,
    PRIMARY KEY(space,id), CHECK ((source IS NULL) = (review IS NULL)))";
const READ_GUIDANCE: &str = "SELECT n.record,g.pack,g.source,g.review
    FROM (SELECT $1 AS space, $2 AS id) a
    LEFT JOIN org_memory n ON n.space=a.space AND n.id=a.id
    LEFT JOIN org_memory_guidance g ON g.space=a.space AND g.id=a.id";
pub(super) const ACCEPT: &str = "WITH args(space,id,revision,record,pack,source,review,request,digest)
    AS (VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9))
    INSERT INTO org_memory_guidance(space,id,pack,source,review)
    SELECT a.space,a.id,a.pack,a.source,a.review FROM args a CROSS JOIN org_memory n JOIN org_memory_receipts r
    ON r.space=n.space AND r.id=n.id AND r.revision=n.revision
    WHERE n.space=a.space AND n.id=a.id AND n.revision=a.revision AND n.record=a.record AND r.request=a.request AND r.digest=a.digest
    ON CONFLICT(space,id) DO UPDATE SET source=excluded.source,review=excluded.review
    WHERE org_memory_guidance.pack=excluded.pack";
pub(super) const WITHDRAW: &str = "UPDATE org_memory_guidance SET source=NULL,review=NULL
    WHERE space=$1 AND id=$2 AND EXISTS (SELECT 1 FROM org_memory
    WHERE space=$1 AND id=$2 AND revision=$3 AND state='forgotten')";

#[derive(Clone, Debug, Serialize)]
pub struct Guidance {
    pub pack: MemoryId,
    pub id: MemoryId,
    pub title: String,
    pub summary: String,
    pub document: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum GuidanceChange {
    Install {},
    Upgrade { revision: NoteRevision },
    Restore { revision: NoteRevision },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuidanceApproval {
    pub id: MemoryId,
    pub change: GuidanceChange,
    pub digest: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum GuidancePreview {
    Offer {
        current: Option<Box<MemoryRecord>>,
        proposed: Box<Guidance>,
        approval: GuidanceApproval,
    },
    Independent {},
    Edited {},
    Unchanged {},
    Withdrawn {
        revision: NoteRevision,
    },
}

#[derive(PartialEq)]
pub(super) struct Marker {
    pub pack: MemoryId,
    pub source: String,
    pub review: String,
}

fn digest(value: &impl Serialize) -> Result<String, Error> {
    Ok(nanocode_digest::blake3(&serde_json::to_vec(value)?)
        .to_hex()
        .to_string())
}

#[derive(PartialEq)]
enum Origin {
    Independent,
    Withdrawn,
    Accepted(Marker),
}

impl Marker {
    fn of(pack: &MemoryId, note: &Note) -> Result<Option<Self>, Error> {
        let Provenance::MemberReview {
            evidence,
            uncertainty,
            ..
        } = &note.provenance
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            pack: pack.clone(),
            source: digest(&(&note.title, &note.summary, &note.kind, &note.document))?,
            review: digest(&(evidence, uncertainty))?,
        }))
    }
}

impl Guidance {
    fn note(&self, provenance: Provenance) -> Result<Note, Error> {
        let note = Note {
            title: self.title.clone(),
            summary: self.summary.clone(),
            document: self.document.clone(),
            kind: MemoryKind::Procedure,
            provenance,
        };
        note.validate()?;
        if note.document.trim().is_empty() {
            return Err(Error::InvalidInput("guidance needs instructions".into()));
        }
        Ok(note)
    }

    fn approval(
        &self,
        memory: &ScopedMemory,
        change: GuidanceChange,
    ) -> Result<GuidanceApproval, Error> {
        Ok(GuidanceApproval {
            id: self.id.clone(),
            change,
            digest: digest(&("guidance-v1", memory.access.scope(), self, change))?,
        })
    }
}

impl ScopedMemory {
    async fn guidance_record(
        &self,
        guidance: &Guidance,
    ) -> Result<Option<(MemoryRecord, Origin)>, Error> {
        let space = MemorySpace::organization(self.access.scope());
        self.access.check(&space, true)?;
        let key = serde_json::to_string(&space)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.guidance",
                &[SqlStatement {
                    sql: READ_GUIDANCE,
                    params: vec![&key, guidance.id.as_str()],
                }],
            )
            .await?;
        let row = rows
            .first()
            .and_then(|rows| rows.first())
            .ok_or(Error::InvalidRecord)?;
        if matches!(row.as_slice(), [None, None, None, None]) {
            return Ok(None);
        }
        let record = decode(text(row, 0)?, &space)?;
        if record.id != guidance.id {
            return Err(Error::InvalidRecord);
        }
        let marker = match row.as_slice() {
            [_, Some(pack), _, _] if pack != guidance.pack.as_str() => Origin::Independent,
            [_, Some(_), Some(source), Some(review)] => Origin::Accepted(Marker {
                pack: guidance.pack.clone(),
                source: source.clone(),
                review: review.clone(),
            }),
            [_, Some(_), None, None] if matches!(record.state, NoteState::Forgotten) => {
                Origin::Withdrawn
            }
            [_, _, None, None] => Origin::Independent,
            _ => return Err(Error::InvalidRecord),
        };
        Ok(Some((record, marker)))
    }

    pub async fn preview_guidance(
        &self,
        guidance: &Guidance,
        restore: Option<NoteRevision>,
    ) -> Result<GuidancePreview, Error> {
        let proposed = guidance.note(Provenance::Unknown)?;
        let current = self.guidance_record(guidance).await?;
        let change = match (restore, &current) {
            (Some(expected), Some((record, Origin::Withdrawn))) if expected == record.revision => {
                GuidanceChange::Restore { revision: expected }
            }
            (Some(_), _) => return Err(Error::RevisionConflict),
            (None, None) => GuidanceChange::Install {},
            (None, Some((_, Origin::Independent))) => return Ok(GuidancePreview::Independent {}),
            (None, Some((record, Origin::Withdrawn))) => {
                return Ok(GuidancePreview::Withdrawn {
                    revision: record.revision,
                });
            }
            (None, Some((record, Origin::Accepted(accepted)))) => {
                let note = record.note()?;
                if Marker::of(&guidance.pack, note)?.as_ref() != Some(accepted) {
                    return Ok(GuidancePreview::Edited {});
                }
                if proposed.title == note.title
                    && proposed.summary == note.summary
                    && proposed.document == note.document
                {
                    return Ok(GuidancePreview::Unchanged {});
                }
                GuidanceChange::Upgrade {
                    revision: record.revision,
                }
            }
        };
        Ok(GuidancePreview::Offer {
            current: current.map(|(record, _)| Box::new(record)),
            proposed: Box::new(guidance.clone()),
            approval: guidance.approval(self, change)?,
        })
    }

    pub async fn approve_guidance(
        &self,
        guidance: &Guidance,
        approval: &GuidanceApproval,
        request: RequestId,
        at_ms: i64,
        review: SharedReview,
    ) -> Result<MemoryReceipt, Error> {
        let scope = self.access.scope();
        let space = MemorySpace::organization(scope);
        self.access.check(&space, true)?;
        if guidance.approval(self, approval.change)? != *approval {
            return Err(Error::RevisionConflict);
        }
        let (expected, restore) = match approval.change {
            GuidanceChange::Install {} => (None, None),
            GuidanceChange::Upgrade { revision } => (Some(revision), None),
            GuidanceChange::Restore { revision } => (Some(revision), Some(revision)),
        };
        let note = guidance.note(review.provenance(scope, &request))?;
        let marker = Marker::of(&guidance.pack, &note)?.ok_or(Error::InvalidRecord)?;
        let mutation = MemoryMutation {
            space,
            id: guidance.id.clone(),
            expected,
            request,
            at_ms,
            replacement: NoteState::Active { note },
        };
        let receipt = match self.receipt(&mutation).await? {
            Some(receipt) => receipt,
            None => {
                match self.preview_guidance(guidance, restore).await? {
                    GuidancePreview::Offer {
                        approval: current, ..
                    } if current == *approval => {}
                    _ => return Err(Error::RevisionConflict),
                }
                self.commit_note(&mutation, Some(&marker), None).await?
            }
        };
        let (saved, origin) = self
            .guidance_record(guidance)
            .await?
            .ok_or(Error::RevisionConflict)?;
        if origin != Origin::Accepted(marker)
            || saved.revision != receipt.revision
            || saved.state != mutation.replacement
        {
            return Err(Error::RevisionConflict);
        }
        Ok(receipt)
    }
}
