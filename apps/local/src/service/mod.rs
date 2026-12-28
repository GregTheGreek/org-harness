#[cfg(target_family = "wasm")]
pub use remorse_team::Team;
#[cfg(test)]
use remorse_team::api::backend;
pub use remorse_team::{Operation, Policy};
#[cfg(not(target_family = "wasm"))]
pub use team::Team;
#[cfg(test)]
mod checks;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod conversation;
#[cfg(not(target_family = "wasm"))]
mod hand_host;
#[cfg(not(target_family = "wasm"))]
mod hands;
#[cfg(not(target_family = "wasm"))]
mod server;
#[cfg(test)]
pub(crate) use server::run as serve_for_check;
#[cfg(test)]
pub(crate) use server::run_with_chat as serve_chat_for_check;
#[cfg(not(target_family = "wasm"))]
mod settings;
#[cfg(not(target_family = "wasm"))]
mod team;

#[cfg(not(target_family = "wasm"))]
use crate::Result;
#[cfg(not(target_family = "wasm"))]
pub(crate) use remorse_team::api::now;
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
pub fn run(
    root: &Path,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
) -> Result<()> {
    let chat = match std::env::var("REMORSE_CHAT_AUTHORIZE") {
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
    let layout = files(root)?;
    let config = root.join(layout.config);
    if root.exists() && !config.exists() {
        for entry in std::fs::read_dir(root)? {
            if entry?.file_name() != layout.lock {
                return Err(
                    "use an empty dedicated state directory, or an existing local workspace".into(),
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
        .open(root.join(layout.lock))?;
    ownership
        .try_lock()
        .map_err(|error| format!("local workspace is already open or cannot be locked: {error}"))?;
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

#[cfg(not(target_family = "wasm"))]
pub(crate) struct Files {
    pub config: &'static str,
    pub database: &'static str,
    pub lock: &'static str,
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn files(root: &Path) -> Result<Files> {
    let current = Files {
        config: "local.json",
        database: "remorse.sqlite",
        lock: ".local.lock",
    };
    let previous = Files {
        config: "desk-config.json",
        database: "desk.sqlite",
        lock: ".desk.lock",
    };
    let present = |layout: &Files| -> std::io::Result<bool> {
        for name in [layout.config, layout.database, layout.lock] {
            if root.join(name).try_exists()? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if !present(&previous)? {
        return Ok(current);
    }
    if present(&current)? {
        return Err(
            "mixed local state layouts; select a single workspace before opening it".into(),
        );
    }
    Ok(previous)
}
