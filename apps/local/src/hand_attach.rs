use crate::Result;
use nanocode::code_mode::remote::{
    ExecutorOptions, HandActivity, HandCore, RemoteFrame, SocketPolicy, WIRE_HEADER,
    WIRE_ZSTD_STREAM, WireDecoder, WireEncoder,
};
use nanocode_sync::{Atom, Signal, SinkExt, StreamExt, mpsc};
use nanocode_tool_host::embedded::HostFuture;
use nanocode_websocket::{IntoClientRequest, Message};
use org_harness::{Error, SessionBinding, prompt::TurnAuthorization};
use org_harness_workbench::{Hand, Limits, Workbench};
use serde::{Deserialize, Serialize};
use std::{io::Read, sync::Arc, time::Duration};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    token: String,
    pub binding: SessionBinding,
    pub workbench: Limits,
    pub expires_at_ms: u64,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Phase {
    Connecting,
    Connected,
    Stopped { reason: String },
}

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
    let host = Hand::new(Workbench::new(
        grant.binding,
        authorization,
        grant.workbench,
    )?)?;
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
    result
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
