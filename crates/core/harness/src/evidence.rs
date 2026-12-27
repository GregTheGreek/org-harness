pub mod deferred;
pub mod media;
mod roster;
pub use roster::{ThreadMatch, ThreadRoster};
mod shape;
pub use shape::observed_shape;

use crate::{AccountId, Error, Revision};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFailure {
    Authentication,
    Permission,
    RateLimit,
    Unavailable,
    Schema,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageResult<T> {
    Available {
        records: Vec<T>,
        next: Option<String>,
    },
    Unavailable {
        kind: SourceFailure,
        repair: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourcePage<T> {
    pub account: AccountId,
    pub binding_revision: Revision,
    pub requested_cursor: Option<String>,
    pub observed_at_ms: i64,
    pub result: PageResult<T>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "coverage", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceCoverage<T> {
    Incomplete {
        records: Vec<T>,
        next: Option<String>,
        reason: String,
    },
    Complete {
        records: Vec<T>,
        observed_at_ms: i64,
        pages: usize,
    },
}

enum Progress<T> {
    Collecting {
        records: Vec<T>,
        next: Option<String>,
        seen: BTreeSet<String>,
        pages: usize,
    },
    Complete {
        records: Vec<T>,
        observed_at_ms: i64,
        pages: usize,
    },
    Blocked {
        records: Vec<T>,
        next: Option<String>,
        reason: String,
    },
}

pub struct SourceReader<T> {
    account: AccountId,
    binding_revision: Revision,
    state: Progress<T>,
}

impl<T: Clone> SourceReader<T> {
    pub fn new(account: AccountId, binding_revision: Revision) -> Self {
        Self {
            account,
            binding_revision,
            state: Progress::Collecting {
                records: vec![],
                next: None,
                seen: BTreeSet::new(),
                pages: 0,
            },
        }
    }
    pub fn page_coverage(page: SourcePage<T>) -> Result<SourceCoverage<T>, Error> {
        let mut reader = Self::new(page.account.clone(), page.binding_revision.clone());
        let suffix = page.requested_cursor.is_some();
        if let Progress::Collecting { next, .. } = &mut reader.state {
            *next = page.requested_cursor.clone();
        }
        reader.accept(page)?;
        Ok(match reader.coverage() {
            SourceCoverage::Complete { records, .. } if suffix => SourceCoverage::Incomplete {
                records,
                next: None,
                reason: "last page only; earlier pages are outside this read".into(),
            },
            coverage => coverage,
        })
    }

    pub fn accept(&mut self, page: SourcePage<T>) -> Result<(), Error> {
        if page.account != self.account || page.binding_revision != self.binding_revision {
            return Err(Error::AccessDenied);
        }
        let Progress::Collecting {
            records,
            next,
            seen,
            pages,
        } = &self.state
        else {
            return Err(Error::InvalidInput("source read is already terminal; start a new read rather than silently extending it".into()));
        };
        if page.requested_cursor != *next {
            return Err(Error::InvalidInput(
                "source page does not continue the requested cursor".into(),
            ));
        }
        self.state = match page.result {
            PageResult::Unavailable { kind, repair } => Progress::Blocked {
                records: records.clone(),
                next: next.clone(),
                reason: format!("{kind:?}: {repair}"),
            },
            PageResult::Available {
                records: incoming,
                next: following,
            } => {
                if following.as_ref().is_some_and(|cursor| {
                    cursor.is_empty() || seen.contains(cursor) || next.as_ref() == Some(cursor)
                }) {
                    return Err(Error::InvalidInput(
                        "source returned an empty or repeated pagination cursor".into(),
                    ));
                }
                let mut collected = records.clone();
                collected.extend(incoming);
                let count = pages
                    .checked_add(1)
                    .ok_or_else(|| Error::InvalidInput("source page count overflow".into()))?;
                if following.is_none() {
                    Progress::Complete {
                        records: collected,
                        observed_at_ms: page.observed_at_ms,
                        pages: count,
                    }
                } else {
                    let mut visited = seen.clone();
                    if let Some(cursor) = next {
                        visited.insert(cursor.clone());
                    }
                    Progress::Collecting {
                        records: collected,
                        next: following,
                        seen: visited,
                        pages: count,
                    }
                }
            }
        };
        Ok(())
    }
    pub fn coverage(&self) -> SourceCoverage<T> {
        match &self.state {
            Progress::Collecting { records, next, .. } => SourceCoverage::Incomplete {
                records: records.clone(),
                next: next.clone(),
                reason: "more source pages have not been checked".into(),
            },
            Progress::Blocked {
                records,
                next,
                reason,
            } => SourceCoverage::Incomplete {
                records: records.clone(),
                next: next.clone(),
                reason: reason.clone(),
            },
            Progress::Complete {
                records,
                observed_at_ms,
                pages,
            } => SourceCoverage::Complete {
                records: records.clone(),
                observed_at_ms: *observed_at_ms,
                pages: *pages,
            },
        }
    }
    pub fn completed(&self) -> Result<(&[T], i64), Error> {
        match &self.state {
            Progress::Complete {
                records,
                observed_at_ms,
                ..
            } => Ok((records, *observed_at_ms)),
            _ => Err(Error::InvalidInput(
                "source coverage is incomplete; do not advance its successful coverage cursor"
                    .into(),
            )),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Detail {
    Available {
        capability: crate::CapabilityId,
        source_id: String,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompactRecord {
    pub id: String,
    pub summary: String,
    pub provenance: Vec<String>,
    pub omissions: Vec<String>,
    pub detail: Detail,
}

pub fn validate_compact_page(
    catalog: &crate::catalog::Catalog,
    page: &SourcePage<CompactRecord>,
) -> Result<(), Error> {
    catalog.validate()?;
    let account = catalog
        .accounts
        .iter()
        .find(|a| a.id == page.account)
        .ok_or(Error::AccessDenied)?;
    if account.configuration != page.binding_revision || page.observed_at_ms < 0 {
        return Err(Error::RevisionConflict);
    }
    match &page.result {
        PageResult::Unavailable { repair, .. } => {
            if repair.trim().is_empty() {
                return Err(Error::InvalidRecord);
            }
        }
        PageResult::Available { records, next } => {
            if account.health != crate::catalog::Health::Available
                || next.as_ref().is_some_and(|s| s.trim().is_empty())
            {
                return Err(Error::InvalidRecord);
            }
            let mut ids = BTreeSet::new();
            for record in records {
                if record.id.trim().is_empty()
                    || record.summary.trim().is_empty()
                    || !ids.insert(&record.id)
                    || record.provenance.is_empty()
                    || record
                        .provenance
                        .iter()
                        .chain(&record.omissions)
                        .any(|s| s.trim().is_empty())
                {
                    return Err(Error::InvalidRecord);
                }
                match &record.detail {
                    Detail::Available {
                        capability,
                        source_id,
                    } => {
                        if source_id != &record.id
                            || !catalog
                                .capabilities
                                .iter()
                                .any(|c| c.id == *capability && c.account == page.account)
                        {
                            return Err(Error::AccessDenied);
                        }
                    }
                    Detail::Unavailable { reason } if reason.trim().is_empty() => {
                        return Err(Error::InvalidRecord);
                    }
                    _ => (),
                }
            }
        }
    }
    Ok(())
}
