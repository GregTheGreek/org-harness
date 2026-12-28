use nanocode::claude::{ClaudeLifecycleEvent, ClaudeLifecycleInvocation, ClaudeToolHooks};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use remorse::{
    ClaudePrompt, Error, PrincipalId, Scope, SessionBinding, SessionId, SessionRegistry, TaskId,
    brain::{Brain, BrainLimits},
    evidence::github,
    history::remote::{self, HistoryRead, RemoteHistory},
    memory::{MemoryLimits, MemoryMutation, MemoryStore},
    organization::{Membership, OrganizationStore},
    prompt::{HarnessPolicy, PolicyDecision, PolicyHooks, PolicyInvocation},
    spaces::{Act, SpaceTriage, SpaceTurns},
    tasks::{TaskAttempts, TaskBindingFactory, TaskChange, TaskState, TaskSummary, TaskTools},
};
use remorse_team::api::learning::observation;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub state_bytes: NonZeroUsize,
    pub result_bytes: NonZeroUsize,
    pub page_items: NonZeroU32,
    pub tool_output_tokens: NonZeroUsize,
}

impl From<Limits> for BrainLimits {
    fn from(value: Limits) -> Self {
        Self {
            state_bytes: value.state_bytes,
            memory: MemoryLimits {
                page_items: value.page_items,
                result_bytes: value.result_bytes,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Directory {
        scope: Scope,
        choices: Vec<remorse::records::hosted::Choice>,
        command: remorse::records::hosted::Command,
    },
    AttentionCatalog {
        scope: Scope,
        registry: Box<remorse::evidence::feeds::Registry>,
        execution: remorse::catalog::ExecutionProfile,
    },
    GithubCatalog {
        scope: Scope,
        source: Box<github::Source>,
        execution: remorse::catalog::ExecutionProfile,
    },
    CatalogRead {
        scope: Scope,
        account: remorse::AccountId,
    },
    CatalogReplace {
        scope: Scope,
        account: remorse::AccountId,
        expected: Option<u64>,
        #[serde(deserialize_with = "remorse::catalog::admit_catalog")]
        catalog: Box<remorse::catalog::Catalog>,
    },
    ContextReview {
        scope: Scope,
        context: Box<remorse::ContextSnapshot>,
    },
    MemoryCorrection {
        scope: Scope,
        mutation: Box<MemoryMutation>,
    },
    Initialize {
        owner: Scope,
    },
    Register {
        scope: Scope,
        binding: Box<SessionBinding>,
    },
    AttachTask {
        scope: Scope,
        task: TaskId,
    },
    Member {
        scope: Scope,
        revision: u64,
        principal: PrincipalId,
        membership: Membership,
    },
    Session {
        scope: Scope,
        session: SessionId,
        command: Box<SessionCommand>,
        #[serde(default)]
        history: bool,
        github: Option<Box<github::Source>>,
        readback: Option<Box<remorse::tasks::ReadbackRoute>>,
        source_event: Option<Box<remorse::tasks::TaskEvent>>,
        /// The member's message that started this foreground turn.
        turn: Option<Box<remorse::records::CurrentTurn>>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionCommand {
    Installation {
        provider: String,
        model: String,
        tools: Vec<remorse::catalog::ToolContract>,
    },
    Learn {
        binding: Box<SessionBinding>,
        request: remorse::RequestId,
        at_ms: Option<i64>,
        offset: Option<usize>,
        change: Box<remorse::records::automatic::ConversationChange>,
    },
    ReviewPublication {
        binding: Box<SessionBinding>,
        operation: remorse::memory::hosted::publication::Operation,
    },
    ReviewIndex {
        binding: Box<SessionBinding>,
    },
    ReviewMemory {
        binding: Box<SessionBinding>,
        name: String,
        input: Value,
    },
    Manifest {},
    ConversationWake {},
    ConversationAuthorize {
        binding: Box<SessionBinding>,
        request: Option<remorse::RequestId>,
    },
    ResolutionInput {
        page: Box<remorse::actions::Resolutions>,
    },
    TaskInput {
        revision: u64,
        request: remorse::RequestId,
    },
    /// A task turn admitted for one task event. The rule is the native `TaskPermit::check`.
    TaskTurnAuthorize {
        binding: Box<SessionBinding>,
        event: Box<remorse::tasks::TaskEvent>,
    },
    HandManage {
        binding: Box<SessionBinding>,
    },
    HandArtifact {
        binding: Box<SessionBinding>,
        workbench: Box<remorse_workbench::Limits>,
        expires_at_ms: u64,
        transfer: Box<crate::hand::transfer::Transfer>,
    },
    HandAuthorize {
        binding: Box<SessionBinding>,
    },
    Guard {
        invocation: nanocode::loop_guard::GuardInvocation,
        budget: Option<crate::chat::TurnBudget>,
    },
    Policy {
        available: PolicyHooks,
        invocation: PolicyInvocation,
    },
    GithubValidate {
        revision: u64,
    },
    HistoryRank {
        plan: remote::SearchPage,
        items: Vec<Option<remote::Observation>>,
    },
    HistoryValidate {
        read: Box<HistoryRead>,
    },
    Lifecycle {
        root_session_id: String,
        invocation: ClaudeLifecycleInvocation,
    },
    Tool {
        root_session_id: String,
        context: ToolCallContext,
        name: String,
        input: Value,
    },
    BeforeTool {
        root_session_id: String,
        context: ToolCallContext,
        name: String,
        input: Value,
    },
    TaskChange {
        revision: u64,
        change: TaskChange,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCallContext {
    session_id: String,
    call_id: String,
    turn_id: Option<String>,
    model: String,
    instruction_revision: Option<u64>,
    origin: Option<String>,
    subagent: Option<Value>,
}

struct Factory(SessionBinding);

impl TaskBindingFactory for Factory {
    fn bind(&self, task: TaskId, session: SessionId) -> Result<SessionBinding, Error> {
        Ok(SessionBinding::new(
            session,
            self.0.context().clone().with_task(task),
        ))
    }
}

pub async fn execute(
    sql: Arc<dyn Sql + Send + Sync>,
    limits: Limits,
    command: Command,
) -> Result<Value, Error> {
    let requested_scope = match &command {
        Command::Initialize { owner } => owner,
        Command::AttentionCatalog { scope, .. }
        | Command::GithubCatalog { scope, .. }
        | Command::CatalogRead { scope, .. }
        | Command::Directory { scope, .. }
        | Command::CatalogReplace { scope, .. }
        | Command::ContextReview { scope, .. }
        | Command::MemoryCorrection { scope, .. }
        | Command::Register { scope, .. }
        | Command::AttachTask { scope, .. }
        | Command::Member { scope, .. }
        | Command::Session { scope, .. } => scope,
    };
    // A space scope admits only its agent's own turns: the session commands that
    // run one, without member connectors or memory review. A space task's session
    // also registers here, and its turns, which run in a space turn admitted for
    // the member who started the task, pass the task permit like any task turn. The two hand commands pass here for the development machine;
    // the session check below admits them only during a contributor's turn or
    // between turns.
    if !requested_scope.is_member()
        && !matches!(&command, Command::AttachTask { .. })
        && !matches!(&command, Command::Session {
            command,
            github: None,
            readback: None,
            ..
        } if matches!(**command,
            SessionCommand::Installation { .. }
                | SessionCommand::Manifest {}
                | SessionCommand::ConversationAuthorize { .. }
                | SessionCommand::Guard { .. }
                | SessionCommand::Policy { .. }
                | SessionCommand::HistoryValidate { .. }
                | SessionCommand::Lifecycle { .. }
                | SessionCommand::Tool { .. }
                | SessionCommand::BeforeTool { .. }
                | SessionCommand::HandManage { .. }
                | SessionCommand::HandAuthorize { .. }
                | SessionCommand::TaskInput { .. }
                | SessionCommand::TaskTurnAuthorize { .. }))
    {
        return Err(Error::InvalidInput(
            "a space scope admits only its agent's turn; no other execution or data access permitted"
                .into(),
        ));
    }
    remorse::upgrade_scopes(sql.as_ref()).await?;
    sql.run(SqlAccess::Schema, "cloud.schema", &[SqlStatement {
        sql: "CREATE TABLE IF NOT EXISTS org_cloud_host (id INTEGER PRIMARY KEY CHECK(id = 1), owner TEXT NOT NULL)",
        params: vec![],
    }]).await?;
    if let Command::Initialize { owner } = command {
        let encoded = serde_json::to_string(&owner)?;
        sql.transaction("cloud.initialize", &[SqlStatement {
            sql: "INSERT INTO org_cloud_host (id,owner) VALUES (1,$1) ON CONFLICT(id) DO NOTHING",
            params: vec![&encoded],
        }]).await?;
        if load_owner(&*sql).await? != owner {
            return Err(Error::BindingConflict);
        }
        return Ok(json!({"owner":owner}));
    }
    let owner = load_owner(&*sql).await?;
    let directory = OrganizationStore::open(sql.clone(), owner.clone(), limits.state_bytes).await?;
    match command {
        Command::Directory {
            scope,
            choices,
            command,
        } => {
            for choice in &choices {
                serde_json::from_value::<crate::chat::Selection>(serde_json::to_value(
                    &choice.execution,
                )?)?;
            }
            remorse::records::hosted::Directory::new(
                sql,
                directory,
                scope,
                choices,
                limits.state_bytes,
                MemoryLimits {
                    page_items: limits.page_items,
                    result_bytes: limits.result_bytes,
                },
            )?
            .execute(command)
            .await
        }
        Command::AttentionCatalog {
            scope,
            registry,
            execution,
        } => {
            directory.load().await?.authorize_scope(&scope)?;
            Ok(serde_json::to_value(registry.catalog(&scope, execution)?)?)
        }
        Command::GithubCatalog {
            scope,
            source,
            execution,
        } => {
            directory.load().await?.authorize_scope(&scope)?;
            Ok(serde_json::to_value(source.catalog(&scope, execution)?)?)
        }
        Command::CatalogRead { scope, account } => {
            directory.load().await?.authorize_scope(&scope)?;
            Ok(serde_json::to_value(
                remorse::catalog::CatalogStore::open(sql, scope, account, limits.state_bytes)
                    .await?
                    .read()
                    .await?,
            )?)
        }
        Command::CatalogReplace {
            scope,
            account,
            expected,
            catalog,
        } => {
            directory.load().await?.authorize_scope(&scope)?;
            Ok(serde_json::to_value(
                remorse::catalog::CatalogStore::open(sql, scope, account, limits.state_bytes)
                    .await?
                    .replace(expected, *catalog)
                    .await?,
            )?)
        }
        Command::ContextReview { scope, context } => {
            directory.load().await?.authorize_scope(&scope)?;
            let store = remorse::catalog::CatalogStore::open(
                sql,
                scope,
                context.read_account().clone(),
                limits.state_bytes,
            )
            .await?;
            Ok(serde_json::to_value(
                store.prepare(*context, limits.result_bytes).await?,
            )?)
        }
        Command::MemoryCorrection { scope, mutation } => {
            let access = directory.load().await?.authorize_scope(&scope)?;
            let memory = MemoryStore::open(sql).await?.scoped(access);
            let bytes = serde_json::to_vec(&mutation)?.len();
            if bytes > limits.state_bytes.get() {
                return Err(Error::BudgetExceeded {
                    required: bytes,
                    allowed: limits.state_bytes.get(),
                });
            }
            Ok(serde_json::to_value(memory.commit(&mutation).await?)?)
        }
        Command::Initialize { .. } => unreachable!(),
        Command::Register { scope, binding } => {
            directory.load().await?.authorize_scope(&scope)?;
            binding.authorize(&scope)?;
            let brain = Brain::open(sql, owner, *binding, limits.into()).await?;
            Ok(json!({"binding":brain.binding()}))
        }
        Command::Member {
            scope,
            revision,
            principal,
            membership,
        } => {
            let mut organization = directory.load().await?;
            organization.authorize_scope(&scope)?;
            if organization.revision != revision {
                return Err(Error::RevisionConflict);
            }
            organization.set_member(scope.principal(), principal, membership)?;
            Ok(serde_json::to_value(directory.save(&organization).await?)?)
        }
        Command::AttachTask { scope, task } => {
            directory.load().await?.authorize_scope(&scope)?;
            let tasks =
                remorse::tasks::ScopedTasks::open(sql.clone(), scope, limits.state_bytes).await?;
            let task = tasks.read(&task).await?;
            SessionRegistry::open(sql)
                .await?
                .register(task.binding())
                .await?;
            Ok(json!({"binding":task.binding()}))
        }
        Command::Session {
            scope,
            session,
            command,
            history,
            github,
            readback,
            source_event,
            turn,
        } => {
            let current = directory.load().await?;
            current.authorize_scope(&scope)?;
            let registry = SessionRegistry::open(sql.clone()).await?;
            let binding = registry.load(&scope, &session).await?;
            let mut brain = Brain::open(sql.clone(), owner, binding.clone(), limits.into()).await?;
            let space = current.space_of(&scope);
            // Hand management between turns, which no turn's policy covers.
            let mut between_turns = false;
            if space.is_some() {
                // A space session acts only inside a contributor's admitted turn,
                // and every check rechecks that sender's role in the space. The
                // development machine joins any contributor's turn, and the host
                // also manages its grant between turns.
                let turn = SpaceTurns::open(sql.clone())
                    .await?
                    .open_turn(&session)
                    .await?;
                let hand = matches!(
                    &*command,
                    SessionCommand::HandManage { .. } | SessionCommand::HandAuthorize { .. }
                );
                match turn {
                    Some(turn) => brain = brain.for_space_turn(turn.request),
                    None if hand => between_turns = true,
                    None => return Err(Error::AccessDenied),
                }
            }
            let space = space.is_some();
            let memory_only = if space
                && let Some(request) = brain.request()
                && matches!(
                    &*command,
                    SessionCommand::Manifest {} | SessionCommand::Tool { .. }
                ) {
                SpaceTriage::open(sql.clone())
                    .await?
                    .triaged(&scope, &[request])
                    .await?
                    .get(request)
                    .and_then(|t| t.act)
                    == Some(Act::Remember)
            } else {
                false
            };
            let history = history && !memory_only;
            let github = github.filter(|_| !memory_only);
            let foreground_request = turn.as_ref().filter(|_| !space).map(|t| t.request.clone());
            if let Some(turn) = turn {
                // A task turn's input is its task event, never a member's message.
                if !matches!(
                    brain.tasks().read(binding.context().task()).await,
                    Err(Error::NotFound)
                ) {
                    return Err(Error::AccessDenied);
                }
                if !turn.request.as_str().starts_with("org-action-")
                    && !turn.request.as_str().starts_with("org-research-")
                    && !turn.request.as_str().starts_with("org-machine-")
                {
                    brain = brain.with_turn(*turn)?;
                }
            }
            if let Some(event) = source_event.as_deref()
                && matches!(
                    &*command,
                    SessionCommand::Manifest {} | SessionCommand::Tool { .. }
                )
            {
                let task = brain.tasks().check_event(&binding, event).await?;
                if let Some((text, _)) = task.member_input(event) {
                    task_permit(&brain, &binding, event, sql.clone(), limits.state_bytes).await?;
                    let (request, _) = remorse::tasks::task_event_turn(&scope, event)?;
                    brain = brain.with_turn(remorse::records::CurrentTurn {
                        request,
                        prompt: text.to_owned(),
                    })?;
                }
            }
            let brain = Arc::new(brain);
            let mut policy = HarnessPolicy::from_brain(brain.clone())?;
            let factory = Arc::new(Factory(binding.clone()));
            let mut tools = if memory_only {
                let mut tools = brain.tools_with_default_memory_scope(
                    factory,
                    remorse::memory::MemoryScope::local(&scope),
                )?;
                tools.retain(|tool| {
                    matches!(
                        tool.definition().name(),
                        "memory_search" | "memory_read" | "org_learning_propose"
                    )
                });
                tools
            } else {
                brain.tools(factory)?
            };
            let attached = match brain.tasks().read(binding.context().task()).await {
                Ok(_) if memory_only => return Err(Error::AccessDenied),
                Ok(task) => {
                    task.authorize(&binding)?;
                    policy = policy.task(brain.tasks().clone(), limits.result_bytes)?;
                    tools.extend(
                        TaskTools::new(
                            binding.clone(),
                            brain.tasks().clone(),
                            limits.result_bytes,
                        )?
                        .with_readback(readback.map(|route| *route))
                        .into_tools(),
                    );
                    true
                }
                Err(Error::NotFound) => {
                    // A space reply answers everyone, so it never hands off to one member.
                    if !space {
                        policy = policy.foreground();
                    }
                    false
                }
                Err(error) => return Err(error),
            };
            let issues =
                match (github.as_deref(), brain.catalog()) {
                    (Some(source), Some(record))
                        if record.catalog.capabilities.iter().any(|c| {
                            matches!(c.tool.name.as_str(), github::LIST | github::READ)
                        }) =>
                    {
                        if attached {
                            if !source.task_reads || history {
                                return Err(Error::AccessDenied);
                            }
                            let event = source_event.as_deref().ok_or(Error::AccessDenied)?;
                            task_permit(&brain, &binding, event, sql.clone(), limits.state_bytes)
                                .await?;
                        } else if source_event.is_some()
                            || SessionRegistry::open(sql.clone())
                                .await?
                                .start_state(&scope, &session)
                                .await?
                                .is_none()
                        {
                            return Err(Error::AccessDenied);
                        }
                        Some((source, record, source.install(&binding, record)?))
                    }
                    _ => None,
                };
            let prompt = ClaudePrompt::from(policy.clone());
            let remote = RemoteHistory::new(
                binding.clone(),
                sql.clone(),
                directory.clone(),
                limits.result_bytes,
            );
            match *command {
                SessionCommand::Installation {
                    provider,
                    model,
                    tools,
                } => {
                    brain.authorize().await?;
                    policy.check_installation(&provider, &model, &tools)?;
                    Ok(json!({"authorized":true}))
                }
                SessionCommand::Learn {
                    binding: attached_binding,
                    request,
                    at_ms,
                    offset,
                    change,
                } => {
                    if *attached_binding != binding || attached || space {
                        return Err(Error::AccessDenied);
                    }
                    brain.authorize().await?;
                    let state = brain.records().load().await?;
                    let personal = remorse::memory::MemoryScope::personal(&scope);
                    if !state.learning_enabled
                        || change.target.as_ref().is_some_and(|t| t.space != personal)
                    {
                        return Ok(json!({"status":"skipped"}));
                    }
                    let memory = MemoryStore::open(sql)
                        .await?
                        .scoped(current.authorize_session(&binding)?);
                    let evidence = remorse::records::automatic::Evidence {
                        session: &session,
                        request: &request,
                        account: &state.account,
                        at_ms,
                        offset,
                    };
                    match change
                        .apply(&memory, personal, evidence, limits.result_bytes)
                        .await
                    {
                        Err(Error::RevisionConflict | Error::NotFound) => {
                            Ok(json!({"status":"superseded"}))
                        }
                        result => result,
                    }
                }
                SessionCommand::ReviewPublication {
                    binding: attached,
                    operation,
                } => {
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    match brain.tasks().read(binding.context().task()).await {
                        Err(Error::NotFound) => {}
                        Ok(_) => return Err(Error::AccessDenied),
                        Err(error) => return Err(error),
                    }
                    let access = directory.load().await?.authorize_scope(&scope)?;
                    let memory = MemoryStore::open(sql).await?.scoped(access);
                    let bytes = serde_json::to_vec(&operation)?.len();
                    if bytes > limits.state_bytes.get() {
                        return Err(Error::BudgetExceeded {
                            required: bytes,
                            allowed: limits.state_bytes.get(),
                        });
                    }
                    remorse::memory::hosted::publication::execute(
                        &memory,
                        MemoryLimits {
                            page_items: limits.page_items,
                            result_bytes: limits.result_bytes,
                        },
                        operation,
                    )
                    .await
                }
                SessionCommand::ReviewIndex { binding: attached } => {
                    if *attached != binding {
                        return Err(Error::AccessDenied);
                    }
                    let memory = MemoryStore::open(sql)
                        .await?
                        .scoped(current.authorize_scope(&scope)?);
                    let limits = BrainLimits::from(limits).memory;
                    let indices = remorse::prompt::memory_indices(&memory, limits).await?;
                    let latest = directory.load().await?;
                    latest.authorize_scope(&scope)?;
                    if latest.revision != current.revision {
                        return Err(Error::RevisionConflict);
                    }
                    limits.check_result(&indices)?;
                    Ok(json!(indices))
                }
                SessionCommand::ReviewMemory {
                    binding: attached,
                    name,
                    input,
                } => {
                    if *attached != binding
                        || !matches!(name.as_str(), "memory_read" | "memory_search")
                    {
                        return Err(Error::AccessDenied);
                    }
                    let tool = tools
                        .iter()
                        .find(|tool| tool.definition().name() == name)
                        .ok_or(Error::NotFound)?;
                    let output = tool
                        .execute(
                            ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                            ToolContext::new(
                                "review-memory",
                                session.as_str(),
                                "review-memory",
                                &[],
                                limits.tool_output_tokens.get(),
                            )
                            .with_root_session_id(Some(session.as_str())),
                        )
                        .await
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                    Ok(json!({"success":output.success,"output":output.output.structured_result()}))
                }
                SessionCommand::ConversationWake {} => {
                    let page = brain
                        .resolutions(remorse::RequestId::new("pending-readback")?)
                        .await?;
                    let status = if registry.archived(&scope, &session).await? {
                        crate::chat::Wake::Archived
                    } else {
                        crate::chat::Wake::Ready(
                            page.as_ref().and_then(|page| page.wake_event()).cloned(),
                        )
                    };
                    Ok(json!(status))
                }
                SessionCommand::ConversationAuthorize {
                    binding: attached,
                    request,
                } => {
                    brain.authorize().await?;
                    if request.is_some_and(|id| id.as_str().starts_with("org-machine-"))
                        && registry.archived(&scope, &session).await?
                    {
                        return Err(Error::AccessDenied);
                    }
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    match brain.tasks().read(binding.context().task()).await {
                        Err(Error::NotFound) => Ok(json!({"authorized":true})),
                        Ok(_) => Err(Error::InvalidInput(
                            "task-attached sessions require their task execution path".into(),
                        )),
                        Err(error) => Err(error),
                    }
                }
                SessionCommand::TaskInput { revision, request } => {
                    brain.authorize().await?;
                    let event = brain.tasks().event_at(&binding, revision).await?;
                    task_permit(&brain, &binding, &event, sql, limits.state_bytes).await?;
                    brain
                        .tasks()
                        .observe_input(&binding, &event, &request)
                        .await?;
                    Ok(json!({"recorded":true}))
                }
                SessionCommand::TaskTurnAuthorize {
                    binding: attached,
                    event,
                } => {
                    brain.authorize().await?;
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    let started =
                        task_permit(&brain, &binding, &event, sql, limits.state_bytes).await?;
                    Ok(json!({"authorized":true,"started_at_ms":started}))
                }
                SessionCommand::HandManage { binding: attached } => {
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    Ok(json!({"authorized":true}))
                }
                SessionCommand::HandArtifact {
                    binding: attached,
                    workbench,
                    expires_at_ms,
                    transfer,
                } => {
                    if *attached != binding || nanocode_platform::unix_millis() >= expires_at_ms {
                        return Err(Error::AccessDenied);
                    }
                    if let PolicyDecision::Block(reason) = policy
                        .before(session.as_str(), session.as_str())
                        .await
                        .map_err(Error::InvalidInput)?
                    {
                        return Err(Error::InvalidInput(reason));
                    }
                    let result =
                        crate::hand::transfer::execute(&brain, limits, *workbench, *transfer)
                            .await?;
                    brain.authorize().await?;
                    Ok(result)
                }
                SessionCommand::HandAuthorize { binding: attached } => {
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    if between_turns {
                        return Ok(json!({"authorized":true}));
                    }
                    match policy
                        .before(session.as_str(), session.as_str())
                        .await
                        .map_err(Error::InvalidInput)?
                    {
                        PolicyDecision::Continue => Ok(json!({"authorized":true})),
                        PolicyDecision::Block(reason) => Err(Error::InvalidInput(reason)),
                    }
                }
                SessionCommand::ResolutionInput { page } => {
                    if space || attached {
                        return Err(Error::AccessDenied);
                    }
                    brain.observe_resolutions(&page).await?;
                    Ok(json!({"recorded":true}))
                }
                SessionCommand::Guard { invocation, budget } => {
                    use nanocode::loop_guard::LoopGuard;
                    if invocation.session_id != session.as_str() {
                        return Err(Error::AccessDenied);
                    }
                    binding.check_call(&invocation.root_session_id)?;
                    let mut page = None;
                    if let Some(request) = foreground_request
                        && matches!(
                            invocation.event,
                            nanocode::loop_guard::GuardEvent::TurnStart
                        )
                    {
                        if attached || budget.is_none() || request.as_str() != invocation.turn_id {
                            return Err(Error::AccessDenied);
                        }
                        page = brain.resolutions(request.clone()).await?;
                        if request.as_str().starts_with("org-action-") {
                            let mut found = false;
                            for event in page.as_ref().ok_or(Error::RevisionConflict)?.wake_events()
                            {
                                if remorse::continuation::action_request(&scope, event)? == request
                                {
                                    found = true;
                                    break;
                                }
                            }
                            if !found {
                                return Err(Error::RevisionConflict);
                            }
                        }
                        if let Some(current) = &page {
                            policy = policy.with_resolutions(current.clone());
                        }
                    }
                    let decision = policy
                        .check(&invocation)
                        .await
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                    let mut result = serde_json::to_value(match budget {
                        Some(budget) => budget.apply(&invocation.event, decision),
                        None => decision,
                    })?;
                    if let Some(page) = page
                        && result["decision"] == "continue"
                    {
                        result["resolutions"] = json!(page);
                    }
                    Ok(result)
                }

                SessionCommand::Policy {
                    available,
                    mut invocation,
                } => {
                    policy.require_hooks(available)?;
                    if invocation.session_id != session.as_str() {
                        return Err(Error::AccessDenied);
                    }
                    binding.check_call(&invocation.root_session_id)?;
                    invocation.session_id = session.as_str().to_owned();
                    Ok(serde_json::to_value(
                        policy
                            .lifecycle(&invocation)
                            .await
                            .map_err(Error::InvalidInput)?,
                    )?)
                }
                SessionCommand::GithubValidate { revision } => {
                    if revision != current.revision || issues.is_none() {
                        return Err(Error::AccessDenied);
                    }
                    brain.authorize().await?;
                    Ok(json!({"authorized":true}))
                }
                SessionCommand::HistoryRank { plan, items } => {
                    if !history || attached {
                        return Err(Error::AccessDenied);
                    }
                    brain.authorize().await?;
                    Ok(json!({"success":true,"output":remote.rank(plan,items).await?}))
                }
                SessionCommand::HistoryValidate { read } => {
                    remote.validate(&read).await?;
                    match policy
                        .before(session.as_str(), session.as_str())
                        .await
                        .map_err(Error::InvalidInput)?
                    {
                        PolicyDecision::Continue => {}
                        PolicyDecision::Block(reason) => return Err(Error::InvalidInput(reason)),
                    }
                    Ok(json!({"authorized":true}))
                }
                SessionCommand::Manifest {} => {
                    brain.authorize().await?;
                    let mut names = tools
                        .iter()
                        .map(|tool| tool.definition().name().to_owned())
                        .collect::<Vec<_>>();
                    if history {
                        names.extend([
                            remote::FIND.to_owned(),
                            "history_sessions".to_owned(),
                            "history_query".to_owned(),
                        ]);
                    }
                    let correction = !attached
                        && issues.is_some()
                        && brain.records().load().await?.learning_enabled;
                    if correction {
                        names.push(observation::TOOL.to_owned());
                    }
                    if issues.is_some() {
                        names.extend([github::LIST.to_owned(), github::READ.to_owned()]);
                    }
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    prompt.check_tools(&names)?;
                    let prompt = prompt.tools(&names);
                    let project_instructions = prompt.project_instructions();
                    let mut definitions = tools.iter().map(|tool| {
                        let definition = tool.definition();
                        json!({"name":definition.name(),"description":definition.description(),"parameters":definition.parameters()})
                    }).collect::<Vec<_>>();
                    if history {
                        definitions.extend(remote::definitions());
                    }
                    if correction {
                        definitions.push(observation::definition());
                    }
                    if let Some((_, _, catalog)) = issues {
                        definitions.extend(catalog.capabilities.into_iter().map(|c| json!(c.tool)));
                    }
                    let lifecycle_events = [
                        ClaudeLifecycleEvent::UserPromptSubmit {
                            prompt: String::new(),
                        },
                        ClaudeLifecycleEvent::Stop {
                            stop_hook_active: false,
                            last_assistant_message: String::new(),
                        },
                    ]
                    .into_iter()
                    .filter(|event| prompt.handles_lifecycle(event))
                    .map(|event| event.name())
                    .collect::<Vec<_>>();
                    Ok(
                        json!({"binding":binding,"tools":definitions,"memory_only":memory_only,"project_instructions":project_instructions,"lifecycle_events":lifecycle_events,"policy_hooks":policy.required_hooks(),"catalog_execution":brain.catalog().map(|r| &r.catalog.execution)}),
                    )
                }
                SessionCommand::Lifecycle {
                    root_session_id,
                    mut invocation,
                } => {
                    invocation.root_session_id = root_session_id;
                    if !prompt.handles_lifecycle(&invocation.event) {
                        return Err(Error::InvalidInput(
                            "unsupported organizational lifecycle hook".into(),
                        ));
                    }
                    let outcome = prompt
                        .lifecycle(&invocation)
                        .await
                        .map_err(Error::InvalidInput)?;
                    Ok(serde_json::to_value(outcome)?)
                }
                SessionCommand::BeforeTool {
                    root_session_id,
                    context,
                    name: _,
                    input: _,
                } => {
                    before(&policy, &root_session_id, &context).await?;
                    Ok(json!({"decision":"allow"}))
                }
                SessionCommand::Tool {
                    root_session_id,
                    context,
                    name,
                    input,
                } => {
                    before(&policy, &root_session_id, &context).await?;
                    if name == observation::TOOL {
                        if attached
                            || issues.is_none()
                            || !brain.records().load().await?.learning_enabled
                        {
                            return Err(Error::AccessDenied);
                        }
                        return Ok(json!({"source_correction":{"draft":input,"session":session}}));
                    }
                    if matches!(name.as_str(), github::LIST | github::READ) {
                        let (source, record, _) = issues.ok_or(Error::AccessDenied)?;
                        let read = github::Read::prepare(
                            source,
                            &binding,
                            record,
                            &name,
                            input,
                            limits.page_items,
                        )?;
                        let grant = if !attached && name == github::READ {
                            let state = brain.records().load().await?;
                            state.learning_enabled.then_some(json!({"epoch":state.learning_epoch,"membership":current.revision,"pin":record.pin()?}))
                        } else {
                            None
                        };
                        return Ok(
                            json!({"github_read":{"revision":current.revision,"read":read,"grant":grant}}),
                        );
                    }
                    if history && !attached && name == remote::FIND {
                        let plan = remote.find(input, limits.into()).await?;
                        return Ok(json!({"history_search":plan}));
                    }
                    if history && name == "history_sessions" {
                        let page = remote
                            .page(input, limits.page_items, limits.state_bytes)
                            .await?;
                        return Ok(json!({"success":true,"output":page}));
                    }
                    if history && name == "history_query" {
                        let read = remote.prepare(input).await?;
                        return Ok(
                            json!({"history_read":{"target_session":read.target().session(),"read":read}}),
                        );
                    }
                    let tool = tools
                        .iter()
                        .find(|tool| tool.definition().name() == name)
                        .ok_or(Error::AccessDenied)?;
                    let output = tool
                        .execute(
                            ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                            ToolContext::new(
                                &context.model,
                                &context.session_id,
                                &context.call_id,
                                &[],
                                limits.tool_output_tokens.get(),
                            )
                            .with_root_session_id(Some(&root_session_id))
                            .with_turn_id(context.turn_id.as_deref())
                            .with_instruction_revision(context.instruction_revision)
                            .with_host_context(context.origin.as_deref()),
                        )
                        .await
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                    let mut reply = json!({"success":output.success,"output":output.output.structured_result()});
                    if output.success
                        && matches!(
                            name.as_str(),
                            "create_task" | "follow_up_task" | "change_reminder"
                        )
                    {
                        let task: TaskSummary = serde_json::from_str(
                            reply["output"].as_str().ok_or(Error::InvalidRecord)?,
                        )?;
                        if matches!(
                            task.state,
                            TaskState::Running { .. } | TaskState::WaitingForFollowup { .. }
                        ) {
                            reply["task_ready"] = json!(true);
                        }
                    }
                    if !attached && issues.is_some() && name == "memory_read" && output.success {
                        let record: Value = serde_json::from_str(
                            reply["output"].as_str().ok_or(Error::InvalidRecord)?,
                        )?;
                        let state = brain.records().load().await?;
                        if state.learning_enabled {
                            reply["note_read"] = json!({"space":record["space"],"id":record["id"],"revision":record["revision"],"session":session,"membership":current.revision,"epoch":state.learning_epoch});
                        }
                    }
                    Ok(reply)
                }
                SessionCommand::TaskChange { revision, change } => {
                    let now = i64::try_from(nanocode_platform::unix_millis())
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                    let task = brain
                        .tasks()
                        .change(&binding, revision, change, now)
                        .await?;
                    SessionRegistry::open(sql)
                        .await?
                        .register(task.binding())
                        .await?;
                    Ok(serde_json::to_value(task)?)
                }
            }
        }
    }
}

async fn load_owner(sql: &dyn Sql) -> Result<Scope, Error> {
    let rows = sql
        .run(
            SqlAccess::Read,
            "cloud.owner",
            &[SqlStatement {
                sql: "SELECT owner FROM org_cloud_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    let encoded = rows
        .first()
        .and_then(|rows| rows.first())
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
        .ok_or(Error::NotFound)?;
    Ok(serde_json::from_str(encoded)?)
}

async fn before(
    policy: &HarnessPolicy,
    root_session_id: &str,
    context: &ToolCallContext,
) -> Result<(), Error> {
    if context.subagent.is_some() {
        return Err(Error::AccessDenied);
    }
    match policy
        .before(&context.session_id, root_session_id)
        .await
        .map_err(Error::InvalidInput)?
    {
        PolicyDecision::Continue => Ok(()),
        PolicyDecision::Block(message) => Err(Error::InvalidInput(message)),
    }
}

async fn task_permit(
    brain: &Brain,
    binding: &SessionBinding,
    event: &remorse::tasks::TaskEvent,
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    bytes: std::num::NonZeroUsize,
) -> Result<i64, Error> {
    let current = brain.tasks().check_event(binding, event).await?;
    if current.state().terminal()
        || brain.tasks().latest_event(binding).await?.as_ref() != Some(event)
    {
        return Err(Error::RevisionConflict);
    }
    TaskAttempts::open(sql, binding.context().scope().clone(), bytes)
        .await?
        .reserved_at(binding, event.revision)
        .await
}
