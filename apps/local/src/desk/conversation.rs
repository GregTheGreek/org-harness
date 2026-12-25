use super::{Operation, Policy};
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
        Self::load(false)?.ok_or_else(|| "foreground credentials are required".into())
    }

    fn load(wait_for_sign_in: bool) -> Result<Option<Self>> {
        crate::backend::authorize("DESK_CHAT_AUTHORIZE", false)?;
        let member = PrincipalId::new(std::env::var("DESK_CHAT_MEMBER")?)?;
        let turns = std::env::var("DESK_CHAT_MAX_TURNS_PER_PROCESS")?.parse()?;
        let Some(model) = operator::Config::load(wait_for_sign_in)? else {
            return Ok(None);
        };
        let client = model.clone();
        Ok(Some(Self {
            model,
            member,
            turns,
            client: Arc::new(move || client.client_base()),
        }))
    }

    pub(crate) fn from_env_or_sign_in() -> Result<Option<Self>> {
        let launch = Self::load(true)?;
        if launch.is_none() {
            eprintln!("desk: foreground chat waits for a provider sign-in in Settings");
        }
        Ok(launch)
    }

    pub(crate) async fn awaits_sign_in() -> Result<bool> {
        if std::env::var_os("DESK_CHAT_AUTHORIZE").is_some()
            && let Some(subscription) = crate::backend::subscription()
        {
            return Ok(!crate::backend::signed_in_async(subscription).await?);
        }
        Ok(false)
    }
}

struct Permit {
    directory: OrganizationStore,
    binding: SessionBinding,
    /// The member who sent the turn and their membership when it started.
    member: PrincipalId,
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
            let scope = binding.context().scope();
            org.authorize_scope(scope)?;
            if org.members.get(&self.member) != Some(&self.membership) {
                return Err(Error::AccessDenied);
            }
            // In a space, the sender must still be a contributor of the open space.
            if org.space_of(scope).is_some() {
                org.space_contributor(scope, &self.member)?;
            } else if scope.principal() != &self.member {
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
    /// Admits and runs one turn in `binding`, a member's private session or,
    /// with `space`, a space's session whose sender `permit` rechecks.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        &mut self,
        binding: SessionBinding,
        role: RoleId,
        request: RequestId,
        prompt: String,
        after: Option<RequestId>,
        acknowledge: Option<RequestId>,
        log: ConversationLog,
        permit: Arc<Permit>,
        space: Option<org_harness::spaces::SpaceTurns>,
    ) -> Result<()> {
        let config = self.launch.as_ref().ok_or("No model is connected")?;
        permit.check(&binding).await?;
        let client =
            (config.client)()?.with_http_layer(org_harness::prompt::AuthorizedRequests::new(
                binding.clone(),
                permit.clone(),
                config.model.budget()?,
            ));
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
        if let Some(turns) = &space {
            let org = permit.directory.load().await?;
            if let Err(error) = turns
                .admit(
                    &org,
                    &binding,
                    request.clone(),
                    permit.member.clone(),
                    super::now()?,
                )
                .await
            {
                log.finish(&request, Err(StopReason::Failed)).await?;
                return Err(error.into());
            }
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
            role,
            prompt,
            request: request.as_str().into(),
            output: output.clone(),
            authorization: permit.clone(),
            cancel: Some(cancel),
            timeout: Duration::from_millis(config.model.timeout_ms.get()),
            space: space.as_ref().map(|_| Box::new(binding.clone())),
        };
        let root = self.root.clone();
        let policy = self.policy.clone();
        let sql = self.sql.clone();
        let member = config.member.clone();
        let model = config.model.clone();
        let binding = binding.clone();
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
            if let Some(turns) = space
                && let Err(error) = turns.finish(&binding, &output.request).await
            {
                eprintln!("space turn did not close: {error}");
            }
            finished.store(true, Ordering::SeqCst);
        });
        Ok(())
    }
    /// The space's own agent session, created and prepared on the first mention.
    /// It reads the space's account, never a member's.
    async fn space_binding(&self, scope: &Scope, account: &AccountId) -> Result<SessionBinding> {
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        if let Some(session) = registry
            .sessions(scope, self.policy.workspace_bytes)
            .await?
            .into_iter()
            .next()
        {
            return Ok(registry.load(scope, &session).await?);
        }
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        let role = crate::roles::latest(&roles, &RoleId::new("executive")?).await?;
        let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
        let binding = SessionBinding::new(
            session.clone(),
            ContextSnapshot::new(
                scope.clone(),
                TaskId::new(session.as_str())?,
                account.clone(),
                role.revision,
                vec![],
                role.policy,
            )?,
        );
        registry.prepare(&binding).await?;
        Ok(binding)
    }

    /// Colleagues' messages since the agent's last reply, oldest first, ending
    /// with the mention it answers.
    async fn space_prompt(
        &self,
        org: &Organization,
        scope: &Scope,
        sender: &PrincipalId,
        seq: u64,
        previous: Option<&RequestId>,
    ) -> Result<String> {
        let (_, space) = org.space_of(scope).ok_or(Error::NotFound)?;
        let window = u64::from(self.policy.memory_page_items.get());
        let page = org_harness::spaces::SpaceMessages::open(self.sql.clone())
            .await?
            .page(
                org,
                scope,
                sender,
                seq.saturating_sub(window),
                self.policy.memory_page_items,
                self.policy.request_bytes,
            )
            .await?;
        let mut lines = std::collections::VecDeque::new();
        for message in page.messages.iter().filter(|m| m.seq <= seq) {
            if Some(&message.request) == previous {
                lines.clear();
                continue;
            }
            lines.push_back(format!("{}: {}", message.sender.as_str(), message.text));
        }
        let head = format!(
            "You are the agent in the shared space \"{}\" (goal: {}). Colleagues talk to each other here and mention @agent when they want you. These are their messages since your last reply, oldest first:\n\n",
            space.name, space.goal
        );
        let tail = format!(
            "\n\nAnswer {}'s last message for everyone in the space.",
            sender.as_str()
        );
        let budget = self.policy.request_bytes.get();
        while head.len() + tail.len() + lines.iter().map(|l| l.len() + 1).sum::<usize>() > budget {
            if lines.len() <= 1 {
                return Err("the mention exceeds the configured request byte budget".into());
            }
            lines.pop_front();
        }
        Ok(format!(
            "{head}{}{tail}",
            lines.into_iter().collect::<Vec<_>>().join("\n")
        ))
    }

    /// Asks the space's agent to answer `message`, a contributor's post that
    /// mentions it. The post stands either way: an error only means the agent
    /// does not answer, and the message shows the reply as unavailable.
    pub(crate) async fn space_mention(
        &mut self,
        sender: &PrincipalId,
        space: &SpaceId,
        message: &Value,
    ) -> Result<()> {
        let config = self.launch.as_ref().ok_or("no model is connected")?;
        if self.attempted >= config.turns.get() {
            return Err("foreground process turn budget exhausted".into());
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| !active.finished.load(Ordering::SeqCst))
        {
            return Err("the agent is answering another message".into());
        }
        let request = RequestId::new(message["request"].as_str().ok_or(Error::InvalidRecord)?)?;
        let seq = message["seq"].as_u64().ok_or(Error::InvalidRecord)?;
        let directory = OrganizationStore::open(
            self.sql.clone(),
            self.policy.scope.clone(),
            self.policy.workspace_bytes,
        )
        .await?;
        let org = directory.load().await?;
        let scope = Scope::space(org.organization.clone(), space);
        org.space_contributor(&scope, sender)?;
        let (_, record) = org.space_of(&scope).ok_or(Error::NotFound)?;
        let binding = self.space_binding(&scope, &record.account).await?;
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        let role = crate::roles::for_binding(&roles, &binding).await?.id;
        let log = ConversationLog::open(
            self.sql.clone(),
            binding.clone(),
            self.policy.workspace_bytes,
        )
        .await?;
        let current = log.recover(&self.process).await?;
        if current.turns.iter().any(|turn| turn.request == request) {
            return Ok(());
        }
        let turns = org_harness::spaces::SpaceTurns::open(self.sql.clone()).await?;
        // A restart can leave the space turn open after its reply stopped.
        if let Some(open) = turns.open_turn(binding.session()).await?
            && !current.turns.iter().any(|turn| {
                turn.request == open.request && matches!(turn.state, TurnState::Running { .. })
            })
        {
            turns.finish(&binding, &open.request).await?;
        }
        let last = current.turns.last();
        let after = last.map(|turn| turn.request.clone());
        // The interrupted reply stays visible to everyone in the space; a new
        // mention continues without replaying it.
        let acknowledge = last
            .filter(|turn| matches!(turn.state, TurnState::Interrupted { .. }))
            .map(|turn| turn.request.clone());
        let prompt = self
            .space_prompt(&org, &scope, sender, seq, after.as_ref())
            .await?;
        validate_selection(&self.root, self.sql.clone(), &binding, &config.model.model).await?;
        let permit = Arc::new(Permit {
            directory,
            binding: binding.clone(),
            member: sender.clone(),
            membership: org.members.get(sender).ok_or(Error::AccessDenied)?.clone(),
            stopped: AtomicBool::new(false),
            deadline: std::time::Instant::now()
                .checked_add(Duration::from_millis(config.model.timeout_ms.get()))
                .ok_or("chat timeout exceeds host clock range")?,
        });
        self.start(
            binding,
            role,
            request,
            prompt,
            after,
            acknowledge,
            log,
            permit,
            Some(turns),
        )
        .await
    }

    /// Stops the agent's running reply in a space. Any contributor can.
    pub(crate) async fn space_stop(
        &mut self,
        principal: &PrincipalId,
        space: &SpaceId,
        request: &RequestId,
    ) -> Result<Value> {
        let org = OrganizationStore::open(
            self.sql.clone(),
            self.policy.scope.clone(),
            self.policy.workspace_bytes,
        )
        .await?
        .load()
        .await?;
        let scope = Scope::space(org.organization.clone(), space);
        org.space_contributor(&scope, principal)
            .map_err(|_| "no such space, or you cannot do that in it; ask its owner")?;
        let sessions = SessionRegistry::open(self.sql.clone())
            .await?
            .sessions(&scope, self.policy.workspace_bytes)
            .await?;
        let active = self
            .active
            .as_mut()
            .filter(|a| {
                sessions.contains(&a.session)
                    && &a.request == request
                    && !a.finished.load(Ordering::SeqCst)
            })
            .ok_or("This reply is no longer running.")?;
        active.permit.stopped.store(true, Ordering::SeqCst);
        if let Some(stop) = active.stop.take() {
            let _ = stop.send(());
        }
        Ok(json!({"stop_requested":true,"request":request}))
    }

    /// Marks a space reply that a previous desk process left running as
    /// interrupted, so members do not wait on it.
    pub(crate) async fn space_recover(&self, space: &SpaceId) -> Result<()> {
        let org = OrganizationStore::open(
            self.sql.clone(),
            self.policy.scope.clone(),
            self.policy.workspace_bytes,
        )
        .await?
        .load()
        .await?;
        let scope = Scope::space(org.organization.clone(), space);
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        for session in registry
            .sessions(&scope, self.policy.workspace_bytes)
            .await?
        {
            ConversationLog::open(
                self.sql.clone(),
                registry.load(&scope, &session).await?,
                self.policy.workspace_bytes,
            )
            .await?
            .recover(&self.process)
            .await?;
        }
        Ok(())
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
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        if !crate::roles::is_operator_binding(&roles, &binding).await? {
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
                    member: principal.clone(),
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
                let role = crate::roles::for_binding(&roles, &binding).await?.id;
                self.start(
                    binding,
                    role,
                    request.clone(),
                    prompt,
                    after,
                    acknowledge,
                    log,
                    permit,
                    None,
                )
                .await?;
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
