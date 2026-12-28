mod attachments;
pub mod captures;
pub use attachments::{Attachment, AttachmentStatus};
pub mod hosted;
mod learning;
mod store;
mod types;
pub use learning::{correction_id, inference_id};

pub use store::{RecordStore, clock};
pub use types::*;

use crate::{Error, MemoryId, PrincipalId, RequestId, memory::*};

struct Proposal {
    source: String,
    source_revision: u64,
    excerpt: String,
    title: String,
    summary: String,
    document: String,
    uncertainty: String,
    target: Option<LearningTarget>,
}

impl ScopeRecords {
    pub fn apply(&mut self, command: Command, now: i64) -> Result<(), Error> {
        let reviewer = self.scope.principal().clone();
        self.apply_as(command, &reviewer, now)
    }

    /// Applies a command, recording `reviewer` on shared memory it publishes. A
    /// space records passes the member who reviewed, since the scope names the space.
    pub fn apply_as(
        &mut self,
        command: Command,
        reviewer: &PrincipalId,
        now: i64,
    ) -> Result<(), Error> {
        match command {
            Command::Import { id, title, content } => {
                valid_id(&id)?;
                nonempty(&title)?;
                nonempty(&content)?;
                match self.sources.get_mut(&id) {
                    Some(source) if source.origin.is_some() => {
                        return Err(invalid(
                            "captured user turns cannot be edited as imported documents",
                        ));
                    }
                    Some(source) if source.title == title && source.content == content => {}
                    Some(source) => {
                        source.revision = increment(source.revision)?;
                        source.title = title;
                        source.content = content;
                        source.imported_at_ms = now;
                        for candidate in self.candidates.values_mut().filter(|c| c.source == id) {
                            candidate.current = false;
                        }
                    }
                    None => {
                        self.sources.insert(
                            id.clone(),
                            Source {
                                id,
                                title,
                                content,
                                revision: 1,
                                imported_at_ms: now,
                                origin: None,
                            },
                        );
                    }
                }
            }
            Command::CaptureUserTurn {
                session,
                request,
                content,
            } => {
                if !self.learning_enabled {
                    return Err(invalid("source learning is paused"));
                }
                capture_turn(self, session, request, content, None, now)?;
                self.format = self.format.max(3);
            }
            Command::CaptureHistory {
                session,
                after_seq,
                through_seq,
                available_through_seq,
                compacted_before_seq,
                messages,
            } => {
                if !self.learning_enabled {
                    return Err(invalid("source learning is paused"));
                }
                let previous = self.history.get(&session);
                if previous.map_or(0, |progress| progress.through_seq) != after_seq {
                    return Err(Error::RevisionConflict);
                }
                if through_seq < after_seq
                    || through_seq > available_through_seq
                    || compacted_before_seq
                        .is_some_and(|seq| seq == 0 || seq > available_through_seq)
                {
                    return Err(invalid("invalid history coverage"));
                }
                let mut staged = self.clone();
                let mut last = after_seq;
                for message in messages {
                    if message.seq < last
                        || message.seq <= after_seq
                        || message.seq > through_seq
                        || message.at_ms.is_some_and(|at| at < 0)
                    {
                        return Err(invalid("invalid history message position"));
                    }
                    last = message.seq;
                    capture_turn(
                        &mut staged,
                        session.clone(),
                        message.request,
                        message.content,
                        Some((message.seq, message.at_ms)),
                        now,
                    )?;
                }
                let missing = previous
                    .and_then(|progress| progress.compacted_before_seq)
                    .into_iter()
                    .chain(compacted_before_seq)
                    .max();
                staged.history.insert(
                    session,
                    HistoryCheckpoint {
                        through_seq,
                        available_through_seq,
                        compacted_before_seq: missing,
                        scanned_at_ms: now,
                    },
                );
                staged.format = staged.format.max(4);
                *self = staged;
            }
            Command::RemoveSource { id } => {
                if self
                    .candidates
                    .values()
                    .any(|c| c.source == id && matches!(c.state, LearningState::Writing { .. }))
                {
                    return Err(invalid(
                        "finish the pending memory write before removing this source",
                    ));
                }
                self.sources.remove(&id).ok_or(Error::NotFound)?;
                if let Some(receipt) = &mut self.last_sweep {
                    receipt.coverage.remove(&id);
                    receipt.source_revisions.remove(&id);
                }
                self.candidates.retain(|_, c| c.source != id);
                self.attention.retain(|_, a| !matches!(&a.origin, AttentionOrigin::Source { source, .. } if source == &id));
            }
            Command::Settings {
                learning_enabled,
                attention_enabled,
            } => {
                if self.learning_enabled && !learning_enabled {
                    self.learning_epoch = increment(self.learning_epoch)?;
                }
                self.learning_enabled = learning_enabled;
                if self.attention_enabled && !attention_enabled {
                    self.attention_epoch = increment(self.attention_epoch)?;
                }
                self.attention_enabled = attention_enabled;
            }
            Command::ProposeInference {
                source,
                source_revision,
                excerpt,
                title,
                summary,
                document,
                uncertainty,
            } => {
                self.propose(Proposal {
                    source,
                    source_revision,
                    excerpt,
                    title,
                    summary,
                    document,
                    uncertainty,
                    target: None,
                })?;
            }
            Command::ProposeCorrection {
                source,
                source_revision,
                excerpt,
                title,
                summary,
                document,
                uncertainty,
                target,
            } => {
                self.propose(Proposal {
                    source,
                    source_revision,
                    excerpt,
                    title,
                    summary,
                    document,
                    uncertainty,
                    target: Some(target),
                })?;
            }
            Command::BeginMemoryReview {
                source,
                source_revision,
                attempt,
            } => {
                if !self.learning_enabled {
                    return Err(invalid("source learning is paused"));
                }
                nonempty(&attempt)?;
                let current = self.sources.get(&source).ok_or(Error::NotFound)?;
                if current.revision != source_revision {
                    return Err(Error::RevisionConflict);
                }
                if self.reviews.get(&source).is_some_and(|review| {
                    !matches!(review.status, MemoryReviewStatus::Completed { .. })
                }) {
                    return Err(invalid(
                        "an unfinished review requires inspection before retrying",
                    ));
                }
                self.reviews.insert(
                    source,
                    MemoryReview {
                        source_revision,
                        attempt,
                        started_at_ms: now,
                        status: MemoryReviewStatus::Running,
                    },
                );
                self.format = self.format.max(3);
            }
            Command::FinishMemoryReview {
                source,
                attempt,
                proposal_calls,
            } => {
                if !self.learning_enabled {
                    return Err(invalid("source learning is paused"));
                }
                let review = self.reviews.get_mut(&source).ok_or(Error::NotFound)?;
                if review.attempt != attempt
                    || !matches!(review.status, MemoryReviewStatus::Running)
                {
                    return Err(Error::RevisionConflict);
                }
                if self
                    .sources
                    .get(&source)
                    .is_none_or(|current| current.revision != review.source_revision)
                {
                    return Err(Error::RevisionConflict);
                }
                review.status = MemoryReviewStatus::Completed {
                    finished_at_ms: now,
                    proposal_calls,
                };
            }
            Command::InterruptMemoryReview {
                source,
                attempt,
                reason,
            } => {
                nonempty(&reason)?;
                let review = self.reviews.get_mut(&source).ok_or(Error::NotFound)?;
                if review.attempt != attempt
                    || !matches!(review.status, MemoryReviewStatus::Running)
                {
                    return Err(Error::RevisionConflict);
                }
                review.status = MemoryReviewStatus::Incomplete {
                    finished_at_ms: now,
                    reason,
                };
            }
            Command::ResetMemoryReview { source } => {
                let review = self.reviews.get(&source).ok_or(Error::NotFound)?;
                if !matches!(review.status, MemoryReviewStatus::Incomplete { .. }) {
                    return Err(invalid(
                        "only an interrupted review can be explicitly retried",
                    ));
                }
                self.reviews.remove(&source);
            }
            Command::DismissLearning { id, reason } => {
                nonempty(&reason)?;
                let candidate = self.candidates.get_mut(&id).ok_or(Error::NotFound)?;
                if !matches!(candidate.state, LearningState::Proposed) {
                    return Err(invalid("only a proposed note can be dismissed"));
                }
                candidate.state = LearningState::Dismissed { reason };
            }
            Command::AcceptLearning {
                id,
                title,
                summary,
                document,
            } => {
                let candidate = self.candidates.get_mut(&id).ok_or(Error::NotFound)?;
                if !matches!(candidate.state, LearningState::Proposed)
                    || !candidate.current
                    || candidate.target.is_some()
                {
                    return Err(invalid("refresh and review the current proposed note"));
                }
                let source_prefix = match self
                    .sources
                    .get(&candidate.source)
                    .and_then(|source| source.origin.as_ref())
                {
                    Some(_) => "user-turn",
                    None => "import",
                };
                let sources = vec![SourceReference {
                    account: self.account.clone(),
                    reference: format!(
                        "{source_prefix}:{}@{}#{}",
                        candidate.source, candidate.source_revision, candidate.id
                    ),
                    observed_at_ms: source_observed_at(
                        self.sources.get(&candidate.source),
                        candidate.observed_at_ms,
                    ),
                }];
                let provenance = if let Some(inference) = &candidate.inference {
                    Provenance::Inference {
                        sources,
                        uncertainty: format!(
                            "Model-proposed interpretation, reviewed and possibly edited by the member; not independently verified. {}",
                            inference.uncertainty
                        ),
                    }
                } else if document == candidate.excerpt {
                    Provenance::SourceObservation { sources }
                } else {
                    Provenance::Inference { sources, uncertainty: "Human-edited interpretation of an imported document; not independently verified.".into() }
                };
                let note = Note {
                    title,
                    summary,
                    document,
                    kind: if candidate.inference.is_some() {
                        MemoryKind::Observation
                    } else {
                        MemoryKind::Reference
                    },
                    provenance,
                };
                note.validate()?;
                candidate.state = LearningState::Writing {
                    mutation: MemoryMutation {
                        space: MemoryScope::personal(&self.scope),
                        id: MemoryId::new(format!("learn-{}", candidate.id))?,
                        expected: None,
                        request: RequestId::new(format!("learn-{}", candidate.id))?,
                        at_ms: now,
                        replacement: NoteState::Active { note },
                    },
                };
            }
            Command::AcceptSharedLearning {
                id,
                title,
                summary,
                document,
                audience,
                evidence,
                uncertainty,
            } => {
                let candidate = self.candidates.get_mut(&id).ok_or(Error::NotFound)?;
                if !matches!(candidate.state, LearningState::Proposed)
                    || !candidate.current
                    || candidate.target.is_some()
                {
                    return Err(invalid("refresh and review the current proposed note"));
                }
                nonempty(&document)?;
                nonempty(&uncertainty)?;
                let request = RequestId::new(format!("learn-{}", candidate.id))?;
                let note = Note {
                    title,
                    summary,
                    document,
                    kind: if candidate.inference.is_some() {
                        MemoryKind::Observation
                    } else {
                        MemoryKind::Reference
                    },
                    provenance: Provenance::MemberReview {
                        principal: reviewer.clone(),
                        request: request.clone(),
                        evidence,
                        uncertainty: if candidate.inference.is_some() {
                            format!(
                                "Model-proposed interpretation, reviewed and possibly edited by the member; not independently verified. {uncertainty}"
                            )
                        } else {
                            uncertainty
                        },
                    },
                };
                note.validate()?;
                candidate.state = LearningState::Writing {
                    mutation: MemoryMutation {
                        space: audience.resolve(&self.scope)?,
                        id: MemoryId::new(format!("learn-{}", candidate.id))?,
                        expected: None,
                        request,
                        at_ms: now,
                        replacement: NoteState::Active { note },
                    },
                };
                self.format = self.format.max(2);
            }
            Command::AcceptCorrection {
                id,
                title,
                summary,
                document,
                evidence,
                uncertainty,
            } => {
                nonempty(&document)?;
                nonempty(&uncertainty)?;
                let candidate = self.candidates.get_mut(&id).ok_or(Error::NotFound)?;
                if !matches!(candidate.state, LearningState::Proposed) || !candidate.current {
                    return Err(invalid(
                        "refresh and review the current proposed correction",
                    ));
                }
                let target = candidate.target.as_ref().ok_or(Error::InvalidRecord)?;
                let inference = candidate.inference.as_ref().ok_or(Error::InvalidRecord)?;
                let request = RequestId::new(format!("learn-{}", candidate.id))?;
                let source_prefix = match self
                    .sources
                    .get(&candidate.source)
                    .and_then(|source| source.origin.as_ref())
                {
                    Some(_) => "user-turn",
                    None => "import",
                };
                let provenance = if target.space == MemoryScope::personal(&self.scope) {
                    Provenance::Inference {
                        sources: vec![SourceReference {
                            account: self.account.clone(),
                            reference: format!(
                                "{source_prefix}:{}@{}#{}",
                                candidate.source, candidate.source_revision, candidate.id
                            ),
                            observed_at_ms: source_observed_at(
                                self.sources.get(&candidate.source),
                                candidate.observed_at_ms,
                            ),
                        }],
                        uncertainty: format!(
                            "Model-proposed interpretation, reviewed and possibly edited by the member; not independently verified. Reviewer: {uncertainty}. Proposal: {}",
                            inference.uncertainty
                        ),
                    }
                } else {
                    Provenance::MemberReview {
                        principal: reviewer.clone(),
                        request: request.clone(),
                        evidence,
                        uncertainty: format!(
                            "Model-proposed interpretation, reviewed and possibly edited by the member; not independently verified. Reviewer: {uncertainty}"
                        ),
                    }
                };
                let note = Note {
                    title,
                    summary,
                    document,
                    kind: target.kind.clone(),
                    provenance,
                };
                note.validate()?;
                candidate.state = LearningState::Writing {
                    mutation: MemoryMutation {
                        space: target.space.clone(),
                        id: target.id.clone(),
                        expected: Some(target.revision),
                        request,
                        at_ms: now,
                        replacement: NoteState::Active { note },
                    },
                };
            }
            Command::AddReminder {
                id,
                title,
                due_at_ms,
            } => {
                valid_id(&id)?;
                nonempty(&title)?;
                if self.attention.contains_key(&id) {
                    return Err(Error::RevisionConflict);
                }
                self.attention.insert(
                    id.clone(),
                    AttentionItem {
                        id,
                        title,
                        origin: AttentionOrigin::Reminder,
                        created_at_ms: now,
                        due_at_ms: Some(due_at_ms),
                        state: AttentionState::Open,
                    },
                );
            }
            Command::Attention { id, decision } => {
                let item = self.attention.get_mut(&id).ok_or(Error::NotFound)?;
                if matches!(item.state, AttentionState::Withdrawn) {
                    return Err(invalid("source no longer contains this open task"));
                }
                item.state = match decision {
                    AttentionDecision::Snooze { until_ms } => {
                        if until_ms <= now {
                            return Err(invalid("snooze must end in the future"));
                        }
                        AttentionState::Snoozed { until_ms }
                    }
                    AttentionDecision::Dismiss { reason } => {
                        nonempty(&reason)?;
                        AttentionState::Dismissed { reason }
                    }
                    AttentionDecision::Resolve => AttentionState::Resolved,
                    AttentionDecision::Reopen => AttentionState::Open,
                };
            }
            Command::Endorse {
                action,
                revision,
                digest,
            } => {
                crate::ActionId::new(&action)?;
                nonempty(&digest)?;
                self.endorsements.insert(
                    action,
                    Endorsement {
                        revision,
                        digest,
                        reviewed_at_ms: now,
                    },
                );
            }
        }
        Ok(())
    }

    fn propose(&mut self, proposal: Proposal) -> Result<(), Error> {
        let Proposal {
            source,
            source_revision,
            excerpt,
            title,
            summary,
            document,
            uncertainty,
            target,
        } = proposal;
        if !self.learning_enabled {
            return Err(invalid("source learning is paused"));
        }
        for text in [&excerpt, &title, &summary, &document, &uncertainty] {
            nonempty(text)?;
        }
        let original = self.sources.get(&source).ok_or(Error::NotFound)?;
        if original.revision != source_revision {
            return Err(Error::RevisionConflict);
        }
        if !original.content.contains(&excerpt) {
            return Err(invalid(
                "the evidence is not an exact excerpt of this source",
            ));
        }
        let observed_at_ms = source_observed_at(Some(original), original.imported_at_ms)
            .unwrap_or(original.imported_at_ms);
        let id = match &target {
            Some(target) => {
                learning::correction_id(&self.scope, &source, &excerpt, &document, target)?
            }
            None => learning::inference_id(&source, &excerpt, &document)?,
        };
        if let Some(candidate) = self.candidates.get_mut(&id) {
            if candidate.source != source
                || candidate.excerpt != excerpt
                || candidate.target != target
                || candidate.inference.as_ref().map(|i| &i.document) != Some(&document)
            {
                return Err(Error::InvalidRecord);
            }
            if matches!(candidate.state, LearningState::Proposed) {
                candidate.source_revision = source_revision;
                candidate.observed_at_ms = observed_at_ms;
                candidate.current = true;
            }
        } else {
            let format = if target.is_some() { 3 } else { 2 };
            self.candidates.insert(
                id.clone(),
                LearningCandidate {
                    id,
                    source,
                    source_revision,
                    title,
                    excerpt,
                    observed_at_ms,
                    current: true,
                    inference: Some(LearningInference {
                        summary,
                        document,
                        uncertainty,
                    }),
                    target,
                    state: LearningState::Proposed,
                },
            );
            self.format = self.format.max(format);
        }
        Ok(())
    }

    pub fn sweep(&mut self, now: i64) -> Result<(), Error> {
        learning::sweep(self, now)
    }
}

fn source_observed_at(source: Option<&Source>, fallback: i64) -> Option<i64> {
    match source.and_then(|source| source.origin.as_ref()) {
        Some(SourceOrigin::HistoricalUserTurn { at_ms, .. }) => *at_ms,
        _ => Some(fallback),
    }
}

fn capture_turn(
    state: &mut ScopeRecords,
    session: crate::SessionId,
    request: RequestId,
    content: String,
    history: Option<(u64, Option<i64>)>,
    now: i64,
) -> Result<(), Error> {
    nonempty(&content)?;
    let id = format!("turn-{}", request.as_str());
    valid_id(&id)?;
    if let Some(source) = state.sources.get(&id) {
        let same_turn = match &source.origin {
            Some(SourceOrigin::UserTurn {
                session: s,
                request: r,
            })
            | Some(SourceOrigin::HistoricalUserTurn {
                session: s,
                request: r,
                ..
            }) => s == &session && r == &request,
            None => false,
        };
        return if same_turn && source.content == content {
            Ok(())
        } else {
            Err(Error::RequestConflict)
        };
    }
    let (title, origin) = match history {
        Some((seq, at_ms)) => (
            "Historical user message",
            SourceOrigin::HistoricalUserTurn {
                session,
                request,
                seq,
                at_ms,
            },
        ),
        None => (
            "Captured user message",
            SourceOrigin::UserTurn { session, request },
        ),
    };
    state.sources.insert(
        id.clone(),
        Source {
            id,
            title: title.into(),
            content,
            revision: 1,
            imported_at_ms: now,
            origin: Some(origin),
        },
    );
    Ok(())
}

fn valid_id(value: &str) -> Result<(), Error> {
    MemoryId::new(value).map(|_| ())
}
fn nonempty(value: &str) -> Result<(), Error> {
    if value.trim().is_empty() {
        Err(invalid("text must not be empty"))
    } else {
        Ok(())
    }
}
fn invalid(value: &str) -> Error {
    Error::InvalidInput(value.into())
}
fn increment(value: u64) -> Result<u64, Error> {
    value
        .checked_add(1)
        .ok_or_else(|| invalid("revision overflow"))
}
