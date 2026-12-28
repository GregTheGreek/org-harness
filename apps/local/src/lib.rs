//! The local desk application. Native builds serve it on loopback. The `hosted` module is the part that also
//! compiles for WebAssembly: the desk's operation handler over a `Sql` host, for a host such as a Cloudflare Worker.
#[cfg(not(target_family = "wasm"))]
mod attachment;
#[cfg(not(target_family = "wasm"))]
mod backend;
#[cfg(not(target_family = "wasm"))]
mod continuation_demo;
#[cfg(not(target_family = "wasm"))]
mod crm;
mod desk;
#[cfg(not(target_family = "wasm"))]
mod ephemeral;
#[cfg(not(target_family = "wasm"))]
mod fixture;
#[cfg(not(target_family = "wasm"))]
mod hand;
#[cfg(not(target_family = "wasm"))]
mod hand_attach;
#[cfg(not(target_family = "wasm"))]
mod history_demo;
#[cfg(not(target_family = "wasm"))]
mod history_import;
#[cfg(not(target_family = "wasm"))]
mod live;
#[cfg(not(target_family = "wasm"))]
mod memory_demo;
#[cfg(not(target_family = "wasm"))]
mod model;
#[cfg(not(target_family = "wasm"))]
mod operator;
#[cfg(not(target_family = "wasm"))]
mod operator_demo;
#[cfg(not(target_family = "wasm"))]
mod review;
#[cfg(not(target_family = "wasm"))]
mod roles;
#[cfg(not(target_family = "wasm"))]
mod run;
#[cfg(not(target_family = "wasm"))]
mod task;
#[cfg(not(target_family = "wasm"))]
mod task_worker;

#[cfg(not(target_family = "wasm"))]
use std::{io::Write, path::PathBuf, process::Command};

#[cfg(not(target_family = "wasm"))]
type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;

#[cfg(not(target_family = "wasm"))]
const HELP: &str = "org-harness-local inspect-attachment < REQUEST.json\norg-harness-local crm-import STATE_DIR MEMBER MANIFEST.json\norg-harness-local hand-attach WSS_URL MAX_FRAME_BYTES TIMEOUT_MS < GRANT.json\norg-harness-local task STATE_DIR MEMBER < COMMAND.json\norg-harness-local task-run STATE_DIR MEMBER TASK_ID\norg-harness-local operator STATE_DIR MEMBER new|SESSION_ID ROLE < PROMPT.txt\norg-harness-local desk|desk-chat|desk-auto|desk-tasks|desk-auto-tasks STATE_DIR\norg-harness-local history-sessions STATE_DIR MEMBER\norg-harness-local history-import STATE_DIR MEMBER SESSION_ID\norg-harness-local <demo|memory-demo|operator-demo|live-memory-demo> STATE_DIR TIMEOUT_MS MAX_FRAME_BYTES\norg-harness-local login [chatgpt|claude]\norg-harness-local --default-model BACKEND\norg-harness-local --setup-preflight\norg-harness-local --operator-preflight\norg-harness-local --live-preflight\n\nNormal demos are entirely synthetic. Automatic workers, operator/task execution and live mode require explicit authorization and limits. See docs/BACKENDS.md and docs/LOCAL.md. login prints a ChatGPT (default) or Claude sign-in URL and waits for the localhost redirect. Preflight only validates configuration and makes no model requests. Demo STATE_DIR must not already exist. The local server reopens its dedicated state directory.\n";

/// Entry point of the `org-harness-local` binary.
#[cfg(not(target_family = "wasm"))]
pub fn main() {
    if let Err(error) = main_result() {
        let _ = writeln!(std::io::stderr(), "org-harness: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_family = "wasm"))]
fn main_result() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        std::io::stdout().write_all(HELP.as_bytes())?;
        return Ok(());
    }
    if args == ["inspect-attachment"] {
        return attachment::run();
    }
    if let [command, url, frame, timeout] = args.as_slice()
        && command == "hand-attach"
    {
        return hand_attach::run(url, frame.parse()?, timeout.parse()?);
    }
    if let [command, path, member, manifest] = args.as_slice()
        && command == "crm-import"
    {
        return crm::import::run(
            std::path::Path::new(path),
            member,
            std::path::Path::new(manifest),
        );
    }
    if args == ["login"] || args == ["login", "chatgpt"] {
        return backend::login();
    }
    if args == ["login", "claude"] {
        return backend::login_claude();
    }
    if let [command, selected] = args.as_slice()
        && command == "--default-model"
    {
        writeln!(std::io::stdout(), "{}", backend::default_model(selected)?)?;
        return Ok(());
    }
    if args == ["--setup-preflight"] {
        let config = operator::Config::load(true)?;
        for member in [
            "DESK_CHAT_MEMBER",
            "TASK_WORKER_MEMBER",
            "AUTOREVIEW_MEMBER",
        ] {
            if let Ok(value) = std::env::var(member) {
                org_harness::PrincipalId::new(value)?;
            }
        }
        for limit in [
            "DESK_CHAT_MAX_TURNS_PER_PROCESS",
            "TASK_WORKER_MAX_TURNS_PER_PROCESS",
            "TASK_WORKER_MAX_REQUESTS_PER_PROCESS",
            "AUTOREVIEW_INTERVAL_MS",
            "AUTOREVIEW_RECHECK_MS",
            "AUTOREVIEW_MAX_REVIEWS_PER_PROCESS",
        ] {
            if let Ok(value) = std::env::var(limit) {
                value.parse::<std::num::NonZeroU64>()?;
            }
        }
        writeln!(
            std::io::stdout(),
            "{}",
            serde_json::json!({
                "signed_in": config.is_some(), "model_requests_sent": 0
            })
        )?;
        return Ok(());
    }
    if args == ["--operator-preflight"] {
        let config = operator::Config::from_env()?;
        writeln!(
            std::io::stdout(),
            "{}",
            serde_json::json!({
                "backend":config.model.family().as_str(), "model":config.model.as_str(),
                "native_loop_guards_required":true, "max_requests":config.requests,
                "max_output_tokens":config.output_tokens, "max_request_bytes":config.request_bytes,
                "timeout_ms":config.timeout_ms, "model_requests_sent":0
            })
        )?;
        return Ok(());
    }
    if args == ["--live-preflight"] {
        writeln!(
            std::io::stdout(),
            "{}",
            serde_json::to_string_pretty(&live::LiveConfig::from_env()?.metadata())?
        )?;
        return Ok(());
    }
    if let [command, path] = args.as_slice()
        && command == "desk-chat"
    {
        let chat = desk::conversation::Launch::from_env_or_sign_in()?;
        return desk::run_with_chat(std::path::Path::new(path), None, None, chat);
    }
    if let [command, path] = args.as_slice()
        && command == "desk"
    {
        return desk::run(std::path::Path::new(path), None, None);
    }
    if let [command, path] = args.as_slice()
        && command == "desk-auto"
    {
        return desk::run(
            std::path::Path::new(path),
            Some(review::Config::from_env()?),
            None,
        );
    }
    if let [command, path] = args.as_slice()
        && (command == "desk-tasks" || command == "desk-auto-tasks")
    {
        let tasks = task_worker::Config::from_env()?;
        let review = if command == "desk-auto-tasks" {
            Some(review::Config::from_env()?)
        } else {
            None
        };
        return desk::run(std::path::Path::new(path), review, Some(tasks.into()));
    }
    if let [command, path, member] = args.as_slice()
        && command == "history-sessions"
    {
        return history_import::run(std::path::Path::new(path), member, None);
    }
    if let [command, path, member, session] = args.as_slice()
        && command == "history-import"
    {
        return history_import::run(std::path::Path::new(path), member, Some(session));
    }
    if let [command, path, member, session, role] = args.as_slice()
        && command == "operator"
    {
        return operator::run(std::path::Path::new(path), member, session, role);
    }
    if let [command, path, member] = args.as_slice()
        && command == "task"
    {
        return task::run(std::path::Path::new(path), member);
    }
    if let [command, path, member, task] = args.as_slice()
        && command == "task-run"
    {
        return task::run_live(std::path::Path::new(path), member, task);
    }
    let [command, path, timeout, frame] = args.as_slice() else {
        return Err(HELP.into());
    };
    let root = PathBuf::from(path);
    let policy = run::policy(timeout.parse()?, frame.parse()?)?;
    match command.as_str() {
        "demo" | "memory-demo" | "operator-demo" | "live-memory-demo" => {
            let live = if command == "live-memory-demo" {
                Some(live::LiveConfig::from_env()?.metadata())
            } else {
                None
            };
            std::fs::create_dir(&root)?;
            std::fs::create_dir(root.join("hand"))?;
            std::fs::write(root.join("hand/source.json"), fixture::SOURCE)?;
            writeln!(
                std::io::stdout(),
                "ORG HARNESS · composition scenario\n{}\n",
                if live.is_some() {
                    "LIVE paid model requests; synthetic source only. No provider-send tools. Request/output/byte limits are not a dollar cap."
                } else {
                    "Synthetic model/data. Real runtime, tools, local hand, and persistence."
                }
            )?;
            let phases: &[&str] = match command.as_str() {
                "operator-demo" => &[
                    "memory-learn",
                    "memory-recall",
                    "action-dispatch",
                    "action-reconcile",
                    "event-enqueue",
                    "event-continue",
                    "event-check",
                    "history-check",
                ],
                "memory-demo" => &["memory-learn", "memory-recall"],
                "live-memory-demo" => &["live-memory-learn", "live-memory-recall"],
                _ => &["start", "resume"],
            };
            let mut attempts = Vec::new();
            for phase in phases {
                if let Some(config) = &live {
                    std::fs::write(
                        root.join("live-run.json"),
                        serde_json::to_vec_pretty(
                            &serde_json::json!({"configuration":config,"phases":phases,"attempts":attempts,"state":"running","human_quality_review_required":true}),
                        )?,
                    )?;
                }
                writeln!(
                    std::io::stdout(),
                    "{}",
                    match *phase {
                        "start" => "1. Start a scoped executive session",
                        "resume" => "2. Restart the process and reopen its session",
                        "memory-learn" | "live-memory-learn" =>
                            "1. Save an explicit correction with a durable receipt",
                        "action-dispatch" =>
                            "3. Edit and approve a synthetic action; inject a lost provider response",
                        "action-reconcile" => "4. Restart and reconcile without resending",
                        "event-enqueue" =>
                            "5. Queue continuation durably; exit before acknowledging its outbox",
                        "event-continue" =>
                            "6. Restart and continue through native nanocode TurnInbox",
                        "event-check" => "7. Restart once more and verify terminal deduplication",
                        "history-check" =>
                            "8. Recall native history with trusted visibility and explicit query limits",
                        _ => "2. Start a fresh task in a new process and a second role",
                    }
                )?;
                let status = Command::new(std::env::current_exe()?)
                    .args([*phase, path, timeout, frame])
                    .status()?;
                attempts.push(serde_json::json!({"phase":phase,"exit_code":status.code(),"passed":status.success()}));
                if let Some(config) = &live {
                    std::fs::write(
                        root.join("live-run.json"),
                        serde_json::to_vec_pretty(
                            &serde_json::json!({"configuration":config,"phases":phases,"attempts":attempts,"state":if status.success() {"phase_completed"} else {"failed"},"human_quality_review_required":true}),
                        )?,
                    )?;
                }
                if !status.success() {
                    return Err(format!("{phase} process failed: {status}").into());
                }
            }
            writeln!(
                std::io::stdout(),
                "\nPASS: {}\nEvidence: {}",
                if live.is_some() {
                    "live model completed the mechanical memory/draft checks. Inspect the draft and response for quality; this is not end-to-end effectiveness."
                } else if command == "operator-demo" {
                    "memory, paginated source, draft, exact review, unknown outcome, readback, durable continuation, and scoped history. Model decisions and provider effects are synthetic."
                } else if command == "memory-demo" {
                    "durable correction, fresh-session retrieval, effective prompt, procedure, second role, isolation."
                } else {
                    "scoped context, native prompt, custom tool, local hand, durable reopen, duplicate admission, isolation."
                },
                root.display()
            )?;
            Ok(())
        }
        "start" | "resume" | "memory-learn" | "memory-recall" | "action-dispatch"
        | "action-reconcile" | "event-enqueue" | "event-continue" | "event-check"
        | "history-check" | "live-memory-learn" | "live-memory-recall" => {
            let phase = if command == "start" {
                model::Phase::Start
            } else {
                model::Phase::Resume
            };
            nanocode_executor::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(async {
                    if command.starts_with("live-memory-") {
                        return nanocode_platform::timeout(
                            policy.request_timeout,
                            memory_demo::live_phase(&root, command == "live-memory-recall", policy),
                        )
                        .await?;
                    }
                    if command == "history-check" {
                        return nanocode_platform::timeout(
                            policy.request_timeout,
                            history_demo::phase(&root, policy),
                        )
                        .await?;
                    }
                    if command.starts_with("event-") {
                        return nanocode_platform::timeout(
                            policy.request_timeout,
                            continuation_demo::phase(&root, command, policy),
                        )
                        .await?;
                    }
                    if command.starts_with("action-") {
                        return nanocode_platform::timeout(
                            policy.request_timeout,
                            operator_demo::phase(
                                &root,
                                command == "action-reconcile",
                                std::num::NonZeroUsize::new(policy.max_frame_bytes)
                                    .ok_or("zero budget")?,
                            ),
                        )
                        .await?;
                    }
                    if command.starts_with("memory-") {
                        return nanocode_platform::timeout(
                            policy.request_timeout,
                            memory_demo::phase(&root, command == "memory-recall", policy),
                        )
                        .await?;
                    }
                    nanocode_platform::timeout(
                        policy.request_timeout,
                        run::phase(&root, phase, policy),
                    )
                    .await?
                })
        }
        _ => Err(HELP.into()),
    }
}
#[cfg(not(target_family = "wasm"))]
mod context;

#[cfg(test)]
mod workbench_checks;

/// The desk's operation handler without native serving, clocks, files, credentials or local hands.
pub mod hosted {
    pub use crate::desk::{Operation, Policy, Team};
}
