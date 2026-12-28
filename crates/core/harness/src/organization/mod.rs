mod store;
pub use store::{AttentionResult, OrganizationStore, WorkCursor, WorkPage};

use crate::{
    AccountId, Error, OrganizationId, PrincipalId, ProjectId, Scope, SessionBinding, SpaceId,
    memory::*,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Membership {
    Active {
        project: ProjectId,
        project_access: Access,
        organization_access: Access,
    },
    Revoked,
}

impl Membership {
    fn valid_for(&self, principal: &PrincipalId) -> bool {
        principal.is_member()
            && !matches!(self, Self::Active { project, .. } if project.is_reserved())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Organization {
    pub format: u32,
    pub organization: OrganizationId,
    pub owner: PrincipalId,
    pub revision: u64,
    pub members: BTreeMap<PrincipalId, Membership>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spaces: BTreeMap<SpaceId, Space>,
    /// The display name each member chose for themselves. A member without one
    /// is shown by principal ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<PrincipalId, String>,
}

/// The longest display name, in characters.
pub const NAME_CHARS: usize = 64;

/// A shared space, like a chat channel for research: its own name, goal, members
/// and notes, owned by the organization rather than by any member. Contributors
/// send turns and decide on shared work; viewers read. It reads only its own
/// account, never a member's.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Space {
    pub name: String,
    pub goal: String,
    pub owner: PrincipalId,
    pub account: AccountId,
    pub state: SpaceState,
    pub members: BTreeMap<PrincipalId, SpaceRole>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceRole {
    Contributor,
    Viewer,
}

/// An archived space keeps its history readable to members and runs nothing. A
/// deleted space keeps only this tombstone, so its ID is never reused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceState {
    Open,
    Archived,
    Deleted,
}

impl Organization {
    pub fn new(owner: &Scope) -> Self {
        Self {
            format: 1,
            organization: owner.organization().clone(),
            owner: owner.principal().clone(),
            revision: 0,
            members: BTreeMap::from([(
                owner.principal().clone(),
                Membership::Active {
                    project: owner.project().clone(),
                    project_access: Access::Write,
                    organization_access: Access::Write,
                },
            )]),
            spaces: BTreeMap::new(),
            names: BTreeMap::new(),
        }
    }

    /// Sets an active member's own display name. An empty name removes it.
    pub fn set_name(&mut self, actor: &PrincipalId, name: &str) -> Result<(), Error> {
        self.access(actor)?;
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.chars().count() > NAME_CHARS || name.chars().any(char::is_control) {
            return Err(Error::InvalidInput(format!(
                "a name is at most {NAME_CHARS} characters"
            )));
        }
        if name.is_empty() {
            self.names.remove(actor);
        } else {
            self.names.insert(actor.clone(), name);
        }
        Ok(())
    }

    /// Display names of active members, for showing people to each other.
    pub fn active_names(&self) -> BTreeMap<&PrincipalId, &String> {
        self.names
            .iter()
            .filter(|(principal, _)| self.access(principal).is_ok())
            .collect()
    }

    pub fn access(&self, principal: &PrincipalId) -> Result<MemoryAccess, Error> {
        match self.members.get(principal) {
            Some(Membership::Active {
                project,
                project_access,
                organization_access,
            }) => Ok(MemoryAccess::personal(Scope::new(
                self.organization.clone(),
                principal.clone(),
                project.clone(),
            ))
            .with_project(*project_access)
            .with_organization(*organization_access)),
            _ => Err(Error::AccessDenied),
        }
    }

    /// Authorizes a member's scope or an open space's scope. A space session reads
    /// organization memory and the space's own notes, never any personal memory.
    pub fn authorize_scope(&self, scope: &Scope) -> Result<MemoryAccess, Error> {
        if let Some((_, space)) = self.space_of(scope) {
            if space.state != SpaceState::Open {
                return Err(Error::AccessDenied);
            }
            return Ok(MemoryAccess::shared(scope.clone())
                .with_project(Access::Read)
                .with_organization(Access::Read));
        }
        let access = self.access(scope.principal())?;
        if access.scope() != scope {
            return Err(Error::AccessDenied);
        }
        Ok(access)
    }

    /// Authorizes a session binding: its scope, and for a space session, the
    /// space's own account.
    pub fn authorize_session(&self, binding: &SessionBinding) -> Result<MemoryAccess, Error> {
        let scope = binding.context().scope();
        let access = self.authorize_scope(scope)?;
        if let Some((_, space)) = self.space_of(scope)
            && binding.context().read_account() != &space.account
        {
            return Err(Error::AccessDenied);
        }
        binding.authorize(scope)?;
        Ok(access)
    }

    /// The space a scope belongs to, if the scope is a space's.
    pub fn space_of(&self, scope: &Scope) -> Option<(&SpaceId, &Space)> {
        if scope.organization() != &self.organization {
            return None;
        }
        self.spaces.get_key_value(scope.space_id()?)
    }

    /// A member's role in the space that owns `scope`. Archived spaces keep their
    /// members, so history stays readable; deleted spaces have none.
    pub fn space_member(&self, scope: &Scope, principal: &PrincipalId) -> Result<SpaceRole, Error> {
        let (_, space) = self.space_of(scope).ok_or(Error::AccessDenied)?;
        match (self.members.get(principal), space.members.get(principal)) {
            (Some(Membership::Active { .. }), Some(role)) if space.state != SpaceState::Deleted => {
                Ok(*role)
            }
            _ => Err(Error::AccessDenied),
        }
    }

    /// Checks that `principal` may send turns to and decide on the work of the
    /// open space that owns `scope`.
    pub fn space_contributor(&self, scope: &Scope, principal: &PrincipalId) -> Result<(), Error> {
        let (_, space) = self.space_of(scope).ok_or(Error::AccessDenied)?;
        if space.state != SpaceState::Open
            || self.space_member(scope, principal)? != SpaceRole::Contributor
        {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }

    /// Memory access for a contributor reviewing the space's proposals: write to
    /// the space's notes, and to organization memory only under their own grant.
    pub fn space_reviewer(
        &self,
        scope: &Scope,
        principal: &PrincipalId,
    ) -> Result<MemoryAccess, Error> {
        self.space_contributor(scope, principal)?;
        let Some(Membership::Active {
            organization_access,
            ..
        }) = self.members.get(principal)
        else {
            return Err(Error::AccessDenied);
        };
        Ok(MemoryAccess::shared(scope.clone())
            .with_project(Access::Write)
            .with_organization(*organization_access))
    }

    /// Spaces a member belongs to, open or archived, with their scopes.
    pub fn member_spaces(&self, principal: &PrincipalId) -> Vec<(Scope, &Space)> {
        self.spaces
            .iter()
            .map(|(id, space)| (Scope::space(self.organization.clone(), id), space))
            .filter(|(scope, _)| self.space_member(scope, principal).is_ok())
            .collect()
    }

    /// Creates an open space owned by `actor`, who becomes its first contributor.
    /// Any active member can. A space ID never reuses a member or project ID.
    pub fn create_space(
        &mut self,
        actor: &PrincipalId,
        id: SpaceId,
        name: String,
        goal: String,
        account: AccountId,
    ) -> Result<Scope, Error> {
        self.access(actor)?;
        if name.trim().is_empty() {
            return Err(Error::InvalidInput("a space needs a name".into()));
        }
        if self.spaces.contains_key(&id)
            || self.members.iter().any(|(principal, membership)| {
                principal.as_str() == id.as_str()
                    || matches!(membership, Membership::Active { project, .. } if project.as_str() == id.as_str())
            })
        {
            return Err(Error::InvalidInput("space ID is already in use".into()));
        }
        let scope = Scope::space(self.organization.clone(), &id);
        self.spaces.insert(
            id,
            Space {
                name,
                goal,
                owner: actor.clone(),
                account,
                state: SpaceState::Open,
                members: BTreeMap::from([(actor.clone(), SpaceRole::Contributor)]),
            },
        );
        Ok(scope)
    }

    fn manage_space(&mut self, actor: &PrincipalId, id: &SpaceId) -> Result<&mut Space, Error> {
        self.access(actor)?;
        let owner = self.owner.clone();
        let space = self.spaces.get_mut(id).ok_or(Error::NotFound)?;
        if space.state == SpaceState::Deleted {
            return Err(Error::NotFound);
        }
        if actor != &space.owner && actor != &owner {
            return Err(Error::AccessDenied);
        }
        Ok(space)
    }

    /// Adds, changes or removes a member of an open space. The space's owner or
    /// the organization owner can; the space owner stays a contributor.
    pub fn set_space_member(
        &mut self,
        actor: &PrincipalId,
        id: &SpaceId,
        principal: PrincipalId,
        role: Option<SpaceRole>,
    ) -> Result<(), Error> {
        let active = matches!(
            self.members.get(&principal),
            Some(Membership::Active { .. })
        );
        let space = self.manage_space(actor, id)?;
        if space.state != SpaceState::Open || principal == space.owner {
            return Err(Error::AccessDenied);
        }
        match role {
            Some(role) if active => {
                space.members.insert(principal, role);
            }
            Some(_) => {
                return Err(Error::InvalidInput(
                    "only active members can join a space".into(),
                ));
            }
            None => {
                space.members.remove(&principal);
            }
        }
        Ok(())
    }

    /// Archives or reopens a space.
    pub fn archive_space(
        &mut self,
        actor: &PrincipalId,
        id: &SpaceId,
        archived: bool,
    ) -> Result<(), Error> {
        let space = self.manage_space(actor, id)?;
        space.state = if archived {
            SpaceState::Archived
        } else {
            SpaceState::Open
        };
        Ok(())
    }

    /// Deletes a space, leaving a tombstone without members. Save the directory,
    /// then remove the space's stored work with `spaces::purge`.
    pub fn delete_space(&mut self, actor: &PrincipalId, id: &SpaceId) -> Result<Scope, Error> {
        let space = self.manage_space(actor, id)?;
        space.state = SpaceState::Deleted;
        space.name.clear();
        space.goal.clear();
        space.members.clear();
        Ok(Scope::space(self.organization.clone(), id))
    }

    pub fn set_member(
        &mut self,
        actor: &PrincipalId,
        principal: PrincipalId,
        membership: Membership,
    ) -> Result<(), Error> {
        self.access(actor)?;
        if actor != &self.owner || principal == self.owner {
            return Err(Error::AccessDenied);
        }
        if !membership.valid_for(&principal) {
            return Err(Error::InvalidInput(
                "space namespace cannot identify a member or private project".into(),
            ));
        }
        if self.spaces.keys().any(|id| {
            id.as_str() == principal.as_str()
                || matches!(&membership, Membership::Active { project, .. } if project.as_str() == id.as_str())
        }) {
            return Err(Error::InvalidInput("principal or project ID names a space".into()));
        }
        self.members.insert(principal, membership);
        Ok(())
    }
}
