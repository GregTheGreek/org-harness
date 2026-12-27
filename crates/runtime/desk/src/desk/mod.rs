mod activity;
pub mod backend;
mod health;
pub mod host;
mod morning;
mod sessions;
mod spaces;
mod team;

pub use backend::Operation;
pub use spaces::{AgentCommand, agent_binding, agent_prompt};
pub use team::{ReadbackWatch, Team, Transfer, attention, learning, standing, token};

use crate::Result;
use org_harness_runtime::{OrganizationId, PrincipalId, ProjectId, Scope};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub scope: Scope,
    pub port: u16,
    pub request_bytes: NonZeroUsize,
    pub workspace_bytes: NonZeroUsize,
    pub memory_page_items: NonZeroU32,
    pub request_timeout_ms: NonZeroU64,
    pub sweep_interval_ms: NonZeroU64,
    pub connections: NonZeroUsize,
}

impl Policy {
    pub fn workbench_limits(&self) -> Result<org_harness_workbench::Limits> {
        Ok(org_harness_workbench::Limits {
            request_bytes: self.request_bytes,
            result_bytes: self.request_bytes,
            file_bytes: NonZeroU64::new(self.request_bytes.get().try_into()?)
                .ok_or("invalid byte limit")?,
            workspace_bytes: NonZeroU64::new(self.workspace_bytes.get().try_into()?)
                .ok_or("invalid workspace limit")?,
            paths: NonZeroUsize::new(self.memory_page_items.get().try_into()?)
                .ok_or("invalid path limit")?,
            path_bytes: NonZeroUsize::new(1024).ok_or("invalid path byte limit")?,
            fuel: NonZeroU64::new(1_000_000).ok_or("invalid fuel limit")?,
            operations: NonZeroU64::new(10_000).ok_or("invalid operation limit")?,
            depth: NonZeroU32::new(64).ok_or("invalid nesting limit")?,
            memory_bytes: NonZeroU64::new(
                u64::try_from(self.workspace_bytes.get())?
                    .checked_mul(4)
                    .ok_or("memory limit overflow")?,
            )
            .ok_or("invalid memory limit")?,
            timeout_ms: self.request_timeout_ms,
            slice: NonZeroU32::new(1024).ok_or("invalid execution slice")?,
        })
    }

    pub fn local() -> Result<Self> {
        Ok(Self {
            scope: Scope::new(
                OrganizationId::new("personal")?,
                PrincipalId::new("owner")?,
                ProjectId::new("executive")?,
            ),
            port: 0,
            request_bytes: NonZeroUsize::new(2 * 1024 * 1024).ok_or("invalid policy")?,
            workspace_bytes: NonZeroUsize::new(16 * 1024 * 1024).ok_or("invalid policy")?,
            memory_page_items: NonZeroU32::new(100).ok_or("invalid policy")?,
            request_timeout_ms: NonZeroU64::new(30_000).ok_or("invalid policy")?,
            sweep_interval_ms: NonZeroU64::new(15_000).ok_or("invalid policy")?,
            connections: NonZeroUsize::new(32).ok_or("invalid policy")?,
        })
    }
}

pub fn now() -> Result<i64> {
    Ok(i64::try_from(nanocode_platform::unix_millis())?)
}
