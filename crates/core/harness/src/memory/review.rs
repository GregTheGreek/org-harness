use crate::{
    Error,
    records::{MemoryReviewStatus, ScopeRecords},
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

pub const INSTRUCTIONS: &str = include_str!("review.md");

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    NoDurableSignal,
    Proposals,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Progress {
    #[default]
    Unread,
    Read,
    Finished {
        proposal_calls: u64,
    },
}
impl Progress {
    pub fn read(&mut self) -> Result<(), Error> {
        if matches!(self, Self::Finished { .. }) {
            return Err(Error::InvalidInput("review already finished".into()));
        }
        *self = Self::Read;
        Ok(())
    }
    pub fn finish(&mut self, result: Finish, calls: u64, failures: u64) -> Result<(), Error> {
        if !matches!(self, Self::Read) || failures != 0 {
            return Err(Error::InvalidInput(
                "read the source and resolve proposal errors before finishing".into(),
            ));
        }
        if !matches!((result, calls), (Finish::NoDurableSignal, 0))
            && !matches!((result, calls), (Finish::Proposals, 1..))
        {
            return Err(Error::InvalidInput(
                "finish result must match the proposal calls".into(),
            ));
        }
        *self = Self::Finished {
            proposal_calls: calls,
        };
        Ok(())
    }
    pub fn outcome(&self, calls: u64, failures: u64) -> Result<u64, Error> {
        match self {
            Self::Finished { proposal_calls } if *proposal_calls == calls && failures == 0 => {
                Ok(calls)
            }
            _ => Err(Error::InvalidInput(
                "model did not complete the source review cleanly".into(),
            )),
        }
    }
}

pub fn due(
    state: &ScopeRecords,
    now: i64,
    recheck_ms: NonZeroU64,
) -> Result<Option<(String, u64)>, Error> {
    let recheck = i64::try_from(recheck_ms.get())
        .map_err(|_| Error::InvalidInput("review interval exceeds clock range".into()))?;
    if now < 0 {
        return Err(Error::InvalidInput("invalid review clock".into()));
    }
    if !state.learning_enabled {
        return Ok(None);
    }
    let mut selected = None;
    for (id, source) in &state.sources {
        let priority = match state.reviews.get(id) {
            None => Some((0, 0)),
            Some(review) => match review.status {
                MemoryReviewStatus::Completed { finished_at_ms, .. } => {
                    if review.source_revision != source.revision {
                        Some((0, 0))
                    } else if now
                        >= finished_at_ms
                            .checked_add(recheck)
                            .ok_or_else(|| Error::InvalidInput("review deadline overflow".into()))?
                    {
                        Some((1, finished_at_ms))
                    } else {
                        None
                    }
                }
                MemoryReviewStatus::Running | MemoryReviewStatus::Incomplete { .. } => None,
            },
        };
        if let Some((priority, finished)) = priority {
            let candidate = (priority, finished, id.clone(), source.revision);
            if selected
                .as_ref()
                .is_none_or(|previous| &candidate < previous)
            {
                selected = Some(candidate);
            }
        }
    }
    Ok(selected.map(|(_, _, id, revision)| (id, revision)))
}
