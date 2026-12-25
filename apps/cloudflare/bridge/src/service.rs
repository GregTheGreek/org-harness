use nanocode::claude::{ClaudeLifecycleEvent, ClaudeLifecycleInvocation, ClaudeToolHooks};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use org_harness::{
    ClaudePrompt, Error, PrincipalId, Scope, SessionBinding, SessionId, SessionRegistry, TaskId,
    brain::{Brain, BrainLimits},
    history::remote::{self, HistoryRead, RemoteHistory},
    memory::{MemoryLimits, MemoryMutation, MemoryStore},
    organization::{Membership, OrganizationStore},
    prompt::{HarnessPolicy, PolicyDecision, PolicyHooks, PolicyInvocation},
    tasks::{TaskAttempts, TaskBindingFactory, TaskChange, TaskTools},
};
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
    Desk {
        scope: Scope,
        choices: Vec<org_harness::desk::hosted::Choice>,
        command: org_harness::desk::hosted::Command,
    },
    CatalogRead {
        scope: Scope,
        account: org_harness::AccountId,
    },
    CatalogReplace {
        scope: Scope,
        account: org_harness::AccountId,
        expected: Option<u64>,
        catalog: Box<org_harness::catalog::Catalog>,
    },
    ContextReview {
        scope: Scope,
        context: Box<org_harness::ContextSnapshot>,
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
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionCommand {
    Installation {
        provider: String,
        model: String,
        tools: Vec<org_harness::catalog::ToolContract>,
    },
    ReviewPublication {
        binding: Box<SessionBinding>,
        operation: org_harness::memory::hosted::publication::Operation,
    },
    ReviewMemory {
        binding: Box<SessionBinding>,
        name: String,
        input: Value,
    },
    Manifest {},
    ConversationAuthorize {
        binding: Box<SessionBinding>,
    },
    /// A task turn admitted for one task event. The rule is the native `TaskPermit::check`.
    TaskTurnAuthorize {
        binding: Box<SessionBinding>,
        event: Box<org_harness::tasks::TaskEvent>,
    },
    HandManage {
        binding: Box<SessionBinding>,
    },
    HandAuthorize {
        binding: Box<SessionBinding>,
    },
    Guard {
        invocation: nanocode::loop_guard::GuardInvocation,
    },
    Policy {
        available: PolicyHooks,
        invocation: PolicyInvocation,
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
        Command::CatalogRead { scope, .. }
        | Command::Desk { scope, .. }
        | Command::CatalogReplace { scope, .. }
        | Command::ContextReview { scope, .. }
        | Command::MemoryCorrection { scope, .. }
        | Command::Register { scope, .. }
        | Command::AttachTask { scope, .. }
        | Command::Member { scope, .. }
        | Command::Session { scope, .. } => scope,
    };
    if requested_scope.principal().as_str().starts_with("space:")
        || requested_scope.project().as_str().starts_with("space:")
    {
        return Err(Error::InvalidInput(
            "shared-space host admission is not installed; no execution or data access permitted"
                .into(),
        ));
    }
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
        Command::Desk {
            scope,
            choices,
            command,
        } => {
            for choice in &choices {
                serde_json::from_value::<crate::chat::Selection>(serde_json::to_value(
                    &choice.execution,
                )?)?;
            }
            org_harness::desk::hosted::Desk::new(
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
        Command::CatalogRead { scope, account } => {
            directory.load().await?.authorize_scope(&scope)?;
            Ok(serde_json::to_value(
                org_harness::catalog::CatalogStore::open(sql, scope, account, limits.state_bytes)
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
                org_harness::catalog::CatalogStore::open(sql, scope, account, limits.state_bytes)
                    .await?
                    .replace(expected, *catalog)
                    .await?,
            )?)
        }
        Command::ContextReview { scope, context } => {
            directory.load().await?.authorize_scope(&scope)?;
            let store = org_harness::catalog::CatalogStore::open(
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
                org_harness::tasks::ScopedTasks::open(sql.clone(), scope, limits.state_bytes)
                    .await?;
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
        } => {
            directory.load().await?.authorize_scope(&scope)?;
            let binding = SessionRegistry::open(sql.clone())
                .await?
                .load(&scope, &session)
                .await?;
            let brain =
                Arc::new(Brain::open(sql.clone(), owner, binding.clone(), limits.into()).await?);
            let mut policy = HarnessPolicy::from_brain(brain.clone())?;
            let mut tools = brain.tools(Arc::new(Factory(binding.clone())))?;
            match brain.tasks().read(binding.context().task()).await {
                Ok(task) => {
                    task.authorize(&binding)?;
                    policy = policy.task(brain.tasks().clone(), limits.result_bytes)?;
                    tools.extend(
                        TaskTools::new(
                            binding.clone(),
                            brain.tasks().clone(),
                            limits.result_bytes,
                        )?
                        .into_tools(),
                    );
                }
                Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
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
                    org_harness::memory::hosted::publication::execute(
                        &memory,
                        MemoryLimits {
                            page_items: limits.page_items,
                            result_bytes: limits.result_bytes,
                        },
                        operation,
                    )
                    .await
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
                SessionCommand::ConversationAuthorize { binding: attached } => {
                    brain.authorize().await?;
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
                SessionCommand::TaskTurnAuthorize {
                    binding: attached,
                    event,
                } => {
                    brain.authorize().await?;
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    let current = brain.tasks().check_event(&binding, &event).await?;
                    if current.state().terminal()
                        || brain.tasks().latest_event(&binding).await?.as_ref() != Some(&*event)
                    {
                        return Err(Error::RevisionConflict);
                    }
                    let attempts = TaskAttempts::open(sql, scope, limits.state_bytes).await?;
                    let started = attempts.reserved_at(&binding, event.revision).await?;
                    Ok(json!({"authorized":true,"started_at_ms":started}))
                }
                SessionCommand::HandManage { binding: attached } => {
                    if *attached != binding {
                        return Err(Error::BindingConflict);
                    }
                    Ok(json!({"authorized":true}))
                }
                SessionCommand::HandAuthorize { binding: attached } => {
                    if *attached != binding {
                        return Err(Error::BindingConflict);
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
                SessionCommand::Guard { invocation } => {
                    use nanocode::loop_guard::LoopGuard;
                    if invocation.session_id != session.as_str() {
                        return Err(Error::AccessDenied);
                    }
                    binding.check_call(&invocation.root_session_id)?;
                    Ok(serde_json::to_value(
                        policy
                            .check(&invocation)
                            .await
                            .map_err(|error| Error::InvalidInput(error.to_string()))?,
                    )?)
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
                        names.extend(["history_sessions".to_owned(), "history_query".to_owned()]);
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
                        json!({"binding":binding,"tools":definitions,"project_instructions":project_instructions,"lifecycle_events":lifecycle_events,"policy_hooks":policy.required_hooks(),"catalog_execution":brain.catalog().map(|r| &r.catalog.execution)}),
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
                    if history && name == "history_sessions" {
                        if input != json!({}) {
                            return Err(Error::InvalidInput(
                                "history_sessions takes no arguments".into(),
                            ));
                        }
                        return Ok(
                            json!({"success":true,"output":{"sessions":remote.sessions().await?}}),
                        );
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
                    Ok(json!({"success":output.success,"output":output.output.structured_result()}))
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
