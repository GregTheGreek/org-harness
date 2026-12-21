mod backend;
#[cfg(test)]
mod checks;
mod server;
#[cfg(test)]
pub(crate) use server::run as serve_for_check;
mod team;

use crate::Result;
use org_harness::{OrganizationId, PrincipalId, ProjectId, Scope};
use serde::{Deserialize, Serialize};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::Path,
};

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

pub fn run(
    root: &Path,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
) -> Result<()> {
    let config = root.join("desk-config.json");
    if root.exists() && !config.exists() {
        for entry in std::fs::read_dir(root)? {
            if entry?.file_name() != ".desk.lock" {
                return Err(
                    "use an empty dedicated state directory, or an existing desk workspace".into(),
                );
            }
        }
    }
    std::fs::create_dir_all(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))?;
    }
    let ownership = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".desk.lock"))?;
    ownership
        .try_lock()
        .map_err(|error| format!("desk workspace is already open or cannot be locked: {error}"))?;
    let policy: Policy = if config.exists() {
        serde_json::from_slice(&std::fs::read(&config)?)?
    } else {
        let policy = Policy::local()?;
        std::fs::write(&config, serde_json::to_vec_pretty(&policy)?)?;
        policy
    };
    for milliseconds in [policy.request_timeout_ms, policy.sweep_interval_ms] {
        std::time::Instant::now()
            .checked_add(std::time::Duration::from_millis(milliseconds.get()))
            .ok_or("configured duration exceeds the host clock range")?;
    }
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(server::run(root, policy, review, tasks))
}

pub(crate) fn now() -> Result<i64> {
    Ok(i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}
