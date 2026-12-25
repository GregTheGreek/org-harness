mod backend;
pub use backend::Operation;
pub use team::Team;
#[cfg(test)]
mod checks;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod conversation;
#[cfg(not(target_family = "wasm"))]
mod hand_host;
#[cfg(not(target_family = "wasm"))]
mod hands;
mod morning;
#[cfg(not(target_family = "wasm"))]
mod server;
#[cfg(test)]
pub(crate) use server::run as serve_for_check;
#[cfg(test)]
pub(crate) use server::run_with_chat as serve_chat_for_check;
mod sessions;
#[cfg(not(target_family = "wasm"))]
mod settings;
mod team;

use crate::Result;
use org_harness::{OrganizationId, PrincipalId, ProjectId, Scope};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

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

#[cfg(not(target_family = "wasm"))]
pub fn run(
    root: &Path,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
) -> Result<()> {
    let chat = match std::env::var("DESK_CHAT_AUTHORIZE") {
        Ok(_) => conversation::Launch::from_env_or_sign_in()?,
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    run_with_chat(root, review, tasks, chat)
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn run_with_chat(
    root: &Path,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
    chat: Option<conversation::Launch>,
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
        .block_on(server::run_with_chat(root, policy, review, tasks, chat))
}

/// Current time in Unix milliseconds, from the installed platform host so that it also works in WebAssembly.
pub(crate) fn now() -> Result<i64> {
    Ok(i64::try_from(nanocode_platform::unix_millis())?)
}
