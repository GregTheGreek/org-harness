use super::{LearningState, RecordStore, ScopeRecords, SourceOrigin};
use crate::{
    AccountId, Error, MemoryId, PrincipalId, RequestId, SessionId,
    memory::{
        MemoryKind, MemoryMutation, MemoryReceipt, MemoryScope, Note, NoteRevision, NoteState,
        Provenance, ScopedMemory, SourceReference,
    },
    organization::Organization,
    spaces::SpaceMessages,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::num::NonZeroUsize;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub space: MemoryScope,
    pub id: MemoryId,
    pub revision: NoteRevision,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationChange {
    pub excerpt: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub document: String,
    #[serde(default)]
    pub uncertainty: String,
    pub target: Option<Target>,
    #[serde(default)]
    pub forget: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preference: bool,
}

pub struct Evidence<'a> {
    pub session: &'a SessionId,
    pub request: &'a RequestId,
    pub account: &'a AccountId,
    pub at_ms: Option<i64>,
    pub offset: Option<usize>,
}

impl ConversationChange {
    pub async fn apply(
        &self,
        memory: &ScopedMemory,
        space: MemoryScope,
        evidence: Evidence<'_>,
        max_bytes: NonZeroUsize,
    ) -> Result<Value, Error> {
        match self.commit(memory, space, evidence, max_bytes).await? {
            Some(receipt) => result(memory, receipt, max_bytes).await,
            None => Ok(json!({"status":"unchanged","memory_written":false})),
        }
    }

    async fn commit(
        &self,
        memory: &ScopedMemory,
        space: MemoryScope,
        evidence: Evidence<'_>,
        max_bytes: NonZeroUsize,
    ) -> Result<Option<MemoryReceipt>, Error> {
        memory.access().check(&space, true)?;
        if self.target.as_ref().is_some_and(|t| t.space != space) {
            return Err(Error::AccessDenied);
        }
        if self.excerpt.trim().is_empty() || (self.forget && self.target.is_none()) {
            return Err(Error::InvalidInput(
                "Quote the message and target the current note to forget it.".into(),
            ));
        }
        let source = (evidence.session, evidence.request);
        let key = |input: Value| -> Result<String, Error> {
            Ok(format!(
                "chat-{}",
                nanocode_digest::blake3(&serde_json::to_vec(&input)?).to_hex()
            ))
        };
        let request = RequestId::new(key(json!([source, self]))?)?;
        if let Some(receipt) = memory.receipt_for(&space, &request).await? {
            return Ok(Some(receipt));
        }
        let (id, kind) = match &self.target {
            Some(target) => {
                let current = memory.read(&space, &target.id).await?;
                if current.revision != target.revision {
                    return Err(Error::RevisionConflict);
                }
                let note = current.note()?;
                if let Some(observed) = evidence.at_ms {
                    let previous = match &note.provenance {
                        Provenance::Inference { sources, .. } => sources
                            .iter()
                            .filter_map(|source| source.observed_at_ms)
                            .max()
                            .unwrap_or(current.modified_at_ms),
                        _ => current.modified_at_ms,
                    };
                    if observed < previous {
                        return Err(Error::RevisionConflict);
                    }
                }
                if !self.forget
                    && note.same_text(&self.document)
                    && note.title == self.title
                    && note.summary == self.summary
                {
                    return Ok(None);
                }
                (target.id.clone(), note.kind.clone())
            }
            None => (
                MemoryId::new(key(json!([
                    source,
                    self.excerpt,
                    self.title.trim().to_lowercase()
                ]))?)?,
                if self.preference && space == MemoryScope::personal(memory.access().scope()) {
                    MemoryKind::Preference
                } else {
                    MemoryKind::Observation
                },
            ),
        };
        let replacement = if self.forget {
            NoteState::Forgotten
        } else {
            if self.document.trim().is_empty() {
                return Err(Error::InvalidInput("A complete note is required.".into()));
            }
            NoteState::Active {
                note: Note {
                    kind,
                    title: self.title.clone(),
                    summary: self.summary.clone(),
                    document: self.document.clone(),
                    provenance: Provenance::Inference {
                        sources: vec![SourceReference {
                            account: evidence.account.clone(),
                            reference: format!("message:{}", evidence.request.as_str()),
                            observed_at_ms: evidence.at_ms,
                        }],
                        uncertainty: self.uncertainty.clone(),
                    },
                },
            }
        };
        let mutation = MemoryMutation {
            space,
            id,
            request,
            replacement,
            expected: self.target.as_ref().map(|t| t.revision),
            at_ms: nanocode_platform::unix_millis()
                .try_into()
                .map_err(|_| Error::InvalidRecord)?,
        };
        let receipt = mutation.receipt()?;
        let required = serde_json::to_vec(&response(&receipt, "superseded", false))?.len();
        if required > max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: max_bytes.get(),
            });
        }
        if let Some(start) = evidence.offset {
            let end = start
                .checked_add(self.excerpt.len())
                .ok_or(Error::InvalidRecord)?;
            let citation = key(json!(source))?;
            return memory
                .commit_cited(&mutation, &citation, start..end)
                .await
                .map(Some);
        }
        memory.commit(&mutation).await.map(Some)
    }
}

fn response(receipt: &MemoryReceipt, status: &str, current: bool) -> Value {
    json!({"status":status,"memory_written":true,"current":current,"id":receipt.id,"receipt":receipt})
}

async fn result(
    memory: &ScopedMemory,
    receipt: MemoryReceipt,
    max_bytes: NonZeroUsize,
) -> Result<Value, Error> {
    let record = memory.inspect(&receipt.space, &receipt.id).await?;
    let current = record.revision == receipt.revision;
    let status = if !current {
        "superseded"
    } else if matches!(record.state, NoteState::Forgotten) {
        "forgotten"
    } else {
        "saved"
    };
    let value = response(&receipt, status, current);
    let required = serde_json::to_vec(&value)?.len();
    if required > max_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: max_bytes.get(),
        });
    }
    Ok(value)
}

pub async fn settle_pending(
    store: &RecordStore,
    memory: &ScopedMemory,
    space_post: Option<(&Organization, &PrincipalId, &SpaceMessages)>,
    max_bytes: NonZeroUsize,
) -> Result<ScopeRecords, Error> {
    let mut state = store.load().await?;
    if !state.learning_enabled {
        return Ok(state);
    }
    if memory.access().scope() != &state.scope {
        return Err(Error::AccessDenied);
    }
    let space = if space_post.is_some() {
        MemoryScope::project(&state.scope)
    } else {
        MemoryScope::personal(&state.scope)
    };
    let mut changed = false;
    for candidate in state.candidates.values_mut() {
        if !candidate.current || !matches!(candidate.state, LearningState::Proposed) {
            continue;
        }
        let Some(source) = state.sources.get(&candidate.source) else {
            continue;
        };
        let (Some(SourceOrigin::UserTurn { session, request }), Some(note)) =
            (&source.origin, &candidate.inference)
        else {
            continue;
        };
        if candidate.target.as_ref().is_some_and(|t| t.space != space)
            || (space_post.is_none() && state.reviews.contains_key(&candidate.source))
        {
            continue;
        }
        let supported = if let Some((org, reader, posts)) = space_post {
            match posts.posted(org, &state.scope, request, reader).await {
                Ok(post) => post.text.contains(&candidate.excerpt),
                Err(Error::AccessDenied | Error::NotFound) => false,
                Err(err) => return Err(err),
            }
        } else {
            source.content.contains(&candidate.excerpt)
        };
        let change = ConversationChange {
            excerpt: candidate.excerpt.clone(),
            title: candidate.title.clone(),
            summary: note.summary.clone(),
            document: note.document.clone(),
            uncertainty: note.uncertainty.clone(),
            target: candidate.target.as_ref().map(|t| Target {
                space: t.space.clone(),
                id: t.id.clone(),
                revision: t.revision,
            }),
            forget: false,
            preference: false,
        };
        let evidence = Evidence {
            session,
            request,
            account: &state.account,
            at_ms: Some(candidate.observed_at_ms),
            offset: source.content.find(&candidate.excerpt),
        };
        let outcome = if supported && source.revision == candidate.source_revision {
            change
                .commit(memory, space.clone(), evidence, max_bytes)
                .await
        } else {
            Err(Error::NotFound)
        };
        candidate.state = match outcome {
            Ok(Some(receipt)) => LearningState::Saved { receipt },
            Ok(None) | Err(Error::RevisionConflict | Error::NotFound) => LearningState::Dismissed {
                reason: "The conversation or note no longer supports this change.".into(),
            },
            Err(err) => return Err(err),
        };
        changed = true;
    }
    if changed {
        return store.save(&state).await;
    }
    Ok(state)
}
