use super::*;
use org_harness::crm::{day::media, source};
use std::{
    io::{Read, Write},
    path::PathBuf,
    time::Instant,
};

#[derive(Clone, Copy, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Protocol {
    #[default]
    McpChild,
    LocalDaemon,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub policy: source::Policy,
    socket: PathBuf,
    daemon_pid: u32,
    #[serde(default)]
    child_pid: Option<std::num::NonZeroU32>,
    #[serde(default)]
    protocol: Protocol,
    since: String,
    owner: String,
    expires_at_ms: i64,
    timeout_ms: NonZeroU64,
    response_bytes: NonZeroUsize,
}
#[derive(Clone)]
pub struct Reader {
    settings: Settings,
    media: Option<media::Policy>,
}
impl Reader {
    pub fn with_media(mut self, policy: media::Policy) -> Result<Self> {
        policy.validate()?;
        if self.settings.protocol != Protocol::LocalDaemon {
            return Err("ephemeral media requires the reviewed local_daemon reader; legacy MCP attachment is metadata/text only".into());
        }
        self.media = Some(policy);
        Ok(self)
    }
    pub fn new(settings: Settings) -> Result<Self> {
        settings.policy.validate()?;
        if !settings.socket.is_absolute()
            || settings.daemon_pid == 0
            || (settings.protocol == Protocol::McpChild) != settings.child_pid.is_some()
            || settings.since.trim().is_empty()
            || settings.owner.trim().is_empty()
            || (settings.protocol == Protocol::McpChild
                && !(1000..=600000).contains(&settings.timeout_ms.get()))
        {
            return Err("source attachment requires an absolute private socket and exact daemon generation/owner; mcp_child requires a child PID and timeout 1000..600000 ms, local_daemon must omit child_pid".into());
        }
        let reader = Self {
            settings,
            media: None,
        };
        reader.current()?;
        Ok(reader)
    }
    fn current(&self) -> std::result::Result<(), Error> {
        if i64::try_from(nanocode_platform::unix_millis()).map_err(|_| Error::InvalidRecord)?
            >= self.settings.expires_at_ms
        {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }
    fn args(&self, args: &[String]) -> std::result::Result<(), Error> {
        let args = if args.len() == 10 && args[8] == "--ephemeral-media" {
            let request: media::Request =
                serde_json::from_str(&args[9]).map_err(|_| Error::AccessDenied)?;
            request.validate(
                self.media.as_ref().ok_or(Error::AccessDenied)?,
                i64::try_from(nanocode_platform::unix_millis())
                    .map_err(|_| Error::InvalidRecord)?,
            )?;
            &args[..8]
        } else {
            args
        };
        let allowed = self.settings.policy.targets.iter().any(|target| {
            args == ["chats", "folder", target.folder.as_str()]
                || ((args.len() == 7 || (args.len() == 8 && args[7] == "--coverage"))
                    && args[0] == "msg"
                    && args[1] == "read"
                    && target.chat().is_ok_and(|chat| chat == args[2])
                    && args[3] == "--limit"
                    && args[4] == self.settings.policy.page_items.to_string()
                    && args[5] == "--offset-id"
                    && args[6].parse::<u32>().is_ok())
        });
        if !allowed {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }
    fn status(&self, status: Value) -> std::result::Result<(), Error> {
        if status["ok"] != true
            || status["up"] != true
            || status["allowed"] != true
            || status["pid"] != self.settings.daemon_pid
            || match self.settings.child_pid {
                Some(pid) => status["childPid"] != pid.get(),
                None => !status["childPid"].is_null(),
            }
            || status["since"] != self.settings.since
            || status["owner"] != self.settings.owner
        {
            return Err(Error::InvalidInput("source session unavailable, unauthorized or rebound; review and reattach the existing session. No client was started or restarted.".into()));
        }
        Ok(())
    }
    #[cfg(unix)]
    fn exchange(&self, request: Value, deadline: Instant) -> Result<Value> {
        use std::os::unix::{
            fs::{FileTypeExt, MetadataExt},
            net::UnixStream,
        };
        self.current()?;
        let path = &self.settings.socket;
        let socket = std::fs::symlink_metadata(path)?;
        let directory =
            std::fs::symlink_metadata(path.parent().ok_or("source socket has no parent")?)?;
        if !socket.file_type().is_socket()
            || !directory.is_dir()
            || socket.mode() & 0o077 != 0
            || directory.mode() & 0o077 != 0
            || socket.uid() != directory.uid()
        {
            return Err("source socket and parent must be owner-only and not symlinks".into());
        }
        let mut stream = UnixStream::connect(path).map_err(|e| format!("source connect: {e}"))?;
        let remaining = || {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or("source call deadline exceeded")
        };
        stream
            .set_write_timeout(Some(remaining()?))
            .map_err(|e| format!("source write timeout: {e}"))?;
        let mut body = serde_json::to_vec(&request)?;
        body.push(b'\n');
        stream
            .set_read_timeout(Some(remaining()?))
            .map_err(|e| format!("source read timeout: {e}"))?;
        stream
            .write_all(&body)
            .map_err(|e| format!("source write: {e}"))?;
        let mut stream = std::io::BufReader::new(stream);
        let mut reply = Vec::new();
        let mut byte = [0_u8; 1];
        loop {
            remaining()?;
            if stream.read(&mut byte)? != 1 {
                return Err("source response ended before its frame".into());
            }
            if byte[0] == b'\n' {
                break;
            }
            if reply.len() >= self.settings.response_bytes.get() {
                return Err("source response exceeded its byte budget".into());
            }
            reply.push(byte[0]);
        }
        self.current()?;
        Ok(serde_json::from_slice(&reply)?)
    }
    #[cfg(not(unix))]
    fn exchange(&self, _: Value, _: Instant) -> Result<Value> {
        Err(
            "this host cannot attach a Unix source reader; configure a supported hand instead"
                .into(),
        )
    }
    fn read(&self, args: Vec<String>) -> Result<Value> {
        self.args(&args)?;
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(self.settings.timeout_ms.get()))
            .ok_or("source deadline overflow")?;
        self.status(self.exchange(json!({"op":"status"}), deadline)?)?;
        let request = match self.settings.protocol {
            Protocol::McpChild => {
                json!({"op":"call","args":args,"write":false,"timeoutMs":self.settings.timeout_ms})
            }
            Protocol::LocalDaemon => {
                let mut wire = args[..2].to_vec();
                if args.len() > 3 {
                    wire.extend([
                        "--limit".into(),
                        args[4].clone(),
                        "--offsetId".into(),
                        args[6].clone(),
                    ]);
                    if args.len() >= 8 {
                        wire.push("--coverage".into());
                        if args.len() == 10 {
                            wire.extend(["--ephemeralMedia".into(), args[9].clone()]);
                        }
                    }
                }
                wire.extend([
                    "--format".into(),
                    "json".into(),
                    format!(
                        "--{}={}",
                        if args[0] == "msg" { "peer" } else { "folder" },
                        args[2]
                    ),
                ]);
                json!({"op":"call","args":wire})
            }
        };
        let response = self.exchange(request, deadline)?;
        if response["ok"] != true {
            return Err("source reader failed; coverage is unknown. No retry, fallback or session restart was attempted".into());
        }
        self.status(self.exchange(json!({"op":"status"}), deadline)?)?;
        match self.settings.protocol {
            Protocol::McpChild => response
                .get("json")
                .cloned()
                .ok_or_else(|| "source response omitted its data".into()),
            Protocol::LocalDaemon => {
                if response["exitCode"] != 0 {
                    return Err("source command did not succeed".into());
                }
                Ok(serde_json::from_str(
                    response["stdout"]
                        .as_str()
                        .ok_or("source response omitted JSON stdout")?,
                )?)
            }
        }
    }
}
impl source::Transport for Reader {
    fn authorize<'a>(
        &'a self,
        policy: &'a source::Policy,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if policy != &self.settings.policy {
                return Err(Error::AccessDenied);
            }
            self.current()
        })
    }
    fn request<'a>(
        &'a self,
        args: Vec<String>,
    ) -> HostFuture<'a, std::result::Result<Value, Error>> {
        Box::pin(async move {
            self.args(&args)?;
            self.current()?;
            let reader = self.clone();
            let (sender, receiver) = nanocode_sync::oneshot::channel();
            std::thread::Builder::new().name("crm-source-reader".into()).spawn(move || {
                let result=reader.read(args).map_err(|_|Error::InvalidInput("source read failed, was denied, exceeded its budget or the attached session changed; nothing was collected. Inspect the authorized reader without retrying or starting another client.".into()));
                let _=sender.send(result);
            }).map_err(|_|Error::InvalidInput("source worker could not start".into()))?;
            let value = nanocode_platform::timeout(
                Duration::from_millis(self.settings.timeout_ms.get()),
                receiver,
            )
            .await
            .map_err(|_| {
                Error::InvalidInput("source collection timed out; coverage is unknown".into())
            })?
            .map_err(|_| Error::InvalidInput("source worker stopped".into()))??;
            self.current()?;
            Ok(value)
        })
    }
}
#[cfg(test)]
mod checks;
