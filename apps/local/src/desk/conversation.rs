use super::{Policy, backend::Operation};
use crate::{Result, operator};
use nanocode_store_sqlite::Sqlite;
use nanocode_sync::{Atom, oneshot};
use org_harness::{conversation::*, organization::*, *};
use serde_json::{Value, json};
use std::{
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub(crate) struct Launch {
    pub(crate) model: operator::Config,
    pub(crate) member: PrincipalId,
    pub(crate) turns: NonZeroU64,
    pub(crate) client: Arc<dyn Fn() -> Result<crate::backend::Client> + Send + Sync>,
}
impl Launch {
    pub(crate) fn from_env() -> Result<Self> {
        crate::backend::authorize("DESK_CHAT_AUTHORIZE", false)?;
        let model = operator::Config::from_env()?;
        std::time::Instant::now()
            .checked_add(Duration::from_millis(model.timeout_ms.get()))
            .ok_or("chat timeout exceeds host clock range")?;
        let client = model.clone();
        Ok(Self {
            model,
            member: PrincipalId::new(std::env::var("DESK_CHAT_MEMBER")?)?,
            turns: std::env::var("DESK_CHAT_MAX_TURNS_PER_PROCESS")?.parse()?,
            client: Arc::new(move || client.client_base()),
        })
    }
}

impl Launch {
    /// `None` when the only missing part is the ChatGPT credential file. The
    /// desk then starts without chat, and the owner signs in from Settings.
    pub(crate) fn from_env_or_sign_in() -> Result<Option<Self>> {
        match Self::from_env() {
            Ok(launch) => Ok(Some(launch)),
            Err(_) if Self::awaits_sign_in() => {
                eprintln!("desk: foreground chat waits for a ChatGPT sign-in in Settings");
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn awaits_sign_in() -> bool {
        std::env::var_os("DESK_CHAT_AUTHORIZE").is_some()
            && crate::backend::chatgpt_selected()
            && crate::backend::chatgpt_auth_file().is_ok_and(|file| !file.exists())
    }
}

struct Permit {
    directory: OrganizationStore,
    binding: SessionBinding,
    membership: Membership,
    stopped: AtomicBool,
    deadline: std::time::Instant,
}
impl TurnAuthorization for Permit {
    fn check<'a>(
        &'a self,
        binding: &'a SessionBinding,
    ) -> nanocode_tool_host::embedded::HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if binding != &self.binding
                || self.stopped.load(Ordering::SeqCst)
                || std::time::Instant::now() >= self.deadline
            {
                return Err(Error::AccessDenied);
            }
            let org = self.directory.load().await?;
            org.authorize_scope(binding.context().scope())?;
            if org.members.get(binding.context().scope().principal()) != Some(&self.membership) {
                return Err(Error::AccessDenied);
            }
            Ok(())
        })
    }
}
struct Output {
    log: ConversationLog,
    request: RequestId,
    answer: Atom<Option<String>>,
    max_bytes: usize,
}
impl operator::ConversationOutput for Output {
    fn event<'a>(
        &'a self,
        event: &'a nanocode::agent::events::AgentEvent,
    ) -> nanocode_tool_host::embedded::HostFuture<'a, Result<()>> {
        Box::pin(async move {
            use nanocode::agent::events::AgentEventKind;
            let (stage, text) = match event.kind {
                AgentEventKind::AssistantDelta => (
                    Stage::Thinking,
                    event
                        .text_delta()
                        .transpose()?
                        .map(|delta| delta.text.into_owned())
                        .unwrap_or_default(),
                ),
                AgentEventKind::ToolCall => (Stage::Tool, String::new()),
                AgentEventKind::ModelCompactionStarted => (Stage::Compacting, String::new()),
                AgentEventKind::ModelCallStarted => (Stage::Thinking, String::new()),
                _ => return Ok(()),
            };
            self.log.progress(&self.request, stage, &text).await?;
            Ok(())
        })
    }
    fn answer(&self, answer: String) -> Result<()> {
        if answer.len() > self.max_bytes {
            return Err(
                "answer exceeds configured conversation byte budget; inspect native history".into(),
            );
        }
        self.answer.set(Some(answer));
        Ok(())
    }
}
struct Active {
    session: SessionId,
    request: RequestId,
    permit: Arc<Permit>,
    stop: Option<oneshot::Sender<()>>,
    finished: Arc<AtomicBool>,
}
pub(crate) struct Chat {
    root: PathBuf,
    policy: Policy,
    sql: Arc<Sqlite>,
    process: String,
    launch: Option<Launch>,
    attempted: u64,
    active: Option<Active>,
}
impl Chat {
    pub(crate) async fn open(
        root: &Path,
        policy: Policy,
        sql: Arc<Sqlite>,
        launch: Option<Launch>,
    ) -> Result<Self> {
        if let Some(launch) = &launch {
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?
                .load()
                .await?
                .access(&launch.member)?;
        }
        Ok(Self {
            root: root.to_owned(),
            policy,
            sql,
            process: nanocode_platform::uuid_v4().to_string(),
            launch,
            attempted: 0,
            active: None,
        })
    }
    pub(crate) async fn enable(&mut self, launch: Launch) -> Result<()> {
        OrganizationStore::open(
            self.sql.clone(),
            self.policy.scope.clone(),
            self.policy.workspace_bytes,
        )
        .await?
        .load()
        .await?
        .access(&launch.member)?;
        self.launch = Some(launch);
        Ok(())
    }
    /// Turns chat off after a sign-out. A running turn keeps its credential,
    /// so the owner must stop it first.
    pub(crate) fn disable(&mut self) -> Result<()> {
        if self
            .active
            .as_ref()
            .is_some_and(|active| !active.finished.load(Ordering::SeqCst))
        {
            return Err("Stop the running foreground turn before you sign out.".into());
        }
        self.launch = None;
        Ok(())
    }
    pub(crate) fn snapshot(&self, principal: &PrincipalId) -> Value {
        let Some(config) = self
            .launch
            .as_ref()
            .filter(|config| &config.member == principal)
        else {
            return json!({"enabled":false});
        };
        json!({"enabled":true,"backend":config.model.model.family().as_str(),"model":config.model.model.as_str(),"turns_remaining":config.turns.get() - self.attempted,"max_requests":config.model.requests,"max_output_tokens":config.model.output_tokens,"timeout_ms":config.model.timeout_ms,"active":self.active.as_ref().filter(|active| !active.finished.load(Ordering::SeqCst)).map(|active| json!({"session":active.session,"request":active.request}))})
    }
    pub(crate) async fn handle(&mut self, principal: &PrincipalId, op: Operation) -> Result<Value> {
        let session = match &op {
            Operation::Conversation { session }
            | Operation::ConversationSend { session, .. }
            | Operation::ConversationStop { session, .. } => session,
            _ => return Err("not a conversation operation".into()),
        };
        let directory = OrganizationStore::open(
            self.sql.clone(),
            self.policy.scope.clone(),
            self.policy.workspace_bytes,
        )
        .await?;
        let org = directory.load().await?;
        let access = org.access(principal)?;
        let binding = SessionRegistry::open(self.sql.clone())
            .await?
            .load(access.scope(), session)
            .await?;
        if !operator::is_operator_binding(&binding)? {
            return Err("task sessions cannot run foreground messages".into());
        }
        let log = ConversationLog::open(
            self.sql.clone(),
            binding.clone(),
            self.policy.workspace_bytes,
        )
        .await?;
        let mut current = log.recover(&self.process).await?;
        if let Some(turn) = current.turns.last()
            && matches!(turn.state, TurnState::Running { .. })
            && !self.active.as_ref().is_some_and(|active| {
                active.session == *session
                    && active.request == turn.request
                    && !active.finished.load(Ordering::SeqCst)
            })
        {
            log.finish(&turn.request, Err(StopReason::Failed)).await?;
            current = log.load().await?;
        }

        match op {
            Operation::Conversation { .. } => {
                Ok(json!({"conversation":current,"host":self.snapshot(principal)}))
            }
            Operation::ConversationStop { session, request } => {
                let active = self
                    .active
                    .as_mut()
                    .filter(|a| {
                        a.session == session
                            && a.request == request
                            && !a.finished.load(Ordering::SeqCst)
                    })
                    .ok_or("This turn is no longer active. Reload its durable receipt.")?;
                active.permit.stopped.store(true, Ordering::SeqCst);
                if let Some(stop) = active.stop.take() {
                    let _ = stop.send(());
                }
                Ok(json!({"stop_requested":true,"request":request}))
            }
            Operation::ConversationSend {
                request,
                prompt,
                after,
                acknowledge,
                ..
            } => {
                if let Some(turn) = current.turns.iter().find(|turn| turn.request == request) {
                    if turn.prompt != prompt {
                        return Err(Error::RequestConflict.into());
                    }
                    return Ok(json!({"request":request,"accepted":true,"replayed":false}));
                }
                let config = self.launch.as_ref().filter(|config| &config.member == principal).ok_or("Foreground chat is not enabled for this member. Start desk-chat with explicit backend authorization and limits.")?;
                if self.attempted >= config.turns.get() {
                    return Err("foreground process turn budget exhausted".into());
                }
                if self
                    .active
                    .as_ref()
                    .is_some_and(|active| !active.finished.load(Ordering::SeqCst))
                {
                    return Err("A foreground turn is still running. Stop it or wait before sending another message.".into());
                }
                if prompt.len() > self.policy.request_bytes.get() {
                    return Err("message exceeds the configured request byte budget".into());
                }
                validate_selection(&self.root, self.sql.clone(), &binding, &config.model.model)
                    .await?;
                let permit = Arc::new(Permit {
                    directory,
                    binding: binding.clone(),
                    membership: org
                        .members
                        .get(principal)
                        .ok_or(Error::AccessDenied)?
                        .clone(),
                    stopped: AtomicBool::new(false),
                    deadline: std::time::Instant::now()
                        .checked_add(Duration::from_millis(config.model.timeout_ms.get()))
                        .ok_or("chat timeout exceeds host clock range")?,
                });
                permit.check(&binding).await?;
                let client = (config.client)()?.with_http_layer(
                    org_harness::prompt::AuthorizedRequests::new(
                        binding.clone(),
                        permit.clone(),
                        config.model.budget()?,
                    ),
                );
                let socket = crate::run::policy(
                    config.model.timeout_ms.get(),
                    config.model.request_bytes.get(),
                )?;
                let (_, admitted) = log
                    .admit(
                        request.clone(),
                        prompt.clone(),
                        after.as_ref(),
                        acknowledge.as_ref(),
                        &self.process,
                        super::now()?,
                    )
                    .await?;
                if !admitted {
                    return Err(Error::RevisionConflict.into());
                }
                self.attempted += 1;
                let output = Arc::new(Output {
                    log,
                    request: request.clone(),
                    answer: Atom::new(None),
                    max_bytes: self.policy.workspace_bytes.get(),
                });
                let (stop, cancel) = oneshot::channel();
                let finished = Arc::new(AtomicBool::new(false));
                self.active = Some(Active {
                    session: binding.session().clone(),
                    request: request.clone(),
                    permit: permit.clone(),
                    stop: Some(stop),
                    finished: finished.clone(),
                });
                let input = operator::Execution::Conversation {
                    session: Some(binding.session().clone()),
                    role: operator::Role::for_binding(&binding)?,
                    prompt,
                    request: request.as_str().into(),
                    output: output.clone(),
                    authorization: permit.clone(),
                    cancel: Some(cancel),
                    timeout: Duration::from_millis(config.model.timeout_ms.get()),
                };
                let root = self.root.clone();
                let policy = self.policy.clone();
                let sql = self.sql.clone();
                let member = principal.clone();
                let model = config.model.clone();
                nanocode_executor::spawn(async move {
                    let result = operator::execute_open(
                        &root,
                        policy,
                        member,
                        input,
                        client,
                        model.model,
                        model.output_tokens,
                        socket,
                        sql,
                    )
                    .await;
                    let reason = if permit.stopped.load(Ordering::SeqCst) {
                        StopReason::Cancelled
                    } else {
                        StopReason::Failed
                    };
                    let answer = match result {
                        Ok(()) => output.answer.read(Clone::clone).ok_or(reason),
                        Err(error) => {
                            eprintln!(
                                "foreground turn stopped; inspect private native history before continuing: {error}"
                            );
                            Err(reason)
                        }
                    };
                    if let Err(error) = output.log.finish(&output.request, answer).await {
                        eprintln!("foreground receipt did not confirm: {error}");
                        if let Err(error) = output
                            .log
                            .finish(&output.request, Err(StopReason::Failed))
                            .await
                        {
                            eprintln!("foreground interruption receipt unavailable: {error}");
                        }
                    }
                    finished.store(true, Ordering::SeqCst);
                });
                Ok(json!({"request":request,"accepted":true,"replayed":false}))
            }
            _ => Err("not a conversation operation".into()),
        }
    }
}

async fn validate_selection(
    root: &Path,
    sql: Arc<Sqlite>,
    binding: &SessionBinding,
    model: &nanocode::ModelSelection,
) -> Result<()> {
    if model.family().as_str() == "codex" {
        binding.session().as_str().parse::<nanocode::oai::session::SessionId>().map_err(|error| format!("This session cannot use Codex: {error}. Review a replacement session in Sessions."))?;
    }
    use nanocode_durability_core::StateStore;
    let gates = nanocode::gates::home_gates(&root.join("operator-runtime")).await?;
    let (_sessions, logs) = nanocode::gates::gate_sessions(
        gates,
        Arc::new(nanocode::gates::ClaudeExtract::new(Vec::new())),
    );
    let summary = nanocode::gates::GateStateStore::new(Arc::clone(logs.facts()))
        .read_summary(binding.session().as_str())
        .await?;
    let prepared = SessionRegistry::open(sql)
        .await?
        .start_state(binding.context().scope(), binding.session())
        .await?
        == Some(SessionStart::Prepared);
    match (prepared, summary) {
        (true, None) => Ok(()),
        (true, Some(_)) => Err("Prepared session already has native state; inspect history instead of replaying.".into()),
        (false, None) => Err("Native session state is missing. This conversation cannot restart automatically; review a replacement session.".into()),
        (false, Some(summary)) if summary.attributes.get("family").map(String::as_str) == Some(model.family().as_str()) && summary.attributes.get("model").map(String::as_str) == Some(model.as_str()) => Ok(()),
        _ => Err("This session belongs to a different backend/model. Restore its original host configuration or review a replacement session.".into()),
    }
}

#[cfg(test)]
mod checks;
