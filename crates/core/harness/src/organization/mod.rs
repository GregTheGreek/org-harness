mod store;
pub use store::OrganizationStore;

use crate::{Error, OrganizationId, PrincipalId, ProjectId, Scope, memory::*};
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Organization {
    pub format: u32,
    pub organization: OrganizationId,
    pub owner: PrincipalId,
    pub revision: u64,
    pub members: BTreeMap<PrincipalId, Membership>,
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
        }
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

    pub fn authorize_scope(&self, scope: &Scope) -> Result<MemoryAccess, Error> {
        let access = self.access(scope.principal())?;
        if access.scope() != scope {
            return Err(Error::AccessDenied);
        }
        Ok(access)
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
        self.members.insert(principal, membership);
        Ok(())
    }
}
