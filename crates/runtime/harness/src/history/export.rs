use crate::{Error, SessionId};
use nanocode_durability_core::StoreError;
use nanocode_gatelog::{
    self as log, Block, ChunkKey, ChunkSink, Content, Entry, GateStore, Head, InputClass, LiveSink,
    Session, ValueKind,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    num::{NonZeroU32, NonZeroUsize},
};

pub trait TextProjection: Send + Sync {
    fn text(&self, block: &Block) -> Option<String>;
}
impl<T: nanocode_gates::Extract> TextProjection for T {
    fn text(&self, block: &Block) -> Option<String> {
        nanocode_gates::Extract::text(self, block)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub session: SessionId,
    pub after: u64,
    pub through: u64,
    pub available: u64,
    pub compacted_before: Option<u64>,
    pub ends_at_turn_boundary: bool,
    pub entries: Vec<Message>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub seq: u64,
    pub entry: usize,
    pub turn: u64,
    pub at_ms: Option<u64>,
    pub content: MessageContent,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
pub enum MessageContent {
    Human { request: String, text: String },
    Assistant { text: String },
    Omitted { kind: String },
}

impl Page {
    pub fn reviewable(&self) -> bool {
        self.ends_at_turn_boundary && self.compacted_before.is_none() && !self.entries.iter().any(|m| {
            matches!(&m.content, MessageContent::Omitted { kind } if kind == "unsupported_human_input" || kind == "non_prompt_input")
        })
    }
}

struct Scan {
    key: u64,
    expected: u64,
    bytes: usize,
    decoded_bytes: usize,
    limit: usize,
    gates: Vec<log::Decoded>,
}
impl LiveSink for Scan {
    fn head(&mut self, _: Head) -> Result<(), StoreError> {
        Ok(())
    }
    fn gate(&mut self, seq: u64, bytes: &[u8]) -> Result<(), StoreError> {
        if seq != self.expected {
            return Err(StoreError::Backend(
                "missing or reordered conversation gate".into(),
            ));
        }
        self.bytes = self
            .bytes
            .checked_add(bytes.len())
            .filter(|n| *n <= self.limit)
            .ok_or_else(|| {
                StoreError::Backend(
                    "conversation page exceeds byte policy; reduce gate window or raise policy"
                        .into(),
                )
            })?;
        let decoded =
            log::decode(self.key, bytes).map_err(|e| StoreError::Backend(e.to_string()))?;
        for entry in &decoded.entries {
            self.decoded_bytes = self
                .decoded_bytes
                .checked_add(entry.payload_len())
                .filter(|n| *n <= self.limit)
                .ok_or_else(|| {
                    StoreError::Backend("decoded conversation exceeds byte policy".into())
                })?;
        }
        if decoded.header.seq != seq {
            return Err(StoreError::Backend(
                "conversation gate identity mismatch".into(),
            ));
        }
        self.expected = seq
            .checked_add(1)
            .ok_or_else(|| StoreError::Backend("conversation sequence overflow".into()))?;
        self.gates.push(decoded);
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    instruction: String,
}

struct Chunks {
    wanted: Vec<ChunkKey>,
    rows: BTreeMap<ChunkKey, Vec<u8>>,
    bytes: usize,
    limit: usize,
}
impl ChunkSink for Chunks {
    fn chunk(&mut self, key: ChunkKey, bytes: &[u8]) -> Result<(), StoreError> {
        if !self.wanted.contains(&key) || self.rows.contains_key(&key) {
            return Err(StoreError::Backend("unexpected conversation chunk".into()));
        }
        self.bytes = self
            .bytes
            .checked_add(bytes.len())
            .filter(|n| *n <= self.limit)
            .ok_or_else(|| StoreError::Backend("conversation chunks exceed byte policy".into()))?;
        self.rows.insert(key, bytes.to_vec());
        Ok(())
    }
}
async fn prompt_bytes(
    gates: &(dyn GateStore + Send + Sync),
    session: &Session,
    gate: &log::Decoded,
    content: &Content,
    limit: usize,
) -> Result<Option<Vec<u8>>, Error> {
    match content {
        Content::Inline(bytes) => Ok(Some(bytes.clone())),
        Content::Chunks { total, chunks } if gate.compressed.is_none() => {
            if *total > limit as u64 {
                return Err(Error::BudgetExceeded {
                    required: usize::try_from(*total).unwrap_or(usize::MAX),
                    allowed: limit,
                });
            }
            let mut keys = BTreeMap::new();
            let mut ordinal = 0u32;
            for entry in &gate.entries {
                if let Some(Content::Chunks { chunks, .. }) = entry.content() {
                    for chunk in chunks {
                        if let std::collections::btree_map::Entry::Vacant(slot) =
                            keys.entry(chunk.hash)
                        {
                            slot.insert(ChunkKey {
                                seq: gate.header.seq,
                                ord: ordinal,
                                hash: chunk.hash,
                            });
                            ordinal = ordinal.checked_add(1).ok_or(Error::InvalidRecord)?;
                        }
                    }
                }
            }
            let mut wanted = Vec::new();
            for chunk in chunks {
                let key = *keys.get(&chunk.hash).ok_or(Error::InvalidRecord)?;
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
            let mut fetched = Chunks {
                wanted: wanted.clone(),
                rows: BTreeMap::new(),
                bytes: 0,
                limit,
            };
            gates.chunks(session, &wanted, &mut fetched).await?;
            if fetched.rows.len() != wanted.len() {
                return Err(Error::NotFound);
            }
            let mut bytes = Vec::new();
            for chunk in chunks {
                let row = log::ChunkRow {
                    hash: chunk.hash,
                    body: fetched
                        .rows
                        .get(keys.get(&chunk.hash).ok_or(Error::InvalidRecord)?)
                        .ok_or(Error::NotFound)?
                        .clone(),
                };
                let plain =
                    log::chunk_body(&row, None).map_err(|e| Error::InvalidInput(e.to_string()))?;
                if plain.len() as u64 != chunk.len
                    || bytes
                        .len()
                        .checked_add(plain.len())
                        .is_none_or(|n| n > limit)
                {
                    return Err(Error::InvalidRecord);
                }
                bytes.extend_from_slice(&plain);
            }
            if bytes.len() as u64 != *total {
                return Err(Error::InvalidRecord);
            }
            Ok(Some(bytes))
        }
        _ => Ok(None),
    }
}

pub async fn read(
    gates: &(dyn GateStore + Send + Sync),
    session: SessionId,
    after: u64,
    gate_limit: NonZeroU32,
    byte_limit: NonZeroUsize,
    projection: &dyn TextProjection,
) -> Result<Page, Error> {
    let key = Session::new(session.as_str());
    let tip = gates.tip(&key).await?.ok_or(Error::NotFound)?;
    if after > tip.head.last {
        return Err(Error::InvalidInput(
            "conversation cursor is ahead of retained history".into(),
        ));
    }
    let start = after.max(tip.head.first() - 1);
    let through = start
        .checked_add(u64::from(gate_limit.get()))
        .ok_or(Error::InvalidRecord)?
        .min(tip.head.last);
    let mut scan = Scan {
        key: key.key(),
        expected: start.checked_add(1).ok_or(Error::InvalidRecord)?,
        bytes: 0,
        decoded_bytes: 0,
        limit: byte_limit.get(),
        gates: vec![],
    };
    if through > start {
        let head = gates.live_range(&key, start, through, &mut scan).await?;
        if head != tip.head
            || scan.expected != through.checked_add(1).ok_or(Error::InvalidRecord)?
        {
            return Err(Error::RevisionConflict);
        }
    }
    let ends_at_turn_boundary = through == start
        || scan.gates.last().is_some_and(|gate| {
            gate.entries
                .iter()
                .any(|entry| matches!(entry, Entry::Close(_)))
        });
    let mut page = Page {
        session,
        after,
        through,
        available: tip.head.last,
        compacted_before: (tip.head.root > after).then_some(tip.head.root),
        ends_at_turn_boundary,
        entries: vec![],
    };
    let mut emitted_bytes = 0usize;
    for gate in scan.gates {
        let mut at_ms = None;
        for entry in &gate.entries {
            if let Entry::Value {
                what: ValueKind::Time,
                bytes,
            } = entry
            {
                let bytes: [u8; 8] = bytes
                    .as_slice()
                    .try_into()
                    .map_err(|_| Error::InvalidRecord)?;
                let time = u64::from_le_bytes(bytes);
                if time > 0 {
                    at_ms = Some(at_ms.map_or(time, |old: u64| old.max(time)));
                }
            }
        }
        for (entry, item) in gate.entries.iter().enumerate() {
            let mut push = |content| -> Result<(), Error> {
                let message = Message {
                    seq: gate.header.seq,
                    entry,
                    turn: gate.header.turn,
                    at_ms,
                    content,
                };
                emitted_bytes = emitted_bytes
                    .checked_add(serde_json::to_vec(&message)?.len())
                    .ok_or(Error::InvalidRecord)?;
                if emitted_bytes > byte_limit.get() {
                    return Err(Error::BudgetExceeded {
                        required: emitted_bytes,
                        allowed: byte_limit.get(),
                    });
                }
                page.entries.push(message);
                Ok(())
            };
            match item {
                Entry::Input {
                    class: InputClass::Prompt,
                    id,
                    content,
                } => {
                    let bytes = prompt_bytes(gates, &key, &gate, content, byte_limit.get()).await?;
                    let result = bytes.and_then(|bytes| {
                        nanocode_gates::unframed(InputClass::Prompt, &bytes)
                            .ok()
                            .filter(|(input, _)| nanocode_gates::prompt_id(&input.turn) == *id)
                            .and_then(|(input, _)| {
                                serde_json::from_str::<Prompt>(input.value.get())
                                    .ok()
                                    .map(|prompt| (input.turn, prompt.instruction))
                            })
                    });
                    match result {
                        Some((request, text)) if !text.trim().is_empty() => {
                            push(MessageContent::Human { request, text })
                        }
                        _ => push(MessageContent::Omitted {
                            kind: "unsupported_human_input".into(),
                        }),
                    }
                }
                Entry::Output { blocks, .. } => {
                    for block in blocks {
                        match block {
                            Block::Text(text) => {
                                push(MessageContent::Assistant { text: text.clone() })
                            }
                            Block::Thinking { .. } | Block::Redacted(_) => {
                                push(MessageContent::Omitted {
                                    kind: "private_reasoning".into(),
                                })
                            }
                            Block::ToolUse { .. } => push(MessageContent::Omitted {
                                kind: "tool_call".into(),
                            }),
                            Block::Native(_) => match projection.text(block) {
                                Some(text) => push(MessageContent::Assistant { text }),
                                None => push(MessageContent::Omitted {
                                    kind: "provider_block".into(),
                                }),
                            },
                            Block::Retrieve(_) => push(MessageContent::Omitted {
                                kind: "provider_reference".into(),
                            }),
                        }?
                    }
                    Ok(())
                }
                Entry::Input { class, .. } => push(MessageContent::Omitted {
                    kind: match class {
                        InputClass::Steer | InputClass::Edit => "unsupported_human_input",
                        InputClass::Harness => "harness_context",
                        InputClass::AgentMessage => "agent_message",
                        InputClass::Prompt => unreachable!(),
                    }
                    .into(),
                }),
                Entry::Result { .. } => push(MessageContent::Omitted {
                    kind: "tool_result".into(),
                }),
                Entry::Summary(_) => push(MessageContent::Omitted {
                    kind: "compaction_summary".into(),
                }),
                _ => Ok(()),
            }?
        }
    }
    if gates.tip(&key).await? != Some(tip) {
        return Err(Error::RevisionConflict);
    }
    let required = serde_json::to_vec(&page)?.len();
    if required > byte_limit.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: byte_limit.get(),
        });
    }
    Ok(page)
}
