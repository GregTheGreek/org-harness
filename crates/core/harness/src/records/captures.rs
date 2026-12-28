use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DEFAULT_PAGE: usize = 50;
const MAX_PAGE: usize = 100;
const DEFAULT_HOURS: u32 = 24;
const MAX_HOURS: u32 = 168;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Context,
    FollowUp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    kind: Kind,
    entry: String,
    created_at_ms: i64,
    handled: Option<Receipt>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum Receipt {
    Context { at_ms: i64 },
    Attention { at_ms: i64, item: String },
    Dismissed { at_ms: i64 },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Submit {
        id: RequestId,
        kind: Kind,
        entry: String,
    },
    Recent(Recent),
    Pending {
        limit: Option<usize>,
    },
    Handle {
        ids: Vec<RequestId>,
        disposition: Disposition,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Process,
    Dismiss,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recent {
    pub within_hours: Option<u32>,
    pub limit: Option<usize>,
}

impl Recent {
    pub fn bounded(mut self, page: std::num::NonZeroU32) -> Result<Self, Error> {
        let allowed = MAX_PAGE.min(page.get() as usize);
        if self.limit.is_some_and(|n| n > allowed) {
            return Err(Error::InvalidInput(format!(
                "request at most {allowed} captures"
            )));
        }
        self.limit = Some(self.limit.unwrap_or(DEFAULT_PAGE.min(allowed)));
        Ok(self)
    }
}

fn limit(value: Option<usize>) -> Result<usize, Error> {
    let size = value.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&size) {
        return Err(invalid("capture batch must contain 1 to 100 entries"));
    }
    Ok(size)
}

fn item_id(id: &RequestId) -> String {
    format!(
        "capture-{}",
        nanocode_digest::blake3(id.as_str().as_bytes()).to_hex()
    )
}

impl ScopeRecords {
    pub fn pending_captures(&self) -> usize {
        self.captures
            .values()
            .filter(|c| c.handled.is_none())
            .count()
    }

    pub fn recent_captures(&self, query: Recent, now: i64) -> Result<Value, Error> {
        let hours = query.within_hours.unwrap_or(DEFAULT_HOURS);
        if !(1..=MAX_HOURS).contains(&hours) {
            return Err(invalid("capture lookback must be 1 to 168 hours"));
        }
        let start = now
            .checked_sub(i64::from(hours) * 3_600_000)
            .ok_or(Error::InvalidRecord)?;
        self.capture_page(query.limit, Some(start..=now))
    }

    fn capture_page(
        &self,
        size: Option<usize>,
        window: Option<std::ops::RangeInclusive<i64>>,
    ) -> Result<Value, Error> {
        let size = limit(size)?;
        let mut selected = self
            .captures
            .iter()
            .filter(|(_, c)| match &window {
                Some(range) => range.contains(&c.created_at_ms),
                None => c.handled.is_none(),
            })
            .collect::<Vec<_>>();
        selected.sort_by_key(|(id, c)| (c.created_at_ms, *id));
        if window.is_some() {
            selected.reverse();
        }
        let count = selected.len();
        let entries = selected.into_iter().take(size).map(|(id,c)| {
            json!({"id":id,"kind":c.kind,"entry":c.entry,"created_at_ms":c.created_at_ms})
        }).collect::<Vec<_>>();
        Ok(json!({"entries":entries,"total":count,"more":count>size}))
    }

    fn handle_captures(
        &mut self,
        ids: &[RequestId],
        disposition: Disposition,
        now: i64,
    ) -> Result<usize, Error> {
        if ids.iter().any(|id| !self.captures.contains_key(id)) {
            return Err(Error::NotFound);
        }
        let mut count = 0;
        for id in ids {
            let capture = self.captures.get_mut(id).ok_or(Error::NotFound)?;
            if capture.handled.is_some() {
                continue;
            }
            capture.handled = Some(match (&disposition, capture.kind) {
                (Disposition::Dismiss, _) => Receipt::Dismissed { at_ms: now },
                (Disposition::Process, Kind::Context) => Receipt::Context { at_ms: now },
                (Disposition::Process, Kind::FollowUp) => {
                    let item = item_id(id);
                    if self.attention.contains_key(&item) {
                        return Err(Error::RequestConflict);
                    }
                    self.attention.insert(
                        item.clone(),
                        AttentionItem {
                            id: item.clone(),
                            title: capture.entry.clone(),
                            origin: AttentionOrigin::Capture { id: id.clone() },
                            created_at_ms: capture.created_at_ms,
                            due_at_ms: None,
                            state: AttentionState::Open,
                        },
                    );
                    Receipt::Attention { at_ms: now, item }
                }
            });
            count += 1;
        }
        Ok(count)
    }

    pub(super) fn process_pending(&mut self, now: i64) -> Result<(), Error> {
        let ids = self
            .captures
            .iter()
            .filter(|(_, c)| c.handled.is_none())
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        self.handle_captures(&ids, Disposition::Process, now)?;
        Ok(())
    }
}

impl RecordStore {
    pub async fn sweep_captures(&self, now: i64) -> Result<(), Error> {
        let mut state = self.load().await?;
        if state.attention_enabled && state.pending_captures() != 0 {
            state.process_pending(now)?;
            self.save(&state).await?;
        }
        Ok(())
    }

    pub async fn captures(&self, command: Command, now: i64) -> Result<Value, Error> {
        let mut state = self.load().await?;
        let (changed, result) = match command {
            Command::Submit { id, kind, entry } => {
                nonempty(&entry)?;
                let inserted = if let Some(current) = state.captures.get(&id) {
                    if current.kind != kind || current.entry != entry {
                        return Err(Error::RequestConflict);
                    }
                    false
                } else {
                    if state.attention.contains_key(&item_id(&id)) {
                        return Err(Error::RequestConflict);
                    }
                    state.format = state.format.max(5);
                    state.captures.insert(
                        id.clone(),
                        Capture {
                            kind,
                            entry,
                            created_at_ms: now,
                            handled: None,
                        },
                    );
                    true
                };
                (
                    inserted,
                    json!({"id":id,"inserted":inserted,"handled":state.captures[&id].handled}),
                )
            }
            Command::Recent(query) => return state.recent_captures(query, now),
            Command::Pending { limit } => return state.capture_page(limit, None),
            Command::Handle { ids, disposition } => {
                limit(Some(ids.len()))?;
                if !state.attention_enabled && matches!(disposition, Disposition::Process) {
                    return Err(Error::AccessDenied);
                }
                let handled = state.handle_captures(&ids, disposition, now)?;
                (
                    handled > 0,
                    json!({"handled":handled,"pending":state.pending_captures()}),
                )
            }
        };
        if changed {
            self.save(&state).await?;
        }
        Ok(result)
    }
}
