use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyWait {
    pub action: crate::ActionId,
    pub verified_revision: u64,
    pub connection_revision: crate::Revision,
    pub parent_digest: String,
    pub armed_at_ms: i64,
    pub expires_at_ms: i64,
}

impl ReplyWait {
    pub(crate) fn arm(
        sent: &crate::actions::Action,
        verified_revision: u64,
        now: i64,
        expires_at_ms: i64,
    ) -> Result<Self, Error> {
        let crate::actions::ActionState::Verified {
            dispatch, readback, ..
        } = &sent.state
        else {
            return Err(Error::InvalidRecord);
        };
        if sent.revision != verified_revision || readback.observed_at_ms > now {
            return Err(Error::RequestConflict);
        }
        let wait = Self {
            action: sent.id.clone(),
            verified_revision,
            connection_revision: dispatch.review.connection_revision.clone(),
            parent_digest: digest(&readback.provider_id)?,
            armed_at_ms: now,
            expires_at_ms,
        };
        wait.validate()?;
        Ok(wait)
    }

    pub(crate) fn matching_reply(&self, observed: &ReplyObservation) -> Result<String, Error> {
        if self.action != observed.action
            || self.verified_revision != observed.verified_revision
            || self.connection_revision != observed.connection_revision
            || self.parent_digest != digest(&observed.in_reply_to)?
        {
            return Err(Error::RequestConflict);
        }
        let id = digest(&observed.provider_id)?;
        self.check_reply(&id, observed.received_at_ms)?;
        Ok(id)
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        time(self.armed_at_ms)?;
        const JS_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
        if self.expires_at_ms <= self.armed_at_ms
            || self.expires_at_ms > JS_MAX_SAFE_INTEGER
            || self.verified_revision == 0
        {
            return Err(Error::InvalidInput(
                "a reply watch needs a verified message and a future deadline".into(),
            ));
        }
        text(&self.parent_digest)
    }

    pub(super) fn check_reply(&self, digest: &str, at: i64) -> Result<(), Error> {
        if digest == self.parent_digest || !(self.armed_at_ms..self.expires_at_ms).contains(&at) {
            return Err(Error::RequestConflict);
        }
        text(digest)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyObservation {
    pub task: TaskId,
    pub session: SessionId,
    pub revision: u64,
    pub action: crate::ActionId,
    pub verified_revision: u64,
    pub account: AccountId,
    pub connection_revision: crate::Revision,
    pub in_reply_to: String,
    pub provider_id: String,
    pub received_at_ms: i64,
}

impl ReplyObservation {
    pub(crate) fn check_route(
        &self,
        binding: &SessionBinding,
        route: &ReadbackRoute,
        now: i64,
    ) -> Result<(), Error> {
        if !route.matches(binding)
            || &self.session != binding.session()
            || &self.task != binding.context().task()
            || self.account != route.account
            || self.connection_revision != route.connection_revision
            || self.received_at_ms > now
        {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }
}

fn digest(id: &str) -> Result<String, Error> {
    text(id)?;
    Ok(nanocode_digest::blake3(id.as_bytes()).to_hex().to_string())
}
