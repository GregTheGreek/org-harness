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
}

impl Correction {
    pub fn input(&self) -> String {
        format!("Member correction ({})\n{}", self.token, self.prompt)
    }
}

impl Turn {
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
        let old = self.load().await?;
        if self
            .binding
            .context()
            .scope()
            .principal()
            .as_str()
            .starts_with("space:")
            || ["org-action-", "org-machine-", "org-task-"]
                .iter()
                .any(|prefix| {
                    after.as_str().starts_with(prefix) || request.as_str().starts_with(prefix)
                })
        {
            return Err(Error::AccessDenied);
        }
        if prompt.trim().is_empty()
            || old
                .turns
                .iter()
                .any(|t| t.request == request || t.correction(&request).is_some())
            || self.queued(&request).await?
        {
            return Err(Error::RequestConflict);
        }
        let mut next = old.clone();
        let turn = Self::active(&mut next, after)?;
        if !matches!(turn.state, TurnState::Running { .. })
            || turn.corrections.len() >= limit.get() as usize
            || turn.corrections.iter().any(|c| {
                matches!(
                    c.status,
                    CorrectionStatus::Accepted | CorrectionStatus::Uncertain
                )
            })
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
        };
        let required = correction.input().len();
        if required > allowed {
            return Err(Error::BudgetExceeded { required, allowed });
        }
        turn.corrections.push(correction.clone());
        self.save(&old, &mut next).await?;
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
