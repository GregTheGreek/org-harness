use super::*;
use crate::catalog::{Account, Health};
use std::collections::BTreeMap;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadRoster {
    pub thread: String,
    pub members: Vec<String>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ThreadMatch {
    Missing,
    Unique { thread: String },
    Ambiguous { threads: Vec<String> },
}

fn members<'a>(ids: &'a [String], own: &str) -> Result<BTreeSet<&'a str>, Error> {
    let mut result = BTreeSet::new();
    for id in ids {
        if id.trim() != id || id.is_empty() || id.contains(char::is_control) {
            return Err(Error::InvalidRecord);
        }
        if id != own {
            result.insert(id.as_str());
        }
    }
    if result.is_empty() {
        return Err(Error::InvalidInput(
            "supply exact adapter-resolved participants".into(),
        ));
    }
    Ok(result)
}

impl SourceReader<ThreadRoster> {
    pub fn find_thread(
        &self,
        account: &Account,
        participants: &[String],
    ) -> Result<ThreadMatch, Error> {
        if self.account != account.id
            || self.binding_revision != account.configuration
            || account.health != Health::Available
        {
            return Err(Error::AccessDenied);
        }
        let (records, at_ms) = self.completed()?;
        if at_ms < 0
            || account.self_identity.trim().is_empty()
            || account.self_identity.trim() != account.self_identity
            || account.self_identity.contains(char::is_control)
        {
            return Err(Error::InvalidRecord);
        }
        let requested = members(participants, &account.self_identity)?;
        let mut threads = BTreeMap::new();
        for record in records {
            if record.thread.trim().is_empty()
                || record.thread.trim() != record.thread
                || record.thread.contains(char::is_control)
            {
                return Err(Error::InvalidRecord);
            }
            let actual = members(&record.members, &account.self_identity)?;
            if let Some(previous) = threads.get(&record.thread) {
                if previous != &actual {
                    return Err(Error::RevisionConflict);
                }
            } else {
                threads.insert(&record.thread, actual);
            }
        }
        let mut matching = threads
            .into_iter()
            .filter_map(|(id, set)| (set == requested).then_some(id.clone()))
            .collect::<Vec<_>>();
        Ok(match matching.len() {
            0 => ThreadMatch::Missing,
            1 => ThreadMatch::Unique {
                thread: matching.remove(0),
            },
            _ => ThreadMatch::Ambiguous { threads: matching },
        })
    }
}
