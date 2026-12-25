#[cfg(target_family = "wasm")]
pub use org_harness_desk::Team;
#[cfg(test)]
use org_harness_desk::desk::backend;
pub use org_harness_desk::{Operation, Policy};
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
pub(crate) use org_harness_desk::desk::now;
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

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
