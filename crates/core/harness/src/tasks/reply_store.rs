use super::*;
use crate::{ActionId, catalog::CatalogStore};

impl ScopedTasks {
    async fn reply_catalog(&self, binding: &SessionBinding) -> Result<(), Error> {
        CatalogStore::open(
            self.sql.clone(),
            self.scope.clone(),
            binding.context().read_account().clone(),
            self.max_bytes,
        )
        .await?
        .check(binding)
        .await?;
        Ok(())
    }

    pub async fn watch_reply(
        &self,
        id: &TaskId,
        revision: u64,
        action: ActionId,
        verified_revision: u64,
        expires_at_ms: i64,
        now: i64,
    ) -> Result<Task, Error> {
        let mut task = self.read(id).await?;
        let TaskState::Reviewable { summary } = task.state() else {
            return Err(Error::RevisionConflict);
        };
        if revision != task.revision {
            return Err(Error::RevisionConflict);
        }
        if self.scope.principal().as_str().starts_with("space:") {
            return Err(Error::AccessDenied);
        }
        let binding = task.binding();
        self.reply_catalog(binding).await?;
        let event = self
            .finished_event(binding)
            .await?
            .ok_or(Error::RevisionConflict)?;
        let ResumeCause::ActionVerified {
            wait,
            verified_revision: verified,
        } = event.cause
        else {
            return Err(Error::RevisionConflict);
        };
        if wait.action != action || verified != verified_revision {
            return Err(Error::RequestConflict);
        }
        let sent = self
            .verified_action(binding, &wait)
            .await?
            .ok_or(Error::RequestConflict)?;
        task.state = TaskState::WaitingForReply {
            wait: ReplyWait::arm(&sent, verified_revision, now, expires_at_ms)?,
            summary: summary.clone(),
        };
        self.commit_transition(revision, task.advance()?, false)
            .await
    }

    pub async fn observe_reply(
        &self,
        route: &ReadbackRoute,
        observed: &ReplyObservation,
        now: i64,
    ) -> Result<(TaskEvent, bool), Error> {
        let mut task = self.read(&observed.task).await?;
        let binding = task.binding();
        observed.check_route(binding, route, now)?;
        self.reply_catalog(binding).await?;
        let revision = observed
            .revision
            .checked_add(1)
            .ok_or(Error::RevisionConflict)?;
        let wait = if task.revision == observed.revision {
            let TaskState::WaitingForReply { wait, .. } = task.state() else {
                return Err(Error::RevisionConflict);
            };
            if now >= wait.expires_at_ms {
                return Err(Error::RevisionConflict);
            }
            wait.clone()
        } else {
            let prior = self.event_at(binding, revision).await?;
            let ResumeCause::ReplyReceived { wait, .. } = prior.cause else {
                return Err(Error::RequestConflict);
            };
            wait
        };
        let cause = ResumeCause::ReplyReceived {
            reply_digest: wait.matching_reply(observed)?,
            wait,
            received_at_ms: observed.received_at_ms,
        };
        let mut duplicate = true;
        if task.revision == observed.revision {
            task.state = TaskState::Running {
                cause: cause.clone(),
            };
            match self
                .commit_transition(observed.revision, task.clone().advance()?, true)
                .await
            {
                Ok(_) => duplicate = false,
                Err(Error::RevisionConflict) => (),
                Err(e) => return Err(e),
            }
        }
        let event = self.event_at(task.binding(), revision).await?;
        if event.cause != cause {
            return Err(Error::RequestConflict);
        }
        Ok((event, duplicate))
    }
}
