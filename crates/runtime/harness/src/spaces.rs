//! Member decisions in a shared space. The host authenticates the member; these
//! commands recheck that they are still a contributor and record who decided.

pub use org_harness_core::spaces::*;

use crate::{
    ActionId, Error, PrincipalId, Scope, SessionBinding,
    actions::{AccountAuthority, Action, ScopedActions},
    desk::{Command, DeskState, DeskStore, LearningState},
    memory::MemoryStore,
    organization::{Organization, OrganizationStore},
    tasks::{ScopedTasks, Task, TaskChange},
};

/// One authenticated member acting on one space's shared work.
pub struct SpaceMember {
    directory: OrganizationStore,
    space: Scope,
    member: PrincipalId,
}

impl SpaceMember {
    pub fn new(directory: OrganizationStore, space: Scope, member: PrincipalId) -> Self {
        Self {
            directory,
            space,
            member,
        }
    }

    async fn contributor(&self) -> Result<Organization, Error> {
        let organization = self.directory.load().await?;
        organization.space_contributor(&self.space, &self.member)?;
        Ok(organization)
    }

    /// Accepts or dismisses a proposal in the space's review queue. Accepted notes
    /// go to the space's own notes (the `project` audience) or to organization
    /// memory under the member's own grant, and record the member as reviewer.
    /// Personal memory is never a space target.
    pub async fn review_learning(
        &self,
        desk: &DeskStore,
        memory: &MemoryStore,
        revision: u64,
        command: Command,
        now_ms: i64,
    ) -> Result<DeskState, Error> {
        let id = match &command {
            Command::AcceptSharedLearning { id, .. }
            | Command::AcceptCorrection { id, .. }
            | Command::DismissLearning { id, .. } => id.clone(),
            _ => {
                return Err(Error::InvalidInput(
                    "a space review accepts shared learning, corrections or dismissals".into(),
                ));
            }
        };
        let organization = self.contributor().await?;
        let mut state = desk.load().await?;
        if state.scope != self.space {
            return Err(Error::AccessDenied);
        }
        if state.revision != revision {
            return Err(Error::RevisionConflict);
        }
        state.apply_as(command, &self.member, now_ms)?;
        let mut state = desk.save(&state).await?;
        let candidate = state.candidates.get_mut(&id).ok_or(Error::NotFound)?;
        let LearningState::Writing { mutation } = &candidate.state else {
            return Ok(state);
        };
        let memory = memory.scoped(organization.space_reviewer(&self.space, &self.member)?);
        candidate.state = match memory.commit(mutation).await {
            Ok(receipt) => LearningState::Saved { receipt },
            Err(Error::RevisionConflict | Error::RequestConflict) => LearningState::Blocked {
                reason: "A conflicting memory already exists; nothing was overwritten.".into(),
            },
            Err(Error::AccessDenied | Error::NotFound) => LearningState::Blocked {
                reason: "The reviewer cannot write that memory audience.".into(),
            },
            Err(error) => return Err(error),
        };
        desk.save(&state).await
    }

    /// Approves a space draft's exact copy, recording the member. The authority
    /// must be the host's grant for the space's own scope and account.
    pub async fn approve_draft(
        &self,
        actions: &ScopedActions,
        id: &ActionId,
        expected: u64,
        authority: &AccountAuthority,
        now_ms: i64,
        expires_ms: i64,
    ) -> Result<Action, Error> {
        self.contributor().await?;
        if actions.scope() != &self.space {
            return Err(Error::AccessDenied);
        }
        actions
            .approve_as(
                self.member.clone(),
                id,
                expected,
                authority,
                now_ms,
                expires_ms,
            )
            .await
    }

    /// Applies a member's decision to a space task. Answers and acceptances record
    /// the member. Changes reserved for the task's own session are refused.
    pub async fn change_task(
        &self,
        tasks: &ScopedTasks,
        binding: &SessionBinding,
        expected: u64,
        change: TaskChange,
        now_ms: i64,
    ) -> Result<Task, Error> {
        if !matches!(
            change,
            TaskChange::Edit { .. }
                | TaskChange::Start {}
                | TaskChange::Followup { .. }
                | TaskChange::Answer { .. }
                | TaskChange::Accept {}
                | TaskChange::Cancel { .. }
        ) {
            return Err(Error::InvalidInput(
                "members start, answer, follow up, accept, edit or cancel space tasks".into(),
            ));
        }
        self.contributor().await?;
        if tasks.scope() != &self.space {
            return Err(Error::AccessDenied);
        }
        tasks
            .change_by(binding, expected, change, Some(self.member.clone()), now_ms)
            .await
    }
}
