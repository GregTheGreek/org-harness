use crate::Result;
use nanocode::codex::{
    OpenAiAuth,
    transport::{ResponsesTransport, host::*},
};
use nanocode::{ClaudeClient, ModelSelection, RuntimeBackend};
use nanocode_http::layer::{BoxFuture, Error, Layer, Next, Request, Response, Sender};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

#[derive(Clone)]
pub(crate) enum Credentials {
    Claude(String),
    /// Claude Pro or Max sign-in, stored in nanocode's Claude credential file.
    ClaudeSubscription,
    Codex(OpenAiAuth),
    Antigravity(nanocode::antigravity::Endpoint),
    Pi(nanocode::pi::OpenAiEndpoint),
}

pub(crate) fn selected() -> Result<&'static str> {
    match std::env::var("OPERATOR_BACKEND").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("claude") => Ok("claude"),
        Ok("codex") => Ok("codex"),
        Ok("antigravity") => Ok("antigravity"),
        Ok("pi") => Ok("pi"),
        _ => Err("OPERATOR_BACKEND must name an enabled guarded backend: claude, codex, antigravity or pi; no fallback is allowed".into()),
    }
}

pub(crate) fn authorize(variable: &str, periodic: bool) -> Result<()> {
    let backend = selected()?;
    let provider = match backend {
        "claude" => "anthropic",
        "antigravity" => "google",
        _ => "openai",
    };
    let expected = format!(
        "{}workspace-data-to-{provider}",
        if periodic { "periodic-" } else { "" }
    );
    if std::env::var(variable).as_deref() != Ok(expected.as_str()) {
        return Err(format!("set {variable}={expected} to authorize {}model requests and disclosure of selected workspace data through {backend}; authorization never enables external actions", if periodic { "recurring " } else { "" }).into());
    }
    Ok(())
}

fn secret(name: &str) -> Result<String> {
    let value =
        std::env::var(name).map_err(|_| format!("configure {name} locally, not in chat"))?;
    if value.trim().is_empty() {
        return Err(format!("{name} is empty").into());
    }
    Ok(value)
}

/// A provider subscription that the owner signs in to instead of configuring a key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subscription {
    ChatGpt,
    Claude,
}

/// The subscription the configured backend uses, if any.
pub(crate) fn subscription() -> Option<Subscription> {
    match (selected().ok()?, std::env::var("OPERATOR_AUTH").as_deref()) {
        ("codex", Ok("chatgpt")) => Some(Subscription::ChatGpt),
        ("claude", Ok("subscription")) => Some(Subscription::Claude),
        _ => None,
    }
}

/// The settings API offers Claude for the claude backend and ChatGPT otherwise.
pub(crate) fn settings_subscription() -> Subscription {
    match selected() {
        Ok("claude") => Subscription::Claude,
        _ => Subscription::ChatGpt,
    }
}

pub(crate) async fn signed_in_async(subscription: Subscription) -> Result<bool> {
    match subscription {
        Subscription::ChatGpt => {
            let file = chatgpt_auth_file()?;
            nanocode_executor::spawn_blocking(move || -> Result<bool> {
                match nanocode::oai::auth::chatgpt_auth_status(file) {
                    Ok(_) => Ok(true),
                    Err(nanocode::oai::auth::ChatGptAuthError::Storage { source, .. })
                        if source.kind() == std::io::ErrorKind::NotFound =>
                    {
                        Ok(false)
                    }
                    Err(error) => Err(error.into()),
                }
            })
            .await?
        }
        Subscription::Claude => {
            let status = nanocode::claude::subscription::ClaudeSubscription::home()?
                .status()
                .await?;
            Ok(matches!(
                status,
                nanocode::claude::subscription::ClaudeSubscriptionStatus::Authenticated { .. }
            ))
        }
    }
}

pub(crate) fn signed_in(subscription: Subscription) -> Result<bool> {
    nanocode_executor::block_on_io(signed_in_async(subscription))
}

pub(crate) fn default_model(backend: &str) -> Result<String> {
    Ok(match backend {
        "claude" => nanocode::HarnessFamily::Claude
            .default_model()
            .as_str()
            .to_owned(),
        "codex" | "pi" => nanocode::HarnessFamily::Codex
            .default_model()
            .as_str()
            .to_owned(),
        "antigravity" => nanocode::antigravity::DEFAULT_MODEL.to_owned(),
        _ => return Err("backend has no enabled guarded local adapter".into()),
    })
}

pub(crate) fn chatgpt_auth_file() -> Result<std::path::PathBuf> {
    match std::env::var_os("OPERATOR_AUTH_FILE") {
        Some(path) => Ok(path.into()),
        None => Ok(nanocode::oai::auth::chatgpt_auth_file()?),
    }
}

/// Warning shown before a Claude subscription sign-in.
pub(crate) const CLAUDE_SUBSCRIPTION_WARNING: &str = "Anthropic may not support Claude Pro or Max access through third-party clients, and it can restrict the account. Use an API key if that risk is unacceptable.";

/// Signs in to a Claude Pro or Max subscription for the claude backend. The SDK owns
/// the OAuth exchange, the loopback redirect listener and nanocode's credential file.
pub(crate) fn login_claude() -> Result<()> {
    use std::io::Write;
    writeln!(std::io::stderr(), "Warning: {CLAUDE_SUBSCRIPTION_WARNING}")?;
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let login = nanocode::claude::ClaudeHomeLogin::start_with_paste_fallback().await?;
            writeln!(std::io::stdout(), "{}", login.authorization_url())?;
            writeln!(
                std::io::stderr(),
                "Open the URL above in a browser and sign in. {}",
                if login.requires_paste() {
                    "The localhost callback port is busy, so paste the code the browser shows here."
                } else {
                    "This command receives the localhost redirect. If the browser is on another machine, paste the code or final callback URL here instead."
                }
            )?;
            let (send, pasted) = nanocode_sync::oneshot::channel();
            std::thread::spawn(move || {
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                let _ = send.send(line.trim().to_owned());
            });
            let pasted = async { pasted.await.ok().filter(|code| !code.is_empty()) };
            login.complete_with_paste(pasted).await?;
            writeln!(
                std::io::stderr(),
                "Signed in to Claude.\nUse OPERATOR_BACKEND=claude OPERATOR_AUTH=subscription."
            )?;
            Ok(())
        })
}

/// Signs in to a ChatGPT subscription for the codex backend. The SDK owns the
/// OAuth exchange, the loopback redirect listener and the credential file.
pub(crate) fn login() -> Result<()> {
    use std::io::Write;
    let file = chatgpt_auth_file()?;
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let login =
                nanocode::oai::auth::ChatGptLogin::start_with_paste_fallback(file.clone()).await?;
            writeln!(std::io::stdout(), "{}", login.authorization_url())?;
            writeln!(
                std::io::stderr(),
                "Open the URL above in a browser and sign in. {}",
                if login.requires_paste() {
                    "Localhost ports 1455 and 1457 are busy, so paste the final http://localhost:1455/auth/callback URL here."
                } else {
                    "This command receives the localhost redirect. If the browser is on another machine, paste the final callback URL here instead."
                }
            )?;
            let (send, pasted) = nanocode_sync::oneshot::channel();
            std::thread::spawn(move || {
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                let _ = send.send(line.trim().to_owned());
            });
            let pasted = async { pasted.await.ok().filter(|url| !url.is_empty()) };
            let status = login.complete_with_paste(pasted).await?;
            writeln!(
                std::io::stderr(),
                "Signed in ({} plan). Credentials: {}\nUse OPERATOR_BACKEND=codex OPERATOR_AUTH=chatgpt.",
                status.plan.as_deref().unwrap_or("unknown"),
                file.display()
            )?;
            Ok(())
        })
}

impl Credentials {
    pub(crate) fn from_env() -> Result<Self> {
        Ok(match selected()? {
            "claude" => match std::env::var("OPERATOR_AUTH").as_deref() {
                Err(std::env::VarError::NotPresent) | Ok("api-key") => Self::Claude(secret("ANTHROPIC_API_KEY")?),
                Ok("subscription") => {
                    if !signed_in(Subscription::Claude)? {
                        return Err("OPERATOR_AUTH=subscription requires a Claude sign-in: run org-harness-local login claude or use the owner settings_sign_in command".into());
                    }
                    Self::ClaudeSubscription
                }
                _ => return Err("claude accepts OPERATOR_AUTH=api-key (the default) or subscription, with no account fallback".into()),
            },
            "codex" => {
                let auth = match std::env::var("OPERATOR_AUTH").as_deref() {
                    Ok("chatgpt") => nanocode::oai::auth::load_chatgpt_auth(chatgpt_auth_file()?)?,
                    Ok("api-key") => OpenAiAuth::api_key(secret("OPENAI_API_KEY")?),
                    _ => return Err("codex requires OPERATOR_AUTH=chatgpt or api-key; OPERATOR_AUTH_FILE can select an existing Codex auth.json, with no account fallback".into()),
                };
                auth.validate()?;
                Self::Codex(auth)
            }
            "antigravity" => Self::Antigravity(nanocode::antigravity::Endpoint::from_env(|name| std::env::var(name).ok()).ok_or("configure a nanocode Gemini API or gateway endpoint before enabling antigravity")?),
            "pi" => Self::Pi(nanocode::pi::OpenAiEndpoint {
                base_url: nanocode::pi::DEFAULT_OPENAI_BASE_URL.into(),
                api_key: Some(secret("OPENAI_API_KEY")?),
                subscription: false,
                model_prefix: None,
            }),
            _ => return Err("unsupported backend".into()),
        })
    }
    pub(crate) fn wire(&self, model: &ModelSelection) -> Result<Wire> {
        Ok(match self {
            Self::Claude(_) => Wire::Claude,
            Self::ClaudeSubscription => Wire::ClaudeSubscription,
            Self::Codex(auth) => {
                Wire::Responses(format!("{}/responses", auth.mode().default_api_base_url()))
            }
            Self::Pi(endpoint) => {
                if nanocode::pi::ProviderKind::for_model(model.as_str())
                    != nanocode::pi::ProviderKind::OpenAi
                {
                    return Err("this Pi desk configuration enables only the OpenAI route; choose an OpenAI model or another configured backend".into());
                }
                Wire::Responses(endpoint.responses_url())
            }
            Self::Antigravity(endpoint) => {
                if !matches!(endpoint.route, nanocode::antigravity::Route::GeminiApi) {
                    return Err("this desk currently requires the Gemini API route for bounded antigravity requests; subscription/gateway setup is not enabled".into());
                }
                Wire::Gemini(format!(
                    "{}{}",
                    endpoint.base_url,
                    endpoint.model_path(model.as_str(), "streamGenerateContent?alt=sse")
                ))
            }
        })
    }
    pub(crate) fn client(&self, timeout: Duration) -> Result<Client> {
        Ok(match self {
            Self::Claude(key) => Client::from(
                ClaudeClient::messages_api(
                    "https://api.anthropic.com/v1",
                    key.clone(),
                    timeout,
                    timeout,
                )?
                .with_request_gzip(false),
            ),
            Self::ClaudeSubscription => {
                let provider = nanocode::claude::subscription::ClaudeSubscription::home()?;
                Client::from(
                    ClaudeClient::subscription(ClaudeClient::http_client(), Arc::new(provider))
                        .with_request_gzip(false),
                )
            }
            _ => Client {
                source: Source::Configured(self.clone()),
                layers: Vec::new(),
                sender: None,
            },
        })
    }
}

#[derive(Clone)]
enum Source {
    Claude(ClaudeClient),
    Configured(Credentials),
}
#[derive(Clone)]
pub(crate) struct Client {
    source: Source,
    layers: Vec<Arc<dyn Layer>>,
    sender: Option<Arc<dyn Sender>>,
}
impl From<ClaudeClient> for Client {
    fn from(client: ClaudeClient) -> Self {
        Self {
            source: Source::Claude(client),
            layers: Vec::new(),
            sender: None,
        }
    }
}
impl Client {
    pub(crate) fn with_http_layer(mut self, layer: impl Layer) -> Self {
        self.layers.push(Arc::new(layer));
        self
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn compose(
        self,
        policy: org_harness::prompt::HarnessPolicy,
        model: ModelSelection,
        output: NonZeroU32,
        facts: Arc<nanocode::gates::GateFacts>,
        remote: nanocode::RemoteCodeModeHost,
        tools: Vec<nanocode_tool_host::FunctionTool>,
    ) -> Result<nanocode::Nanocode> {
        self.compose_inner(policy, model, output, Some(facts), Some(remote), tools)
            .await
    }
    pub(crate) async fn ephemeral(
        self,
        policy: org_harness::prompt::HarnessPolicy,
        model: ModelSelection,
        output: NonZeroU32,
    ) -> Result<nanocode::Nanocode> {
        self.compose_inner(policy, model, output, None, None, vec![])
            .await
    }
    async fn compose_inner(
        self,
        policy: org_harness::prompt::HarnessPolicy,
        model: ModelSelection,
        output: NonZeroU32,
        facts: Option<Arc<nanocode::gates::GateFacts>>,
        remote: Option<nanocode::RemoteCodeModeHost>,
        tools: Vec<nanocode_tool_host::FunctionTool>,
    ) -> Result<nanocode::Nanocode> {
        let ephemeral = facts.is_none();
        let layers = Layers(self.layers);
        let runtime = match self.source {
            Source::Claude(client) => {
                compose(
                    |instructions| {
                        Ok(nanocode::ClaudeHarness::new(client.with_http_layer(layers))
                            .direct_tools_for(|_| true)
                            .configure(move |builder| {
                                let builder = if ephemeral {
                                    builder.tools_adapter(|_| {
                                        Ok(nanocode::claude::ClaudeTools::default())
                                    })
                                } else {
                                    builder
                                };
                                Ok(builder.max_tokens(output.get()).environment(
                                    nanocode::claude::ClaudeEnvironment::new()
                                        .project_instructions(instructions.clone()),
                                ))
                            }))
                    },
                    policy,
                    model,
                    facts,
                    remote,
                    tools,
                )
                .await?
            }
            Source::Configured(credentials) => {
                let native = match self.sender {
                    Some(sender) => sender,
                    None => nanocode::pi::native_sender()?,
                };
                let sender = Arc::new(Layered {
                    layers,
                    next: native,
                });
                match credentials {
                    Credentials::Codex(auth) => {
                        let client = nanocode::OpenAi::builder(auth)
                            .model(model.as_str().parse()?)
                            .max_output_tokens(u64::from(output.get()))
                            .transport(ResponsesTransport::Https)
                            .host_transport(Http(sender))
                            .build()?;
                        compose(
                            |instructions| {
                                Ok(nanocode::CodexHarness::new(client)
                                    .headless(true)
                                    .direct_tools_for(|_| true)
                                    .configure(move |builder| {
                                        Ok(builder.additional_instructions(instructions.clone()))
                                    }))
                            },
                            policy,
                            model,
                            facts,
                            remote,
                            tools,
                        )
                        .await?
                    }
                    Credentials::Antigravity(endpoint) => {
                        compose(
                            |instructions| {
                                Ok(WithInstructions {
                                    backend: nanocode::antigravity::AntigravityHarness::new()
                                        .endpoint(endpoint)
                                        .sender(sender)
                                        .direct_tools_for(|_| true),
                                    instructions,
                                })
                            },
                            policy,
                            model,
                            facts,
                            remote,
                            tools,
                        )
                        .await?
                    }
                    Credentials::Pi(endpoint) => {
                        compose(
                            |instructions| {
                                Ok(nanocode::pi::PiHarness::new()
                                    .openai(endpoint)
                                    .sender(sender)
                                    .headless(true)
                                    .instructions(instructions)
                                    .max_output_tokens(output.get()))
                            },
                            policy,
                            model,
                            facts,
                            remote,
                            tools,
                        )
                        .await?
                    }
                    Credentials::Claude(_) | Credentials::ClaudeSubscription => {
                        return Err("invalid Claude transport configuration".into());
                    }
                }
            }
        };
        Ok(runtime)
    }
}

async fn compose<B: RuntimeBackend>(
    configure: impl FnOnce(String) -> Result<B, nanocode::NanocodeError>,
    policy: org_harness::prompt::HarnessPolicy,
    model: ModelSelection,
    facts: Option<Arc<nanocode::gates::GateFacts>>,
    remote: Option<nanocode::RemoteCodeModeHost>,
    tools: Vec<nanocode_tool_host::FunctionTool>,
) -> Result<nanocode::Nanocode> {
    Ok(match facts {
        Some(facts) => {
            org_harness::compose_harness(configure, policy, model, facts, remote, tools).await?
        }
        None => {
            if remote.is_some() || !tools.is_empty() {
                return Err("ephemeral inference must have no hand or tools".into());
            }
            org_harness::compose_ephemeral_harness(configure, policy, model).await?
        }
    })
}

struct WithInstructions<B> {
    backend: B,
    instructions: String,
}
impl<B: RuntimeBackend> RuntimeBackend for WithInstructions<B> {
    fn id(&self) -> nanocode::BackendId {
        self.backend.id()
    }
    fn is_harness(&self) -> bool {
        self.backend.is_harness()
    }
    fn default_model(&self) -> ModelSelection {
        self.backend.default_model()
    }
    fn validate_model(&self, model: &str) -> nanocode::agent::Result<()> {
        self.backend.validate_model(model)
    }
    fn supports_loop_guard(&self) -> bool {
        self.backend.supports_loop_guard()
    }
    fn checkpoint_format(&self) -> Option<Arc<dyn nanocode::durability::CheckpointFormat>> {
        self.backend.checkpoint_format()
    }
    fn gate_extract(&self, tools: Vec<String>) -> Option<Arc<dyn nanocode::gates::Extract>> {
        self.backend.gate_extract(tools)
    }
    fn build(
        &self,
        mut request: nanocode_agent::configuration::RuntimeRequest,
    ) -> nanocode::backend::BackendFuture<nanocode_agent::configuration::AgentResult> {
        request.settings.instructions = Some(self.instructions.clone().into());
        self.backend.build(request)
    }
}

#[derive(Clone)]
pub(crate) enum Wire {
    Claude,
    ClaudeSubscription,
    Responses(String),
    Gemini(String),
}
pub(crate) struct Budget {
    pub(crate) wire: Wire,
    pub(crate) requests: Arc<AtomicU64>,
    pub(crate) limit: NonZeroU64,
    pub(crate) bytes: NonZeroUsize,
    pub(crate) output_tokens: NonZeroU32,
    pub(crate) model: String,
}
impl Layer for Budget {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        self.dispatch(request, next, None)
    }
}

struct Observed(Budget, Arc<AtomicBool>, Arc<AtomicBool>);
impl Layer for Observed {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        self.0.dispatch(request, next, Some(self))
    }
}

impl Budget {
    pub(crate) fn observe_refusals(
        self,
        refused: Arc<AtomicBool>,
        exhausted: Arc<AtomicBool>,
    ) -> impl Layer {
        Observed(self, refused, exhausted)
    }

    fn dispatch<'a>(
        &'a self,
        mut request: Request,
        next: Next<'a>,
        refused: Option<&'a Observed>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        Box::pin(async move {
            if refused.is_some_and(|observed| observed.1.load(Ordering::SeqCst)) {
                return Err(
                    Error::new("prior model request exceeded the payload limit").unsent(true)
                );
            }
            let too_large = || {
                if let Some(observed) = refused {
                    observed.1.store(true, Ordering::SeqCst);
                }
            };
            let (endpoint, field) = match &self.wire {
                Wire::Claude => ("https://api.anthropic.com/v1/messages", "max_tokens"),
                Wire::ClaudeSubscription => (
                    "https://api.anthropic.com/v1/messages?beta=true",
                    "max_tokens",
                ),
                Wire::Responses(url) => (url.as_str(), "max_output_tokens"),
                Wire::Gemini(url) => (url.as_str(), "maxOutputTokens"),
            };
            if request.url != endpoint || request.method != nanocode_http::types::Method::POST {
                return Err(Error::new(
                    "backend request endpoint or method differs from authorized setup",
                )
                .unsent(true));
            }
            let body = request.body.collect().await?;
            if body.len() > self.bytes.get() {
                too_large();
                return Err(Error::new("model request exceeds caller byte budget").unsent(true));
            }
            let mut value: serde_json::Value = serde_json::from_slice(&body)
                .map_err(|e| Error::new(format!("invalid model request: {e}")).unsent(true))?;
            if !matches!(self.wire, Wire::Gemini(_)) && value["model"].as_str() != Some(&self.model)
            {
                return Err(Error::new("model differs from explicit selection").unsent(true));
            }
            if matches!(self.wire, Wire::Gemini(_)) {
                let generation = value
                    .get_mut("generationConfig")
                    .and_then(serde_json::Value::as_object_mut)
                    .ok_or_else(|| Error::new("missing generationConfig").unsent(true))?;
                generation.insert(field.into(), self.output_tokens.get().into());
            } else if value[field].as_u64() != Some(u64::from(self.output_tokens.get())) {
                return Err(
                    Error::new("model request lacks exact caller output-token limit").unsent(true),
                );
            }
            let body =
                serde_json::to_vec(&value).map_err(|e| Error::new(e.to_string()).unsent(true))?;
            if body.len() > self.bytes.get() {
                too_large();
                return Err(
                    Error::new("encoded model request exceeds caller byte budget").unsent(true),
                );
            }
            request.body = body.into();
            self.requests
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                    if n < self.limit.get() {
                        n.checked_add(1)
                    } else {
                        None
                    }
                })
                .map_err(|_| {
                    if let Some(observed) = refused {
                        observed.2.store(true, Ordering::SeqCst);
                    }
                    Error::new("model request limit reached; no further request dispatched")
                        .unsent(true)
                })?;
            let response = next.send(request).await?;
            if response.status.as_u16() == 413 {
                too_large();
            }
            Ok(response)
        })
    }
}

struct Layers(Vec<Arc<dyn Layer>>);
impl Layer for Layers {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, Error>> {
        Box::pin(async move {
            struct End<'a>(Next<'a>);
            impl Sender for End<'_> {
                fn send(
                    &self,
                    request: Request,
                ) -> BoxFuture<'_, std::result::Result<Response, Error>> {
                    self.0.send(request)
                }
            }
            let end = End(next);
            send_layers(&self.0, request, &end).await
        })
    }
}
fn send_layers<'a>(
    layers: &'a [Arc<dyn Layer>],
    request: Request,
    next: &'a dyn Sender,
) -> BoxFuture<'a, std::result::Result<Response, Error>> {
    Box::pin(async move {
        if let Some((first, rest)) = layers.split_first() {
            struct Rest<'a>(&'a [Arc<dyn Layer>], &'a dyn Sender);
            impl Sender for Rest<'_> {
                fn send(
                    &self,
                    request: Request,
                ) -> BoxFuture<'_, std::result::Result<Response, Error>> {
                    send_layers(self.0, request, self.1)
                }
            }
            first.send(request, Next::new(&Rest(rest, next))).await
        } else {
            next.send(request).await
        }
    })
}
struct Layered {
    layers: Layers,
    next: Arc<dyn Sender>,
}
impl Sender for Layered {
    fn send(&self, request: Request) -> BoxFuture<'_, std::result::Result<Response, Error>> {
        self.layers.send(request, Next::new(self.next.as_ref()))
    }
}
struct Http(Arc<dyn Sender>);
impl HostTransport for Http {
    fn connect<'a>(
        &'a self,
        _: HostConnectRequest<'a>,
    ) -> HostFuture<'a, std::result::Result<ConnectedHost, HostError>> {
        Box::pin(async { Err(HostError::new("desk requires budgeted HTTPS")) })
    }
    fn http<'a>(
        &'a self,
        request: HostConnectRequest<'a>,
        body: &'a str,
    ) -> HostFuture<'a, std::result::Result<HostHttpResponse, HostError>> {
        Box::pin(send_http(self.0.as_ref(), request, body))
    }
    fn sleep<'a>(&'a self, _: &'a str, duration: Duration) -> HostFuture<'a, ()> {
        Box::pin(nanocode_executor::sleep(duration))
    }
}

#[cfg(test)]
pub(crate) mod checks;

#[cfg(test)]
mod guard_checks;
