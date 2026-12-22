pub mod collection;
pub mod day;
pub mod plan;
pub mod semantic;
mod store;
pub use store::Store;

use org_harness_core::{
    AccountId, Error, MemoryId, PrincipalId, RequestId, Revision, Scope, memory::MemorySpace,
};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryReference {
    pub space: MemorySpace,
    pub id: MemoryId,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub account: AccountId,
    pub connection_revision: Revision,
    pub workspace: Revision,
    pub list: Revision,
    pub attribute: Revision,
    pub writer: PrincipalId,
    pub procedure: String,
    pub memories: Vec<MemoryReference>,
    pub page_items: NonZeroU32,
    pub max_pages: NonZeroU32,
    pub review_ttl_ms: NonZeroU64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub source: String,
    pub revision: u64,
    pub excerpt: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub id: RequestId,
    pub company: Revision,
    pub context_digest: String,
    pub addition: String,
    pub evidence: Vec<Quote>,
    pub uncertainty: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub entry: Revision,
    pub company: Revision,
    pub company_object: Revision,
    pub name: String,
    pub before: String,
    pub pages: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    PendingReview,
    OutcomeUnknown {
        actor: PrincipalId,
        approved_at_ms: i64,
    },
    Verified {
        actor: PrincipalId,
        approved_at_ms: i64,
        observed_at_ms: i64,
    },
    Dismissed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub format: u32,
    pub revision: u64,
    pub scope: Scope,
    pub policy: Policy,
    pub proposal: Proposal,
    pub context: serde_json::Value,
    pub observation: Observation,
    pub after: String,
    pub prepared_at_ms: i64,
    pub state: State,
}

impl Run {
    pub fn prepare(
        scope: Scope,
        policy: Policy,
        proposal: Proposal,
        context: serde_json::Value,
        observation: Observation,
        now: i64,
    ) -> Result<Self, Error> {
        if proposal.addition.trim().is_empty()
            || proposal.uncertainty.trim().is_empty()
            || proposal.evidence.is_empty()
            || now < 0
        {
            return Err(Error::InvalidInput(
                "a CRM proposal requires evidence, a nonempty addition and uncertainty".into(),
            ));
        }
        if proposal.company != observation.company
            || proposal.context_digest != digest(&context["operating"])?
        {
            return Err(Error::RevisionConflict);
        }
        if observation.before.contains(&proposal.addition) {
            return Err(Error::InvalidInput(
                "the exact addition already exists; inspect the record instead of appending again"
                    .into(),
            ));
        }
        let after = if observation.before.is_empty() {
            proposal.addition.clone()
        } else {
            format!("{}\n\n{}", observation.before, proposal.addition)
        };
        Ok(Self {
            format: 1,
            revision: 1,
            scope,
            policy,
            proposal,
            context,
            observation,
            after,
            prepared_at_ms: now,
            state: State::PendingReview,
        })
    }
    pub fn review_digest(&self) -> Result<String, Error> {
        digest(self)
    }
    pub fn target_key(&self) -> Result<String, Error> {
        digest(&(
            self.scope.organization(),
            &self.policy.workspace,
            &self.policy.list,
            &self.observation.entry,
        ))
    }
    pub fn claim(&mut self, actor: &PrincipalId, expected: &str, now: i64) -> Result<(), Error> {
        if actor != self.scope.principal() || actor != &self.policy.writer {
            return Err(Error::AccessDenied);
        }
        if !matches!(self.state, State::PendingReview) || self.review_digest()? != expected {
            return Err(Error::RevisionConflict);
        }
        let elapsed = now
            .checked_sub(self.prepared_at_ms)
            .ok_or(Error::InvalidRecord)?;
        if elapsed < 0
            || u64::try_from(elapsed).map_err(|_| Error::InvalidRecord)?
                >= self.policy.review_ttl_ms.get()
        {
            return Err(Error::InvalidInput(
                "CRM review expired; prepare a new observation and review".into(),
            ));
        }
        self.state = State::OutcomeUnknown {
            actor: actor.clone(),
            approved_at_ms: now,
        };
        Ok(())
    }
    pub fn verify(&mut self, observation: &Observation, now: i64) -> Result<(), Error> {
        let State::OutcomeUnknown {
            actor,
            approved_at_ms,
        } = &self.state
        else {
            return Err(Error::RevisionConflict);
        };
        if observation.entry != self.observation.entry
            || observation.company != self.observation.company
            || observation.company_object != self.observation.company_object
            || observation.before != self.after
            || now < *approved_at_ms
        {
            return Err(Error::InvalidInput("CRM intended-field readback does not match; outcome remains uncertain, never retry the write".into()));
        }
        self.state = State::Verified {
            actor: actor.clone(),
            approved_at_ms: *approved_at_ms,
            observed_at_ms: now,
        };
        Ok(())
    }
}

pub fn digest(value: &impl Serialize) -> Result<String, Error> {
    Ok(nanocode_digest::blake3(&serde_json::to_vec(value)?)
        .to_hex()
        .to_string())
}
