use crate::{ContextSnapshot, PrincipalId, SessionId, SpaceId, organization::SpaceRole};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub execution: crate::catalog::ExecutionProfile,
    pub context: ContextSnapshot,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Read {},
    SessionNew {
        choice: String,
        previous: Option<SessionId>,
    },
    SessionReview {
        session: SessionId,
        choice: String,
        previous: Option<SessionId>,
    },
    SessionCreate {
        session: SessionId,
        choice: String,
        previous: Option<SessionId>,
        digest: String,
    },
    SessionOpen {
        session: SessionId,
        digest: String,
    },
    SpaceCreate {
        revision: u64,
        id: SpaceId,
        name: String,
        goal: String,
    },
    SpaceMember {
        revision: u64,
        id: SpaceId,
        principal: PrincipalId,
        role: Option<SpaceRole>,
    },
    ArchiveSpace {
        revision: u64,
        id: SpaceId,
        archived: bool,
    },
}
