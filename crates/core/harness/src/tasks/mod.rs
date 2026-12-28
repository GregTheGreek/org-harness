pub(crate) use store::task_event_message;
mod followups;
pub use followups::Followup;
mod execution;
pub mod milliseconds;
pub use execution::{AttemptState, TaskAttempt, TaskAttempts};
mod store;
use crate::{AccountId, Error, PrincipalId, RequestId, SessionBinding, SessionId, TaskId};
use serde::{Deserialize, Serialize};
pub(crate) use store::SCHEMA as TABLE;
pub use store::{
    GroupCommand, GroupRef, ModelInput, ProposalGroup, ScopedTasks, StagedProposal, TaskGroup,
    TaskSearch, TaskSearchPage, task_event_said, task_event_turn,
};
mod reply;
pub use reply::{ReplyObservation, ReplyWait};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskDelegation {
    pub role: crate::RoleId,
    pub details: TaskDetails,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskDetails {
    pub title: String,
    pub rationale: String,
    pub description: String,
}
impl TaskDetails {
    fn validate(&self) -> Result<(), Error> {
        for value in [&self.title, &self.rationale, &self.description] {
            text(value)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadbackRoute {
    pub scope: crate::Scope,
    pub account: AccountId,
    pub connection_revision: crate::Revision,
}
impl ReadbackRoute {
    pub fn matches(&self, binding: &SessionBinding) -> bool {
        binding.context().scope() == &self.scope
            && self.scope.is_member()
            && binding.context().read_account() == &self.account
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionWait {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_revision: Option<crate::Revision>,
    pub action: crate::ActionId,
    pub action_revision: u64,
    pub payload_digest: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskInputKind {
    #[default]
    Question,
    BrowserAction,
}

impl TaskInputKind {
    pub const BROWSER_REASON_MAX_UTF16: usize = 1_000;
    const BROWSER_REPLY: &str = "\n\nUse your own browser. Reply only done or blocked. Never share a password, code or screenshot.";

    pub fn browser_available(binding: &SessionBinding) -> bool {
        binding.context().scope().is_member()
    }

    fn is_question(&self) -> bool {
        *self == Self::Question
    }

    fn validate(self, question: &str, answer: Option<&str>) -> Result<(), Error> {
        text(question)?;
        if let Some(answer) = answer {
            text(answer)?;
        }
        if self == Self::BrowserAction {
            let reason = question
                .strip_suffix(Self::BROWSER_REPLY)
                .ok_or(Error::InvalidRecord)?;
            text(reason)?;
            if reason.encode_utf16().count() > Self::BROWSER_REASON_MAX_UTF16 {
                return Err(Error::InvalidInput(format!(
                    "shorten the browser action to {} UTF-16 units",
                    Self::BROWSER_REASON_MAX_UTF16
                )));
            }
            if let Some(answer) = answer
                && !matches!(answer, "done" | "blocked")
            {
                return Err(Error::InvalidInput(
                    "reply only done or blocked without credentials or codes".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnLimit {
    Deadline,
    Requests,
}

impl TurnLimit {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Deadline => {
                "Task turn reached its deadline. Check earlier effects before continuing."
            }
            Self::Requests => {
                "Task turn reached its model request limit. Check earlier effects before continuing."
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResumeCause {
    HostContinuation {
        previous: RequestId,
        limit: TurnLimit,
        number: u8,
    },
    ReplyReceived {
        wait: ReplyWait,
        reply_digest: String,
        received_at_ms: i64,
    },
    ReplyExpired {
        wait: ReplyWait,
    },
    ActionVerified {
        wait: ActionWait,
        verified_revision: u64,
    },
    ExternalEvent {
        source: RequestId,
        event: RequestId,
    },
    Start {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started_by: Option<PrincipalId>,
    },
    InputAnswered {
        #[serde(default, skip_serializing_if = "TaskInputKind::is_question")]
        input_kind: TaskInputKind,
        request: RequestId,
        question: String,
        answer: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answered_by: Option<PrincipalId>,
    },
    FollowupDue {
        id: RequestId,
        scheduled_at_ms: i64,
        instruction: String,
    },
    UserFollowup {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        followed_by: Option<PrincipalId>,
    },
    Replanned {},
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskState {
    WaitingForReply {
        wait: ReplyWait,
        summary: String,
    },
    WaitingForAction {
        wait: ActionWait,
    },
    WaitingForEvent {
        source: RequestId,
        event: RequestId,
    },
    Recorded {},
    Running {
        cause: ResumeCause,
    },
    WaitingForInput {
        #[serde(default, skip_serializing_if = "TaskInputKind::is_question")]
        input_kind: TaskInputKind,
        request: RequestId,
        question: String,
    },
    WaitingForFollowup {
        id: RequestId,
        run_at_ms: i64,
        instruction: String,
    },
    Reviewable {
        summary: String,
    },
    Completed {
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        accepted_by: Option<PrincipalId>,
    },
    Cancelled {
        reason: String,
    },
}
impl TaskState {
    fn holds_handoff(&self) -> bool {
        matches!(
            self,
            Self::WaitingForFollowup { .. }
                | Self::Running {
                    cause: ResumeCause::FollowupDue { .. } | ResumeCause::HostContinuation { .. }
                }
        )
    }

    /// Records the member behind a start, an answer or an acceptance.
    fn attribute(&mut self, member: PrincipalId) {
        match self {
            Self::Running {
                cause: ResumeCause::Start { started_by },
            } => *started_by = Some(member),
            Self::Running {
                cause: ResumeCause::InputAnswered { answered_by, .. },
            } => *answered_by = Some(member),
            Self::Running {
                cause: ResumeCause::UserFollowup { followed_by, .. },
            } => *followed_by = Some(member),
            Self::Completed { accepted_by, .. } => *accepted_by = Some(member),
            _ => {}
        }
    }
    pub fn next_due_ms(&self) -> Option<i64> {
        match self {
            Self::WaitingForFollowup { run_at_ms, .. } => Some(*run_at_ms),
            Self::WaitingForReply { wait, .. } => Some(wait.expires_at_ms),
            _ => None,
        }
    }
    pub fn terminal(&self) -> bool {
        matches!(self, Self::Completed { .. } | Self::Cancelled { .. })
    }
    fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Running {
                cause:
                    ResumeCause::InputAnswered {
                        input_kind,
                        question,
                        answer,
                        ..
                    },
            } => input_kind.validate(question, Some(answer)),
            Self::Running {
                cause:
                    ResumeCause::FollowupDue {
                        scheduled_at_ms,
                        instruction,
                        ..
                    },
            } => {
                time(*scheduled_at_ms)?;
                text(instruction)
            }
            Self::Running {
                cause: ResumeCause::UserFollowup { message, .. },
            } => text(message),
            Self::WaitingForReply { wait, summary } => {
                wait.validate()?;
                text(summary)
            }
            Self::Running {
                cause:
                    ResumeCause::ReplyReceived {
                        wait,
                        reply_digest,
                        received_at_ms,
                    },
            } => {
                wait.validate()?;
                wait.check_reply(reply_digest, *received_at_ms)
            }
            Self::Running {
                cause: ResumeCause::ReplyExpired { wait },
            } => wait.validate(),
            Self::WaitingForInput {
                input_kind,
                question,
                ..
            } => input_kind.validate(question, None),
            Self::WaitingForFollowup {
                run_at_ms,
                instruction,
                ..
            } => {
                time(*run_at_ms)?;
                text(instruction)
            }
            Self::Reviewable { summary } | Self::Completed { summary, .. } => text(summary),
            Self::Cancelled { reason } => text(reason),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    question_context: Vec<QuestionContext>,
    format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    listing: Option<Listing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    member_input_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reminder: Option<(PrincipalId, i64)>,
    binding: SessionBinding,
    details: TaskDetails,
    revision: u64,
    state: TaskState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_message: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    queued: Vec<Followup>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Listing {
    Organization,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct QuestionContext {
    by: PrincipalId,
    at_ms: i64,
    revision: u64,
    range: std::ops::Range<usize>,
}

impl Task {
    pub const AGENT_MESSAGE_MAX_UTF16: usize = 4_000;

    fn recorded(binding: SessionBinding, details: TaskDetails) -> Self {
        let space = !binding.context().scope().is_member();
        Self {
            format: 1,
            listing: (!space).then_some(Listing::Organization),
            member_input_ms: None,
            question_context: Vec::new(),
            reminder: None,
            binding,
            details,
            revision: 1,
            state: TaskState::Recorded {},
            agent_message: None,
            queued: Vec::new(),
        }
    }
    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }
    pub fn details(&self) -> &TaskDetails {
        &self.details
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn state(&self) -> &TaskState {
        &self.state
    }
    pub fn reminder(&self) -> Option<&(PrincipalId, i64)> {
        self.reminder.as_ref()
    }

    pub fn member_input(&self, event: &TaskEvent) -> Option<(&str, i64)> {
        if self.revision != event.revision {
            return None;
        }
        let TaskState::Running { cause } = &self.state else {
            return None;
        };
        if cause != &event.cause {
            return None;
        }
        let text = match cause {
            ResumeCause::UserFollowup { message, .. } => message,
            ResumeCause::InputAnswered {
                input_kind: TaskInputKind::Question,
                answer,
                ..
            } => answer,
            _ => return None,
        };
        Some((text, self.member_input_ms?))
    }
    pub(crate) fn question_evidence(
        &self,
        event: &TaskEvent,
        excerpt: &str,
    ) -> Option<(&PrincipalId, &str, i64, u64)> {
        self.member_input(event)?;
        if !matches!(
            event.cause,
            ResumeCause::InputAnswered {
                input_kind: TaskInputKind::Question,
                ..
            }
        ) {
            return None;
        }
        self.question_context.iter().rev().find_map(|source| {
            let message = self.details.description.get(source.range.clone())?;
            message.contains(excerpt).then_some((
                &source.by,
                message,
                source.at_ms,
                source.revision,
            ))
        })
    }
    pub fn agent_message(&self) -> Option<&str> {
        self.agent_message.as_deref()
    }
    pub fn authorize(&self, binding: &SessionBinding) -> Result<(), Error> {
        if &self.binding != binding {
            return Err(Error::BindingConflict);
        }
        self.validate()
    }
    pub fn preview(&self, expected: u64, change: TaskChange, now_ms: i64) -> Result<Self, Error> {
        self.preview_by(expected, change, None, now_ms)
    }
    /// Previews a change made by `by`, which starts, answers and acceptances record.
    pub fn preview_by(
        &self,
        expected: u64,
        change: TaskChange,
        by: Option<PrincipalId>,
        now_ms: i64,
    ) -> Result<Self, Error> {
        if self.revision != expected {
            return Err(Error::RevisionConflict);
        }
        let mut next = self.clone();
        if !matches!(self.state, TaskState::WaitingForInput { .. })
            || !matches!(
                change,
                TaskChange::Followup { .. } | TaskChange::Answer { .. }
            )
        {
            next.question_context.clear();
        }
        next.member_input_ms = matches!(
            change,
            TaskChange::Followup { .. } | TaskChange::Answer { .. }
        )
        .then_some(now_ms);
        match change {
            TaskChange::Followup { message }
                if matches!(self.state, TaskState::WaitingForInput { .. }) =>
            {
                time(now_ms)?;
                text(&message)?;
                next.member_input_ms = None;
                let author = by.as_ref().map_or("Member", |p| p.as_str());
                next.details.description.push_str(&format!(
                    "\n\nAdditional context from {author} (question still open)\n"
                ));
                let start = next.details.description.len();
                next.details.description.push_str(&message);
                if let Some(by) = by.or_else(|| {
                    self.binding
                        .context()
                        .scope()
                        .is_member()
                        .then(|| self.binding.context().scope().principal().clone())
                }) {
                    next.question_context.push(QuestionContext {
                        by,
                        at_ms: now_ms,
                        revision: expected,
                        range: start..next.details.description.len(),
                    });
                }
            }
            TaskChange::Edit { details } => {
                time(now_ms)?;
                if !matches!(self.state, TaskState::Recorded {}) {
                    return Err(Error::InvalidInput("only unstarted tasks can be edited; active work requires an explicit follow-up".into()));
                }
                next.details = details;
            }
            TaskChange::PlanFollowups { checks } => next.plan(checks, now_ms)?,
            TaskChange::WaitForFollowups {} => next.rearm(now_ms)?,
            TaskChange::CancelFollowup { id } => next.revise_check(&id, None, now_ms)?,
            TaskChange::Schedule {
                id,
                run_at_ms,
                instruction,
            } => {
                let agent_message = self
                    .pending_followups()
                    .into_iter()
                    .find(|c| c.id == id)
                    .and_then(|c| c.agent_message);
                next.schedule(
                    Followup {
                        id,
                        run_at_ms,
                        instruction,
                        agent_message,
                    },
                    now_ms,
                )?;
            }
            TaskChange::ScheduleWithHandoff {
                id,
                run_at_ms,
                instruction,
                agent_message,
            } => {
                next.schedule(
                    Followup {
                        id,
                        run_at_ms,
                        instruction,
                        agent_message,
                    },
                    now_ms,
                )?;
            }
            change => {
                let answers = matches!(
                    change,
                    TaskChange::Start {}
                        | TaskChange::Followup { .. }
                        | TaskChange::Answer { .. }
                        | TaskChange::Accept {}
                );
                next.state = transition(&self.state, change, now_ms)?;
                if answers && let Some(member) = by {
                    next.state.attribute(member);
                }
            }
        }
        next.advance()
    }
    fn advance(mut self) -> Result<Self, Error> {
        if self.state.terminal() || matches!(self.state, TaskState::Reviewable { .. }) {
            self.queued.clear();
        }
        if !self.state.holds_handoff() {
            self.agent_message = None;
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| Error::InvalidInput("task revision overflow".into()))?;
        self.validate()?;
        Ok(self)
    }
    pub fn summary(&self) -> TaskSummary {
        TaskSummary {
            id: self.binding.context().task().clone(),
            session: self.binding.session().clone(),
            account: self.binding.context().read_account().clone(),
            details: self.details.clone(),
            revision: self.revision,
            state: self.state.clone(),
        }
    }
    fn validate(&self) -> Result<(), Error> {
        if self.format != 1 || self.revision == 0 {
            return Err(Error::InvalidRecord);
        }
        self.binding.authorize(self.binding.context().scope())?;
        if matches!(
            self.state,
            TaskState::WaitingForInput {
                input_kind: TaskInputKind::BrowserAction,
                ..
            } | TaskState::Running {
                cause: ResumeCause::InputAnswered {
                    input_kind: TaskInputKind::BrowserAction,
                    ..
                }
            }
        ) && !TaskInputKind::browser_available(&self.binding)
        {
            return Err(Error::AccessDenied);
        }
        self.details.validate()?;
        self.check_followups()?;
        self.state.validate()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSummary {
    pub id: TaskId,
    pub session: SessionId,
    pub account: AccountId,
    pub details: TaskDetails,
    pub revision: u64,
    pub state: TaskState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskPage {
    pub entries: Vec<TaskSummary>,
    pub next: Option<TaskId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskEvent {
    pub task: crate::TaskId,
    pub session: crate::SessionId,
    pub revision: u64,
    pub cause: ResumeCause,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskChange {
    CancelReply {},
    WaitForEvent {
        source: RequestId,
        event: RequestId,
    },
    #[serde(skip)]
    Notify {
        source: RequestId,
        event: RequestId,
    },
    Edit {
        details: TaskDetails,
    },
    Start {},
    Followup {
        message: String,
    },
    RequestInput {
        request: RequestId,
        message: String,
    },
    DeleteInput {
        request: RequestId,
    },
    #[serde(skip)]
    RequestBrowserAction {
        request: RequestId,
        reason: String,
    },
    #[serde(skip)]
    DeleteBrowserAction {
        request: RequestId,
    },
    Answer {
        request: RequestId,
        answer: String,
    },
    Schedule {
        id: RequestId,
        run_at_ms: i64,
        instruction: String,
    },
    #[serde(skip)]
    PlanFollowups {
        checks: Vec<Followup>,
    },
    #[serde(skip)]
    WaitForFollowups {},
    #[serde(skip)]
    ScheduleWithHandoff {
        id: RequestId,
        run_at_ms: i64,
        instruction: String,
        agent_message: Option<String>,
    },
    CancelFollowup {
        id: RequestId,
    },
    Due {},
    Outcome {
        summary: String,
    },
    Accept {},
    Cancel {
        reason: String,
    },
}

fn text(value: &str) -> Result<(), Error> {
    if value.trim().is_empty() {
        return Err(Error::InvalidInput("task text cannot be empty".into()));
    }
    Ok(())
}
fn time(value: i64) -> Result<(), Error> {
    if value < 0 {
        return Err(Error::InvalidInput("negative task time".into()));
    }
    Ok(())
}

fn pending_input(
    state: &TaskState,
    input_kind: TaskInputKind,
    request: RequestId,
    question: String,
) -> Result<TaskState, Error> {
    match state {
        TaskState::Running { .. } => {}
        TaskState::WaitingForInput {
            input_kind: current,
            request: old,
            ..
        } if current == &input_kind && old == &request => {}
        _ => {
            return Err(Error::InvalidInput(
                "read current_task_read and edit only the same pending request".into(),
            ));
        }
    }
    Ok(TaskState::WaitingForInput {
        input_kind,
        request,
        question,
    })
}

fn transition(state: &TaskState, change: TaskChange, now_ms: i64) -> Result<TaskState, Error> {
    time(now_ms)?;
    let next = match (state, change) {
        (
            TaskState::Running { .. }
            | TaskState::WaitingForAction { .. }
            | TaskState::Reviewable { .. }
            | TaskState::Completed { .. },
            TaskChange::Followup { message },
        ) => TaskState::Running {
            cause: ResumeCause::UserFollowup {
                message,
                followed_by: None,
            },
        },
        (TaskState::WaitingForReply { summary, .. }, TaskChange::CancelReply {}) => {
            TaskState::Reviewable {
                summary: summary.clone(),
            }
        }
        (TaskState::WaitingForReply { wait, .. }, TaskChange::Due {})
            if now_ms >= wait.expires_at_ms =>
        {
            TaskState::Running {
                cause: ResumeCause::ReplyExpired { wait: wait.clone() },
            }
        }
        (TaskState::Recorded {}, TaskChange::WaitForEvent { source, event }) => {
            TaskState::WaitingForEvent { source, event }
        }
        (
            TaskState::WaitingForEvent {
                source: expected_source,
                event: expected_event,
            },
            TaskChange::Notify { source, event },
        ) if &source == expected_source && &event == expected_event => TaskState::Running {
            cause: ResumeCause::ExternalEvent { source, event },
        },
        (TaskState::Recorded {}, TaskChange::Start {}) => TaskState::Running {
            cause: ResumeCause::Start { started_by: None },
        },
        (_, TaskChange::RequestInput { request, message }) => {
            pending_input(state, TaskInputKind::Question, request, message)?
        }
        (_, TaskChange::RequestBrowserAction { request, reason }) => pending_input(
            state,
            TaskInputKind::BrowserAction,
            request,
            reason + TaskInputKind::BROWSER_REPLY,
        )?,
        (
            TaskState::WaitingForInput {
                input_kind: TaskInputKind::Question,
                request: old,
                ..
            },
            TaskChange::DeleteInput { request },
        )
        | (
            TaskState::WaitingForInput {
                input_kind: TaskInputKind::BrowserAction,
                request: old,
                ..
            },
            TaskChange::DeleteBrowserAction { request },
        ) if old == &request => TaskState::Running {
            cause: ResumeCause::Replanned {},
        },
        (
            TaskState::WaitingForInput {
                input_kind,
                request: old,
                question,
            },
            TaskChange::Answer { request, answer },
        ) if old == &request => TaskState::Running {
            cause: ResumeCause::InputAnswered {
                input_kind: *input_kind,
                request,
                question: question.clone(),
                answer,
                answered_by: None,
            },
        },
        (
            TaskState::WaitingForFollowup {
                id,
                run_at_ms,
                instruction,
            },
            TaskChange::Due {},
        ) if now_ms >= *run_at_ms => TaskState::Running {
            cause: ResumeCause::FollowupDue {
                id: id.clone(),
                scheduled_at_ms: *run_at_ms,
                instruction: instruction.clone(),
            },
        },
        (TaskState::Running { .. }, TaskChange::Outcome { summary }) => {
            TaskState::Reviewable { summary }
        }
        (TaskState::Reviewable { summary }, TaskChange::Accept {}) => TaskState::Completed {
            summary: summary.clone(),
            accepted_by: None,
        },
        (state, TaskChange::Cancel { reason }) if !state.terminal() => {
            TaskState::Cancelled { reason }
        }
        _ => {
            return Err(Error::InvalidInput(
                "task transition is stale or invalid; read current_task_read before changing it"
                    .into(),
            ));
        }
    };
    next.validate()?;
    Ok(next)
}
