use crate::{
    Result,
    desk::{self, Policy},
};
use nanocode::{
    gates::{
        self,
        log::{
            self, ChunkKey, ChunkSink, Content, Entry, GateStore, Head, InputClass, LiveSink,
            Session, ValueKind,
        },
    },
    log_query::{GateLogIndex, QueryBounds, QueryResult, ReadOnlySql, SessionSetup},
};
use nanocode_durability_core::StoreError;
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::{
    AccountId, Error, PrincipalId, RequestId, SessionId, SessionRegistry,
    desk::{Command, DeskStore, HistoryMessage},
    organization::OrganizationStore,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::Arc, time::Duration};

#[derive(Serialize)]
pub(crate) struct ScanResult {
    session: SessionId,
    through_seq: u64,
    available_through_seq: u64,
    compacted_before_seq: Option<u64>,
    messages_seen: usize,
    pub(crate) more_available: bool,
}

#[derive(Default)]
pub(crate) struct Rotation {
    last: Option<SessionId>,
    pending: Option<SessionId>,
}

pub(crate) async fn scan_next(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
    rotation: &mut Rotation,
) -> Result<()> {
    let sessions = sessions(root, policy, sql.clone(), member).await?;
    let selected = rotation
        .pending
        .as_ref()
        .filter(|id| sessions.contains(id))
        .or_else(|| {
            sessions
                .iter()
                .find(|id| rotation.last.as_ref().is_none_or(|last| *id > last))
        })
        .or_else(|| sessions.first())
        .cloned();
    let Some(session) = selected else {
        rotation.pending = None;
        return Ok(());
    };
    let result = scan(root, policy, sql, member, &session).await;
    rotation.last = Some(session.clone());
    rotation.pending = match &result {
        Ok(Some(result)) if result.more_available => Some(session),
        _ => None,
    };
    result.map(|_| ())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlainPrompt {
    instruction: String,
}

fn coverage(after: u64, head: Head) -> Result<Option<(u64, Option<u64>)>> {
    if head.root > head.last || after > head.last {
        return Err("history is older than its saved checkpoint or has an invalid root; restore the correct state directory before importing".into());
    }
    if after == head.last {
        return Ok(None);
    }
    i64::try_from(head.last)
        .map_err(|_| "history sequence exceeds the query engine's supported range")?;
    let compacted = (head.root > after && head.root > 0).then_some(head.root);
    Ok(Some((after.max(head.first().saturating_sub(1)), compacted)))
}

struct GateCount {
    key: u64,
    expected: u64,
    counts: BTreeMap<u64, usize>,
    single: bool,
    decoded: Option<log::Decoded>,
}
impl LiveSink for GateCount {
    fn head(&mut self, _: Head) -> std::result::Result<(), StoreError> {
        Ok(())
    }
    fn gate(&mut self, seq: u64, record: &[u8]) -> std::result::Result<(), StoreError> {
        if seq != self.expected {
            return Err(StoreError::Backend(
                "history has a missing or reordered gate".into(),
            ));
        }
        let decoded =
            log::decode(self.key, record).map_err(|e| StoreError::Backend(e.to_string()))?;
        if decoded.header.seq != seq {
            return Err(StoreError::Backend(
                "history gate identity does not match its position".into(),
            ));
        }
        let count = decoded
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry,
                    Entry::Input {
                        class: InputClass::Prompt,
                        ..
                    }
                )
            })
            .count();
        if count != 0 {
            self.counts.insert(seq, count);
        }
        if self.single {
            self.decoded = Some(decoded);
        }
        self.expected = seq
            .checked_add(1)
            .ok_or_else(|| StoreError::Backend("history gate sequence overflow".into()))?;
        Ok(())
    }
}

async fn access(
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
) -> Result<org_harness::Scope> {
    let directory =
        OrganizationStore::open(sql, policy.scope.clone(), policy.workspace_bytes).await?;
    Ok(directory.load().await?.access(member)?.scope().clone())
}

pub(crate) async fn sessions(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
) -> Result<Vec<SessionId>> {
    if !root.join("operator-runtime").exists() {
        return Ok(vec![]);
    }
    let scope = access(policy, sql.clone(), member).await?;
    let roles = crate::roles::open(sql.clone(), policy).await?;
    let registry = SessionRegistry::open(sql).await?;
    let ids = registry.sessions(&scope, policy.workspace_bytes).await?;
    let mut result = Vec::new();
    for id in ids {
        let binding = registry.load(&scope, &id).await?;
        if crate::roles::is_operator_binding(&roles, &binding).await? {
            result.push(id);
        }
    }
    Ok(result)
}

pub(crate) async fn scan(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
    session: &SessionId,
) -> Result<Option<ScanResult>> {
    if !root.join("operator-runtime").exists() {
        return Err("retained operator history is unavailable".into());
    }
    let scope = access(policy, sql.clone(), member).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let binding = registry.load(&scope, session).await?;
    let roles = crate::roles::open(sql.clone(), policy).await?;
    if !crate::roles::is_operator_binding(&roles, &binding).await? {
        return Err("the selected session is not a recognized foreground operator session; no history was imported".into());
    }
    let desk = DeskStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let state = desk.load().await?;
    if !state.learning_enabled {
        return Ok(None);
    }
    let after = state
        .history
        .get(session)
        .map_or(0, |checkpoint| checkpoint.through_seq);
    let page = nanocode_platform::timeout(
        Duration::from_millis(policy.request_timeout_ms.get()),
        read_page(root, policy, session, after),
    )
    .await
    .map_err(|_| "history read timed out; no checkpoint was advanced")??;
    let Some((available, compacted, through, messages)) = page else {
        return Ok(None);
    };
    let messages_seen = messages.len();
    let command = Command::CaptureHistory {
        session: session.clone(),
        after_seq: after,
        through_seq: through,
        available_through_seq: available,
        compacted_before_seq: compacted,
        messages,
    };
    let saved = nanocode_platform::timeout(
        Duration::from_millis(policy.request_timeout_ms.get()),
        async {
            loop {
                if access(policy, sql.clone(), member).await? != scope {
                    return Err::<
                        Option<org_harness::desk::DeskState>,
                        Box<dyn std::error::Error + Send + Sync>,
                    >(
                        "member access changed; history was not imported".into()
                    );
                }
                let mut latest = desk.load().await?;
                if !latest.learning_enabled {
                    return Ok(None);
                }
                latest.apply(command.clone(), desk::now()?)?;
                match desk.save(&latest).await {
                    Ok(saved) => break Ok(Some(saved)),
                    Err(Error::RevisionConflict) => nanocode_executor::yield_now().await,
                    Err(error) => break Err(error.into()),
                }
            }
        },
    )
    .await??;
    let Some(saved) = saved else {
        return Ok(None);
    };
    Ok(Some(ScanResult {
        session: session.clone(),
        through_seq: through,
        available_through_seq: available,
        compacted_before_seq: saved.history[session].compacted_before_seq,
        messages_seen,
        more_available: through < available,
    }))
}

async fn read_page(
    root: &Path,
    policy: &Policy,
    session: &SessionId,
    after: u64,
) -> Result<Option<(u64, Option<u64>, u64, Vec<HistoryMessage>)>> {
    let gates = gates::home_gates(&root.join("operator-runtime")).await?;
    let gate_session = Session::new(session.as_str());
    let tip = gates
        .tip(&gate_session)
        .await?
        .ok_or("operator session has no committed history; no coverage was recorded")?;
    let Some((start_after, compacted)) = coverage(after, tip.head)? else {
        return Ok(None);
    };
    let mut window = u64::from(policy.memory_page_items.get());
    let index = GateLogIndex::new(gates.clone(), Arc::new(vec![session.as_str().to_owned()]));
    let bounds = QueryBounds {
        max_rows: policy.memory_page_items.get(),
        max_bytes: u32::try_from(policy.request_bytes.get())?,
        statement_timeout: Duration::from_millis(policy.request_timeout_ms.get()),
        ..QueryBounds::default()
    };
    let (through, messages) = loop {
        let through = start_after
            .checked_add(window)
            .ok_or("history window overflow")?
            .min(tip.head.last);
        let mut count = GateCount {
            key: gate_session.key(),
            expected: start_after + 1,
            counts: BTreeMap::new(),
            single: through == start_after + 1,
            decoded: None,
        };
        let read_head = gates
            .live_range(&gate_session, start_after, through, &mut count)
            .await?;
        if read_head != tip.head
            || count.expected != through.checked_add(1).ok_or("history sequence overflow")?
        {
            return Err(
                "history changed or a gate was unavailable; no checkpoint was advanced".into(),
            );
        }
        let after_text = start_after.to_string();
        let through_text = through.to_string();
        let output = index.query(&SessionSetup::default(), bounds,
            "SELECT seq, turn_id, payload, at_ms FROM nanocode_log_events WHERE scope = $1 AND kind = $2 AND status = $3 AND seq > $4 AND seq <= $5 ORDER BY seq ASC",
            &[session.as_str(), "fact_input", "prompt", &after_text, &through_text],
        ).await;
        let projected = match output {
            Ok(output) => projected(output, count.counts, policy.request_bytes.get()),
            Err(error) => Err(error.into()),
        };
        let messages = match projected {
            Ok(messages) => messages,
            Err(_) if !count.single => {
                window = (window / 2).max(1);
                continue;
            }
            Err(projection_error) => {
                let decoded = count.decoded.ok_or("history gate was unavailable")?;
                single_gate(&*gates, &gate_session, decoded, policy).await.map_err(|error| {
                    format!("history projection was incomplete ({projection_error}); direct gate recovery failed ({error}); no checkpoint was advanced")
                })?
            }
        };
        break (through, messages);
    };
    if gates.tip(&gate_session).await? != Some(tip) {
        return Err("history changed while being read; no checkpoint was advanced".into());
    }
    Ok(Some((tip.head.last, compacted, through, messages)))
}

fn projected(
    output: QueryResult,
    mut counts: BTreeMap<u64, usize>,
    max_bytes: usize,
) -> Result<Vec<HistoryMessage>> {
    if output.truncated || serde_json::to_vec(&output)?.len() > max_bytes {
        return Err("history projection exceeds the configured page or byte limit".into());
    }
    let mut messages = Vec::with_capacity(output.rows.len());
    for row in output.rows {
        let [Some(seq), Some(request), Some(payload), Some(at)] = row.as_slice() else {
            return Err("history projection omitted a required field".into());
        };
        let seq: u64 = seq.parse()?;
        let remaining = counts
            .get_mut(&seq)
            .ok_or("history projection did not match the committed gates")?;
        *remaining = remaining
            .checked_sub(1)
            .ok_or("history projection duplicated a prompt")?;
        let prompt: PlainPrompt = serde_json::from_str(payload).map_err(|_| {
            format!(
                "history prompt at sequence {seq} is incomplete or is not a plain operator message"
            )
        })?;
        if prompt.instruction.trim().is_empty() {
            return Err("history contained an empty prompt".into());
        }
        let at: i64 = at.parse()?;
        if at < 0 {
            return Err("history contained an invalid timestamp".into());
        }
        messages.push(HistoryMessage {
            request: RequestId::new(request)?,
            seq,
            at_ms: (at > 0).then_some(at),
            content: prompt.instruction,
        });
    }
    if counts.values().any(|remaining| *remaining != 0) {
        return Err("history projection omitted a committed prompt".into());
    }
    Ok(messages)
}

struct BoundedChunks {
    allowed: BTreeMap<ChunkKey, ()>,
    rows: BTreeMap<ChunkKey, Vec<u8>>,
    bytes: usize,
    max_bytes: usize,
}
impl ChunkSink for BoundedChunks {
    fn chunk(&mut self, key: ChunkKey, body: &[u8]) -> std::result::Result<(), StoreError> {
        if !self.allowed.contains_key(&key) || self.rows.contains_key(&key) {
            return Err(StoreError::Backend(
                "unexpected or duplicate history chunk".into(),
            ));
        }
        self.bytes = self
            .bytes
            .checked_add(body.len())
            .filter(|n| *n <= self.max_bytes)
            .ok_or_else(|| {
                StoreError::Backend("history chunks exceed the configured byte limit".into())
            })?;
        self.rows.insert(key, body.to_vec());
        Ok(())
    }
}

async fn single_gate(
    gates: &(dyn GateStore + Send + Sync),
    session: &Session,
    decoded: log::Decoded,
    policy: &Policy,
) -> Result<Vec<HistoryMessage>> {
    let seq = decoded.header.seq;
    let mut keys = BTreeMap::new();
    let mut ordinal = 0u32;
    for entry in &decoded.entries {
        if let Some(Content::Chunks { chunks, .. }) = entry.content() {
            for chunk in chunks {
                if let std::collections::btree_map::Entry::Vacant(slot) = keys.entry(chunk.hash) {
                    slot.insert(ChunkKey {
                        seq,
                        ord: ordinal,
                        hash: chunk.hash,
                    });
                    ordinal = ordinal
                        .checked_add(1)
                        .ok_or("history chunk ordinal overflow")?;
                }
            }
        }
    }
    let mut wanted = BTreeMap::new();
    let mut total_bytes = 0u64;
    let mut prompts = 0u32;
    for entry in &decoded.entries {
        if let Entry::Input {
            class: InputClass::Prompt,
            content,
            ..
        } = entry
        {
            prompts = prompts
                .checked_add(1)
                .ok_or("history prompt count overflow")?;
            if prompts > policy.memory_page_items.get() {
                return Err("history page exceeds the configured item limit".into());
            }
            let size = content
                .bytes_len()
                .ok_or("history prompt references content outside this gate")?;
            total_bytes = total_bytes
                .checked_add(size)
                .ok_or("history page length overflow")?;
            if total_bytes > u64::try_from(policy.request_bytes.get())? {
                return Err("history prompts exceed the configured byte limit".into());
            }
        }
        if let Entry::Input {
            class: InputClass::Prompt,
            content: Content::Chunks { total, chunks },
            ..
        } = entry
        {
            if decoded.compressed.is_some() {
                return Err("historical compressed chunk gates are not supported".into());
            }
            if *total > u64::try_from(policy.request_bytes.get())? {
                return Err("one prompt exceeds the configured byte limit".into());
            }
            for chunk in chunks {
                wanted.insert(
                    *keys
                        .get(&chunk.hash)
                        .ok_or("history chunk location unavailable")?,
                    (),
                );
            }
        }
    }
    let mut fetched = BoundedChunks {
        allowed: wanted.clone(),
        rows: BTreeMap::new(),
        bytes: 0,
        max_bytes: policy.request_bytes.get(),
    };
    if !wanted.is_empty() {
        let keys: Vec<_> = wanted.keys().copied().collect();
        gates.chunks(session, &keys, &mut fetched).await?;
    }
    if fetched.rows.len() != wanted.len() {
        return Err("one or more history chunks are unavailable in this gate".into());
    }
    let mut timestamp = None;
    for entry in &decoded.entries {
        if let Entry::Value {
            what: ValueKind::Time,
            bytes,
        } = entry
        {
            let raw: [u8; 8] = bytes
                .as_slice()
                .try_into()
                .map_err(|_| "invalid history timestamp")?;
            let at = i64::try_from(u64::from_le_bytes(raw))?;
            if at > 0 {
                timestamp = Some(timestamp.map_or(at, |prior: i64| prior.max(at)));
            }
        }
    }
    let mut messages = Vec::new();
    for entry in decoded.entries {
        let Entry::Input {
            class: InputClass::Prompt,
            id,
            content,
        } = entry
        else {
            continue;
        };
        let bytes = match content {
            Content::Inline(bytes) => bytes,
            Content::Chunks { total, chunks } => {
                let mut bytes = Vec::new();
                for chunk in chunks {
                    let key = keys
                        .get(&chunk.hash)
                        .ok_or("history chunk location unavailable")?;
                    let body = fetched.rows.get(key).ok_or("history chunk unavailable")?;
                    let row = log::ChunkRow {
                        hash: chunk.hash,
                        body: body.clone(),
                    };
                    let plain = log::chunk_body(&row, None)?;
                    if u64::try_from(plain.len())? != chunk.len {
                        return Err("history chunk length mismatch".into());
                    }
                    let new_len = bytes
                        .len()
                        .checked_add(plain.len())
                        .ok_or("history prompt length overflow")?;
                    if new_len > policy.request_bytes.get() {
                        return Err("one prompt exceeds the configured byte limit".into());
                    }
                    bytes.extend_from_slice(&plain);
                }
                if u64::try_from(bytes.len())? != total {
                    return Err("history prompt length mismatch".into());
                }
                bytes
            }
            Content::Same { .. } | Content::Workspace { .. } => {
                return Err("history prompt references content outside this gate".into());
            }
        };
        if bytes.len() > policy.request_bytes.get() {
            return Err("one prompt exceeds the configured byte limit".into());
        }
        let (input, _) = gates::unframed(InputClass::Prompt, &bytes)?;
        if gates::prompt_id(&input.turn) != id {
            return Err("history prompt identity mismatch".into());
        }
        let prompt: PlainPrompt = serde_json::from_str(input.value.get())?;
        if prompt.instruction.trim().is_empty() {
            return Err("history contained an empty prompt".into());
        }
        messages.push(HistoryMessage {
            request: RequestId::new(input.turn)?,
            seq,
            at_ms: timestamp,
            content: prompt.instruction,
        });
    }
    if messages.len() > usize::try_from(policy.memory_page_items.get())?
        || serde_json::to_vec(&messages)?.len() > policy.request_bytes.get()
    {
        return Err("history page exceeds the configured item or byte limit".into());
    }
    Ok(messages)
}

pub fn run(root: &Path, member: &str, session: Option<&str>) -> Result<()> {
    if std::env::var("HISTORY_IMPORT_AUTHORIZE").as_deref()
        != Ok("copy-retained-user-prompts-for-review")
    {
        return Err("set HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review to authorize copying retained user prompts into private review sources".into());
    }
    let policy: Policy = serde_json::from_slice(&std::fs::read(root.join("desk-config.json"))?)?;
    let member = PrincipalId::new(member)?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".desk.lock"))?;
    lock.try_lock()
        .map_err(|_| "stop the desk or operator before importing history")?;
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let sql = Arc::new(Sqlite::exclusive(&root.join("desk.sqlite"), Synchronous::Full)?);
        let result: Result<()> = async {
            if let Some(session) = session {
                let session = SessionId::new(session)?;
                match scan(root, &policy, sql.clone(), &member, &session).await? {
                    Some(result) => println!("{}", serde_json::to_string_pretty(&result)?),
                    None => {
                        let scope = access(&policy, sql.clone(), &member).await?;
                        let desk = DeskStore::open(sql.clone(), scope, AccountId::new("local-imports")?, policy.workspace_bytes).await?;
                        if desk.load().await?.learning_enabled {
                            println!("No new available history was copied; existing checkpoints remain unchanged.");
                        } else {
                            println!("Learning is paused; no history was copied and no checkpoint was advanced.");
                        }
                    },
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&sessions(root, &policy, sql.clone(), &member).await?)?);
            }
            Ok(())
        }.await;
        sql.close().await?;
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_chunk_collector_rejects_unexpected_duplicate_and_oversized_rows() -> Result<()> {
        let allowed = ChunkKey {
            seq: 2,
            ord: 0,
            hash: [7; 32],
        };
        let unexpected = ChunkKey {
            seq: 2,
            ord: 1,
            hash: [8; 32],
        };
        let mut sink = BoundedChunks {
            allowed: BTreeMap::from([(allowed, ())]),
            rows: BTreeMap::new(),
            bytes: 0,
            max_bytes: 3,
        };
        assert!(sink.chunk(unexpected, b"a").is_err());
        assert!(sink.chunk(allowed, b"four").is_err());
        sink.chunk(allowed, b"abc")?;
        assert!(sink.chunk(allowed, b"a").is_err());
        assert_eq!(sink.rows[&allowed], b"abc");
        Ok(())
    }

    #[test]
    fn single_gate_recovers_complete_chunked_input_and_rejects_corrupt_rows() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let session = Session::new("history-test");
                let mut frame = Vec::new();
                log::put_var(&mut frame, 7);
                frame.extend_from_slice(b"request");
                log::put_var(&mut frame, 0);
                log::put_var(&mut frame, 0);
                log::put_var(&mut frame, 2);
                frame.extend_from_slice(b"{}");
                frame.extend_from_slice(br#"{"instruction":"a complete message"}"#);
                let hash = log::hash(&frame);
                let content = Content::Chunks {
                    total: u64::try_from(frame.len())?,
                    chunks: vec![log::ChunkRef {
                        hash,
                        len: u64::try_from(frame.len())?,
                    }],
                };
                let policy = Policy::local()?;
                for corrupt in [false, true] {
                    let store = log::MemoryGates::new();
                    let head = store.claim(&session).await?;
                    let entries = vec![
                        Entry::Value {
                            what: ValueKind::Time,
                            bytes: 123_u64.to_le_bytes().to_vec(),
                        },
                        Entry::Input {
                            class: InputClass::Prompt,
                            id: gates::prompt_id("request"),
                            content: content.clone(),
                        },
                    ];
                    let row = log::ChunkRow {
                        hash,
                        body: if corrupt {
                            b"wrong".to_vec()
                        } else {
                            frame.clone()
                        },
                    };
                    let gate = log::encode(
                        session.key(),
                        log::Header {
                            kind: log::Kind::Effect,
                            epoch: head.epoch,
                            seq: head.next(),
                            turn: 1,
                        },
                        &entries,
                        vec![row],
                        log::Codec::Plain,
                    )?;
                    store
                        .append(&session, head, &gate)
                        .await
                        .map_err(|error| format!("append failed: {error:?}"))?;
                    let decoded = log::decode(session.key(), &gate.bytes)?;
                    let result = single_gate(&store, &session, decoded.clone(), &policy).await;
                    if corrupt {
                        assert!(result.is_err());
                    } else {
                        let messages = result?;
                        assert_eq!(messages.len(), 1);
                        assert_eq!(messages[0].content, "a complete message");
                        assert_eq!(messages[0].request, RequestId::new("request")?);
                        assert_eq!(messages[0].at_ms, Some(123));
                        let mut wrong_id = decoded.clone();
                        if let Entry::Input { id, .. } = &mut wrong_id.entries[1] {
                            *id = [0; log::ID_BYTES];
                        }
                        assert!(
                            single_gate(&store, &session, wrong_id, &policy)
                                .await
                                .is_err()
                        );
                        let mut unknown_time = decoded.clone();
                        unknown_time.entries.remove(0);
                        assert_eq!(
                            single_gate(&store, &session, unknown_time, &policy).await?[0].at_ms,
                            None
                        );
                        let mut compressed = decoded.clone();
                        compressed.compressed = Some(1);
                        assert!(
                            single_gate(&store, &session, compressed, &policy)
                                .await
                                .is_err()
                        );
                        let mut external = decoded.clone();
                        if let Entry::Input { content, .. } = &mut external.entries[1] {
                            *content = Content::Same { seq: 0, entry: 0 };
                        }
                        assert!(
                            single_gate(&store, &session, external, &policy)
                                .await
                                .is_err()
                        );
                        let mut wrong_length = decoded;
                        if let Entry::Input {
                            content: Content::Chunks { total, .. },
                            ..
                        } = &mut wrong_length.entries[1]
                        {
                            *total += 1;
                        }
                        assert!(
                            single_gate(&store, &session, wrong_length, &policy)
                                .await
                                .is_err()
                        );
                    }
                }
                Ok(())
            })
    }

    #[test]
    fn retained_history_marks_possible_compaction_gaps_and_rejects_rewound_logs() -> Result<()> {
        let initial = Head {
            root: 0,
            last: 12,
            ..Head::default()
        };
        assert_eq!(coverage(0, initial)?, Some((0, None)));
        let compacted = Head { root: 8, ..initial };
        assert_eq!(coverage(0, compacted)?, Some((7, Some(8))));
        assert_eq!(coverage(6, compacted)?, Some((7, Some(8))));
        assert_eq!(coverage(10, compacted)?, Some((10, None)));
        assert_eq!(coverage(12, compacted)?, None);
        assert!(coverage(13, compacted).is_err());
        assert!(
            coverage(
                0,
                Head {
                    root: 13,
                    ..initial
                }
            )
            .is_err()
        );
        Ok(())
    }
}
