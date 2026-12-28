use crate::{Limits, Request, timeout};
use nanocode_shell::{Commands, FileSystem, HostInfo, Identity, Machine, NoCommands};
use nanocode_sync::FutureExt;
use nanocode_workspace::{Command, Config, Ended, Platform, Workspace};
use nanocode_workspace_fs::{Caps, Digest, MemStore, WorkspaceFs};
use serde_json::{Value, json};
use std::{rc::Rc, sync::Arc};

fn start(limits: Limits) -> Result<Workspace, String> {
    let caps = Caps {
        file_bytes: limits.file_bytes.get(),
        workspace_bytes: limits.workspace_bytes.get(),
        paths: limits.paths.get(),
        ops: limits
            .operations
            .get()
            .try_into()
            .map_err(|error: std::num::TryFromIntError| error.to_string())?,
        path_bytes: limits.path_bytes.get(),
    };
    Workspace::start(Config {
        files: Arc::new(move || -> Rc<dyn FileSystem> {
            let files = WorkspaceFs::open(
                Arc::new(MemStore::new()),
                "scratch",
                caps,
                Rc::new(Platform),
            )
            .now_or_never()
            .expect("MemStore load is immediately ready");
            Rc::new(files.expect("a fresh MemStore returns an empty manifest without I/O"))
        }),
        machine: Arc::new(|| -> Rc<dyn Machine> { Rc::new(Platform) }),
        fetch: None,
        credentials: None,
        commands: Arc::new(|| -> Rc<dyn Commands> { Rc::new(NoCommands) }),
        identity: Identity {
            info: HostInfo::default(),
            pid: 1,
            user: b"scratch".to_vec(),
            group: b"scratch".to_vec(),
            home: b"/".to_vec(),
        },
        limits: nanocode_shell::Limits {
            fuel: limits.fuel.get(),
            output: limits.result_bytes.get() as u64,
            file: limits.file_bytes.get(),
            operations: limits.operations.get(),
            depth: limits.depth.get(),
            memory: limits.memory_bytes.get(),
        },
        env: vec![(b"PATH".to_vec(), b"/usr/bin:/bin".to_vec())],
        without: Vec::new(),
        strict: true,
        git: false,
        slice: limits.slice.get(),
    })
    .map_err(|error| error.to_string())
}

pub(crate) async fn run(request: Request, limits: Limits) -> Result<Value, String> {
    let files = start(limits)?;
    for file in request.files {
        files
            .write(format!("/{}", file.path).as_bytes(), &file.body)
            .await?;
    }
    let finished = files
        .run(Command {
            script: request.script,
            cwd: b"/".to_vec(),
            env: Vec::new(),
            stdin: None,
            timeout: Some(timeout(limits)),
        })
        .await?;
    let ran = finished.ran;
    let exit = match ran.ended {
        Ended::Exited(status) => Some(status),
        _ => None,
    };
    let reason = match &ran.ended {
        Ended::Exited(_) => "exited".to_owned(),
        Ended::Cancelled if finished.timed_out => "timed_out".to_owned(),
        Ended::Cancelled => "cancelled".to_owned(),
        Ended::Refused(limit) => format!("limit:{limit:?}"),
        Ended::Unanswered(what) => format!("unanswered:{what}"),
    };
    let mut output = Vec::new();
    let mut output_bytes = ran
        .stdout
        .len()
        .checked_add(ran.stderr.len())
        .ok_or("output byte count overflow")?;
    let mut missing = Vec::new();
    for path in request.outputs {
        match files.read(format!("/{path}").as_bytes()).await? {
            Some(bytes) => {
                let digest = Digest::of(&bytes).hex();
                let size = bytes.len();
                let body = if request.binary_output {
                    remorse_runtime::artifacts::ArtifactDocument::encode_binary(&bytes)
                } else {
                    String::from_utf8(bytes)
                        .map_err(|error| format!("{path}: output is not UTF-8: {error}"))?
                };
                let mut item = json!({"path":path,"bytes":size,"sha256":digest,"body":body});
                if request.binary_output {
                    item["encoding"] = json!("base64");
                }
                output_bytes = output_bytes
                    .checked_add(
                        serde_json::to_vec(&item)
                            .map_err(|error| error.to_string())?
                            .len(),
                    )
                    .ok_or("output byte count overflow")?;
                if output_bytes > limits.result_bytes.get() {
                    return Err("workbench result exceeds byte limit; no files saved; narrow the computation".into());
                }
                output.push(item);
            }
            None => missing.push(path),
        }
    }
    Ok(json!({
        "completion": if exit == Some(0) && !ran.truncated && missing.is_empty() { "complete" } else { "incomplete" },
        "reason":reason,"exit_code":exit,"output_truncated":ran.truncated,
        "stdout":String::from_utf8(ran.stdout).map_err(|error| format!("stdout is not UTF-8: {error}"))?,
        "stderr":String::from_utf8(ran.stderr).map_err(|error| format!("stderr is not UTF-8: {error}"))?,
        "fuel":ran.fuel,"operations":ran.operations,"files":output,"missing_outputs":missing,
        "scratch_discarded":true
    }))
}
