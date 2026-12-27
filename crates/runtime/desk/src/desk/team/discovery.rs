use super::*;
use org_harness_runtime::{
    catalog::{Account, ExecutionProfile},
    evidence::feeds::Registry,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discovery {
    pub(super) attempt: SessionId,
    pub(super) recheck: bool,
    status: Option<u16>,
    body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Decline {
    Unavailable,
    AccessDenied,
    Changed,
    Invalid,
}

impl Discovery {
    pub(super) fn request(
        scope: &Scope,
        attempt: &SessionId,
        deadline: i64,
        recheck: bool,
    ) -> Value {
        json!({"kind":"read","provider":"catalog","recheck":recheck,"attempt":attempt,"deadline_ms":deadline,"query":{"scope":scope}})
    }

    pub(super) fn verify<'a>(
        self,
        scope: &Scope,
        execution: &ExecutionProfile,
        selected: impl IntoIterator<Item = &'a Account>,
        limit: usize,
    ) -> std::result::Result<(), Decline> {
        match self.status {
            Some(200) if self.body.len() <= limit => {}
            None | Some(429 | 500..=599) => return Err(Decline::Unavailable),
            Some(401 | 403) => return Err(Decline::AccessDenied),
            _ => return Err(Decline::Invalid),
        }
        let registry: Registry = serde_json::from_str(&self.body).map_err(|_| Decline::Invalid)?;
        let fresh = registry
            .catalog(scope, execution.clone())
            .map_err(|_| Decline::Invalid)?;
        for account in selected {
            let found = fresh
                .accounts
                .binary_search_by(|entry| entry.id.cmp(&account.id));
            if found.ok().map(|i| &fresh.accounts[i]) != Some(account) {
                return Err(Decline::Changed);
            }
        }
        Ok(())
    }
}
