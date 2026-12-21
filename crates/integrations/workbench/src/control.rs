use crate::Limits;
use org_harness_runtime::{Error, Scope, SessionBinding, SessionId};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub scope: Scope,
    pub session: SessionId,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub provider: String,
    pub workbench: Limits,
    pub max_lease_ms: NonZeroU64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Inspect {},
    Issue { review: String, expires_at_ms: u64 },
    Revoke { review: String },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub token: String,
    pub binding: SessionBinding,
    pub workbench: Limits,
    pub expires_at_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lease {
    Closed,
    Issued {
        expires_at_ms: u64,
        workbench: Limits,
    },
    Connected {
        expires_at_ms: u64,
        workbench: Limits,
    },
    Ready {
        expires_at_ms: u64,
        workbench: Limits,
    },
    Expired {
        expires_at_ms: u64,
        workbench: Limits,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub binding: SessionBinding,
    pub policy: Policy,
    pub revision: u64,
    pub review: String,
    pub lease: Lease,
    pub available: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub view: View,
    pub hand_url: String,
    pub grant: Option<Grant>,
}

pub fn provider(value: &str) -> Result<(), Error> {
    if !matches!(value, "claude" | "codex" | "antigravity") {
        return Err(Error::InvalidInput(format!(
            "backend {value} cannot enable the attached workbench: this adapter requires native Code Mode hand calls; choose claude, codex or antigravity"
        )));
    }
    Ok(())
}
