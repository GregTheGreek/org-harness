use org_harness_crm::{
    self as crm,
    attio::{Request, Transport},
};
pub mod import;
mod semantic;
mod source;
use crate::Result;
use nanocode_durability_core::Sql;
use nanocode_tool_host::embedded::HostFuture;
use org_harness::{Error, Scope};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    num::{NonZeroU64, NonZeroUsize},
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    scope: Scope,
    policy: crm::Policy,
    endpoint: String,
    expires_at_ms: i64,
    timeout_ms: NonZeroU64,
    response_bytes: NonZeroUsize,
    route: Route,
    #[serde(default)]
    sources: Option<source::Settings>,
    #[serde(default)]
    semantic: Option<semantic::Settings>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Route {
    ReviewedRestAdapter,
}

#[derive(Clone)]
pub struct Config {
    settings: Settings,
    transport: Arc<Http>,
    sources: Option<Arc<source::Reader>>,
    semantic: Option<Arc<semantic::Model>>,
}
struct Http {
    settings: Settings,
    token: String,
    write: bool,
    client: nanocode_http::Client,
}
impl Config {
    pub async fn load() -> Result<Option<Self>> {
        let (sender, receiver) = nanocode_sync::oneshot::channel();
        std::thread::Builder::new()
            .name("crm-configuration".into())
            .spawn(move || {
                let _ = sender.send(Self::from_env());
            })?;
        receiver
            .await
            .map_err(|_| "CRM configuration worker stopped before returning its result")?
    }
    fn from_env() -> Result<Option<Self>> {
        let Some(path) = std::env::var_os("CRM_CONFIG") else {
            return Ok(None);
        };
        if std::env::var("CRM_AUTHORIZE").as_deref()
            != Ok("selected-workspace-data-to-reviewed-crm-adapter")
        {
            return Err("set CRM_AUTHORIZE=selected-workspace-data-to-reviewed-crm-adapter only after reviewing the exact account, procedure and writer route".into());
        }
        let settings: Settings = serde_json::from_slice(&std::fs::read(path)?)?;
        if settings.sources.is_some()
            && std::env::var("CRM_SOURCE_AUTHORIZE").as_deref()
                != Ok("existing-session-selected-peer-metadata-only")
        {
            return Err("set CRM_SOURCE_AUTHORIZE=existing-session-selected-peer-metadata-only only after reviewing the existing reader attachment and peer/company mappings".into());
        }
        let write=match std::env::var("CRM_WRITE_AUTHORIZE") {
            Err(std::env::VarError::NotPresent)=>false,
            Ok(value) if value=="designated-writer-exact-reviewed-notes"=>true,
            _=>return Err("unset CRM_WRITE_AUTHORIZE or explicitly authorize the designated writer's exact reviewed notes".into()),
        };
        let token = std::env::var("CRM_TOKEN")?;
        Self::build(settings, token, write, false).map(Some)
    }
    fn build(mut settings: Settings, token: String, write: bool, fixture: bool) -> Result<Self> {
        let url = nanocode_http::Url::parse(&settings.endpoint)?;
        if (!fixture && url.scheme() != "https")
            || (fixture && (url.scheme() != "http" || url.host_str() != Some("127.0.0.1")))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || token.trim().is_empty()
            || token.contains(['\r', '\n'])
        {
            return Err("CRM endpoint must be an explicitly reviewed HTTPS origin/path, without embedded credentials or query; a separate token is required".into());
        }
        settings.endpoint = settings.endpoint.trim_end_matches('/').to_owned();
        if settings.expires_at_ms <= i64::try_from(nanocode_platform::unix_millis())? {
            return Err("CRM host authorization has expired".into());
        }
        let _route = &settings.route;
        let client = nanocode_http::Client::builder()
            .timeout(Duration::from_millis(settings.timeout_ms.get()))
            .redirect(nanocode_http::redirect::Policy::none())
            .build()?;
        let transport = Arc::new(Http {
            settings: settings.clone(),
            token,
            write,
            client,
        });
        let media_policy = settings.semantic.as_ref().and_then(|s| s.media.clone());
        let sources = settings
            .sources
            .clone()
            .map(|s| {
                let reader = source::Reader::new(s)?;
                match &media_policy {
                    Some(policy) => reader.with_media(policy.clone()),
                    None => Ok(reader),
                }
            })
            .transpose()?
            .map(Arc::new);
        if settings.semantic.is_some() && sources.is_none() {
            return Err("semantic collection requires an attached source reader".into());
        }
        let semantic = settings
            .semantic
            .clone()
            .map(|s| semantic::Model::load(s, settings.scope.clone()))
            .transpose()?
            .map(Arc::new);
        Ok(Self {
            semantic,
            settings,
            transport,
            sources,
        })
    }
    pub async fn service(
        &self,
        sql: Arc<dyn Sql + Send + Sync>,
        owner: Scope,
        scope: Scope,
        bytes: NonZeroUsize,
    ) -> Result<Option<crm::Service>> {
        if scope != self.settings.scope {
            return Ok(None);
        }
        let mut service = crm::Service::open(
            sql,
            owner,
            scope,
            self.settings.policy.clone(),
            self.transport.clone(),
            bytes,
        )
        .await?;
        if let (Some(settings), Some(reader)) = (&self.settings.sources, &self.sources) {
            service = service.with_sources(settings.policy.clone(), reader.clone())?;
        }
        if let (Some(settings), Some(model)) = (&self.settings.semantic, &self.semantic) {
            service = service.with_semantic(settings.policy.clone(), model.clone())?;
            if let Some(policy) = &settings.media {
                service = service.with_media(policy.clone())?;
            }
        }
        Ok(Some(service))
    }
}
impl Transport for Http {
    fn authorize<'a>(
        &'a self,
        policy: &'a crm::Policy,
        write: bool,
    ) -> HostFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            if policy != &self.settings.policy
                || (write && !self.write)
                || i64::try_from(nanocode_platform::unix_millis())
                    .map_err(|e| Error::InvalidInput(e.to_string()))?
                    >= self.settings.expires_at_ms
            {
                return Err(Error::AccessDenied);
            }
            Ok(())
        })
    }
    fn request<'a>(&'a self, request: Request) -> HostFuture<'a, Result<Value, Error>> {
        Box::pin(async move {
            self.authorize(&self.settings.policy, request.method == "PATCH")
                .await?;
            if !request.path.starts_with("/v2/")
                || request.path.contains(['?', '#'])
                || request.path.contains("..")
                || !matches!(request.method.as_str(), "GET" | "POST" | "PATCH")
            {
                return Err(Error::AccessDenied);
            }
            let method = nanocode_http::Method::from_bytes(request.method.as_bytes())
                .map_err(|e| Error::InvalidInput(e.to_string()))?;
            let mut call = self
                .client
                .request(
                    method,
                    format!("{}{}", self.settings.endpoint, request.path),
                )
                .bearer_auth(&self.token);
            if let Some(body) = request.body {
                call = call
                    .header("content-type", "application/json")
                    .body(serde_json::to_vec(&body)?);
            }
            let (status,body)=nanocode_http::bounded_text(call,self.settings.response_bytes.get()).await.map_err(|_|Error::InvalidInput("CRM transport failed or exceeded its response budget; inspect the saved run. A dispatched write is uncertain and must not be replayed.".into()))?;
            self.authorize(&self.settings.policy, false).await?;
            if !(200..300).contains(&status) {
                return Err(Error::InvalidInput(format!(
                    "CRM returned HTTP {status}; no fallback or retry was attempted. Inspect the saved run before further work."
                )));
            }
            serde_json::from_str(&body).map_err(Error::from)
        })
    }
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    CollectDay {
        request: crm::collection::Request,
    },
    FillSummaryPlan {
        id: org_harness::RequestId,
        plan: Value,
        digest: String,
    },
    SummaryPlanDigest {
        plan: Value,
    },
    CollectSemantic {
        request: crm::collection::Request,
    },
    SemanticSource {
        id: org_harness::RequestId,
    },
    SourceTargets,
    Sources {
        after: Option<String>,
    },
    Collect {
        request: crm::collection::Request,
    },
    Source {
        id: org_harness::RequestId,
    },
    Context,
    List {
        after: Option<String>,
    },
    Read {
        id: org_harness::RequestId,
    },
    Prepare {
        proposal: Box<crm::Proposal>,
    },
    Execute {
        id: org_harness::RequestId,
        digest: String,
    },
    Reconcile {
        id: org_harness::RequestId,
    },
    Dismiss {
        id: org_harness::RequestId,
        digest: String,
    },
}
pub async fn command(
    service: &crm::Service,
    actor: &org_harness::PrincipalId,
    command: Command,
) -> Result<Value> {
    Ok(match command {
        Command::CollectDay { request } => service.collect_day(request).await?,
        Command::FillSummaryPlan { id, plan, digest } => {
            service.fill_summary_plan(&id, plan, &digest).await?
        }
        Command::SummaryPlanDigest { plan } => json!({"digest":crm::digest(&plan)?}),
        Command::CollectSemantic { request } => service.collect_semantic(request).await?,
        Command::SemanticSource { id } => service.semantic_read(&id).await?,
        Command::Sources { after } => service.source_list(after.as_deref().unwrap_or("")).await?,
        Command::SourceTargets => service.source_targets().await?,
        Command::Collect { request } => service.collect(request).await?,
        Command::Source { id } => service.source_read(&id).await?,
        Command::Context => service.context().await?,
        Command::List { after } => service.list(after.as_deref().unwrap_or("")).await?,
        Command::Read { id } => service.read(&id).await?,
        Command::Prepare { proposal } => json!(service.prepare(*proposal).await?),
        Command::Execute { id, digest } => json!(service.execute(&id, &digest, actor).await?),
        Command::Reconcile { id } => json!(service.reconcile(&id).await?),
        Command::Dismiss { id, digest } => json!(service.dismiss(&id, &digest).await?),
    })
}

#[cfg(test)]
mod checks;
