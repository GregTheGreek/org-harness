use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionStatus {
    Retained,
    Uncertain,
    Accepted,
    ModelInput,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correction {
    pub request: RequestId,
    pub prompt: String,
    pub status: CorrectionStatus,
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue_revision: Option<u64>,
}

pub enum CorrectionInput {
    Text(String),
    Queued { revision: u64 },
}

impl Correction {
    pub fn matches(&self, input: &CorrectionInput) -> bool {
        match input {
            CorrectionInput::Text(text) => self.queue_revision.is_none() && self.prompt == *text,
            CorrectionInput::Queued { revision } => self.queue_revision == Some(*revision),
        }
    }

    pub fn input(&self) -> String {
        format!("Member correction ({})\n{}", self.token, self.prompt)
    }
}

impl Turn {
    pub fn dispatched_corrections(&self) -> impl Iterator<Item = &Correction> {
        self.corrections
            .iter()
            .filter(|c| c.status != CorrectionStatus::Retained)
    }

    pub fn pending_correction(&self) -> Option<&Correction> {
        self.dispatched_corrections().find(|c| {
            matches!(
                c.status,
                CorrectionStatus::Accepted | CorrectionStatus::Uncertain
            )
        })
    }

    pub fn received_corrections(&self) -> impl DoubleEndedIterator<Item = &Correction> {
        self.corrections
            .iter()
            .filter(|c| c.status == CorrectionStatus::ModelInput)
    }

    pub fn correction(&self, request: &RequestId) -> Option<&Correction> {
        self.corrections.iter().find(|c| &c.request == request)
    }
}

impl ConversationLog {
    pub async fn offer_correction(
        &self,
        after: &RequestId,
        request: RequestId,
        prompt: String,
        limit: NonZeroU32,
        ready: bool,
        allowed: usize,
    ) -> Result<Correction, Error> {
        self.offer_correction_input(
            after,
            request,
            CorrectionInput::Text(prompt),
            limit,
            ready,
            allowed,
        )
        .await
    }

    pub async fn offer_correction_input(
        &self,
        after: &RequestId,
        request: RequestId,
        input: CorrectionInput,
        limit: NonZeroU32,
        ready: bool,
        allowed: usize,
    ) -> Result<Correction, Error> {
        let old = self.load().await?;
        if self
            .binding
            .context()
            .scope()
            .principal()
            .as_str()
            .starts_with("space:")
            || Turn::generated_request(after)
            || Turn::generated_request(&request)
        {
            return Err(Error::AccessDenied);
        }
        let (prompt, queue_revision, promotion) = match input {
            CorrectionInput::Text(text) => {
                if self.queued(&request).await? {
                    return Err(Error::RequestConflict);
                }
                (text, None, None)
            }
            CorrectionInput::Queued { revision } => {
                let promotion = self.queued_correction(after, &request, revision).await?;
                (promotion.input().1, Some(revision), Some(promotion))
            }
        };
        if prompt.trim().is_empty()
            || old
                .turns
                .iter()
                .any(|t| t.request == request || t.correction(&request).is_some())
        {
            return Err(Error::RequestConflict);
        }
        let mut next = old.clone();
        let turn = Self::active(&mut next, after)?;
        if !matches!(turn.state, TurnState::Running { .. })
            || turn.corrections.len() >= limit.get() as usize
            || turn.pending_correction().is_some()
        {
            return Err(Error::RevisionConflict);
        }
        let correction = Correction {
            request,
            prompt,
            status: if ready {
                CorrectionStatus::Uncertain
            } else {
                CorrectionStatus::Retained
            },
            token: nanocode_platform::uuid_v7().to_string(),
            queue_revision,
        };
        let required = correction.input().len();
        if required > allowed {
            return Err(Error::BudgetExceeded { required, allowed });
        }
        turn.corrections.push(correction.clone());
        self.save_checked(&old, &mut next, promotion.as_ref())
            .await?;
        Ok(correction)
    }

    pub async fn record_correction(
        &self,
        after: &RequestId,
        request: &RequestId,
        status: CorrectionStatus,
    ) -> Result<Correction, Error> {
        use CorrectionStatus::*;
        let old = self.load().await?;
        let mut next = old.clone();
        let turn = Self::active(&mut next, after)?;
        let correction = turn
            .corrections
            .iter_mut()
            .find(|c| &c.request == request)
            .ok_or(Error::NotFound)?;
        match (correction.status, status) {
            (Uncertain, Retained | Accepted | ModelInput) | (Accepted, ModelInput) => {
                correction.status = status;
            }
            (ModelInput, Accepted) => return Ok(correction.clone()),
            _ if correction.status == status => return Ok(correction.clone()),
            _ => return Err(Error::RevisionConflict),
        }
        let result = correction.clone();
        self.save(&old, &mut next).await?;
        Ok(result)
    }
}
