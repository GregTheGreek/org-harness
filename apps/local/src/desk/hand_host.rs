use super::Policy;
use crate::Result;
use nanocode_http::{Client, Url, bounded_text, redirect};
use org_harness::{Error, SessionBinding};
use org_harness_workbench::control::{Command, Grant, Response, View};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

pub struct Host {
    id: String,
    endpoint: Url,
    credential: String,
    client: Client,
    policy: Policy,
    binding: SessionBinding,
    state: State,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum State {
    Ready { view: Box<View>, hand_url: String },
    Uncertain { reason: String },
}

impl Host {
    pub async fn connect(endpoint: String, credential: String, policy: &Policy) -> Result<Self> {
        let endpoint = endpoint_url(&endpoint)?;
        if credential.is_empty() || !credential.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("invalid host bearer credential".into());
        }
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .referer(false)
            .timeout(Duration::from_millis(policy.request_timeout_ms.get()))
            .build()?;
        let response = request(
            &client,
            &endpoint,
            &credential,
            &Command::Inspect {},
            policy,
        )
        .await?;
        if response.grant.is_some() {
            return Err("host returned a grant without issuance".into());
        }
        validate(&endpoint, &response)?;
        Ok(Self {
            id: nanocode_platform::uuid_v4().to_string(),
            endpoint,
            credential,
            client,
            policy: policy.clone(),
            binding: response.view.binding.clone(),
            state: State::Ready {
                view: Box::new(response.view),
                hand_url: response.hand_url,
            },
        })
    }

    pub fn snapshot(&self) -> Value {
        json!({"id":self.id,"endpoint":self.endpoint.as_str(),"state":self.state})
    }

    pub fn check(&self, id: &str) -> Result<()> {
        if id != self.id {
            return Err(Error::RevisionConflict.into());
        }
        Ok(())
    }

    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }

    pub async fn execute(&mut self, id: &str, command: Command) -> Result<Option<(String, Grant)>> {
        self.check(id)?;
        let issue = match &command {
            Command::Inspect {} => None,
            Command::Issue {
                review,
                expires_at_ms,
            } => {
                self.review(review)?;
                if let State::Ready { view, .. } = &self.state {
                    super::hands::limits(&self.policy, view.policy.workbench)?;
                }
                Some(*expires_at_ms)
            }
            Command::Revoke { review } => {
                self.review(review)?;
                None
            }
        };
        self.state = State::Uncertain { reason: "Host operation may have committed. Refresh cloud state before retrying; no operation was repeated.".into() };
        let response = request(
            &self.client,
            &self.endpoint,
            &self.credential,
            &command,
            &self.policy,
        )
        .await?;
        validate(&self.endpoint, &response)?;
        if response.view.binding != self.binding {
            return Err(
                "host session binding changed; disconnect this host and review its identity again"
                    .into(),
            );
        }
        let attached = match (issue, response.grant) {
            (None, None) => None,
            (Some(expires), Some(grant))
                if grant.binding == self.binding
                    && grant.expires_at_ms == expires
                    && serde_json::to_value(grant.workbench)?
                        == serde_json::to_value(response.view.policy.workbench)? =>
            {
                Some((response.hand_url.clone(), grant))
            }
            _ => return Err(
                "host returned an unexpected grant; refresh state and revoke before reconnecting"
                    .into(),
            ),
        };
        self.state = State::Ready {
            view: Box::new(response.view),
            hand_url: response.hand_url,
        };
        Ok(attached)
    }

    fn review(&self, expected: &str) -> Result<()> {
        if !matches!(&self.state, State::Ready { view, .. } if view.review == expected) {
            return Err(
                "cloud review is stale or uncertain; refresh before changing a grant".into(),
            );
        }
        Ok(())
    }
}

fn endpoint_url(value: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| "invalid host control URL")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("host control URL must not contain credentials, query or fragment".into());
    }
    if url.scheme() != "https"
        && !(url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
    {
        return Err("host control requires HTTPS except on loopback".into());
    }
    Ok(url)
}

fn validate(endpoint: &Url, response: &Response) -> Result<()> {
    let address = if let Some(path) = response.hand_url.strip_prefix("wss:") {
        format!("https:{path}")
    } else if let Some(path) = response.hand_url.strip_prefix("ws:") {
        format!("http:{path}")
    } else {
        return Err("invalid hand protocol from host".into());
    };
    let hand = endpoint_url(&address)?;
    if hand.origin() != endpoint.origin() {
        return Err("hand endpoint must belong to the authenticated control origin".into());
    }
    Ok(())
}

async fn request(
    client: &Client,
    endpoint: &Url,
    credential: &str,
    command: &Command,
    policy: &Policy,
) -> Result<Response> {
    let body = serde_json::to_vec(command)?;
    if body.len() > policy.request_bytes.get() {
        return Err("control request exceeds desk byte policy".into());
    }
    let request = client
        .post(endpoint.as_str())
        .header("authorization", format!("Bearer {credential}"))
        .header("content-type", "application/json")
        .body(body);
    let (status, body) = bounded_text(request, policy.request_bytes.get()).await
        .map_err(|_| "Cloud control unavailable or response invalid. Outcome may be uncertain; refresh before retrying.")?;
    match status {
        200 => serde_json::from_str(&body).map_err(|_| "Invalid host control response. Refresh before retrying.".into()),
        401 | 403 => Err("Host credential expired, revoked or not authorized for this session. Reconnect with an authorized credential.".into()),
        409 => Err("Host refused the reviewed change or its outcome is uncertain. Refresh cloud state before another issue or revoke.".into()),
        300..=399 => Err("Host redirected the control request. Redirects are not followed; use the exact authenticated endpoint.".into()),
        _ => Err("Host control failed. No automatic retry; refresh cloud state before another change.".into()),
    }
}
