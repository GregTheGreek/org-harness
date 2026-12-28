//! Operating roles for local sessions and tasks.
//!
//! Roles are organization data in [`RoleStore`]. New sessions and tasks pin one
//! stored revision. Bindings created before roles became data (`desk-v1`,
//! `desk-v2`, `desk-v3` and `task-v1`) still resolve against the compiled packs
//! they were created with.
use crate::{Result, api::Policy};
use nanocode_durability_core::Sql;
use remorse_runtime::{
    AccountId, ContextSnapshot, Error, Revision, RoleId, SessionBinding,
    organization::OrganizationStore,
    roles::{RoleDraft, RoleRevision, RoleStore, parse_pin},
};
use std::sync::Arc;

const LEGACY_FRAME: &str = "This workspace contains only imported documents, scoped memory and reviewable local drafts. Search relevant memory and read the relevant notes before acting; check current imported source evidence where possible. Use available tools, not guesses. The account is local-imports, not a connected provider. There is no send, external account, arbitrary shell or connected-app capability. Never claim an import is a live source or a proposal was sent. If a capability is missing, say so. Preparing a draft is not approval or sending.";

/// Roles every new organization starts with. Owners can edit or add roles.
const SEEDS: [(&str, &str, &str); 2] = [
    (
        "executive",
        "Executive",
        include_str!("../../../../packs/executive/operating.md"),
    ),
    (
        "business-development",
        "Business development",
        include_str!("../../../../packs/business_development/operating.md"),
    ),
];

/// A role verified against a session or task binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundRole {
    pub id: RoleId,
    pub revision: Revision,
    pub policy: String,
}

impl BoundRole {
    fn pinned(role: &RoleRevision) -> Result<Self> {
        Ok(Self {
            id: role.id.clone(),
            revision: role.pin()?,
            policy: compose(&role.instructions),
        })
    }
}

fn compose(instructions: &str) -> String {
    let memory = include_str!("../../../../packs/executive/memory.md");
    format!("{instructions}\n{memory}")
}

fn legacy_policy(instructions: &str, version: PromptVersion) -> String {
    let memory = match version {
        PromptVersion::V1 => include_str!("../../../../packs/legacy/memory-session-v1.md"),
        PromptVersion::V2 | PromptVersion::V3 => {
            include_str!("../../../../packs/legacy/memory-session-v2.md")
        }
    };
    format!("{instructions}\n{memory}\n\n{LEGACY_FRAME}")
}

/// Opens the organization's roles, seeding each missing built-in role without replacing existing revisions.
pub async fn open(sql: Arc<dyn Sql + Send + Sync>, policy: &Policy) -> Result<RoleStore> {
    let store = RoleStore::open(
        sql.clone(),
        policy.scope.organization().clone(),
        policy.workspace_bytes,
    )
    .await?;
    {
        let organization =
            OrganizationStore::open(sql, policy.scope.clone(), policy.workspace_bytes)
                .await?
                .load()
                .await?;
        for (id, name, instructions) in SEEDS {
            let id = RoleId::new(id)?;
            match store.read(&id, None).await {
                Ok(_) => continue,
                Err(Error::NotFound) => {}
                Err(error) => return Err(error.into()),
            }
            let draft = RoleDraft {
                id,
                expected: None,
                name: name.into(),
                instructions: instructions.into(),
            };
            match store
                .publish(
                    &organization,
                    &organization.owner,
                    draft,
                    crate::api::now()?,
                )
                .await
            {
                Ok(_) | Err(Error::RevisionConflict) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(store)
}

/// The latest revision of a role, for a new session or task.
pub async fn latest(store: &RoleStore, id: &RoleId) -> Result<BoundRole> {
    match store.read(id, None).await {
        Ok(role) => BoundRole::pinned(&role),
        Err(Error::NotFound) => Err(format!("unknown role {}", id.as_str()).into()),
        Err(error) => Err(error.into()),
    }
}

/// The role a binding was created with. Refuses bindings whose policy differs
/// from the stored revision they pin.
pub async fn for_binding(store: &RoleStore, binding: &SessionBinding) -> Result<BoundRole> {
    let context = binding.context();
    let Some((id, revision)) = parse_pin(context.revision()) else {
        return LegacyRole::for_binding(binding);
    };
    let stored = store.read(&id, Some(revision)).await?;
    let role = if stored.pin()? == *context.revision() {
        let mut pinned = BoundRole::pinned(&stored)?;
        let previous = format!(
            "{}\n{}",
            stored.instructions,
            include_str!("../../../../packs/legacy/scoped-knowledge.md")
        );
        if context.operating_policy() == previous {
            pinned.policy = previous;
        }
        pinned
    } else {
        BoundRole {
            id,
            revision: context.revision().clone(),
            policy: legacy_policy(&stored.instructions, PromptVersion::V3),
        }
    };
    // A space's session reads only that space's own account.
    let account = match context.scope().principal().as_str().strip_prefix("space:") {
        Some(space) => format!("space-{space}"),
        None => "local-imports".into(),
    };
    if context.operating_policy() == role.policy
        && context.read_account().as_str() == account
        && context.preferences().is_empty()
        && (context.catalog().is_some() || context.procedures().is_empty())
    {
        Ok(role)
    } else {
        Err("binding does not match its pinned role revision".into())
    }
}

/// The role that tasks created from this binding pin. Pinned bindings pass on
/// their exact revision; legacy bindings move to their role's latest revision.
pub async fn for_tasks(store: &RoleStore, binding: &SessionBinding) -> Result<BoundRole> {
    let role = for_binding(store, binding).await?;
    if parse_pin(&role.revision).is_some() {
        Ok(role)
    } else {
        latest(store, &role.id).await
    }
}

/// Whether a binding is a foreground operator session (not a task session).
pub async fn is_operator_binding(store: &RoleStore, binding: &SessionBinding) -> Result<bool> {
    let context = binding.context();
    if context.task().as_str() != binding.session().as_str()
        || context.read_account().as_str() != "local-imports"
        || (parse_pin(context.revision()).is_none()
            && PromptVersion::parse(context.revision()).is_none())
    {
        return Ok(false);
    }
    Ok(for_binding(store, binding).await.is_ok())
}

/// Context revisions that predate stored roles.
#[derive(Clone, Copy)]
pub enum PromptVersion {
    V1,
    V2,
    V3,
}
impl PromptVersion {
    pub fn parse(revision: &Revision) -> Option<Self> {
        match revision.as_str() {
            "desk-v1" => Some(Self::V1),
            "desk-v2" => Some(Self::V2),
            "desk-v3" => Some(Self::V3),
            _ => None,
        }
    }
    pub fn revision(self) -> &'static str {
        match self {
            Self::V1 => "desk-v1",
            Self::V2 => "desk-v2",
            Self::V3 => "desk-v3",
        }
    }
}

/// The two compiled roles that existed before roles became data. Only used to
/// verify bindings created by earlier builds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegacyRole {
    Executive,
    BusinessDevelopment,
}
impl LegacyRole {
    fn id(self) -> Result<RoleId> {
        Ok(RoleId::new(match self {
            Self::Executive => "executive",
            Self::BusinessDevelopment => "business-development",
        })?)
    }
    fn for_binding(binding: &SessionBinding) -> Result<BoundRole> {
        let context = binding.context();
        let version = if context.revision().as_str() == "task-v1" {
            PromptVersion::V2
        } else {
            PromptVersion::parse(context.revision()).ok_or("unknown role policy revision")?
        };
        for role in [Self::Executive, Self::BusinessDevelopment] {
            let policy = role.policy(version);
            let matches = if matches!(version, PromptVersion::V3) {
                context.preference_profile().is_some()
                    && context.operating_policy() == policy
                    && context.preferences().is_empty()
                    && (context.catalog().is_some() || context.procedures().is_empty())
                    && context.read_account().as_str() == "local-imports"
            } else {
                context
                    == &ContextSnapshot::new(
                        context.scope().clone(),
                        context.task().clone(),
                        AccountId::new("local-imports")?,
                        context.revision().clone(),
                        vec![],
                        policy.clone(),
                    )?
            };
            if matches {
                return Ok(BoundRole {
                    id: role.id()?,
                    revision: context.revision().clone(),
                    policy,
                });
            }
        }
        Err("cannot derive the role from a different pinned policy".into())
    }
    pub fn policy(self, version: PromptVersion) -> String {
        let role = match (self, version) {
            (Self::Executive, PromptVersion::V1) => {
                include_str!("../../../../packs/legacy/executive-session-v1.md")
            }
            (Self::BusinessDevelopment, PromptVersion::V1) => {
                include_str!("../../../../packs/legacy/business-development-session-v1.md")
            }
            (Self::Executive, PromptVersion::V2 | PromptVersion::V3) => {
                include_str!("../../../../packs/legacy/executive-session-v2.md")
            }
            (Self::BusinessDevelopment, PromptVersion::V2 | PromptVersion::V3) => {
                include_str!("../../../../packs/legacy/business-development-session-v2.md")
            }
        };
        legacy_policy(role, version)
    }
}
