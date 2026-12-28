pub mod actions;
pub mod artifacts;
pub mod catalog;
mod context;
pub mod conversation;
mod error;
pub mod evidence;
mod identity;
pub mod memory;
mod migration;
pub use migration::apply as upgrade_scopes;
pub mod organization;
pub mod planning;
pub mod preferences;
pub mod procedures;
pub mod prompt;
pub mod records;
pub mod roles;
pub mod routing;
mod session;
pub mod tasks;
pub mod work_history;

pub use context::{ContextSnapshot, MemorySelection, Scope, SessionBinding, assemble_context};
pub use error::Error;
pub use identity::{
    AccountId, ActionId, ArtifactId, CapabilityId, MemoryId, OrganizationId, PrincipalId,
    ProcedureId, RequestId, Revision, RoleId, SessionId, SpaceId, TaskId,
};
pub use session::{RecallPage, SessionRegistry, SessionStart};

pub mod spaces;
