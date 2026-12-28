//! Member decisions in a shared space. The host authenticates the member; these
//! commands recheck that they are still a contributor and record who decided.

pub use remorse_core::spaces::*;

use crate::{
    ActionId, Error, PrincipalId, Scope, SessionBinding,
    actions::{AccountAuthority, Action, ScopedActions},
    memory::{MemoryAccess, MemoryStore, NoteState, Provenance},
    organization::{Organization, OrganizationStore},
    records::{Command, LearningState, RecordStore, ScopeRecords},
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

    async fn review_queue(
        &self,
        records: &RecordStore,
        revision: u64,
    ) -> Result<(ScopeRecords, MemoryAccess), Error> {
        let state = records.load().await?;
        let organization = self.directory.load().await?;
        let access = organization.space_reviewer(&self.space, &self.member)?;
        let account = &organization
            .space_of(&self.space)
            .ok_or(Error::AccessDenied)?
            .1
            .account;
        if state.scope != self.space || &state.account != account {
            return Err(Error::AccessDenied);
        }
        if state.revision != revision {
            return Err(Error::RevisionConflict);
        }
        Ok((state, access))
    }

    /// Accepts or dismisses a proposal in the space's review queue. Accepted notes
    /// go to the space's own notes (the `project` audience) or to organization
    /// memory under the member's own grant, and record the member as reviewer.
    /// Personal memory is never a space target.
    pub async fn review_learning(
        &self,
        records: &RecordStore,
        memory: &MemoryStore,
        revision: u64,
        command: Command,
        now_ms: i64,
    ) -> Result<ScopeRecords, Error> {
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
        let (mut state, access) = self.review_queue(records, revision).await?;
        state.apply_as(command, &self.member, now_ms)?;
        let candidate = state.candidates.get(&id).ok_or(Error::NotFound)?;
        if let LearningState::Writing { mutation } = &candidate.state {
            access.check(&mutation.space, true)?;
        } else {
            return records.save(&state).await;
        }
        let saved = records.save(&state).await?;
        self.finish_learning(records, memory, saved.revision, &id)
            .await
    }

    pub async fn finish_learning(
        &self,
        records: &RecordStore,
        memory: &MemoryStore,
        revision: u64,
        id: &str,
    ) -> Result<ScopeRecords, Error> {
        let (mut state, access) = self.review_queue(records, revision).await?;
        let candidate = state.candidates.get_mut(id).ok_or(Error::NotFound)?;
        let LearningState::Writing { mutation } = &candidate.state else {
            return Err(Error::RevisionConflict);
        };
        let NoteState::Active { note } = &mutation.replacement else {
            return Err(Error::InvalidRecord);
        };
        if !matches!(&note.provenance, Provenance::MemberReview { principal, request, .. }
            if principal == &self.member && request == &mutation.request)
        {
            return Err(Error::AccessDenied);
        }
        access.check(&mutation.space, true)?;
        let memory = memory.scoped(access);
        let result = match memory.receipt(mutation).await {
            Ok(Some(receipt)) => Ok(receipt),
            Ok(None) => memory.commit(mutation).await,
            Err(error) => Err(error),
        };
        candidate.state = match result {
            Ok(receipt) => LearningState::Saved { receipt },
            Err(Error::RevisionConflict | Error::RequestConflict) => LearningState::Blocked {
                reason: "A conflicting memory already exists. Nothing was overwritten.".into(),
            },
            Err(error) => return Err(error),
        };
        records.save(&state).await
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
        let org = self.contributor().await?;
        if actions.scope() != &self.space
            || org
                .space_of(&self.space)
                .ok_or(Error::AccessDenied)?
                .1
                .account
                != authority.account
        {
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
        let org = self.contributor().await?;
        if tasks.scope() != &self.space
            || &org
                .space_of(&self.space)
                .ok_or(Error::AccessDenied)?
                .1
                .account
                != binding.context().read_account()
        {
            return Err(Error::AccessDenied);
        }
        tasks
            .change_by(binding, expected, change, Some(self.member.clone()), now_ms)
            .await
    }
}
