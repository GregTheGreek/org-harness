use super::{
    Operation, Policy,
    team::{Team, token},
};
use crate::Result;
use nanocode_http::{
    Method, StatusCode, header,
    server::{self, Outgoing, Reply, Request},
};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_sync::{mpsc, oneshot};
use serde_json::json;
use std::{
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

type Answer = std::result::Result<serde_json::Value, (StatusCode, String)>;
type Job = (String, Operation, oneshot::Sender<Answer>);

struct Guard(Arc<AtomicUsize>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone)]
struct Web {
    host: String,
    policy: Policy,
    jobs: mpsc::Sender<Job>,
}

#[cfg(test)]
pub(crate) async fn run(
    root: &Path,
    policy: Policy,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
) -> Result<()> {
    run_with_chat(root, policy, review, tasks, None).await
}

pub(crate) async fn run_with_chat(
    root: &Path,
    policy: Policy,
    review: Option<crate::review::Config>,
    tasks: Option<crate::task_worker::Launch>,
    chat: Option<super::conversation::Launch>,
) -> Result<()> {
    let foreground_enabled = chat.is_some();
    let sql = Arc::new(Sqlite::exclusive(
        &root.join(crate::service::files(root)?.database),
        Synchronous::Full,
    )?);
    let token = token();
    let mut team = Team::open(sql.clone(), policy.clone(), token.clone()).await?;
    let chat_waiting = !foreground_enabled && super::conversation::Launch::awaits_sign_in().await?;
    let mut settings = super::settings::Settings::new(
        chat_waiting || (foreground_enabled && crate::backend::subscription().is_some()),
        chat_waiting,
    );
    let owner = policy.scope.principal().clone();
    let mut chat = super::conversation::Chat::open(root, policy.clone(), sql.clone(), chat).await?;
    let listener =
        nanocode_executor::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, policy.port)).await?;
    let host = listener.local_addr()?.to_string();
    let automatic = review.is_some() || tasks.is_some() || foreground_enabled;
    team.automatic_tasks(tasks.as_ref().map(|launch| launch.member().clone()));
    let task_status = if let Some(config) = tasks {
        Some(crate::task_worker::launch(root, policy.clone(), sql.clone(), config).await?)
    } else {
        None
    };
    let review_status = if let Some(review) = review {
        Some(crate::review::launch(root, policy.clone(), sql, review).await?)
    } else {
        None
    };
    let (jobs, mut inbox) = mpsc::channel::<Job>(policy.connections.get());
    let interval = Duration::from_millis(policy.sweep_interval_ms.get());
    nanocode_executor::spawn(async move {
        let mut next = Instant::now() + interval;
        loop {
            match nanocode_platform::timeout(
                next.saturating_duration_since(Instant::now()),
                inbox.recv(),
            )
            .await
            {
                Ok(Some((token, op, answer))) => {
                    let snapshot = matches!(op, Operation::Snapshot { .. });
                    let workflows = matches!(op, Operation::Workflows {});
                    let result = match team.authenticate(&token).await {
                        Ok(principal) => {
                            if principal == owner && settings.take_chat_ready() {
                                let enabled = match nanocode_executor::spawn_blocking(
                                    super::conversation::Launch::from_env,
                                )
                                .await
                                {
                                    Ok(Ok(launch)) => chat.enable(launch).await,
                                    Ok(Err(error)) => Err(error),
                                    Err(error) => Err(error.into()),
                                };
                                if let Err(error) = enabled {
                                    settings.chat_failed(error.to_string());
                                }
                            }
                            let result = if matches!(
                                op,
                                Operation::Settings {}
                                    | Operation::SettingsSignIn {}
                                    | Operation::SettingsSignOut {}
                            ) {
                                let changing = matches!(
                                    op,
                                    Operation::SettingsSignIn {} | Operation::SettingsSignOut {}
                                ) && settings.chat_subscription();
                                match settings
                                    .authorize(principal == owner, &op)
                                    .and_then(|()| if changing { chat.disable() } else { Ok(()) })
                                {
                                    Ok(()) => settings.handle(principal == owner, op).await,
                                    Err(error) => Err(error),
                                }
                            } else if matches!(
                                op,
                                Operation::Conversation { .. }
                                    | Operation::ConversationReceipt { .. }
                                    | Operation::ConversationPage { .. }
                                    | Operation::ConversationQueue { .. }
                                    | Operation::ConversationSend { .. }
                                    | Operation::ConversationStop { .. }
                            ) {
                                chat.handle(&principal, op).await
                            } else if matches!(&op, Operation::SpaceWriter { .. }) {
                                let grants = std::env::var("SPACE_WRITERS").ok();
                                team.handle_with_space_writers(&principal, op, grants.as_deref())
                                    .await
                            } else if let Operation::SpaceStop { space, request } = &op {
                                chat.space_stop(&principal, space, request).await
                            } else if let Operation::SpaceSend { space, .. } = &op {
                                // The post stands on its own; a mention then asks the agent.
                                let space = space.clone();
                                let posted = team.handle(&principal, op).await;
                                if let Ok(message) = &posted
                                    && message["mention"] == true
                                    && let Err(error) =
                                        chat.space_mention(&principal, &space, message).await
                                {
                                    eprintln!(
                                        "local server: the space agent did not answer: {error}"
                                    );
                                }
                                posted
                            } else {
                                if let Operation::SpaceMessages { space, .. } = &op
                                    && let Err(error) = chat.space_recover(space).await
                                {
                                    eprintln!("local server: space reply recovery failed: {error}");
                                }
                                team.handle(&principal, op).await
                            };
                            result.and_then(|mut value| {
                                // Periodic review runs in this host, so only the host can report it.
                                if workflows && let Some(list) = value["workflows"].as_array_mut() {
                                    let review = review_status.as_ref().filter(|status| status.member() == &principal);
                                    let at = list.iter().position(|workflow| workflow["status"] == "template").unwrap_or(list.len());
                                    list.insert(at, serde_json::to_value(remorse_team::workflows::model_review(
                                        review.is_some(),
                                        review.map_or(0, |status| status.remaining()),
                                        review.is_some_and(|status| status.start_failed()),
                                    ))?);
                                    if let Some(worker) = task_status.as_ref().map(|status| status.snapshot(&principal)).filter(|worker| worker["enabled"] == true) {
                                        let spent = worker["turns_remaining"] == 0 || worker["requests_attempted"].as_u64() >= worker["request_limit"].as_u64();
                                        remorse_team::workflows::task_worker_stopped(list, spent, worker["scheduling_failed"] == true);
                                    }
                                }
                                if snapshot {
                                    value["foreground"] = chat.snapshot(&principal);
                                    value["task_worker"] = task_status.as_ref().map(|status| status.snapshot(&principal)).unwrap_or_else(|| json!({"enabled":false}));
                                    value["model_review"] = match review_status.as_ref().filter(|status| status.member() == &principal) {
                                        Some(status) => json!({"enabled":status.remaining()>0,"reviews_remaining":status.remaining(),"start_failed":status.start_failed(),"history_enabled":status.history_enabled() && status.remaining()>0,"history_failed":status.history_failed()}),
                                        None => json!({"enabled":false}),
                                    };
                                }
                                Ok(value)
                            }).map_err(|error| (StatusCode::CONFLICT, error.to_string()))
                        }
                        Err(error)
                            if matches!(
                                error.downcast_ref::<remorse::Error>(),
                                Some(remorse::Error::AccessDenied)
                            ) =>
                        {
                            Err((
                                StatusCode::UNAUTHORIZED,
                                "Access expired or revoked; request a new member credential".into(),
                            ))
                        }
                        Err(_) => Err((
                            StatusCode::SERVICE_UNAVAILABLE,
                            "Membership storage unavailable; no operation was authorized".into(),
                        )),
                    };
                    let _ = answer.send(result);
                }
                Ok(None) => return,
                Err(_) => {}
            }
            if Instant::now() >= next {
                if let Err(error) = team.sweep().await {
                    eprintln!("local server: member source pass failed: {error}");
                }
                next = Instant::now() + interval;
            }
        }
    });
    let web = Web {
        host: host.clone(),
        policy,
        jobs,
    };
    let url = format!("http://{host}/#token={token}");
    let marker = root.join(format!(".local-url-{}.tmp", nanocode_platform::uuid_v4()));
    nanocode_executor::fs::write(&marker, format!("{url}\n")).await?;
    nanocode_executor::fs::rename(&marker, root.join("local-url.txt")).await?;
    writeln!(
        std::io::stdout(),
        "Harness API: {url}\nState: {}\nLocal-only JSON API; no browser UI. {} Keep this connection descriptor private. Ctrl-C stops the service; state survives.",
        root.display(),
        if automatic {
            "Model work explicitly enabled; inspect the snapshot for foreground/task/review limits."
        } else {
            "No model or provider calls."
        }
    )?;
    let connections = Arc::new(AtomicUsize::new(0));
    loop {
        let (stream, _) = listener.accept().await?;
        if connections
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < web.policy.connections.get()).then_some(count + 1)
            })
            .is_err()
        {
            drop(stream);
            continue;
        }
        let guard = Guard(connections.clone());
        let web = web.clone();
        nanocode_executor::spawn(async move {
            let _guard = guard;
            let duration = Duration::from_millis(web.policy.request_timeout_ms.get());
            let result = nanocode_platform::timeout(
                duration,
                server::serve(
                    Box::new(stream),
                    server::Options {
                        header_read_timeout: Some(duration),
                    },
                    move |request| {
                        let web = web.clone();
                        async move { web.handle(request).await }
                    },
                ),
            )
            .await;
            if let Ok(Err(_)) = result {
                eprintln!("local server: invalid or interrupted local HTTP connection");
            }
        });
    }
}

impl Web {
    fn permitted(&self, request: &Request) -> bool {
        let text = |name: &str| {
            request
                .headers
                .get(name)
                .and_then(|value| value.to_str().ok())
        };
        if text("host") != Some(self.host.as_str()) {
            return false;
        }
        if text("origin").is_some_and(|origin| origin != format!("http://{}", self.host)) {
            return false;
        }
        if text("sec-fetch-site").is_some_and(|site| site != "same-origin" && site != "none") {
            return false;
        }
        true
    }

    async fn handle(&self, mut request: Request) -> Reply {
        if !self.permitted(&request) {
            return problem(StatusCode::FORBIDDEN, "Local origin required");
        }
        if request.method != Method::POST || request.target != "/api" {
            return problem(StatusCode::NOT_FOUND, "Not found");
        }
        let Some(token) = request
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::to_owned)
        else {
            return problem(
                StatusCode::UNAUTHORIZED,
                "Member bearer credential required",
            );
        };
        if request
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            != Some("application/json")
        {
            return problem(StatusCode::UNSUPPORTED_MEDIA_TYPE, "JSON required");
        }
        let mut body = Vec::new();
        loop {
            match request.body.chunk().await {
                Ok(Some(chunk))
                    if body
                        .len()
                        .checked_add(chunk.len())
                        .is_some_and(|len| len <= self.policy.request_bytes.get()) =>
                {
                    body.extend_from_slice(&chunk)
                }
                Ok(Some(_)) => {
                    return problem(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Request exceeds configured request_bytes",
                    );
                }
                Ok(None) => break,
                Err(_) => return problem(StatusCode::BAD_REQUEST, "Incomplete request"),
            }
        }
        let operation = match serde_json::from_slice::<Operation>(&body) {
            Ok(operation) => operation,
            Err(_) => return problem(StatusCode::BAD_REQUEST, "Invalid operation or fields"),
        };
        let (answer, result) = oneshot::channel();
        if self.jobs.send((token, operation, answer)).await.is_err() {
            return problem(StatusCode::SERVICE_UNAVAILABLE, "Server worker stopped");
        }
        match result.await {
            Ok(Ok(value)) => match serde_json::to_vec(&value) {
                Ok(bytes) if bytes.len() <= self.policy.workspace_bytes.get() => {
                    reply(StatusCode::OK, "application/json", bytes)
                }
                _ => problem(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "Result exceeds configured workspace_bytes; narrow the query or raise the local policy",
                ),
            },
            Ok(Err((status, error))) => problem(status, &error),
            Err(_) => problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "Outcome uncertain; reload canonical state before retrying",
            ),
        }
    }
}

fn problem(status: StatusCode, message: &str) -> Reply {
    reply(
        status,
        "application/json",
        json!({"error":message}).to_string().into_bytes(),
    )
}
fn reply(status: StatusCode, content_type: &str, bytes: Vec<u8>) -> Reply {
    let mut result = Reply::new(status, Outgoing::Full(bytes.into()));
    for (key, value) in [
        ("content-type", content_type),
        ("cache-control", "no-store"),
        ("connection", "close"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    ] {
        result.headers.insert(
            key,
            header::HeaderValue::from_str(value).expect("static header"),
        );
    }
    result
}
