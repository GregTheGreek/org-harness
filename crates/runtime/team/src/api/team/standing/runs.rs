use super::*;

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum Stage {
    Discovering,
    Reading { cursor: String },
    Prepared {},
    Dispatched { bytes: NonZeroU32 },
}

#[derive(Serialize, Deserialize)]
pub(super) struct Attempt {
    pub(super) attempt: SessionId,
    number: u32,
    scheduled_ms: i64,
    earliest_due_ms: i64,
    started_ms: i64,
    pub(super) deadline_ms: i64,
    pub(super) stage: Stage,
    pub(super) sources: Vec<Value>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum Outcome {
    Completed {
        message: String,
        usage: Value,
        cost_usd: Value,
        overlap: Option<[i64; 2]>,
    },
    Declined {
        catalog: discovery::Decline,
    },
    Stopped,
    Interrupted,
}

impl Outcome {
    pub(super) fn overlap(
        &mut self,
        calendar: &Calendar,
        scheduled: i64,
        completed: i64,
    ) -> Result<()> {
        let first = calendar.after(scheduled)?;
        if first <= completed
            && let Self::Completed { overlap, .. } = self
        {
            *overlap = Some([first, calendar.latest(completed)?]);
        }
        Ok(())
    }
}

impl Attempt {
    pub(super) fn new(
        review: &Review,
        now: i64,
        scheduled_ms: i64,
        earliest_due_ms: i64,
        number: u32,
    ) -> Result<Self> {
        let deadline_ms = now
            .checked_add(i64::from(review.assignment.budget.timeout_ms.get()))
            .ok_or(Error::InvalidRecord)?;
        Ok(Self {
            attempt: SessionId::new(nanocode_platform::uuid_v7().to_string())?,
            scheduled_ms,
            earliest_due_ms,
            started_ms: now,
            deadline_ms,
            number,
            stage: Stage::Prepared {},
            sources: Vec::new(),
        })
    }
    pub(super) fn outcome(&self, report: Value) -> Result<Outcome> {
        if !matches!(self.stage, Stage::Dispatched { .. })
            || report["request_id"] != json!(self.attempt)
            || report["status"] != "completed"
        {
            return Err(Error::RevisionConflict.into());
        }
        let message = report["ok"]["message"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::InvalidRecord)?
            .to_owned();
        Ok(Outcome::Completed {
            message,
            usage: report["ok"]["usage"].clone(),
            cost_usd: report["cost_usd"].clone(),
            overlap: None,
        })
    }
    pub(super) fn receipt(&self, id: &TaskId, review: &Review, now: i64, result: Outcome) -> Value {
        json!({"id":id,"number":self.number,"session":self.attempt,"scheduled_ms":self.scheduled_ms,"earliest_due_ms":self.earliest_due_ms,
        "started_ms":self.started_ms,"ended_ms":now,"proof":review.proof,"procedure":review.assignment.procedure,
        "expected":review.assignment.expected,"catalog":review.assignment.pin,"execution":review.execution,"stage":self.stage,
        "schedule":review.assignment.schedule,"memory":review.assignment.memory,"budget":review.assignment.budget,
        "sources":self.sources,"result":result})
    }

    pub(super) fn scheduled_ms(&self) -> i64 {
        self.scheduled_ms
    }
}
