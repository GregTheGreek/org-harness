use super::*;
use crate::{
    AccountId,
    memory::{ComparisonIndex, MemoryRecord, MemoryScope},
};
use nanocode_gatelog::{GateStore, Session};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Group {
    Source {
        coordinator: SessionId,
    },
    Coordinator {
        sources: Vec<SessionId>,
        last: Option<Summary>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum Summary {
    Compared {
        at_ms: u64,
        groups: usize,
        conflicts: usize,
        stale: usize,
    },
    Incomplete {
        at_ms: u64,
        unavailable: Option<SessionId>,
    },
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    coordinator: SessionId,
    session: SessionId,
    scope: Scope,
    account: AccountId,
    expected: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    patterns: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proof: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    session: SessionId,
    cursor: u64,
    revision: u64,
    candidates: Vec<Candidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signals: Option<patterns::Signals>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    session: SessionId,
    id: String,
    request: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    change: Option<Change>,
    at_ms: Option<u64>,
    draft: Draft,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    snapshots: Vec<Snapshot>,
    notes: Vec<MemoryRecord>,
}

#[derive(Serialize)]
struct Concept {
    space: MemoryScope,
    id: crate::MemoryId,
    candidates: Vec<Candidate>,
}

pub(super) fn configure(
    state: &mut State,
    revision: u64,
    sources: Vec<SessionId>,
) -> Result<(), Error> {
    if state.revision != revision || !matches!(state.phase, Phase::Scheduled { .. }) {
        return Err(Error::RevisionConflict);
    }
    if sources.is_empty()
        || sources.contains(state.binding.session())
        || sources.iter().collect::<BTreeSet<_>>().len() != sources.len()
    {
        return Err(invalid(
            "provide unique peer sessions without the coordinator",
        ));
    }
    state.group = Some(Group::Coordinator {
        sources,
        last: None,
    });
    Ok(())
}

fn request(state: &State, session: &SessionId, expected: Option<u64>) -> Request {
    Request {
        coordinator: state.binding.session().clone(),
        session: session.clone(),
        scope: state.binding.context().scope().clone(),
        account: state.binding.context().read_account().clone(),
        expected,
        patterns: state.enrollment.as_ref().map(|_| true),
        proof: None,
    }
}

pub(super) fn start(state: &mut State, now: u64) -> Result<Option<Value>, Error> {
    let Some(Group::Coordinator { sources, .. }) = &state.group else {
        return Ok(None);
    };
    let Phase::Scheduled {
        policy,
        due_ms,
        waiting,
    } = &state.phase
    else {
        return Ok(None);
    };
    if matches!(waiting, Some(Waiting::ConversationStillRunning)) {
        return Ok(None);
    }
    let requests: Vec<_> = sources.iter().map(|id| request(state, id, None)).collect();
    let attempt = nanocode_platform::uuid_v7().to_string();
    let deadline_ms = deadline(now, policy.timeout_ms)?;
    state.phase = Phase::Comparing {
        policy: policy.clone(),
        due_ms: *due_ms,
        attempt: attempt.clone(),
        deadline_ms,
    };
    Ok(Some(json!({"attempt":attempt,"requests":requests})))
}

async fn snapshot(state: &State, sql: Arc<dyn Sql + Send + Sync>) -> Result<Snapshot, Error> {
    let session = state.binding.session();
    let gates = SqlGates::sole(sql).await?;
    let head = gates
        .tip(&Session::new(session.as_str()))
        .await?
        .ok_or(Error::NotFound)?
        .head;
    if head.last != state.cursor || state.cursor == 0 {
        return Err(Error::RevisionConflict);
    }
    let mut candidates = vec![];
    for proposal in &state.pending {
        if proposal.draft.correction.is_none()
            || matches!(proposal.publication, Publication::Saved { .. })
        {
            continue;
        }
        if proposal.source_session != *session
            || proposal.draft.seq <= head.root
            || proposal.draft.seq > state.cursor
            || matches!(proposal.publication, Publication::Writing { .. })
        {
            return Err(Error::RevisionConflict);
        }
        candidates.push(Candidate {
            session: session.clone(),
            id: proposal.id.clone(),
            request: proposal.request.clone(),
            change: proposal.change.clone(),
            at_ms: proposal.at_ms,
            draft: proposal.draft.clone(),
        });
    }
    Ok(Snapshot {
        session: session.clone(),
        cursor: state.cursor,
        revision: state.revision,
        candidates,
        signals: None,
    })
}

pub(super) async fn evidence(
    state: &State,
    sql: Arc<dyn Sql + Send + Sync>,
    read: Request,
    bytes: NonZeroUsize,
    projection: &dyn export::TextProjection,
) -> Result<Value, Error> {
    if state.binding.session() != &read.session
        || state.binding.context().scope() != &read.scope
        || state.binding.context().read_account() != &read.account
        || !matches!(&state.group, Some(Group::Source{coordinator}) if *coordinator==read.coordinator)
        || !matches!(state.phase, Phase::Scheduled { .. })
    {
        return Err(Error::AccessDenied);
    }
    let mut snapshot = snapshot(state, sql.clone()).await?;
    if read.patterns == Some(true) {
        let source = patterns::signals(state, sql, bytes, projection).await?;
        if let Some(expected) = read.proof {
            if source.key()? != expected {
                return Err(Error::RevisionConflict);
            }
            return Ok(json!({"current":true}));
        }
        snapshot.signals = Some(source);
    }
    if let Some(revision) = read.expected {
        if revision != snapshot.revision {
            return Err(Error::RevisionConflict);
        }
        return Ok(json!({"current":true}));
    }
    Ok(serde_json::to_value(snapshot)?)
}

fn owner<'a>(state: &'a State, attempt: &str, now: u64) -> Result<&'a [SessionId], Error> {
    match (&state.group, &state.phase) {
        (
            Some(Group::Coordinator { sources, .. }),
            Phase::Comparing {
                attempt: active,
                deadline_ms,
                ..
            },
        ) if active == attempt && now < *deadline_ms => Ok(sources),
        _ => Err(Error::RevisionConflict),
    }
}

struct Batch {
    concepts: Vec<Concept>,
    coverage: Vec<Value>,
    confirm: Vec<Request>,
}

async fn batch(
    state: &State,
    sql: Arc<dyn Sql + Send + Sync>,
    attempt: &str,
    snapshots: Vec<Snapshot>,
) -> Result<Batch, Error> {
    let sources = owner(state, attempt, nanocode_platform::unix_millis())?;
    if snapshots.len() != sources.len() {
        return Err(Error::RevisionConflict);
    }
    let mut confirm = vec![];
    for (id, source) in sources.iter().zip(&snapshots) {
        if source.session != *id || source.cursor == 0 {
            return Err(Error::RevisionConflict);
        }
        confirm.push(request(state, id, Some(source.revision)));
    }
    let mut concepts: Vec<Concept> = vec![];
    let mut by_target = BTreeMap::new();
    let mut coverage = vec![];
    for page in std::iter::once(snapshot(state, sql).await?).chain(snapshots) {
        coverage
            .push(json!({"session":page.session,"cursor":page.cursor,"revision":page.revision}));
        for item in page.candidates {
            if item.session != page.session || item.draft.seq > page.cursor {
                return Err(Error::InvalidRecord);
            }
            let target = &item
                .draft
                .correction
                .as_ref()
                .ok_or(Error::InvalidRecord)?
                .target;
            let key = (target.space.clone(), target.id.clone());
            let position = by_target.entry(key).or_insert_with(|| {
                concepts.push(Concept {
                    space: target.space.clone(),
                    id: target.id.clone(),
                    candidates: vec![],
                });
                concepts.len() - 1
            });
            concepts[*position].candidates.push(item);
        }
    }
    Ok(Batch {
        concepts,
        coverage,
        confirm,
    })
}

pub(super) async fn plan(
    state: &State,
    sql: Arc<dyn Sql + Send + Sync>,
    attempt: &str,
    snapshots: Vec<Snapshot>,
) -> Result<Value, Error> {
    let batch = batch(state, sql, attempt, snapshots).await?;
    let reads: Vec<_> = batch
        .concepts
        .into_iter()
        .map(|c| {
            publication_request(
                state,
                Operation::Inspect {
                    space: c.space,
                    id: c.id,
                },
            )
        })
        .collect();
    let binding = &state.binding;
    let index=state.enrollment.as_ref().map(|_|json!({"op":"session","scope":binding.context().scope(),"session":binding.session(),"command":{"op":"review_index","binding":binding}}));
    Ok(json!({"reads":reads,"confirm":batch.confirm,"index":index}))
}

pub(super) async fn finish(
    state: &mut State,
    sql: Arc<dyn Sql + Send + Sync>,
    attempt: &str,
    result: Option<Comparison>,
    unavailable: Option<SessionId>,
    now: u64,
) -> Result<Option<Value>, Error> {
    let sources = owner(state, attempt, now)?;
    if unavailable
        .as_ref()
        .is_some_and(|id| result.is_some() || !sources.contains(id))
    {
        return Err(Error::InvalidRecord);
    }
    let (summary, detail) = if let Some(result) = result {
        let batch = batch(state, sql, attempt, result.snapshots).await?;
        if batch.concepts.len() != result.notes.len() {
            return Err(Error::RevisionConflict);
        }
        let mut groups = vec![];
        let mut conflicts = 0;
        let mut stale = 0;
        let mut index = ComparisonIndex::default();
        for (mut concept, current) in batch.concepts.into_iter().zip(&result.notes) {
            if concept.id != current.id || concept.space != current.space {
                return Err(Error::RevisionConflict);
            }
            let note = current.note()?;
            concept.candidates.sort_by_key(|c| c.at_ms);
            let mut changed = false;
            for candidate in &concept.candidates {
                let target = &candidate
                    .draft
                    .correction
                    .as_ref()
                    .ok_or(Error::InvalidRecord)?
                    .target;
                changed |= target.revision != current.revision || target.kind != note.kind;
            }
            let competing = concept.candidates.windows(2).any(|pair| {
                let a = &pair[0].draft;
                let b = &pair[1].draft;
                a.title != b.title || a.summary != b.summary || a.document != b.document
            });
            conflicts += usize::from(competing);
            stale += usize::from(changed);
            let mut group = json!({"current":current,"competing":competing,"stale":changed,"candidates":concept.candidates});
            let peers = index.observe(current)?;
            if let Some(related) = peers.related {
                group["related"] = json!(related);
            }
            if !peers.additional.is_empty() {
                group["additional_relations"] = json!(peers.additional);
            }
            let matching = concept
                .candidates
                .iter()
                .filter(|c| note.same_text(&c.draft.document))
                .map(|c| json!({"session":c.session,"id":c.id}))
                .collect::<Vec<_>>();
            if !matching.is_empty() {
                group["matches_current_body"] = json!(matching);
            }
            groups.push(group);
        }
        (
            Summary::Compared {
                at_ms: now,
                groups: groups.len(),
                conflicts,
                stale,
            },
            Some(json!({"coverage":batch.coverage,"groups":groups})),
        )
    } else {
        (
            Summary::Incomplete {
                at_ms: now,
                unavailable,
            },
            None,
        )
    };
    let Some(Group::Coordinator { last, .. }) = &mut state.group else {
        return Err(Error::RevisionConflict);
    };
    let Phase::Comparing { policy, due_ms, .. } = &state.phase else {
        return Err(Error::RevisionConflict);
    };
    *last = Some(summary);
    state.phase = Phase::Scheduled {
        policy: policy.clone(),
        due_ms: *due_ms,
        waiting: None,
    };
    Ok(detail)
}

pub(super) async fn patterns(
    state: &mut State,
    sql: Arc<dyn Sql + Send + Sync>,
    bytes: NonZeroUsize,
    projection: &dyn export::TextProjection,
    attempt: &str,
    snapshots: &[Snapshot],
    step: patterns::Step,
) -> Result<Value, Error> {
    let now = nanocode_platform::unix_millis();
    let peers = owner(state, attempt, now)?;
    if peers.len() != snapshots.len() {
        return Err(Error::RevisionConflict);
    }
    let own = patterns::signals(state, sql, bytes, projection).await?;
    let mut windows = vec![&own];
    let mut reads = vec![];
    for (id, snapshot) in peers.iter().zip(snapshots) {
        let signal = snapshot.signals.as_ref().ok_or(Error::AccessDenied)?;
        if id != &signal.session || id != &snapshot.session {
            return Err(Error::BindingConflict);
        }
        let mut check = request(state, id, None);
        check.proof = Some(signal.key()?);
        reads.push(check);
        windows.push(signal);
    }
    match step {
        patterns::Step::Start { index } => patterns::start(state, attempt, &windows, &index, now),
        patterns::Step::Check { index } => {
            patterns::validate(state, attempt, &windows, &index)?;
            Ok(json!({"current":true}))
        }
        patterns::Step::Finish { index, answer } => {
            patterns::finish(state, attempt, &windows, reads, &answer, &index)?;
            Ok(json!({}))
        }
    }
}
