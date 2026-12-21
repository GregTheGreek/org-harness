use super::{ScopedTasks, TaskEvent, TaskState};
use crate::{
    Error, SessionBinding,
    organization::{Membership, OrganizationStore},
    prompt::TurnAuthorization,
};
use nanocode_platform::Instant;
use nanocode_tool_host::embedded::HostFuture;

#[derive(Clone)]
pub struct TaskPermit {
    directory: OrganizationStore,
    membership: Membership,
    tasks: ScopedTasks,
    binding: SessionBinding,
    event: TaskEvent,
    expires_at: Instant,
}
impl TaskPermit {
    pub async fn admit(
        directory: OrganizationStore,
        membership: Membership,
        tasks: ScopedTasks,
        binding: SessionBinding,
        event: TaskEvent,
        expires_at: Instant,
    ) -> Result<Self, Error> {
        let permit = Self {
            directory,
            membership,
            tasks,
            binding,
            event,
            expires_at,
        };
        permit.check(&permit.binding).await?;
        let current = permit
            .tasks
            .check_event(&permit.binding, &permit.event)
            .await?;
        if !matches!(current.state(), TaskState::Running { .. })
            || current.revision() != permit.event.revision
        {
            return Err(Error::RevisionConflict);
        }
        permit.deadline()?;
        Ok(permit)
    }

    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }

    fn deadline(&self) -> Result<(), Error> {
        if Instant::now() >= self.expires_at {
            return Err(Error::InvalidInput("task execution window expired".into()));
        }
        Ok(())
    }
}
impl TurnAuthorization for TaskPermit {
    fn check<'a>(&'a self, binding: &'a SessionBinding) -> HostFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            self.deadline()?;
            if binding != &self.binding {
                return Err(Error::AccessDenied);
            }
            let org = self.directory.load().await?;
            org.authorize_scope(binding.context().scope())?;
            if org.members.get(binding.context().scope().principal()) != Some(&self.membership) {
                return Err(Error::AccessDenied);
            }
            let current = self.tasks.check_event(binding, &self.event).await?;
            if current.state().terminal()
                || self.tasks.latest_event(binding).await?.as_ref() != Some(&self.event)
            {
                return Err(Error::RevisionConflict);
            }
            self.deadline()
        })
    }
}
