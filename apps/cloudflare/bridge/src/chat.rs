mod inputs;
mod questions;
mod research;
mod routing;
mod steering;
use crate::Limits;
use nanocode::gates::log::{GateStore, Session, SqlGates};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use remorse::tasks::{ResumeCause, TaskEvent, TurnLimit, task_event_turn};
use remorse::{
    Error, RequestId, Scope, SessionBinding, SessionId, SessionRegistry, SessionStart,
    conversation::{
        ConversationLog, QueueCommand, QueueReply, ReceiptWindow, Stage, StopReason, TurnState,
    },
};
use remorse_team::api::attention::recent;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{num::NonZeroU32, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
    Pi,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub provider: Provider,
    pub model: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub scope: Scope,
    pub session: SessionId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub max_turns: NonZeroU32,
    pub requests_per_turn: NonZeroU32,
    pub timeout_ms: NonZeroU32,
    pub request_bytes: NonZeroU32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Wake {
    Archived,
    Ready(Option<remorse::actions::ActionEvent>),
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Drain {
        verified: Wake,
    },
    Read {},
    Queue {
        command: QueueCommand,
        #[serde(default)]
        images: Vec<String>,
    },
    Receipt {
        request: RequestId,
    },
    Page {
        window: ReceiptWindow,
    },
    Send {
        request: RequestId,
        prompt: String,
        after: Option<RequestId>,
        acknowledge: Option<RequestId>,
        /// Present for a task turn: the task event that the organization admitted.
        #[serde(default)]
        event: Option<Box<TaskEvent>>,
        started_at_ms: Option<u64>,
        /// How many images the host passes to the model with this message, which may then have no text.
        #[serde(default)]
        attached: u32,
    },
    Stop {
        request: RequestId,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnHandoff {
    request: RequestId,
    process: String,
    deadline_ms: u64,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    ResearchResult {
        process: String,
        request: RequestId,
        id: RequestId,
        answer: Option<String>,
    },
    ResearchInput {
        process: String,
        request: RequestId,
        status: u16,
        body: Value,
    },
    QuestionTools {},
    /// The stored turns with the tools each called, read without a process, so a running turn keeps running.
    Transcript {},
    RecoverTask {
        request: RequestId,
    },
    QuestionTool {
        process: String,
        request: RequestId,
        call: questions::Call,
    },
    QuestionControl {
        identity: Identity,
        command: remorse::conversation::questions::Command,
    },
    Steer {
        identity: Identity,
        process: String,
        input: steering::Input,
        ready: bool,
    },
    SteerResult {
        after: RequestId,
        request: RequestId,
        accepted: bool,
    },
    SteerInput {
        process: String,
        request: RequestId,
        status: u16,
        body: Value,
    },
    TurnInputs {
        process: String,
        request: RequestId,
        input: Option<Box<remorse::prompt::TurnInputs>>,
    },
    ProcedureInput {
        process: String,
        request: RequestId,
        context: Vec<String>,
        status: u16,
        body: Value,
    },
    ProcedureLearning {
        binding: Box<SessionBinding>,
        selection: Selection,
        record: Option<Box<remorse::catalog::CatalogRecord>>,
        step: Box<remorse::conversation::procedure::Step>,
    },
    InstallBranch {
        binding: Box<SessionBinding>,
        evidence: Box<remorse::conversation::BranchCut>,
    },
    BranchEvidence {
        images: Vec<RequestId>,
        binding: Box<SessionBinding>,
        selection: Selection,
        command: Box<remorse::conversation::BranchCommand>,
    },
    RecoveryEvidence {
        binding: Box<SessionBinding>,
        selection: Selection,
    },
    FitHistory {
        process: String,
        request: RequestId,
        bytes: u64,
        rejected: Option<u32>,
        notice: u32,
        items: Vec<inputs::Item>,
    },
    PayloadRefused {
        process: String,
        request: RequestId,
    },
    AttentionDigest {
        target: recent::Target,
        binding: Box<SessionBinding>,
        selection: Selection,
        revision: Option<u64>,
    },
    AttentionPrompt {
        prompt: String,
        targets: Vec<recent::Target>,
        digests: Vec<recent::Digest>,
    },
    Bind {
        binding: Box<SessionBinding>,
        selection: Selection,
        routing: Option<routing::Config>,
    },
    Route {
        process: String,
        request: RequestId,
        step: routing::Step,
    },
    Authorization {
        identity: Identity,
        request: Option<RequestId>,
        /// The admitted event of a task turn that has no stored execution yet.
        #[serde(default)]
        event: Option<Box<TaskEvent>>,
    },
    Control {
        identity: Identity,
        process: String,
        policy: Policy,
        routing: Option<Box<routing::Config>>,
        #[serde(default)]
        configured_model_only: bool,
        #[serde(default)]
        hand: bool,
        active: Option<RequestId>,
        command: Input,
    },
    Check {
        process: String,
        request: RequestId,
    },
    /// Hands the running turn of a lost process to `process`, which resumes it.
    Adopt {
        identity: Identity,
        process: String,
        handoff: Option<TurnHandoff>,
    },
    /// Starts the running turn `request` again under a new native request after its resume failed.
    Restart {
        process: String,
        request: RequestId,
    },
    ResolutionInput {
        process: String,
        request: RequestId,
        page: Box<remorse::actions::Resolutions>,
        status: u16,
        body: Value,
    },
    TaskInput {
        process: String,
        request: RequestId,
        status: u16,
        body: Value,
    },
    Dispatch {
        process: String,
        request: RequestId,
        bytes: u64,
        #[serde(default)]
        terminal: bool,
    },
    Events {
        process: String,
        request: RequestId,
        events: Vec<Value>,
    },
    Finish {
        process: String,
        request: RequestId,
        report: Option<Value>,
    },
}

#[derive(Serialize, Deserialize)]
struct State {
    binding: SessionBinding,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    research: Vec<research::Child>,
    selection: Selection,
    execution: Option<Execution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    router: Option<routing::Router>,
}

#[derive(Serialize, Deserialize)]
struct Execution {
    request: RequestId,
    process: String,
    deadline_ms: u64,
    requests: u32,
    requests_limit: u32,
    request_bytes: u32,
    stopping: bool,
    native_started: bool,
    #[serde(default)]
    route: routing::Phase,
    #[serde(default)]
    recovering: bool,
    #[serde(default)]
    refusal: Option<Refusal>,
    #[serde(default)]
    size_recovery: SizeRecovery,
    #[serde(default)]
    event: Option<Box<TaskEvent>>,
    /// The native request that runs the turn, when a restart replaced the turn's own ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native: Option<RequestId>,
}

impl Execution {
    fn native(&self) -> &RequestId {
        self.native.as_ref().unwrap_or(&self.request)
    }

    fn refuse(&mut self, reason: Refusal) -> bool {
        if self.refusal.is_none()
            && matches!(reason, Refusal::Bytes)
            && matches!(self.size_recovery, SizeRecovery::Ready)
        {
            self.size_recovery = SizeRecovery::Pending;
            true
        } else {
            self.refusal = Some(reason);
            false
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
enum SizeRecovery {
    #[default]
    Unavailable,
    Ready,
    Pending,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Refusal {
    Requests,
    Bytes,
}

impl Refusal {
    fn reason(self) -> StopReason {
        match self {
            Self::Requests => StopReason::BudgetExhausted,
            Self::Bytes => StopReason::RequestTooLarge,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnBudget {
    remaining: u32,
    recovering: bool,
    history: Option<remorse::conversation::ForegroundHistory>,
}

impl TurnBudget {
    pub fn apply(
        self,
        event: &nanocode::loop_guard::GuardEvent,
        mut decision: nanocode::loop_guard::GuardDecision,
    ) -> nanocode::loop_guard::GuardDecision {
        use nanocode::loop_guard::{GuardDecision, GuardEvent};
        decision = remorse::prompt::guard_requests(u64::from(self.remaining), event, decision);
        if let GuardDecision::Continue { context } = &mut decision
            && matches!(event, GuardEvent::TurnStart)
        {
            if self.recovering {
                context.push("The previous turn was interrupted. Check relevant receipts before continuing. Never replay an uncertain write or treat acknowledgment as approval.".into());
            }
            if let Some(history) = self.history {
                context.push(history.context());
            }
        }
        decision
    }
}

pub async fn execute(
    sql: Arc<dyn Sql + Send + Sync>,
    limits: Limits,
    command: Command,
) -> Result<Value, Error> {
    if let Command::AttentionPrompt {
        prompt,
        targets,
        digests,
    } = command
    {
        return recent::compose(&prompt, &targets, digests);
    }
    schema(&*sql).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    if let Command::InstallBranch { binding, evidence } = command {
        evidence.install(&*sql, &binding).await?;
        return Ok(json!({"installed":true}));
    }
    if let Command::Bind {
        binding,
        selection,
        routing,
    } = command
    {
        binding.authorize(binding.context().scope())?;
        let inherited = if let Some(branch) = binding.branch() {
            if selection.provider == Provider::Pi {
                return Err(Error::InvalidInput(
                    "This backend cannot inherit a private transcript".into(),
                ));
            }
            Some(branch.read(&*sql, &binding).await?)
        } else {
            None
        };
        if selection.model.trim().is_empty() {
            return Err(Error::InvalidInput("model is required".into()));
        }
        if selection.provider == Provider::Codex {
            let uuid =
                nanocode_platform::Uuid::parse_str(binding.session().as_str()).map_err(|_| {
                    Error::InvalidInput("Codex requires a native UUIDv7 session".into())
                })?;
            if uuid.get_version_num() != 7 {
                return Err(Error::InvalidInput(
                    "Codex requires a native UUIDv7 session".into(),
                ));
            }
        }
        if let Some(config) = &routing {
            config.validate(&selection)?;
        }
        if let Some(old) = load(&*sql).await? {
            if old.binding != *binding || old.selection != selection {
                return Err(Error::BindingConflict);
            }
        } else {
            if tip(sql.clone(), &binding).await? {
                return Err(Error::InvalidInput(
                    "existing native state requires an explicit migration, not chat adoption"
                        .into(),
                ));
            }
            registry.prepare(&binding).await?;
            save(
                &*sql,
                limits,
                &State {
                    binding: *binding,
                    research: vec![],
                    selection,
                    execution: None,
                    router: routing.map(routing::Router::new),
                },
            )
            .await?;
        }
        return Ok(match inherited {
            Some(transcript) => {
                json!({"bound":true,"transcript":transcript})
            }
            None => json!({"bound":true}),
        });
    }
    let Some(mut state) = load(&*sql).await? else {
        // A task can fail during setup, before the session has its first turn.
        return match command {
            Command::RecoverTask { .. } => Ok(Value::Null),
            Command::Transcript {} => Ok(json!({"turns":[]})),
            _ => Err(Error::NotFound),
        };
    };
    let log = ConversationLog::open(sql.clone(), state.binding.clone(), limits.state_bytes).await?;
    match command {
        Command::InstallBranch { .. } | Command::Bind { .. } | Command::AttentionPrompt { .. } => {
            unreachable!()
        }
        Command::QuestionTools {} => Ok(questions::tools(&state.binding)),
        Command::Transcript {} => log.transcript().await,
        Command::RecoverTask { request } => {
            if let Some(run) = &state.execution
                && run.event.is_some()
                && run.request == request
            {
                log.finish(&request, Err(StopReason::HostRestarted)).await?;
                state.finish_children(&request, false);
                state.execution = None;
                save(&*sql, limits, &state).await?;
            }
            Ok(Value::Null)
        }
        Command::QuestionTool {
            process,
            request,
            call,
        } => {
            let result = Box::pin(questions::invoke(
                &mut state, &log, limits, process, request, call,
            ))
            .await?;
            save(&*sql, limits, &state).await?;
            Ok(result)
        }
        Command::ResearchResult {
            process,
            request,
            id,
            answer,
        } => {
            let result = state.settle(&process, &request, &id, answer, limits)?;
            save(&*sql, limits, &state).await?;
            Ok(result)
        }
        Command::ResearchInput {
            process,
            request,
            status,
            body,
        } => {
            active(&state, &log, &process, &request, true).await?;
            let c = log.load().await?;
            let item = c
                .turns
                .last()
                .filter(|t| t.request == request && request.as_str().starts_with(research::PREFIX))
                .ok_or(Error::AccessDenied)?;
            Ok(
                json!({"recorded":remorse::tasks::confirms_task_input(state.selection.provider.name(),status,&body,&item.prompt)}),
            )
        }
        Command::QuestionControl { identity, command } => {
            identity_check(&state, &identity)?;
            let mut bytes = questions::bytes(limits)?;
            if matches!(
                command,
                remorse::conversation::questions::Command::Answer { .. }
            ) {
                bytes = bytes.min(limits.tool_output_tokens);
            }
            Box::pin(log.question_control(command, limits.page_items, bytes)).await
        }
        Command::Steer {
            identity,
            process,
            input,
            ready,
        } => {
            identity_check(&state, &identity)?;
            steering::offer(&state, &log, limits, &process, input, ready).await
        }
        Command::SteerResult {
            after,
            request,
            accepted,
        } => steering::settle(&log, after, request, accepted).await,
        Command::SteerInput {
            process,
            request,
            status,
            body,
        } => steering::observe(&state, &log, &process, &request, status, &body).await,
        Command::TurnInputs {
            process,
            request,
            input,
        } => {
            let run = active(&state, &log, &process, &request, false).await?;
            if run.event.is_some() || run.requests == 0 {
                return Err(Error::AccessDenied);
            }
            inputs::observe(
                &*sql,
                &state,
                &request,
                &log,
                input.map(|v| *v),
                limits.result_bytes,
            )
            .await
        }
        Command::ProcedureInput {
            process,
            request,
            context,
            status,
            body,
        } => {
            let run = active(&state, &log, &process, &request, true).await?;
            if run.event.is_some() || run.requests == 0 || run.refusal.is_some() {
                return Err(Error::AccessDenied);
            }
            let recorded = remorse::prompt::observe_procedure_input(
                &log,
                &request,
                &context,
                state.selection.provider.name(),
                status,
                &body,
            )
            .await?;
            Ok(json!({"recorded":recorded}))
        }
        Command::Route {
            process,
            request,
            step,
        } => {
            active(&state, &log, &process, &request, true).await?;
            let opening = state.router.as_ref().is_some_and(|r| r.last.is_none());
            let result = routing::advance(&mut state, &log, step).await?;
            if opening
                && state
                    .execution
                    .as_ref()
                    .is_some_and(|run| run.route.resolved())
            {
                registry.claim_start(&state.binding).await?;
            }
            save(&*sql, limits, &state).await?;
            Ok(result)
        }
        Command::ProcedureLearning {
            binding,
            selection,
            record,
            step,
        } => {
            if *binding != state.binding
                || selection != state.selection
                || state.execution.is_some()
            {
                return Err(Error::BindingConflict);
            }
            let execution = serde_json::from_value(serde_json::to_value(selection)?)?;
            Box::pin(log.procedure_learning(
                *step,
                execution,
                record.map(|r| *r),
                limits.page_items,
                limits.result_bytes,
            ))
            .await
        }
        Command::BranchEvidence {
            images,
            binding,
            selection,
            command,
        } => {
            if *binding != state.binding
                || selection != state.selection
                || state.execution.is_some()
            {
                return Err(Error::BindingConflict);
            }
            if selection.provider == Provider::Pi {
                return Err(Error::InvalidInput(
                    "This backend cannot inherit a private transcript".into(),
                ));
            }
            Ok(serde_json::to_value(log.branch(&command, &images).await?)?)
        }
        Command::RecoveryEvidence { binding, selection } => {
            if *binding != state.binding
                || selection != state.selection
                || state.execution.is_some()
            {
                return Err(Error::BindingConflict);
            }
            Ok(serde_json::to_value(log.recovery_evidence().await?)?)
        }
        Command::FitHistory {
            process,
            request,
            bytes,
            rejected,
            notice,
            items,
        } => {
            let run = active(&state, &log, &process, &request, true).await?;
            Ok(inputs::fit(
                &items,
                bytes,
                notice,
                run.request_bytes,
                rejected,
            ))
        }
        Command::PayloadRefused { process, request } => {
            active(&state, &log, &process, &request, true).await?;
            let run = state.execution.as_mut().ok_or(Error::InvalidRecord)?;
            if run.requests == 0 || run.refusal.is_some() {
                return Err(Error::AccessDenied);
            }
            let recover = run.refuse(Refusal::Bytes);
            save(&*sql, limits, &state).await?;
            Ok(json!({"recorded":true,"recover":recover}))
        }
        Command::AttentionDigest {
            target,
            binding,
            selection,
            revision,
        } => {
            if *binding != state.binding
                || selection != state.selection
                || state.execution.is_some()
            {
                return Err(Error::BindingConflict);
            }
            target.project(&log.load().await?, revision)
        }
        Command::Authorization {
            identity,
            event,
            request,
        } => {
            identity_check(&state, &identity)?;
            // A task turn is authorized for its admitted event only. Any other use of the session is a conversation.
            let event = event.or_else(|| state.execution.as_ref().and_then(|e| e.event.clone()));
            let command = match event {
                Some(event) => {
                    json!({"op":"task_turn_authorize","binding":state.binding,"event":event})
                }
                None => {
                    json!({"op":"conversation_authorize","binding":state.binding,"request":request})
                }
            };
            Ok(
                json!({"op":"session","scope":identity.scope,"session":identity.session,"command":command}),
            )
        }
        Command::Control {
            identity,
            process,
            policy,
            routing,
            configured_model_only,
            hand,
            active,
            command,
        } => {
            identity_check(&state, &identity)?;
            if configured_model_only && routing.is_some() {
                return Err(Error::BindingConflict);
            }
            if policy.timeout_ms.get() > i32::MAX as u32 {
                return Err(Error::InvalidInput(
                    "deadline exceeds host timer range".into(),
                ));
            }
            if process.is_empty() {
                return Err(Error::InvalidInput("process is required".into()));
            }
            if matches!(command, Input::Queue { .. })
                && state
                    .execution
                    .as_ref()
                    .is_some_and(|run| run.event.is_some())
            {
                return Err(Error::AccessDenied);
            }
            let mut conversation = log.recover(&process).await?;
            if let Some(turn) = conversation.turns.last()
                && matches!(turn.state, TurnState::Running { .. })
                && active.as_ref() != Some(&turn.request)
            {
                log.finish(&turn.request, Err(StopReason::Failed)).await?;
                conversation = log.load().await?;
            }
            if state.execution.is_some()
                && !conversation
                    .turns
                    .last()
                    .is_some_and(|t| matches!(t.state, TurnState::Running { .. }))
            {
                if let Some(run) = state.execution.take() {
                    state.finish_children(&run.request, false);
                }
                save(&*sql, limits, &state).await?;
            }
            let mut dispatch = None;
            let mut stop = None;
            let mut automatic = None;
            let mut research_turn = false;
            let command = if let Input::Drain { verified } = command {
                let idle = || json!({"conversation":null,"host":{},"dispatch":null,"stop":null});
                if active.is_some() || state.execution.is_some() || !identity.scope.is_member() {
                    return Err(Error::AccessDenied);
                }
                let Wake::Ready(verified) = verified else {
                    return Ok(idle());
                };
                let Some(last) = conversation.turns.last() else {
                    return Ok(idle());
                };
                if matches!(
                    last.state,
                    TurnState::Interrupted { .. } | TurnState::Running { .. }
                ) {
                    return Ok(idle());
                }
                if let Some(command) = log.next_input(&last.request).await? {
                    Input::Queue {
                        command,
                        images: vec![],
                    }
                } else if let Some(event) = verified
                    && matches!(last.state, TurnState::Completed { .. })
                {
                    if event.session != identity.session
                        || &event.task != state.binding.context().task()
                        || !event.wakes_conversation()
                        || event.revision == 0
                    {
                        return Err(Error::AccessDenied);
                    }
                    let request = remorse::continuation::action_request(&identity.scope, &event)?;
                    if conversation
                        .turns
                        .iter()
                        .any(|turn| turn.request == request)
                    {
                        return Ok(idle());
                    }
                    automatic = Some(event);
                    Input::Send {
                        request, after: Some(last.request.clone()), acknowledge: None, event: None,
                        started_at_ms: None, attached: 0,
                        prompt: "Automatic status update. Reconcile resolved_events with the outstanding request. Briefly report what changed and what remains uncertain. Distinguish verified readback, a direct reply and an expired watch. Do not infer reply contents or a business outcome. No tools, approvals or external actions are authorized.".into(),
                    }
                } else if matches!(last.state, TurnState::Completed { .. })
                    && let Some((request, prompt)) = state.next_child(&process)?
                {
                    research_turn = true;
                    Input::Send {
                        request,
                        prompt,
                        after: Some(last.request.clone()),
                        acknowledge: None,
                        event: None,
                        started_at_ms: None,
                        attached: 0,
                    }
                } else {
                    return Ok(idle());
                }
            } else {
                command
            };
            let (command, promotion) = if let Input::Queue { command, images } = command {
                match log
                    .queue_with_images(command, limits.page_items, limits.result_bytes, images)
                    .await?
                {
                    QueueReply::List(queue) => {
                        return Ok(
                            json!({"conversation":queue,"host":{},"dispatch":null,"stop":null}),
                        );
                    }
                    QueueReply::Promote(pending) => {
                        if active.is_some() {
                            return Err(Error::RevisionConflict);
                        }
                        let (request, prompt, after, acknowledge) = pending.input();
                        (
                            Input::Send {
                                request,
                                prompt,
                                after: Some(after),
                                acknowledge,
                                event: None,
                                started_at_ms: None,
                                attached: u32::try_from(pending.images().len())
                                    .map_err(|_| Error::InvalidRecord)?,
                            },
                            Some(pending),
                        )
                    }
                }
            } else {
                (command, None)
            };
            match command {
                Input::Queue { .. } | Input::Drain { .. } => return Err(Error::InvalidRecord),
                Input::Read {} => (),
                Input::Receipt { request } => {
                    let mut receipt = conversation.receipt(&request, limits.result_bytes)?;
                    inputs::attach(
                        &*sql,
                        state.binding.session(),
                        &request,
                        &mut receipt,
                        limits.result_bytes,
                    )
                    .await?;
                    return Ok(
                        json!({"conversation":receipt,"host":{},"dispatch":null,"stop":null}),
                    );
                }
                Input::Page { window } => {
                    let page = conversation.page(window, limits.page_items, limits.result_bytes)?;
                    return Ok(json!({"conversation":page,"host":{},"dispatch":null,"stop":null}));
                }
                Input::Stop { request } => {
                    let active = state.execution.as_mut().ok_or(Error::RevisionConflict)?;
                    if active.request != request
                        || active.process != process
                        || !conversation.turns.last().is_some_and(|t| {
                            t.request == request && matches!(t.state, TurnState::Running { .. })
                        })
                    {
                        return Err(Error::RevisionConflict);
                    }
                    log.cancel_tool_questions(&request).await?;
                    active.stopping = true;
                    save(&*sql, limits, &state).await?;
                    stop = Some(request);
                }
                Input::Send {
                    request,
                    prompt,
                    mut after,
                    mut acknowledge,
                    event,
                    started_at_ms,
                    attached,
                } => {
                    if request.as_str().starts_with(research::PREFIX) != research_turn
                        || request.as_str().starts_with("org-action-") != automatic.is_some()
                        || request.as_str().starts_with("org-task-") != event.is_some()
                    {
                        return Err(Error::AccessDenied);
                    }
                    if prompt.trim().is_empty() && attached == 0 {
                        return Err(Error::InvalidInput(
                            "a message needs text or an image".into(),
                        ));
                    }
                    if let Some(event) = &event {
                        let (expected, text) = task_event_turn(&identity.scope, event)?;
                        if event.session != identity.session
                            || &event.task != state.binding.context().task()
                            || expected != request
                            || text != prompt
                            || after.is_some()
                            || acknowledge.is_some()
                            || started_at_ms.is_none()
                        {
                            return Err(Error::RequestConflict);
                        }
                        if let Some(last) = conversation.turns.last() {
                            after = Some(last.request.clone());
                            if let TurnState::Interrupted { reason, .. } = &last.state {
                                let allowed = match &event.cause {
                                    ResumeCause::UserFollowup { .. }
                                    | ResumeCause::InputAnswered { .. } => true,
                                    ResumeCause::HostContinuation {
                                        previous, limit, ..
                                    } => {
                                        previous == &last.request
                                            && matches!(
                                                (limit, reason),
                                                (TurnLimit::Requests, StopReason::BudgetExhausted)
                                                    | (TurnLimit::Deadline, StopReason::Failed)
                                            )
                                    }
                                    _ => false,
                                };
                                if allowed {
                                    acknowledge = after.clone();
                                }
                            }
                        }
                    } else if started_at_ms.is_some() {
                        return Err(Error::RequestConflict);
                    }
                    if let Some(old) = conversation.turns.iter().find(|t| t.request == request) {
                        if promotion.is_some() || old.prompt != prompt {
                            return Err(Error::RequestConflict);
                        }
                    } else {
                        if promotion.is_none()
                            && event.is_none()
                            && let Some(last) = conversation.turns.last()
                            && matches!(
                                last.state,
                                TurnState::Completed { .. } | TurnState::Waiting { .. }
                            )
                            && log.next_input(&last.request).await?.is_some()
                        {
                            return Err(Error::RevisionConflict);
                        }
                        if let Some(router) = &state.router {
                            router.admit(
                                routing.as_deref(),
                                configured_model_only,
                                hand,
                                &policy,
                            )?;
                        }
                        if conversation.turns.len() >= policy.max_turns.get() as usize {
                            return Err(Error::InvalidInput(
                                "session turn budget exhausted; host review required".into(),
                            ));
                        }
                        let start = registry
                            .start_state(&identity.scope, &identity.session)
                            .await?;
                        let has_tip = tip(sql.clone(), &state.binding).await?;
                        if !matches!(
                            (start, has_tip),
                            (Some(SessionStart::Prepared), false)
                                | (Some(SessionStart::Claimed), true)
                        ) {
                            return Err(Error::InvalidInput("native session state is missing or unexpected; create a reviewed replacement".into()));
                        }
                        let now = nanocode_platform::unix_millis();
                        let deadline = started_at_ms
                            .unwrap_or(now)
                            .checked_add(u64::from(policy.timeout_ms.get()))
                            .ok_or(Error::InvalidRecord)?;
                        if deadline <= now || started_at_ms.is_some_and(|start| start > now) {
                            return Err(Error::RevisionConflict);
                        }
                        let interrupted = conversation
                            .turns
                            .last()
                            .filter(|turn| matches!(turn.state, TurnState::Interrupted { .. }));
                        let recover = interrupted.map(|turn| &turn.request);
                        let recover_steers: Vec<_> = interrupted
                            .into_iter()
                            .flat_map(|turn| turn.dispatched_corrections())
                            .map(|c| &c.request)
                            .collect();
                        let at_ms = i64::try_from(now).map_err(|_| Error::InvalidRecord)?;
                        if let Some(pending) = &promotion {
                            pending.admit(&log, &process, at_ms).await?;
                        } else {
                            log.admit(
                                request.clone(),
                                prompt.clone(),
                                after.as_ref(),
                                acknowledge.as_ref(),
                                &process,
                                at_ms,
                            )
                            .await?;
                        }
                        if start == Some(SessionStart::Prepared) && state.router.is_none() {
                            registry.claim_start(&state.binding).await?;
                        }
                        state.execution = Some(Execution {
                            request: request.clone(),
                            process,
                            deadline_ms: deadline,
                            requests: 0,
                            requests_limit: policy.requests_per_turn.get(),
                            request_bytes: policy.request_bytes.get(),
                            stopping: false,
                            native_started: false,
                            route: match (&state.router, configured_model_only) {
                                (None, _) => routing::Phase::Disabled,
                                (Some(_), true) => routing::Phase::Configured,
                                (Some(_), false) => routing::Phase::Pending,
                            },
                            recovering: recover.is_some(),
                            refusal: None,
                            // Claude's size recovery replaces all media with placeholders. Never
                            // substitute a placeholder for an image the member just sent.
                            size_recovery: if attached == 0
                                && state.selection.provider == Provider::Claude
                            {
                                SizeRecovery::Ready
                            } else {
                                SizeRecovery::Unavailable
                            },
                            event: event.clone(),
                            native: None,
                        });
                        save(&*sql, limits, &state).await?;
                        if event.is_none() && !research_turn {
                            log.observe_input(&request, &prompt, attached > 0).await?;
                        }
                        let procedure = event.is_none()
                            && automatic.is_none()
                            && !research_turn
                            && attached == 0
                            && log.procedure_candidate(&prompt);
                        let mut job = json!({"request":request,"prompt":prompt,"procedure":procedure,"research":research_turn,"deadline_ms":deadline,"event":event,"automatic":automatic,"recover":recover,"recover_steers":recover_steers,"hedge":{"cap_percent":0},"route":state.router.is_some()});
                        if let Some(pending) =
                            promotion.as_ref().filter(|item| !item.images().is_empty())
                        {
                            job["queued_images"] = json!(pending.images());
                        }
                        dispatch = Some(job);
                    }
                }
            }
            let conversation = log.load().await?;
            let mut host = json!({"selection":state.selection,"max_turns":policy.max_turns,"requests_per_turn":policy.requests_per_turn,"timeout_ms":policy.timeout_ms,"stopping":state.execution.as_ref().is_some_and(|e| e.stopping)});
            if dispatch.is_none()
                && stop.is_none()
                && let Some(turn) = conversation.turns.last()
            {
                if let Some(receipt) = state.router.as_ref().and_then(|r| r.last.as_ref())
                    && receipt.request == turn.request
                {
                    host["routing"] = json!(receipt);
                }
                if let Some(observation) = log.grounding(&turn.request).await? {
                    host["vision_grounding"] = observation;
                }
                if let Some(evidence) = log.turn_evidence(turn).await? {
                    host["turn_evidence"] = evidence;
                }
            }
            if promotion.is_some() {
                let request = &conversation
                    .turns
                    .last()
                    .ok_or(Error::InvalidRecord)?
                    .request;
                return Ok(
                    json!({"conversation":{"request":request,"accepted":true,"replayed":false},"host":{},"dispatch":dispatch,"stop":null}),
                );
            }
            Ok(json!({"conversation":conversation,"host":host,"dispatch":dispatch,"stop":stop}))
        }
        Command::Adopt {
            identity,
            process,
            handoff,
        } => {
            identity_check(&state, &identity)?;
            if process.is_empty() {
                return Err(Error::InvalidInput("process is required".into()));
            }
            let conversation = log.load().await?;
            let Some(turn) = conversation.turns.last() else {
                return Ok(json!({"dispatch":null}));
            };
            let TurnState::Running { process: owner, .. } = &turn.state else {
                return Ok(json!({"dispatch":null}));
            };
            // Task turns, automatic updates and research settle through their own paths, and a routed
            // turn would need its route again. A turn waiting on a member's question cannot resume
            // either: the SDK answers the waiting call as an unknown outcome, which loses the question.
            // These keep the restart interruption, and a question stays answerable for the next turn.
            if *owner == process {
                return Ok(json!({"dispatch":null}));
            }
            if turn.pending_correction().is_some() || log.awaits_member(&turn.request).await? {
                log.recover(&process).await?;
                return Ok(json!({"dispatch":null}));
            }
            let Some(run) = state.execution.as_mut().filter(|run| {
                run.request == turn.request
                    && run.process == *owner
                    && handoff.is_some_and(|saved| {
                        saved.process == *owner
                            && saved.request == turn.request
                            && saved.deadline_ms == run.deadline_ms
                    })
                    && run.refusal.is_none()
                    && !run.stopping
                    && run.event.is_none()
                    && matches!(run.route, routing::Phase::Disabled)
                    && !turn.request.as_str().starts_with("org-action-")
                    && !turn.request.as_str().starts_with(research::PREFIX)
                    && nanocode_platform::unix_millis() < run.deadline_ms
            }) else {
                log.recover(&process).await?;
                return Ok(json!({"dispatch":null}));
            };
            run.process.clone_from(&process);
            let job = json!({"request":turn.request,"prompt":turn.prompt,"procedure":false,"research":false,"deadline_ms":run.deadline_ms,"event":null,"automatic":null,"recover":null,"recover_steers":[],"hedge":{"cap_percent":0},"route":false,"resume":true,"native":run.native});
            let request = turn.request.clone();
            save(&*sql, limits, &state).await?;
            log.adopt(&request, &process).await?;
            Ok(json!({"dispatch":job}))
        }
        Command::Restart { process, request } => {
            active(&state, &log, &process, &request, true).await?;
            let run = state.execution.as_mut().ok_or(Error::InvalidRecord)?;
            let conversation = log.load().await?;
            let turn = conversation.turns.last().ok_or(Error::InvalidRecord)?;
            if run.native.is_some()
                || run.native_started
                || run.requests != 0
                || run.event.is_some()
                || run.refusal.is_some()
                || turn.dispatched_corrections().next().is_some()
            {
                return Err(Error::AccessDenied);
            }
            let native = RequestId::new(format!("{}.restart", request.as_str()))?;
            run.native = Some(native.clone());
            run.native_started = false;
            run.recovering = true;
            save(&*sql, limits, &state).await?;
            Ok(json!({"native":native,"recover":request}))
        }
        Command::Check { process, request } => {
            let run = active(&state, &log, &process, &request, true).await?;
            let remaining = run
                .requests_limit
                .checked_sub(run.requests)
                .and_then(|n| n.checked_sub(run.route.cost()))
                .ok_or(Error::InvalidRecord)?;
            let mut budget = json!({"remaining":remaining,"recovering":run.recovering});
            if run.event.is_none()
                && run.requests == 0
                && let Some(history) = log.load().await?.foreground_history(&request)
            {
                budget["history"] = json!(history);
            }
            Ok(json!({"authorized":true,"budget":budget}))
        }
        Command::ResolutionInput {
            process,
            request,
            page,
            status,
            body,
        } => {
            let run = active(&state, &log, &process, &request, true).await?;
            if run.event.is_some()
                || run.requests == 0
                || run.refusal.is_some()
                || page.request() != &request
            {
                return Err(Error::AccessDenied);
            }
            if !remorse::prompt::confirms_resolutions(
                state.selection.provider.name(),
                status,
                &body,
                &page,
            )? {
                return Ok(Value::Null);
            }
            Ok(
                json!({"op":"session","scope":state.binding.context().scope(),"session":state.binding.session(),"command":{"op":"resolution_input","page":page}}),
            )
        }
        Command::TaskInput {
            process,
            request,
            status,
            body,
        } => {
            let run = active(&state, &log, &process, &request, true).await?;
            let event = run.event.as_deref().ok_or(Error::AccessDenied)?;
            if run.requests == 0 || run.refusal.is_some() {
                return Err(Error::AccessDenied);
            }
            let scope = state.binding.context().scope();
            let (expected, prompt) = task_event_turn(scope, event)?;
            if expected != request {
                return Err(Error::RequestConflict);
            }
            if !remorse::tasks::confirms_task_input(
                state.selection.provider.name(),
                status,
                &body,
                &prompt,
            ) {
                return Ok(Value::Null);
            }
            Ok(
                json!({"op":"session","scope":scope,"session":event.session,"command":{"op":"task_input","revision":event.revision,"request":request}}),
            )
        }
        Command::Dispatch {
            process,
            request,
            bytes,
            terminal,
        } => {
            active(&state, &log, &process, &request, true).await?;
            let run = state.execution.as_mut().ok_or(Error::InvalidRecord)?;
            if !run.route.resolved() {
                return Err(Error::AccessDenied);
            }
            let refusal = run.refusal.or_else(|| {
                if run.requests >= run.requests_limit - run.route.cost() {
                    Some(Refusal::Requests)
                } else if bytes > u64::from(run.request_bytes) {
                    Some(Refusal::Bytes)
                } else {
                    None
                }
            });
            if let Some(refusal) = refusal {
                if !terminal {
                    return Err(Error::InvalidInput(
                        "provider request exceeds admitted host budget".into(),
                    ));
                }
                let recover = run.refuse(refusal);
                save(&*sql, limits, &state).await?;
                let mut result = json!({"authorized":false,"reason":refusal.reason()});
                if recover {
                    result["recover"] = json!(true);
                }
                return Ok(result);
            }

            run.requests += 1;
            save(&*sql, limits, &state).await?;
            Ok(json!({"authorized":true}))
        }
        Command::Events {
            process,
            request,
            events,
        } => {
            active(&state, &log, &process, &request, true).await?;
            let run = state.execution.as_mut().ok_or(Error::InvalidRecord)?;
            if !run.route.resolved() {
                return Err(Error::AccessDenied);
            }
            let native = run.native().as_str().to_owned();
            let mut receipt = json!({"recorded":true});
            for row in events {
                if row["event"]["source"] != "agent" {
                    continue;
                }
                let event = &row["event"]["event"];
                if event["request_id"].as_str() != Some(state.binding.session().as_str()) {
                    continue;
                }
                if event["type"] == "input.accepted"
                    && event["payload"]["request_id"].as_str() == Some(&native)
                    && row["request_id"].as_str() == Some(&native)
                {
                    run.native_started = true;
                }
                if !run.native_started
                    || (!row["request_id"].is_null() && row["request_id"].as_str() != Some(&native))
                {
                    continue;
                }
                if let Some(router) = &mut state.router {
                    router.observe(&request, event);
                }
                let kind = event["type"].as_str();
                if run.event.is_none()
                    && matches!(
                        kind,
                        Some(
                            "input.accepted"
                                | "model.call.started"
                                | "model.call.completed"
                                | "assistant.message"
                                | "tool.call"
                                | "tool.result"
                        )
                    )
                    && let Ok(observation) = serde_json::from_value(event.clone())
                {
                    let _ = log.observe_foreground(&request, &observation).await;
                }
                let (stage, text) = match kind {
                    Some("assistant.delta") => (
                        Stage::Thinking,
                        event["payload"]["text"]
                            .as_str()
                            .ok_or(Error::InvalidRecord)?,
                    ),
                    Some("tool.call") => {
                        let tool = event["payload"]["tool"].as_str().unwrap_or("tool");
                        log.step(&request, tool).await?;
                        continue;
                    }
                    Some("model.compaction.started") => {
                        receipt["compaction"] = json!("started");
                        (Stage::Compacting, "")
                    }
                    Some("model.compaction.failed") => {
                        receipt["compaction"] = json!("failed");
                        continue;
                    }
                    Some("model.compaction.completed") => {
                        receipt["compaction"] = json!("completed");
                        if matches!(run.size_recovery, SizeRecovery::Pending) {
                            run.size_recovery = SizeRecovery::Unavailable;
                        }
                        (Stage::Thinking, "")
                    }
                    Some("model.call.started") => (Stage::Thinking, ""),
                    _ => continue,
                };
                log.progress(&request, stage, text).await?;
            }
            save(&*sql, limits, &state).await?;
            Ok(receipt)
        }
        Command::Finish {
            process,
            request,
            report,
        } => {
            let run = active(&state, &log, &process, &request, false).await?;
            let mut limit = None;
            let answer = if run.stopping {
                Err(StopReason::Cancelled)
            } else if let Some(refusal) = run.refusal {
                if matches!(refusal, Refusal::Requests) {
                    limit = Some(TurnLimit::Requests);
                }
                Err(refusal.reason())
            } else if run.recovering && !run.native_started && run.requests == 0 {
                Err(StopReason::RecoveryRequired)
            } else if nanocode_platform::unix_millis() >= run.deadline_ms {
                if run.event.is_none() {
                    let _ = log.observe_deadline(&request).await;
                } else if run.requests > 0 {
                    limit = Some(TurnLimit::Deadline);
                }
                Err(StopReason::Failed)
            } else if let Some(report) = report.filter(|r| {
                run.route.resolved()
                    && r["request_id"].as_str() == Some(run.native().as_str())
                    && r["status"] == "completed"
            }) {
                report["ok"]["message"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(StopReason::Failed)
            } else if matches!(run.size_recovery, SizeRecovery::Pending) {
                Err(StopReason::RequestTooLarge)
            } else {
                Err(StopReason::Failed)
            };
            // A task turn and a space reply answer without handing off to one member.
            let shared = run.event.is_some() || !state.binding.context().scope().is_member();
            let completed = answer
                .as_ref()
                .is_ok_and(|text| remorse::conversation::has_foreground_answer(text));
            let mut receipt = json!({"finished":true,"completed":completed});
            if run.event.is_some()
                && !matches!(run.size_recovery, SizeRecovery::Pending)
                && let Some(limit) = limit
            {
                receipt["limit"] = json!(limit);
            }
            if shared {
                log.finish(&request, answer).await?;
            } else {
                log.finish_foreground(&request, answer).await?;
            }
            state.finish_children(&request, completed);
            state.execution = None;
            save(&*sql, limits, &state).await?;
            Ok(receipt)
        }
    }
}

fn identity_check(state: &State, identity: &Identity) -> Result<(), Error> {
    state.binding.authorize(&identity.scope)?;
    if state.binding.session() != &identity.session {
        return Err(Error::AccessDenied);
    }
    Ok(())
}
async fn active<'a>(
    state: &'a State,
    log: &ConversationLog,
    process: &str,
    request: &RequestId,
    permit: bool,
) -> Result<&'a Execution, Error> {
    let run = state.execution.as_ref().ok_or(Error::AccessDenied)?;
    if run.process != process
        || &run.request != request
        || (permit && (run.stopping || nanocode_platform::unix_millis() >= run.deadline_ms))
        || !log
            .load()
            .await?
            .turns
            .last()
            .is_some_and(|t| &t.request == request && matches!(t.state, TurnState::Running { .. }))
    {
        return Err(Error::AccessDenied);
    }
    Ok(run)
}
async fn tip(sql: Arc<dyn Sql + Send + Sync>, binding: &SessionBinding) -> Result<bool, Error> {
    Ok(SqlGates::sole(sql)
        .await?
        .tip(&Session::new(binding.session().as_str()))
        .await?
        .is_some())
}

async fn schema(sql: &dyn Sql) -> Result<(), Error> {
    sql.run(SqlAccess::Schema, "chat.schema", &[SqlStatement {
        sql: "CREATE TABLE IF NOT EXISTS org_chat_host (id INTEGER PRIMARY KEY CHECK(id = 1), state TEXT NOT NULL)", params: vec![],
    }]).await?;
    Ok(())
}

pub(crate) async fn history_provider(
    sql: &dyn Sql,
    binding: &SessionBinding,
) -> Result<Option<&'static str>, Error> {
    schema(sql).await?;
    let Some(state) = load(sql).await? else {
        return Ok(None);
    };
    if state.binding != *binding || state.execution.is_some_and(|e| e.event.is_some()) {
        return Err(Error::BindingConflict);
    }
    Ok(Some(state.selection.provider.name()))
}

impl Provider {
    fn name(&self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Antigravity => "antigravity",
            Provider::Pi => "pi",
        }
    }
}

async fn load(sql: &dyn Sql) -> Result<Option<State>, Error> {
    let rows = sql
        .run(
            SqlAccess::Read,
            "chat.load",
            &[SqlStatement {
                sql: "SELECT state FROM org_chat_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    rows.first()
        .ok_or(Error::InvalidRecord)?
        .first()
        .map(|row| {
            serde_json::from_str(
                row.first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?,
            )
            .map_err(Error::from)
        })
        .transpose()
}
async fn save(sql: &dyn Sql, limits: Limits, state: &State) -> Result<(), Error> {
    let value = serde_json::to_string(state)?;
    if value.len() > limits.state_bytes.get() {
        return Err(Error::BudgetExceeded {
            required: value.len(),
            allowed: limits.state_bytes.get(),
        });
    }
    sql.transaction("chat.save", &[SqlStatement { sql: "INSERT INTO org_chat_host (id,state) VALUES (1,$1) ON CONFLICT(id) DO UPDATE SET state=excluded.state", params: vec![&value] }]).await?;
    Ok(())
}
