mod execution;
pub use execution::{AttemptState, TaskAttempt, TaskAttempts};
mod store;
use crate::{AccountId, Error, PrincipalId, RequestId, SessionBinding, SessionId, TaskId};
use serde::{Deserialize, Serialize};
pub use store::ScopedTasks;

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
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResumeCause {
    Start {},
    InputAnswered {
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
    },
    Replanned {},
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskState {
    Recorded {},
    Running {
        cause: ResumeCause,
    },
    WaitingForInput {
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
    /// Records the member behind an answer or an acceptance, for space tasks.
    fn attribute(&mut self, member: PrincipalId) {
        match self {
            Self::Running {
                cause: ResumeCause::InputAnswered { answered_by, .. },
            } => *answered_by = Some(member),
            Self::Completed { accepted_by, .. } => *accepted_by = Some(member),
            _ => {}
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
                        question, answer, ..
                    },
            } => {
                text(question)?;
                text(answer)
            }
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
                cause: ResumeCause::UserFollowup { message },
            } => text(message),
            Self::WaitingForInput { question, .. } => text(question),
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
    format: u32,
    binding: SessionBinding,
    details: TaskDetails,
    revision: u64,
    state: TaskState,
}
impl Task {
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
    pub fn authorize(&self, binding: &SessionBinding) -> Result<(), Error> {
        if &self.binding != binding {
            return Err(Error::BindingConflict);
        }
        self.validate()
    }
    pub fn preview(&self, expected: u64, change: TaskChange, now_ms: i64) -> Result<Self, Error> {
        self.preview_by(expected, change, None, now_ms)
    }
    /// Previews a change made by `by`, which answers and acceptances record.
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
        if let TaskChange::Edit { details } = change {
            time(now_ms)?;
            if !matches!(self.state, TaskState::Recorded {}) {
                return Err(Error::InvalidInput("only unstarted tasks can be edited; active work requires an explicit follow-up".into()));
            }
            next.details = details;
        } else {
            let answers = matches!(change, TaskChange::Answer { .. } | TaskChange::Accept {});
            next.state = transition(&self.state, change, now_ms)?;
            if answers && let Some(member) = by {
                next.state.attribute(member);
            }
        }
        next.revision = expected
            .checked_add(1)
            .ok_or_else(|| Error::InvalidInput("task revision overflow".into()))?;
        next.validate()?;
        Ok(next)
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
        self.details.validate()?;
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
    Answer {
        request: RequestId,
        answer: String,
    },
    Schedule {
        id: RequestId,
        run_at_ms: i64,
        instruction: String,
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

fn transition(state: &TaskState, change: TaskChange, now_ms: i64) -> Result<TaskState, Error> {
    time(now_ms)?;
    let next = match (state, change) {
        (
            TaskState::Running { .. } | TaskState::Reviewable { .. } | TaskState::Completed { .. },
            TaskChange::Followup { message },
        ) => TaskState::Running {
            cause: ResumeCause::UserFollowup { message },
        },
        (TaskState::Recorded {}, TaskChange::Start {}) => TaskState::Running {
            cause: ResumeCause::Start {},
        },
        (TaskState::Running { .. }, TaskChange::RequestInput { request, message }) => {
            TaskState::WaitingForInput {
                request,
                question: message,
            }
        }
        (
            TaskState::WaitingForInput { request: old, .. },
            TaskChange::RequestInput { request, message },
        ) if old == &request => TaskState::WaitingForInput {
            request,
            question: message,
        },
        (TaskState::WaitingForInput { request: old, .. }, TaskChange::DeleteInput { request })
            if old == &request =>
        {
            TaskState::Running {
                cause: ResumeCause::Replanned {},
            }
        }
        (
            TaskState::WaitingForInput {
                request: old,
                question,
            },
            TaskChange::Answer { request, answer },
        ) if old == &request => TaskState::Running {
            cause: ResumeCause::InputAnswered {
                request,
                question: question.clone(),
                answer,
                answered_by: None,
            },
        },
        (
            TaskState::Running { .. },
            TaskChange::Schedule {
                id,
                run_at_ms,
                instruction,
            },
        ) if run_at_ms > now_ms => TaskState::WaitingForFollowup {
            id,
            run_at_ms,
            instruction,
        },
        (
            TaskState::WaitingForFollowup { id: old, .. },
            TaskChange::Schedule {
                id,
                run_at_ms,
                instruction,
            },
        ) if old == &id && run_at_ms > now_ms => TaskState::WaitingForFollowup {
            id,
            run_at_ms,
            instruction,
        },
        (TaskState::WaitingForFollowup { id: old, .. }, TaskChange::CancelFollowup { id })
            if old == &id =>
        {
            TaskState::Running {
                cause: ResumeCause::Replanned {},
            }
        }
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
