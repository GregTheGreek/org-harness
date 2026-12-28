#[cfg(test)]
use crate::roles::{LegacyRole, PromptVersion};
use crate::{Result, hand, run, service::Policy};
#[cfg(test)]
use nanocode::Thinking;
#[cfg(test)]
use nanocode::{ClaudeClient, ClaudeModel};
use nanocode::{PromptRequest, agent::events::AgentEventKind, gates};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{
    AccountId, ContextSnapshot, PrincipalId, RoleId, SessionBinding, SessionId, SessionRegistry,
    TaskId, memory::MemoryLimits, organization::OrganizationStore,
};
#[cfg(test)]
use remorse::{
    Revision,
    actions::ActionStore,
    memory::{MemorySpace, MemoryStore},
    records::RecordStore,
};
use std::{
    io::{Read, Write},
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::Path,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

#[cfg(test)]
mod catalog;
#[cfg(test)]
mod history;
#[cfg(test)]
mod workflow;

#[derive(Clone)]
pub(crate) struct Config {
    pub(crate) model: nanocode::ModelSelection,
    pub(crate) requests: NonZeroU64,
    pub(crate) output_tokens: NonZeroU32,
    pub(crate) request_bytes: NonZeroUsize,
    pub(crate) timeout_ms: NonZeroU64,
    pub(crate) credentials: crate::backend::Credentials,
}

impl Config {
    pub(crate) fn from_env() -> Result<Self> {
        Self::load(false)?.ok_or_else(|| "operator credentials are required".into())
    }

    pub(crate) fn load(wait_for_sign_in: bool) -> Result<Option<Self>> {
        crate::backend::authorize("OPERATOR_AUTHORIZE", false)?;
        let model = nanocode::ModelSelection::new(
            nanocode::BackendId::new(crate::backend::selected()?),
            std::env::var("OPERATOR_MODEL")?,
        );
        model.validate()?;
        let requests = std::env::var("OPERATOR_MAX_REQUESTS")?.parse()?;
        let output_tokens = std::env::var("OPERATOR_MAX_OUTPUT_TOKENS")?.parse()?;
        let request_bytes = std::env::var("OPERATOR_MAX_REQUEST_BYTES")?.parse()?;
        let timeout_ms: NonZeroU64 = std::env::var("OPERATOR_TIMEOUT_MS")?.parse()?;
        std::time::Instant::now()
            .checked_add(Duration::from_millis(timeout_ms.get()))
            .ok_or("operator timeout exceeds host clock range")?;
        if wait_for_sign_in
            && let Some(subscription) = crate::backend::subscription()
            && !crate::backend::signed_in(subscription)?
        {
            return Ok(None);
        }
        let credentials = crate::backend::Credentials::from_env()?;
        credentials.wire(&model)?;
        Ok(Some(Self {
            model,
            requests,
            output_tokens,
            request_bytes,
            timeout_ms,
            credentials,
        }))
    }

    pub(crate) fn client_base(&self) -> Result<crate::backend::Client> {
        self.credentials
            .client(Duration::from_millis(self.timeout_ms.get()))
    }
    pub(crate) fn budget(&self) -> Result<crate::backend::Budget> {
        Ok(crate::backend::Budget {
            wire: self.credentials.wire(&self.model)?,
            requests: Arc::new(AtomicU64::new(0)),
            limit: self.requests,
            bytes: self.request_bytes,
            output_tokens: self.output_tokens,
            model: self.model.as_str().to_owned(),
        })
    }
    pub(crate) fn client(&self) -> Result<crate::backend::Client> {
        Ok(self.client_base()?.with_http_layer(self.budget()?))
    }
}

pub fn run(root: &Path, member: &str, session: &str, role: &str) -> Result<()> {
    let config = Config::from_env()?;
    let client = config.client()?;
    let policy: Policy =
        serde_json::from_slice(&std::fs::read(root.join(crate::service::CONFIG))?)?;
    let mut prompt = String::new();
    std::io::stdin()
        .take(u64::try_from(policy.request_bytes.get())?.saturating_add(1))
        .read_to_string(&mut prompt)?;
    if prompt.trim().is_empty() || prompt.len() > policy.request_bytes.get() {
        return Err("prompt must be nonempty and fit the server's request byte limit".into());
    }
    let member = PrincipalId::new(member)?;
    let session = if session == "new" {
        None
    } else {
        Some(SessionId::new(session)?)
    };
    let role = RoleId::new(role)?;
    let record_user_turns = match std::env::var("OPERATOR_RECORD_USER_TURNS") {
        Ok(value) if value == "review-explicit-user-prompts" => true,
        Err(std::env::VarError::NotPresent) => false,
        _ => return Err("unset OPERATOR_RECORD_USER_TURNS, or set it to review-explicit-user-prompts to save your new prompts for possible model review".into()),
    };
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(crate::service::LOCK))?;
    lock.try_lock()
        .map_err(|_| "stop the server or other operator before starting this operator")?;
    writeln!(
        std::io::stderr(),
        "Model requests are enabled: your prompt and accessed workspace data can be sent to the explicitly configured provider. No provider send tools are installed; drafts require review."
    )?;
    writeln!(
        std::io::stderr(),
        "Each admitted turn includes workspace status, bound-account action metadata, and the first configured page of each authorized memory index. Index metadata and accessed note/draft bodies remain in runtime history."
    )?;
    writeln!(
        std::io::stderr(),
        "The operator can retrieve retained native history for this member, project and account. Retrieved conversation text can be sent to the model; other members' transcripts remain excluded. History recall does not enable learning review or publication."
    )?;
    if record_user_turns {
        writeln!(
            std::io::stderr(),
            "New user prompts will be stored as private review sources before dispatch, even if the model request fails. An explicitly enabled automatic reviewer may later transmit them; earlier history and assistant replies are not included. Paused learning skips capture."
        )?;
    }
    let timeout = Duration::from_millis(config.timeout_ms.get());
    std::time::Instant::now()
        .checked_add(timeout)
        .ok_or("operator timeout exceeds the host clock range")?;
    writeln!(
        std::io::stderr(),
        "Model: {}; limit: {} requests, {} output tokens/request, {} bytes/request, {} ms total. These limits are not a dollar cap.",
        config.model.as_str(),
        config.requests,
        config.output_tokens,
        config.request_bytes,
        config.timeout_ms
    )?;
    let result = nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            nanocode_platform::timeout(
                timeout,
                turn(
                    root,
                    policy,
                    member,
                    session,
                    role,
                    prompt,
                    client,
                    config.model,
                    config.output_tokens,
                    run::policy(config.timeout_ms.get(), config.request_bytes.get())?,
                    record_user_turns,
                ),
            )
            .await?
        });
    drop(lock);
    result.map_err(|error| format!("operator stopped: {error}. A draft may already exist; inspect the server before retrying. If a session ID was printed, it may be used to resume.").into())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn turn(
    root: &Path,
    policy: Policy,
    member: PrincipalId,
    session: Option<SessionId>,
    role: RoleId,
    prompt: String,
    client: impl Into<crate::backend::Client>,
    model: impl Into<nanocode::ModelSelection>,
    output_tokens: NonZeroU32,
    socket: nanocode::code_mode::remote::SocketPolicy,
    record_user_turns: bool,
) -> Result<()> {
    let sql = Arc::new(Sqlite::exclusive(
        &root.join(crate::service::DATABASE),
        Synchronous::Full,
    )?);
    let result = turn_open(
        root,
        policy,
        member,
        session,
        role,
        prompt,
        client,
        model,
        output_tokens,
        socket,
        sql.clone(),
        record_user_turns,
    )
    .await;
    let close = sql.close().await;
    result?;
    close?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn turn_open(
    root: &Path,
    policy: Policy,
    member: PrincipalId,
    session: Option<SessionId>,
    role: RoleId,
    prompt: String,
    client: impl Into<crate::backend::Client>,
    model: impl Into<nanocode::ModelSelection>,
    output_tokens: NonZeroU32,
    socket: nanocode::code_mode::remote::SocketPolicy,
    sql: Arc<Sqlite>,
    record_user_turns: bool,
) -> Result<()> {
    execute_open(
        root,
        policy,
        member,
        Execution::Foreground {
            session,
            role,
            prompt,
            record_user_turns,
        },
        client,
        model,
        output_tokens,
        socket,
        sql,
    )
    .await
}

pub(crate) trait ConversationOutput: Send + Sync {
    fn event<'a>(
        &'a self,
        event: &'a nanocode::agent::events::AgentEvent,
    ) -> nanocode_tool_host::embedded::HostFuture<'a, Result<()>>;
    fn answer(&self, answer: String) -> Result<()>;
}

pub(crate) enum Execution {
    Conversation {
        session: Option<SessionId>,
        history: Option<remorse::conversation::ForegroundHistory>,
        budget: (NonZeroU64, Arc<AtomicU64>),
        role: RoleId,
        prompt: String,
        request: String,
        output: Arc<dyn ConversationOutput>,
        authorization: Arc<dyn remorse::TurnAuthorization>,
        cancel: Option<nanocode_sync::oneshot::Receiver<()>>,
        timeout: Duration,
        /// A space's own registered session, for a turn a member asked of the
        /// space's agent. `request` is then the space turn the harness rechecks.
        space: Option<Box<SessionBinding>>,
    },
    Foreground {
        session: Option<SessionId>,
        role: RoleId,
        prompt: String,
        record_user_turns: bool,
    },
    Task {
        binding: Box<SessionBinding>,
    },
    AutomaticTask {
        readback: Option<Box<remorse::tasks::ReadbackRoute>>,
        binding: Box<SessionBinding>,
        authorization: Arc<dyn remorse::TurnAuthorization>,
        timeout: Duration,
    },
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_open(
    root: &Path,
    policy: Policy,
    member: PrincipalId,
    mut input: Execution,
    client: impl Into<crate::backend::Client>,
    model: impl Into<nanocode::ModelSelection>,
    output_tokens: NonZeroU32,
    socket: nanocode::code_mode::remote::SocketPolicy,
    sql: Arc<Sqlite>,
) -> nanocode_tool_host::embedded::HostFuture<'_, Result<()>> {
    let client = client.into();
    let model = model.into();
    Box::pin(async move {
        let deadline = if let Execution::AutomaticTask { timeout, .. }
        | Execution::Conversation { timeout, .. } = &input
        {
            Some(
                std::time::Instant::now()
                    .checked_add(*timeout)
                    .ok_or("task timeout exceeds host clock range")?,
            )
        } else {
            None
        };
        let directory =
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?;
        let access = directory.load().await?.access(&member)?;
        let scope = access.scope().clone();
        let registry = SessionRegistry::open(sql.clone()).await?;
        let roles = crate::roles::open(sql.clone(), &policy).await?;
        let task_mode = matches!(
            &input,
            Execution::Task { .. } | Execution::AutomaticTask { .. }
        );
        let space = match &input {
            Execution::Conversation {
                space: Some(binding),
                request,
                ..
            } => Some((binding.as_ref().clone(), remorse::RequestId::new(request)?)),
            _ => None,
        };
        let (mut binding, fresh) = match &input {
            Execution::Conversation {
                space: Some(binding),
                role,
                ..
            } => {
                if binding
                    .context()
                    .scope()
                    .principal()
                    .as_str()
                    .starts_with("space:")
                    && crate::roles::for_binding(&roles, binding).await?.id == *role
                {
                    (binding.as_ref().clone(), false)
                } else {
                    return Err("not a space session for this role".into());
                }
            }
            Execution::Task { binding } | Execution::AutomaticTask { binding, .. } => {
                binding.authorize(&scope)?;
                if binding.context().revision().as_str() != "task-v1"
                    && remorse::roles::parse_pin(binding.context().revision()).is_none()
                    && !(binding.context().revision().as_str()
                        == crate::roles::PromptVersion::V3.revision()
                        && binding.context().catalog().is_some())
                {
                    return Err("unsupported task policy version".into());
                }
                crate::roles::for_binding(&roles, binding).await?;
                remorse::tasks::ScopedTasks::open(
                    sql.clone(),
                    scope.clone(),
                    policy.workspace_bytes,
                )
                .await?
                .read(binding.context().task())
                .await?
                .authorize(binding)?;
                (binding.as_ref().clone(), false)
            }
            Execution::Foreground { session, role, .. }
            | Execution::Conversation { session, role, .. } => {
                let fresh = session.is_none();
                let session = session
                    .clone()
                    .unwrap_or(SessionId::new(nanocode_platform::uuid_v7().to_string())?);
                let binding = if fresh {
                    let role = crate::roles::latest(&roles, role).await?;
                    SessionBinding::new(
                        session.clone(),
                        ContextSnapshot::new(
                            scope.clone(),
                            TaskId::new(session.as_str())?,
                            AccountId::new("local-imports")?,
                            role.revision,
                            vec![],
                            role.policy,
                        )?
                        .with_preference_profile(
                            remorse::preferences::load(
                                &remorse::memory::MemoryStore::open(sql.clone())
                                    .await?
                                    .scoped(access.clone()),
                                policy.request_bytes,
                            )
                            .await?,
                            policy.request_bytes,
                        )?,
                    )
                } else {
                    let binding = registry.load(&scope, &session).await?;
                    if !crate::roles::is_operator_binding(&roles, &binding).await?
                        || crate::roles::for_binding(&roles, &binding).await?.id != *role
                    {
                        return Err("this session belongs to a different role or operating policy; start a new session".into());
                    }
                    binding
                };
                (binding, fresh)
            }
        };
        if fresh {
            let catalog = remorse::catalog::CatalogStore::open(
                sql.clone(),
                scope.clone(),
                binding.context().read_account().clone(),
                policy.workspace_bytes,
            )
            .await?;
            binding = SessionBinding::new(
                binding.session().clone(),
                catalog
                    .prepare(binding.context().clone(), policy.request_bytes)
                    .await?,
            );
        }
        let mut brain = remorse::brain::Brain::open(
            sql.clone(),
            policy.scope.clone(),
            binding.clone(),
            remorse::brain::BrainLimits {
                state_bytes: policy.workspace_bytes,
                memory: MemoryLimits {
                    page_items: policy.memory_page_items,
                    result_bytes: policy.request_bytes,
                },
            },
        )
        .await?;
        if let Some((_, request)) = &space {
            brain = brain.for_space_turn(request.clone());
        }
        if let Execution::Conversation {
            request, prompt, ..
        } = &input
        {
            brain = brain.with_turn(remorse::records::CurrentTurn {
                request: remorse::RequestId::new(request)?,
                prompt: prompt.clone(),
            })?;
        }
        let brain = Arc::new(brain);
        let records = brain.records().clone();
        let mut prompt_context = remorse::prompt::HarnessPolicy::from_brain(brain.clone())?;
        if let Execution::AutomaticTask { authorization, .. }
        | Execution::Conversation { authorization, .. } = &input
        {
            authorization.check(&binding).await?;
            prompt_context = prompt_context.authorization(authorization.clone());
        }
        if let Execution::Conversation {
            space: None,
            history,
            budget,
            ..
        } = &input
        {
            prompt_context = prompt_context
                .foreground_with_context(history.clone())
                .request_budget(budget.0, budget.1.clone());
        }
        let role = crate::roles::for_tasks(&roles, &binding).await?;
        let factory: Arc<dyn remorse::tasks::TaskBindingFactory> =
            if binding.context().catalog().is_some() || space.is_some() {
                Arc::new(crate::task::PinnedBindingFactory(binding.context().clone()))
            } else {
                Arc::new(crate::task::BindingFactory {
                    scope: scope.clone(),
                    role,
                })
            };
        let mut tools = brain.tools(factory)?;
        let tasks = brain.tasks().clone();
        let mut client = client;
        if let Execution::Conversation {
            space: None,
            request,
            ..
        } = &input
            && let Some(page) = brain.resolutions(remorse::RequestId::new(request)?).await?
        {
            prompt_context = prompt_context.with_resolutions(page.clone());
            client = client.with_http_layer(remorse::prompt::ResolutionInput::new(
                brain.clone(),
                page,
                model.backend.as_str(),
            ));
        }
        let task_log = if task_mode {
            let log =
                crate::task::prepare(sql.clone(), &tasks, &binding, policy.request_bytes).await?;
            let pending = log.pending().await?;
            let [queued] = pending.as_slice() else {
                return Err("task requires one queued continuation; start it, answer its question, or tick a due follow-up first".into());
            };
            client = client.with_http_layer(remorse::tasks::TaskInputLayer::new(
                tasks.clone(),
                &binding,
                queued,
                model.backend.as_str(),
            )?);
            prompt_context = prompt_context.task(tasks.clone(), policy.request_bytes)?;
            let readback = match &input {
                Execution::AutomaticTask { readback, .. } => readback.as_deref().cloned(),
                _ => None,
            };
            tools.extend(
                remorse::tasks::TaskTools::new(binding.clone(), tasks, policy.request_bytes)?
                    .with_readback(readback)
                    .into_tools(),
            );
            Some(log)
        } else {
            None
        };
        // A space never uses a member's connectors.
        if space.is_none()
            && let Some(config) = crate::crm::Config::load().await?
            && let Some(service) = config
                .service(
                    sql.clone(),
                    policy.scope.clone(),
                    scope.clone(),
                    policy.workspace_bytes,
                )
                .await?
        {
            tools.extend(service.tools(binding.clone())?);
        }
        let history_gates = gates::home_gates(&root.join("operator-runtime")).await?;
        if matches!(&input, Execution::Conversation { space: None, .. })
            && binding.branch().is_none()
            && !task_mode
        {
            tools.push(brain.discovery_tool());
        }
        tools.push(brain.history_tool(
            history_gates.clone(),
            nanocode::log_query::QueryBounds {
                max_rows: policy.memory_page_items.get(),
                max_bytes: policy.request_bytes.get().try_into()?,
                statement_timeout: socket.request_timeout,
                ..nanocode::log_query::QueryBounds::default()
            },
        )?);
        let (sessions, logs) = gates::gate_sessions(
            history_gates,
            Arc::new(gates::ClaudeExtract::new(Vec::new())),
        );
        if binding.branch().is_some() && model.family().as_str() == "pi" {
            return Err("This backend cannot inherit a private transcript".into());
        }
        let prepared = !task_mode
            && !fresh
            && registry
                .start_state(binding.context().scope(), binding.session())
                .await?
                == Some(remorse::SessionStart::Prepared);
        if prepared && logs.facts().holds(binding.session().as_str()).await? {
            return Err("prepared session already has native state; refusing to replay it".into());
        }
        let fresh = if task_mode {
            !logs.facts().holds(binding.session().as_str()).await?
        } else {
            fresh || prepared
        };
        if !fresh {
            use nanocode_durability_core::StateStore;
            let summary = gates::GateStateStore::new(Arc::clone(logs.facts()))
                .read_summary(binding.session().as_str())
                .await?
                .ok_or("session metadata is unavailable; refusing to choose another backend")?;
            if summary.attributes.get("family").map(String::as_str) != Some(model.family().as_str())
                || summary.attributes.get("model").map(String::as_str) != Some(model.as_str())
            {
                return Err("session belongs to a different backend or model; restore its original selection or start a new session".into());
            }
        }
        let mut workbench = remorse_workbench::Workbench::new(
            binding.clone(),
            brain.clone(),
            policy.workbench_limits()?,
        )?;
        if space.is_none() {
            workbench = workbench.local_artifacts(brain.artifacts().clone())?;
        }
        if let Execution::AutomaticTask { authorization, .. }
        | Execution::Conversation { authorization, .. } = &input
        {
            workbench = workbench.authorization(authorization.clone());
        }
        let hand = hand::connect_tools(root, socket, vec![workbench.into_tool()?]).await?;
        let hand_task = crate::run::AbortOnDrop(hand.task);
        let runtime = client
            .with_http_layer(remorse::prompt::authorize_requests(
                binding.clone(),
                brain.clone(),
            ))
            .compose(
                prompt_context,
                model.clone(),
                output_tokens,
                Arc::clone(logs.facts()),
                hand.host,
                tools,
            )
            .await?;
        let session = binding.session().clone();
        let cancel = if let Execution::Conversation { cancel, .. } = &mut input {
            cancel.take()
        } else {
            None
        };
        let active_agent = nanocode_sync::Atom::new(None::<nanocode::Agent>);
        let work = Box::pin(async {
            if prepared {
                registry.claim_start(&binding).await?;
            }
            let (agent, events) = if fresh {
                runtime.spawn().session_id(session.as_str()).build().await?
            } else {
                runtime.open_session(session.as_str()).await?
            };
            let agent = if fresh && let Some(branch) = binding.branch() {
                agent.with_transcript(branch.read(&*sql, &binding).await?)?
            } else {
                agent
            };
            active_agent.set(Some(agent.clone()));
            if fresh {
                registry.register(&binding).await?;
            }
            writeln!(std::io::stderr(), "Session: {}", session.as_str())?;
            if let Some(log) = task_log {
                agent.leave_interrupted_turns_to_host();
                return crate::task::drive(
                    nanocode::session_host::Attach {
                        runtime: (*runtime).clone(),
                        agent,
                        events,
                        model: model.as_str().into(),
                    },
                    log,
                )
                .await;
            }
            let (prompt, record_user_turns, request, output) = match &input {
                Execution::Foreground {
                    prompt,
                    record_user_turns,
                    ..
                } => (
                    prompt,
                    *record_user_turns,
                    nanocode_platform::uuid_v4().to_string(),
                    None,
                ),
                Execution::Conversation {
                    prompt,
                    request,
                    output,
                    ..
                } => (prompt, false, request.clone(), Some(output)),
                _ => return Err("task admission was not prepared".into()),
            };
            agent.leave_interrupted_turns_to_host();
            if matches!(input, Execution::Foreground { .. }) {
                remorse::history::OperatorInputs::open(
                    sql.clone(),
                    binding.clone(),
                    policy.workspace_bytes,
                )
                .await?
                .record(&remorse::RequestId::new(&request)?, prompt)
                .await?;
            }
            if record_user_turns {
                let mut state = records.load().await?;
                if state.learning_enabled {
                    state.apply(
                        remorse::records::Command::CaptureUserTurn {
                            session: session.clone(),
                            request: remorse::RequestId::new(&request)?,
                            content: prompt.clone(),
                        },
                        crate::service::now()?,
                    )?;
                    records.save(&state).await?;
                } else {
                    writeln!(
                        std::io::stderr(),
                        "Learning is paused; this user prompt was not captured for review."
                    )?;
                }
            }
            let turn = agent
                .prompt(PromptRequest::new(prompt.as_str()).request_id(&request))
                .await?;
            let mut turn_events = turn.events;
            let mut pending = turn.result;
            let answer = loop {
                nanocode_sync::select! {
                    Some(event) = turn_events.recv() => {
                        if let Some(output) = output {
                            output.event(&event).await?;
                        }
                        if matches!(event.kind, AgentEventKind::ToolCall) {
                            writeln!(std::io::stderr(), "Working with authorized tools…")?;
                        }
                    }
                    answer = &mut pending => break answer,
                }
            };
            if let Some(output) = output {
                while let Some(event) = turn_events.try_recv() {
                    output.event(&event).await?;
                }
            }
            let answer = answer?;
            agent.flush().await?;
            if let Some(output) = output {
                output.answer(answer.final_message().to_owned())?;
            } else {
                writeln!(std::io::stdout(), "{}", answer.final_message())?;
            }
            Ok(())
        });
        let work = async {
            nanocode_sync::select! {
                result = work => result,
                _ = async { match cancel { Some(cancel) => { let _ = cancel.await; }, None => std::future::pending::<()>().await } } => Err("conversation stop requested; inspect native history before continuing".into()),
            }
        };
        let result: Result<()> = if let Some(deadline) = deadline {
            match nanocode_platform::timeout(
                deadline.saturating_duration_since(std::time::Instant::now()),
                work,
            )
            .await
            {
                Ok(result) => result,
                Err(error) => Err(error.into()),
            }
        } else {
            work.await
        };
        if result.is_err()
            && let Execution::Conversation { request, .. } = &input
            && let Some(agent) = active_agent.read(Clone::clone)
        {
            if let Err(error) = agent.cancel_request(request).await {
                eprintln!("native conversation cancellation did not confirm: {error}");
            }
            if let Err(error) = agent.flush().await {
                eprintln!("native conversation flush did not confirm: {error}");
            }
        }
        let shutdown = runtime.shutdown().await;
        drop(hand_task);
        drop(runtime);
        drop(sessions);
        drop(logs);
        result?;
        shutdown?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model;
    use nanocode::claude::transport::{
        HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
    };
    use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
    use remorse::{memory::*, records::Command};
    use serde_json::{Value, json};
    use std::sync::atomic::Ordering;

    struct Scripted {
        calls: Arc<AtomicU64>,
        resumed: bool,
        host_secret_path: String,
    }
    impl HttpTransport for Scripted {
        fn post(
            &self,
            request: HttpRequest,
        ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
            let count = self.calls.fetch_add(1, Ordering::SeqCst);
            let resumed = self.resumed;
            let host_secret_path = self.host_secret_path.clone();
            Box::pin(async move {
                let body: Value = serde_json::from_str(&request.body)?;
                let wire = body.to_string();
                let system = body["system"]
                    .as_array()
                    .ok_or_else(|| model::invalid("missing native prompt"))?;
                for block in nanocode::claude::upstream::system_blocks() {
                    let expected = block["text"]
                        .as_str()
                        .ok_or_else(|| model::invalid("missing upstream text"))?;
                    if !system.iter().any(|item| {
                        item["text"]
                            .as_str()
                            .is_some_and(|text| text.contains(expected))
                    }) {
                        return Err(model::invalid("upstream native prompt missing"));
                    }
                }
                if !wire.contains("Executive operation") {
                    return Err(model::invalid("role policy missing from effective prompt"));
                }
                let contexts: Vec<Value> = body["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["content"].as_array())
                    .flatten()
                    .filter_map(|block| block["text"].as_str())
                    .flat_map(str::lines)
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .filter(|value| value.get("pinned_revision").is_some())
                    .collect();
                let current = contexts
                    .last()
                    .ok_or_else(|| model::invalid("missing native turn-context hook output"))?;
                if current["scope"]["principal"] != "owner"
                    || current["read_account"] != "local-imports"
                    || current["observed_at_ms"].as_i64().is_none_or(|at| at <= 0)
                    || current["workspace"]["kind"] != "local_imports"
                    || current["memory"]
                        .as_array()
                        .is_none_or(|pages| pages.len() != 3)
                {
                    return Err(model::invalid("invalid current host context"));
                }
                let personal = current["memory"]
                    .as_array()
                    .and_then(|pages| {
                        pages
                            .iter()
                            .find(|page| page["space"]["visibility"] == "personal")
                    })
                    .ok_or_else(|| model::invalid("personal discovery index missing"))?;
                let revision = if resumed { 2 } else { 1 };
                if personal["entries"][0]["id"] != "style"
                    || personal["entries"][0]["revision"] != revision
                    || (!resumed && contexts.len() != 1)
                    || (resumed && contexts.len() < 2)
                    || current.to_string().contains("Initial style: warm")
                    || current.to_string().contains("Updated style: concise")
                    || current.to_string().contains("OTHER_PRIVATE_DOCUMENT")
                {
                    return Err(model::invalid(
                        "turn context is stale, duplicated, or contains note bodies",
                    ));
                }
                if current["preference_drift"] != resumed {
                    return Err(model::invalid("complete preference drift not observed"));
                }
                if !body["system"].to_string().contains("Initial style: warm")
                    || body["system"]
                        .to_string()
                        .contains("Updated style: concise")
                    || (count == 0 && !resumed && wire.contains("Shared org operating rule"))
                {
                    return Err(model::invalid(
                        "pinned preference changed or unselected body injected",
                    ));
                }
                let tools = body["tools"]
                    .as_array()
                    .ok_or_else(|| model::invalid("missing tools"))?;
                if tools.iter().any(|tool| {
                    matches!(
                        tool["name"].as_str(),
                        Some("WebSearch" | "WebFetch" | "Bash")
                    )
                }) {
                    return Err(model::invalid("unexpected unscoped provider or shell tool"));
                }
                let response = if count == 0 {
                    if resumed && !wire.contains("initial user request") {
                        return Err(model::invalid("session did not restore the prior turn"));
                    }
                    let code = if resumed {
                        "const shared = await tools.memory_search({query:'shared-rule'}); const rule = await tools.memory_read({id:shared.entries[0].id}); const idx = await tools.memory_search({space:{visibility:'personal',organization:'personal',principal:'owner'},query:'style'}); const note = await tools.memory_read({space:idx.space,id:idx.entries[0].id}); const actions = await tools.actions_list({}); text(JSON.stringify({rule,note,actions}));".to_owned()
                    } else {
                        let forbidden_path = serde_json::to_string(&host_secret_path)?;
                        format!(
                            "if (ALL_TOOLS.some(t => ['Bash','Read','Write','WebSearch','WebFetch'].includes(t.name))) throw new Error('unexpected tool'); if (require('fs').existsSync({forbidden_path})) throw new Error('host filesystem exposed'); try {{ await fetch('https://example.invalid/'); throw new Error('network exposed'); }} catch (e) {{ if (String(e).includes('network exposed')) throw e; }} const shared = await tools.memory_search({{query:'shared-rule'}}); const rule = await tools.memory_read({{id:shared.entries[0].id}}); const idx = await tools.memory_search({{space:{{visibility:'personal',organization:'personal',principal:'owner'}},query:'style'}}); const note = await tools.memory_read({{space:idx.space,id:idx.entries[0].id}}); const hits = await tools.org_sources_search({{query:'client'}}); const source = await tools.org_sources_read({{id:hits.entries[0].id,revision:hits.entries[0].revision}}); const proposal = await tools.org_learning_propose({{source:'meeting',source_revision:1,excerpt:'Client asked for a follow-up.',title:'Client follow-up',summary:'A possible follow-up pattern',document:'The client may expect a follow-up.',uncertainty:'One note, not independently checked.'}}); const again = await tools.org_learning_propose({{source:'meeting',source_revision:1,excerpt:'Client asked for a follow-up.',title:'Client follow-up',summary:'A possible follow-up pattern',document:'The client may expect a follow-up.',uncertainty:'One note, not independently checked.'}}); if(proposal.id!==again.id || proposal.memory_written) throw new Error('proposal lifecycle incorrect'); const actions = await tools.actions_list({{}}); if(actions.length) throw new Error('duplicate'); const draft = await tools.actions_prepare({{id:'client-followup',destination:{{kind:'new_message',recipient:'client@example.invalid'}},body:'Hello, following up on our discussion.'}}); text(JSON.stringify({{rule,note,source,draft,proposal}}));"
                        )
                    };
                    model::events(
                        json!({"type":"tool_use","id":"toolu_operator","name":"exec","input":{}}),
                        json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                        "tool_use",
                    )
                } else if count == 1 {
                    if resumed {
                        if !wire.contains("Shared org operating rule")
                            || !wire.contains("Updated style: concise")
                            || !wire.contains("client-followup")
                        {
                            return Err(model::invalid(
                                "resumed session missed current memory or canonical draft",
                            ));
                        }
                    } else if !wire.contains("Shared org operating rule")
                        || !wire.contains("Initial style: warm")
                        || !wire.contains("Client meeting notes")
                        || !wire.contains("pending_review")
                        || !wire.contains("memory_written")
                        || wire.contains("OTHER_PRIVATE_DOCUMENT")
                        || wire.contains("HOST_SECRET_DO_NOT_EXPOSE")
                    {
                        return Err(model::invalid(
                            "operator did not read real workspace evidence and prepare the draft",
                        ));
                    }
                    model::answer("Prepared an unsent draft based on the imported source.")
                } else {
                    return Err(model::invalid("unexpected model request"));
                };
                let mut headers = HeaderMap::new();
                headers.insert(
                    "content-type",
                    HeaderValue::from_static("text/event-stream"),
                );
                Ok(HttpResponse::new(
                    StatusCode::OK,
                    headers,
                    Box::pin(nanocode_sync::stream::once(async move {
                        Ok(response.into_bytes())
                    })),
                ))
            })
        }
    }
    fn client(calls: Arc<AtomicU64>, resumed: bool, root: &Path) -> Result<ClaudeClient> {
        Ok(ClaudeClient::messages_api(
            "http://scripted.invalid/v1",
            "not-a-secret",
            Duration::from_secs(15),
            Duration::from_secs(15),
        )?
        .with_transport(Scripted {
            calls,
            resumed,
            host_secret_path: root.join("host-secret.txt").to_string_lossy().into_owned(),
        }))
    }
    fn note(document: &str) -> Note {
        Note {
            title: "style".into(),
            summary: "writing style".into(),
            kind: MemoryKind::Preference,
            document: document.into(),
            provenance: Provenance::Unknown,
        }
    }
    #[test]
    fn foreground_operator_reads_real_records_prepares_draft_and_resumes_with_updated_memory()
    -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../output/operator-test")
                    .join(nanocode_platform::uuid_v4().to_string());
                std::fs::create_dir_all(&root)?;
                std::fs::write(root.join("host-secret.txt"), "HOST_SECRET_DO_NOT_EXPOSE")?;
                let policy = Policy::local()?;
                let scope = policy.scope.clone();
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let records = RecordStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let mut state = records.load().await?;
                state.apply(
                    Command::Import {
                        id: "meeting".into(),
                        title: "Client meeting notes".into(),
                        content: "Client asked for a follow-up. It is awaiting a response.".into(),
                    },
                    1,
                )?;
                records.save(&state).await?;
                let other_scope = remorse::Scope::new(
                    scope.organization().clone(),
                    PrincipalId::new("other")?,
                    scope.project().clone(),
                );
                let other_records = RecordStore::open(
                    sql.clone(),
                    other_scope,
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let mut other_state = other_records.load().await?;
                other_state.apply(
                    Command::Import {
                        id: "private".into(),
                        title: "Client private".into(),
                        content: "OTHER_PRIVATE_DOCUMENT".into(),
                    },
                    1,
                )?;
                other_records.save(&other_state).await?;
                drop(other_records);
                let memory = MemoryStore::open(sql.clone())
                    .await?
                    .scoped(MemoryAccess::personal(scope.clone()).with_organization(Access::Write));
                memory
                    .commit(&MemoryMutation {
                        space: MemorySpace::organization(&scope),
                        id: remorse::MemoryId::new("shared-rule")?,
                        expected: None,
                        request: remorse::RequestId::new("shared-rule")?,
                        at_ms: 1,
                        replacement: NoteState::Active {
                            note: Note {
                                title: "shared-rule".into(),
                                summary: "Organization-wide operating rule".into(),
                                kind: MemoryKind::Procedure,
                                document: "Shared org operating rule".into(),
                                provenance: Provenance::MemberReview {
                                    principal: scope.principal().clone(),
                                    request: remorse::RequestId::new("shared-rule")?,
                                    evidence: "Reviewed team guidance".into(),
                                    uncertainty: "Verify it is current".into(),
                                },
                            },
                        },
                    })
                    .await?;
                let mutation = MemoryMutation {
                    space: MemorySpace::personal(&scope),
                    id: remorse::MemoryId::new("style")?,
                    expected: None,
                    request: remorse::RequestId::new("initial-style")?,
                    at_ms: 1,
                    replacement: NoteState::Active {
                        note: note("Initial style: warm"),
                    },
                };
                let receipt = memory.commit(&mutation).await?;
                drop(memory);
                drop(records);
                sql.close().await?;
                drop(sql);
                let calls = Arc::new(AtomicU64::new(0));
                turn(
                    &root,
                    policy.clone(),
                    scope.principal().clone(),
                    None,
                    remorse::RoleId::new("executive")?,
                    "initial user request".into(),
                    client(calls.clone(), false, &root)?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    true,
                )
                .await?;
                assert_eq!(calls.load(Ordering::SeqCst), 2);
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let registry = SessionRegistry::open(sql.clone()).await?;
                let sessions = registry.sessions(&scope, policy.request_bytes).await?;
                assert_eq!(sessions.len(), 1);
                let actions = ActionStore::open(sql.clone())
                    .await?
                    .scoped(scope.clone())
                    .list(policy.request_bytes)
                    .await?;
                assert_eq!(actions.len(), 1);
                assert!(matches!(
                    actions[0].state,
                    remorse::actions::ActionState::PendingReview
                ));
                let records = RecordStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let learned = records.load().await?;
                assert_eq!(learned.format, 3);
                let captured = learned
                    .sources
                    .values()
                    .find(|source| source.origin.is_some())
                    .unwrap();
                assert_eq!(captured.content, "initial user request");
                assert!(matches!(
                    captured.origin,
                    Some(remorse::records::SourceOrigin::UserTurn { .. })
                ));
                assert_eq!(learned.candidates.len(), 1);
                let candidate = learned.candidates.values().next().unwrap();
                assert!(candidate.inference.is_some());
                assert!(matches!(
                    candidate.state,
                    remorse::records::LearningState::Proposed
                ));
                assert_eq!(candidate.excerpt, "Client asked for a follow-up.");
                drop(records);
                let memory = MemoryStore::open(sql.clone())
                    .await?
                    .scoped(MemoryAccess::personal(scope.clone()));
                memory
                    .commit(&MemoryMutation {
                        expected: Some(receipt.revision),
                        request: remorse::RequestId::new("correct-style")?,
                        at_ms: 2,
                        replacement: NoteState::Active {
                            note: note("Updated style: concise"),
                        },
                        ..mutation
                    })
                    .await?;
                drop(memory);
                drop(registry);
                sql.close().await?;
                drop(sql);
                let calls = Arc::new(AtomicU64::new(0));
                turn(
                    &root,
                    policy.clone(),
                    scope.principal().clone(),
                    Some(sessions[0].clone()),
                    remorse::RoleId::new("executive")?,
                    "continue the task".into(),
                    client(calls.clone(), true, &root)?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                assert_eq!(calls.load(Ordering::SeqCst), 2);
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let mut small_pages = policy.clone();
                small_pages.memory_page_items = std::num::NonZeroU32::new(1).unwrap();
                let scoped_records = RecordStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                assert_eq!(
                    scoped_records
                        .load()
                        .await?
                        .sources
                        .values()
                        .filter(|s| s.origin.is_some())
                        .count(),
                    1
                );
                let mut pages = 0;
                let mut rotation = crate::history_import::Rotation::default();
                loop {
                    crate::history_import::scan_next(
                        &root,
                        &small_pages,
                        sql.clone(),
                        scope.principal(),
                        &mut rotation,
                    )
                    .await?;
                    pages += 1;
                    let state = scoped_records.load().await?;
                    if state.history.get(&sessions[0]).is_some_and(|progress| {
                        progress.through_seq == progress.available_through_seq
                    }) {
                        break;
                    }
                    assert!(pages < 100);
                }
                assert!(pages > 1);
                let scanned = scoped_records.load().await?;
                assert_eq!(scanned.format, 4);
                let captured: Vec<_> = scanned
                    .sources
                    .values()
                    .filter(|s| s.origin.is_some())
                    .collect();
                assert_eq!(captured.len(), 2);
                assert!(captured.iter().any(|s| s.content == "initial user request"));
                assert!(captured.iter().any(|s| s.content == "continue the task"
                    && matches!(
                        s.origin,
                        Some(remorse::records::SourceOrigin::HistoricalUserTurn { .. })
                    )));
                assert_eq!(
                    scanned.history[&sessions[0]].through_seq,
                    scanned.history[&sessions[0]].available_through_seq
                );
                assert!(
                    crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        scope.principal(),
                        &sessions[0]
                    )
                    .await?
                    .is_none()
                );
                assert!(
                    crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        &PrincipalId::new("not-a-member")?,
                        &sessions[0]
                    )
                    .await
                    .is_err()
                );
                let directory = OrganizationStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    policy.workspace_bytes,
                )
                .await?;
                let mut organization = directory.load().await?;
                let other = PrincipalId::new("other")?;
                organization.set_member(
                    scope.principal(),
                    other.clone(),
                    remorse::organization::Membership::Active {
                        project: scope.project().clone(),
                        project_access: Access::Read,
                        organization_access: Access::Read,
                    },
                )?;
                directory.save(&organization).await?;
                assert!(
                    crate::history_import::sessions(&root, &small_pages, sql.clone(), &other)
                        .await?
                        .is_empty()
                );
                assert!(
                    crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        &other,
                        &sessions[0]
                    )
                    .await
                    .is_err()
                );
                let mut paused = scoped_records.load().await?;
                paused.apply(
                    Command::Settings {
                        learning_enabled: false,
                        attention_enabled: true,
                    },
                    1,
                )?;
                scoped_records.save(&paused).await?;
                drop(directory);
                drop(scoped_records);
                sql.close().await?;
                drop(sql);

                let long_calls = Arc::new(AtomicU64::new(0));
                turn(
                    &root,
                    policy.clone(),
                    scope.principal().clone(),
                    Some(sessions[0].clone()),
                    remorse::RoleId::new("executive")?,
                    "x".repeat(70_000),
                    client(long_calls, true, &root)?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let history_records = RecordStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let paused = history_records.load().await?;
                assert!(
                    crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        scope.principal(),
                        &sessions[0]
                    )
                    .await?
                    .is_none()
                );
                let still_paused = history_records.load().await?;
                assert_eq!(paused.revision, still_paused.revision);
                let mut before = still_paused;
                before.apply(
                    Command::Settings {
                        learning_enabled: true,
                        attention_enabled: true,
                    },
                    2,
                )?;
                let before = history_records.save(&before).await?;
                let mut tight_bytes = small_pages.clone();
                tight_bytes.request_bytes = std::num::NonZeroUsize::new(64 * 1024).unwrap();
                let error = crate::history_import::scan(
                    &root,
                    &tight_bytes,
                    sql.clone(),
                    scope.principal(),
                    &sessions[0],
                )
                .await
                .err()
                .ok_or("expected oversized prompt refusal")?;
                assert!(
                    error.to_string().contains("no checkpoint was advanced"),
                    "{error}"
                );
                let after = history_records.load().await?;
                assert_eq!(
                    before.history[&sessions[0]].through_seq,
                    after.history[&sessions[0]].through_seq
                );
                assert_eq!(before.sources.len(), after.sources.len());
                assert!(
                    crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        scope.principal(),
                        &sessions[0],
                    )
                    .await?
                    .is_some()
                );
                let recovered = history_records.load().await?;
                assert!(
                    recovered.history[&sessions[0]].through_seq
                        > before.history[&sessions[0]].through_seq
                );
                assert_eq!(recovered.sources.len(), before.sources.len() + 1);
                assert!(recovered.sources.values().any(|source| source.content
                    == "x".repeat(70_000)
                    && matches!(
                        source.origin,
                        Some(remorse::records::SourceOrigin::HistoricalUserTurn { .. })
                    )));
                drop(history_records);
                sql.close().await?;
                drop(sql);

                let later_calls = Arc::new(AtomicU64::new(0));
                turn(
                    &root,
                    policy.clone(),
                    scope.principal().clone(),
                    Some(sessions[0].clone()),
                    remorse::RoleId::new("executive")?,
                    "later message after the large prompt".into(),
                    client(later_calls, true, &root)?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let records_after = RecordStore::open(
                    sql.clone(),
                    scope.clone(),
                    AccountId::new("local-imports")?,
                    policy.workspace_bytes,
                )
                .await?;
                let mut finished = false;
                for _ in 0..100 {
                    if crate::history_import::scan(
                        &root,
                        &small_pages,
                        sql.clone(),
                        scope.principal(),
                        &sessions[0],
                    )
                    .await?
                    .is_none()
                    {
                        finished = true;
                        break;
                    }
                }
                assert!(finished, "history import did not catch up");
                let state_after = records_after.load().await?;
                assert!(
                    state_after
                        .sources
                        .values()
                        .any(|source| source.content == "later message after the large prompt")
                );
                assert!(
                    state_after
                        .sources
                        .values()
                        .any(|source| source.content == "x".repeat(70_000))
                );
                drop(records_after);
                sql.close().await?;
                drop(sql);
                let denied_calls = Arc::new(AtomicU64::new(0));
                assert!(
                    turn(
                        &root,
                        policy.clone(),
                        scope.principal().clone(),
                        Some(sessions[0].clone()),
                        remorse::RoleId::new("business-development")?,
                        "wrong role".into(),
                        client(denied_calls.clone(), true, &root)?,
                        ClaudeModel::Haiku55,
                        NonZeroU32::new(128).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        true,
                    )
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("different role or operating policy")
                );
                assert_eq!(denied_calls.load(Ordering::SeqCst), 0);
                let outsider_calls = Arc::new(AtomicU64::new(0));
                assert!(
                    turn(
                        &root,
                        policy.clone(),
                        PrincipalId::new("not-a-member")?,
                        Some(sessions[0].clone()),
                        remorse::RoleId::new("executive")?,
                        "foreign member".into(),
                        client(outsider_calls.clone(), true, &root)?,
                        ClaudeModel::Haiku55,
                        NonZeroU32::new(128).unwrap(),
                        run::policy(15_000, policy.request_bytes.get())?,
                        true,
                    )
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("not authorized")
                );
                assert_eq!(outsider_calls.load(Ordering::SeqCst), 0);
                Ok(())
            })
    }

    #[test]
    fn host_context_budget_failure_stops_before_model_dispatch() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../output/operator-context-budget")
                    .join(nanocode_platform::uuid_v4().to_string());
                std::fs::create_dir_all(&root)?;
                let mut policy = Policy::local()?;
                let frame_bytes = policy.request_bytes;
                policy.request_bytes = NonZeroUsize::new(1).unwrap();
                let calls = Arc::new(AtomicU64::new(0));
                let result = turn(
                    &root,
                    policy.clone(),
                    policy.scope.principal().clone(),
                    None,
                    remorse::RoleId::new("executive")?,
                    "work".into(),
                    client(calls.clone(), false, &root)?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, frame_bytes.get())?,
                    false,
                )
                .await;
                let error = result
                    .err()
                    .ok_or("context budget was ignored")?
                    .to_string();
                assert!(error.contains("caller allows 1"), "{error}");
                assert_eq!(calls.load(Ordering::SeqCst), 0);
                Ok(())
            })
    }
}
