use super::{Error, RequestId, ResumeCause, Task, TaskState, text, time};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Followup {
    pub id: RequestId,
    pub run_at_ms: i64,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_message: Option<String>,
}

impl Task {
    pub const MAX_FOLLOWUPS: usize = 3;

    pub fn queued_followups(&self) -> &[Followup] {
        &self.queued
    }

    pub fn pending_followups(&self) -> Vec<Followup> {
        let mut checks = Vec::new();
        if let TaskState::WaitingForFollowup {
            id,
            run_at_ms,
            instruction,
        } = &self.state
        {
            checks.push(Followup {
                id: id.clone(),
                run_at_ms: *run_at_ms,
                instruction: instruction.clone(),
                agent_message: self.agent_message.clone(),
            });
        }
        checks.extend_from_slice(&self.queued);
        checks
    }

    pub(super) fn check_followups(&self) -> Result<(), Error> {
        if let Some(message) = self.agent_message() {
            if !self.state.holds_handoff() {
                return Err(Error::InvalidRecord);
            }
            Self::check_note(message)?;
        }
        if self.queued.is_empty() {
            return Ok(());
        }
        if !matches!(
            self.state,
            TaskState::Running { .. }
                | TaskState::WaitingForFollowup { .. }
                | TaskState::WaitingForInput { .. }
                | TaskState::WaitingForAction { .. }
        ) {
            return Err(Error::InvalidRecord);
        }
        let checks = self.pending_followups();
        if checks.len() > Self::MAX_FOLLOWUPS || !checks.is_sorted_by_key(|check| check.run_at_ms) {
            return Err(Error::InvalidRecord);
        }
        for (index, check) in checks.iter().enumerate() {
            time(check.run_at_ms)?;
            text(&check.instruction)?;
            if let Some(note) = &check.agent_message {
                Self::check_note(note)?;
            }
            if checks[..index].iter().any(|old| {
                old.id == check.id
                    || (old.run_at_ms == check.run_at_ms && old.instruction == check.instruction)
            }) {
                return Err(Error::InvalidInput("duplicate task follow-up".into()));
            }
        }
        Ok(())
    }

    fn check_note(message: &str) -> Result<(), Error> {
        text(message)?;
        if message.encode_utf16().count() > Self::AGENT_MESSAGE_MAX_UTF16 {
            return Err(Error::InvalidInput(format!(
                "agent_message exceeds {} UTF-16 units",
                Self::AGENT_MESSAGE_MAX_UTF16
            )));
        }
        Ok(())
    }

    fn arm(&mut self, mut checks: Vec<Followup>) -> Result<(), Error> {
        if checks.is_empty() || checks.len() > Self::MAX_FOLLOWUPS {
            return Err(Error::InvalidInput(
                "expected one to three pending checks".into(),
            ));
        }
        checks.sort_by_key(|check| check.run_at_ms);
        let Followup {
            id,
            run_at_ms,
            instruction,
            agent_message,
        } = checks.remove(0);
        self.state = TaskState::WaitingForFollowup {
            id,
            run_at_ms,
            instruction,
        };
        self.agent_message = agent_message;
        self.queued = checks;
        Ok(())
    }

    pub(super) fn plan(&mut self, checks: Vec<Followup>, now: i64) -> Result<(), Error> {
        time(now)?;
        if !matches!(
            self.state,
            TaskState::Running { .. } | TaskState::WaitingForFollowup { .. }
        ) || checks.is_empty()
            || checks.iter().any(|check| check.run_at_ms <= now)
        {
            return Err(Error::InvalidInput(
                "schedule a future check on an active task".into(),
            ));
        }
        let mut pending = self.pending_followups();
        pending.extend(checks);
        self.arm(pending)
    }

    pub(super) fn rearm(&mut self, now: i64) -> Result<(), Error> {
        time(now)?;
        if !matches!(self.state, TaskState::Running { .. }) {
            return Err(Error::RevisionConflict);
        }
        let pending = std::mem::take(&mut self.queued);
        self.arm(pending)
    }

    pub(super) fn schedule(&mut self, check: Followup, now: i64) -> Result<(), Error> {
        if matches!(self.state, TaskState::Running { .. })
            && !self.queued.iter().any(|c| c.id == check.id)
        {
            return self.plan(vec![check], now);
        }
        self.revise_check(&check.id.clone(), Some(check), now)
    }

    pub(super) fn revise_check(
        &mut self,
        id: &RequestId,
        update: Option<Followup>,
        now: i64,
    ) -> Result<(), Error> {
        time(now)?;
        if !matches!(
            self.state,
            TaskState::WaitingForFollowup { .. } | TaskState::Running { .. }
        ) {
            return Err(Error::RevisionConflict);
        }
        let mut checks = self.pending_followups();
        let index = checks
            .iter()
            .position(|check| &check.id == id)
            .ok_or(Error::RevisionConflict)?;
        if let Some(check) = update {
            if check.run_at_ms <= now {
                return Err(Error::InvalidInput("choose a future check time".into()));
            }
            checks[index] = check;
        } else {
            checks.remove(index);
            if checks.is_empty() {
                self.state = TaskState::Running {
                    cause: ResumeCause::Replanned {},
                };
                return Ok(());
            }
        }
        self.arm(checks)
    }
}
