use crate::Result;
use nanocode::code_mode::remote::{
    ExecutorOptions, HandActivity, HandCore, RemoteFrame, SocketPolicy, WIRE_HEADER,
    WIRE_ZSTD_STREAM, WireDecoder, WireEncoder,
};
use nanocode_sync::{Atom, Signal, SinkExt, StreamExt, mpsc};
use nanocode_tool_host::embedded::HostFuture;
use nanocode_websocket::{IntoClientRequest, Message};
use org_harness::{Error, SessionBinding, prompt::TurnAuthorization};
pub use org_harness_desk::desk::host::Connection as Phase;
pub use org_harness_workbench::control::Grant;
use org_harness_workbench::{Hand, Workbench, development};
use std::{io::Read, sync::Arc, time::Duration};

pub struct Control {
    pub stop: Signal,
    pub done: Signal,
    pub phase: Atom<Phase>,
}
impl Control {
    pub fn new() -> Self {
        Self {
            stop: Signal::new(),
            done: Signal::new(),
            phase: Atom::new(Phase::Connecting),
        }
    }
}

pub fn validate(url: &str, grant: &Grant) -> Result<()> {
    endpoint(url)?;
    if grant.expires_at_ms <= nanocode_platform::unix_millis() {
        return Err("hand grant has expired; request a new grant".into());
    }
    if grant.token.len() != 64 || !grant.token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid hand grant token".into());
    }
    Ok(())
}

fn endpoint(url: &str) -> Result<nanocode_websocket::client::Request> {
    let request = url
        .into_client_request()
        .map_err(|_| "invalid hand endpoint")?;
    let uri = request.uri();
    if uri.query().is_some()
        || url.contains('#')
        || uri
            .authority()
            .is_none_or(|value| value.as_str().contains('@'))
    {
        return Err("hand endpoint must not contain credentials, a query or fragment".into());
    }
    if uri.scheme_str() != Some("wss")
        && !(uri.scheme_str() == Some("ws")
            && matches!(uri.host(), Some("127.0.0.1" | "localhost" | "[::1]")))
    {
        return Err("hand endpoint requires WSS except on loopback".into());
    }
    Ok(request)
}
struct Lease(u64);
impl TurnAuthorization for Lease {
    fn check<'a>(
        &'a self,
        _: &'a SessionBinding,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if nanocode_platform::unix_millis() >= self.0 {
                return Err(Error::AccessDenied);
            }
            Ok(())
        })
    }
}

pub fn run(url: &str, max_frame_bytes: usize, timeout_ms: u64) -> Result<()> {
    let policy = super::run::policy(timeout_ms, max_frame_bytes)?;
    let mut input = String::new();
    std::io::stdin()
        .take(
            u64::try_from(max_frame_bytes)?
                .checked_add(1)
                .ok_or("frame policy overflow")?,
        )
        .read_to_string(&mut input)?;
    if input.len() > max_frame_bytes {
        return Err("hand grant exceeds frame policy".into());
    }
    let grant: Grant = serde_json::from_str(&input)?;
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(connect(url, grant, policy, None, Arc::new(Control::new())))
}

struct Authorization {
    lease: Lease,
    control: Arc<Control>,
    local: Option<Arc<dyn TurnAuthorization>>,
}
impl TurnAuthorization for Authorization {
    fn check<'a>(
        &'a self,
        binding: &'a SessionBinding,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.control.stop.is_fired() {
                return Err(Error::AccessDenied);
            }
            self.lease.check(binding).await?;
            if let Some(local) = &self.local {
                local.check(binding).await?;
            }
            Ok(())
        })
    }
}

pub async fn connect(
    url: &str,
    grant: Grant,
    policy: SocketPolicy,
    local: Option<Arc<dyn TurnAuthorization>>,
    control: Arc<Control>,
) -> Result<()> {
    std::time::Instant::now()
        .checked_add(Duration::from_millis(
            grant
                .expires_at_ms
                .checked_sub(nanocode_platform::unix_millis())
                .ok_or("hand grant expired")?,
        ))
        .ok_or("hand expiry exceeds host clock range")?;
    let mut request = endpoint(url)?;
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {}", grant.token).parse()?);
    request
        .headers_mut()
        .insert(WIRE_HEADER, WIRE_ZSTD_STREAM.parse()?);
    let authorization = Arc::new(Authorization {
        lease: Lease(grant.expires_at_ms),
        control: control.clone(),
        local,
    });
    authorization.check(&grant.binding).await?;
    let (host, shell) = host(
        grant.binding,
        authorization,
        grant.workbench,
        grant.development,
        std::env::var_os(development::WRAPPER),
    )?;
    let (core, driver) = HandCore::new(
        Arc::new(host),
        ExecutorOptions {
            name: Some("workbench".into()),
            runtime_id: None,
            callback_timeout: Some(policy.request_timeout),
            callback_hold: None,
            device: None,
            tools_only: true,
            environment: None,
            moves: false,
            version: None,
            host_info: None,
        },
        HandActivity::default(),
    );
    let driver = nanocode_executor::spawn(driver);
    let result = nanocode_sync::select! {
        () = control.stop.wait() => Err("hand disconnected locally; dispatched work was not repeated".into()),
        result = attach(request, &core, policy, grant.expires_at_ms, &control) => result,
    };
    core.reset().await;
    driver.abort();
    if let Some(shell) = shell {
        shell.terminate_all().await;
    }
    result
}

/// Builds the hand's tools from the grant. Only a grant that names development gets a shell.
fn host(
    binding: SessionBinding,
    authorization: Arc<dyn TurnAuthorization>,
    workbench: org_harness_workbench::Limits,
    limits: Option<development::Limits>,
    wrapper: Option<std::ffi::OsString>,
) -> Result<(Hand, Option<Arc<development::Shell>>)> {
    let hand = Hand::new(Workbench::new(
        binding.clone(),
        authorization.clone(),
        workbench,
    )?)?;
    let Some(limits) = limits else {
        return Ok((hand, None));
    };
    let wrapper = wrapper.filter(|value| !value.is_empty()).ok_or(
        "the grant names development but ORG_HARNESS_DEV_WRAPPER is unset; refusing to install the shell",
    )?;
    let shell = Arc::new(development::Shell::new(
        binding,
        authorization,
        limits,
        wrapper.into(),
    )?);
    Ok((hand.development(shell.tools()?), Some(shell)))
}

async fn attach(
    request: nanocode_websocket::client::Request,
    core: &HandCore,
    policy: nanocode::code_mode::remote::SocketPolicy,
    expires: u64,
    control: &Control,
) -> Result<()> {
    let config = nanocode_websocket::WebSocketConfig::default()
        .message_bytes_max(policy.max_frame_bytes)
        .frame_bytes_max(policy.max_frame_bytes);
    let connector = if request.uri().scheme_str() == Some("wss") {
        nanocode_websocket::Connector::Rustls(nanocode_tls::native_client_config().await?)
    } else {
        nanocode_websocket::Connector::Plain
    };
    let connect =
        nanocode_websocket::connect_async_tls_with_config(request, Some(config), false, connector);
    let (mut socket, response) =
        nanocode_platform::timeout(policy.request_timeout, connect).await??;
    if response
        .headers()
        .get(WIRE_HEADER)
        .and_then(|value| value.to_str().ok())
        != Some(WIRE_ZSTD_STREAM)
    {
        return Err("hand peer did not negotiate nanocode wire".into());
    }
    let mut encoder = WireEncoder::new();
    let catalog = core.catalog(policy.max_frame_bytes).await?;
    socket
        .send(Message::Binary(encoder.encode_one(&catalog)))
        .await?;
    let (outgoing, mut frames) = mpsc::unbounded_channel();
    let connection = core.connect(outgoing, policy.max_frame_bytes);
    let mut decoder = WireDecoder::new(policy.max_frame_bytes);
    let mut expiry = Box::pin(nanocode_platform::sleep(Duration::from_millis(
        expires
            .checked_sub(nanocode_platform::unix_millis())
            .ok_or("hand lease expired")?,
    )));
    let mut accepted = false;
    let mut admission = Box::pin(nanocode_platform::sleep(policy.request_timeout));
    let result = async {
        loop {
            nanocode_sync::select! {
                () = &mut admission, if !accepted => return Err("hand catalog acceptance timed out".into()),
                () = &mut expiry => return Err("hand lease expired; dispatched work was not repeated".into()),
                frame = frames.recv() => {
                    let frame = frame.ok_or("hand stopped; dispatched work was not repeated")?;
                    socket.send(Message::Binary(encoder.encode_one(&frame))).await?;
                },
                message = socket.next() => match message {
                    Some(Ok(Message::Binary(bytes))) => for text in decoder.decode(&bytes)? {
                        let frame = RemoteFrame::decode(&text, policy.max_frame_bytes)?;
                        if !accepted {
                            if !matches!(&frame, RemoteFrame::Ack { ids } if ids.is_empty()) {
                                return Err("hand peer did not accept the catalog".into());
                            }
                            accepted = true;
                            control.phase.set(Phase::Connected);
                        }
                        core.receive(connection.id, frame);
                    },
                    Some(Ok(Message::Ping(bytes))) => socket.send(Message::Pong(bytes)).await?,
                    Some(Ok(Message::Pong(_))) => {},
                    Some(Ok(Message::Close(_))) | None => return Err("hand disconnected; dispatched work was not repeated".into()),
                    Some(Ok(_)) => return Err("hand requires binary nanocode wire".into()),
                    Some(Err(error)) => return Err(error.into()),
                }
            }
        }
    }.await;
    core.closed(connection.id).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{desk::Policy, fixture};
    use nanocode::code_mode::remote::HandHost;
    use nanocode_tool_host::{FunctionHandler, ToolContext};
    use serde_json::{Value, json};

    fn limits(root: &str, max_sessions: u8, output_bytes: u32) -> development::Limits {
        development::Limits {
            root: root.into(),
            max_sessions,
            output_bytes,
            max_yield_ms: 30_000,
        }
    }

    fn build(
        development: Option<development::Limits>,
        wrapper: Option<&str>,
    ) -> Result<(Hand, Option<Arc<development::Shell>>)> {
        host(
            fixture::binding()?,
            Arc::new(Lease(u64::MAX)),
            Policy::local()?.workbench_limits()?,
            development,
            wrapper.map(Into::into),
        )
    }

    fn names(hand: &Hand) -> Vec<String> {
        nanocode_executor::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(hand.definitions())
            .iter()
            .map(|tool| tool.name().to_owned())
            .collect()
    }

    async fn call(shell: &development::Shell, name: &str, input: Value) -> Result<Value, String> {
        let context = ToolContext::new("check", fixture::SESSION, "call", &[], usize::MAX);
        shell.call(name, input, context).await
    }

    #[test]
    fn grant_without_development_cannot_install_the_shell() -> Result<()> {
        let grant = json!({"token":"0".repeat(64),"binding":fixture::binding()?,
            "workbench":Policy::local()?.workbench_limits()?,"expires_at_ms":u64::MAX});
        let parsed: Grant = serde_json::from_value(grant.clone())?;
        assert!(parsed.development.is_none());
        assert!(!serde_json::to_string(&parsed)?.contains("development"));
        let (hand, shell) = build(parsed.development, Some("/bin/sh"))?;
        assert_eq!(names(&hand), ["workbench_run"]);
        assert!(shell.is_none());
        let mut unknown = grant;
        unknown["shell"] = json!(true);
        assert!(serde_json::from_value::<Grant>(unknown).is_err());
        let error = build(Some(limits("/tmp", 1, 64)), None).err().unwrap();
        assert!(error.to_string().contains(development::WRAPPER));
        for invalid in [
            limits("tmp", 1, 64),
            limits("/tmp/../etc", 1, 64),
            limits("/tmp", 9, 64),
        ] {
            assert!(build(Some(invalid), Some("/bin/sh")).is_err());
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn development_grant_runs_bounded_commands_only_through_the_wrapper() -> Result<()> {
        let scratch =
            std::env::temp_dir().join(format!("dev-hand-{}", nanocode_platform::uuid_v4()));
        std::fs::create_dir_all(&scratch)?;
        let owned = build(
            Some(limits(scratch.to_str().unwrap(), 1, 64)),
            Some("/bin/sh"),
        );
        assert!(
            owned
                .err()
                .unwrap()
                .to_string()
                .contains("must not run as the user")
        );
        if owns_tmp(&scratch)? {
            return Ok(());
        }
        let wrapper = scratch.join("as-agent");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$0.argv\"\nexec \"$@\"\n",
        )?;
        std::fs::set_permissions(
            &wrapper,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )?;
        let (hand, shell) = build(Some(limits("/tmp", 1, 64)), wrapper.to_str())?;
        let mut expected = vec!["workbench_run".to_owned()];
        expected.extend(development::TOOLS.map(String::from));
        assert_eq!(names(&hand), expected);
        let shell = shell.unwrap();
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let ran = call(&shell, "dev_exec_command", json!({"cmd":"pwd; echo done"}))
                    .await
                    .unwrap();
                assert_eq!(ran["exit_code"], 0, "{ran}");
                assert!(
                    ran["output"].as_str().unwrap().contains("/tmp\ndone"),
                    "{ran}"
                );
                let argv = std::fs::read_to_string(scratch.join("as-agent.argv")).unwrap();
                assert_eq!(argv, "bash\n");
                for workdir in ["/etc", "/tmp/../etc", "../etc"] {
                    let refused = call(
                        &shell,
                        "dev_exec_command",
                        json!({"cmd":"true","workdir":workdir}),
                    )
                    .await;
                    assert!(refused.unwrap_err().contains("must stay under /tmp"));
                }
                let long = call(
                    &shell,
                    "dev_exec_command",
                    json!({"cmd":"head -c 5000 /dev/zero | tr '\\0' a"}),
                )
                .await
                .unwrap();
                assert!(long["output"].as_str().unwrap().len() <= 64, "{long}");
                let slow = call(
                    &shell,
                    "dev_exec_command",
                    json!({"cmd":"sleep 30","yield_time_ms":200}),
                )
                .await
                .unwrap();
                let id = slow["session_id"].as_i64().unwrap();
                let second = call(&shell, "dev_exec_command", json!({"cmd":"true"})).await;
                assert!(second.unwrap_err().contains("session limit 1"));
                let listed = call(&shell, "dev_list_sessions", json!({})).await.unwrap();
                assert_eq!(listed["sessions"][0]["cmd"], "sleep 30");
                let stopped = call(&shell, "dev_terminate_session", json!({"session_id":id}))
                    .await
                    .unwrap();
                assert_eq!(stopped["terminated"], true);
                let listed = call(&shell, "dev_list_sessions", json!({})).await.unwrap();
                assert_eq!(listed["sessions"], json!([]));
            });
        std::fs::remove_dir_all(&scratch)?;
        Ok(())
    }

    /// Reports whether this test user owns /tmp, which the hand would rightly refuse as its root.
    #[cfg(unix)]
    fn owns_tmp(scratch: &std::path::Path) -> Result<bool> {
        use std::os::unix::fs::MetadataExt;
        Ok(std::fs::metadata(scratch)?.uid() == std::fs::metadata("/tmp")?.uid())
    }
}
