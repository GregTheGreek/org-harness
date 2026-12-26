mod work;
use super::*;
use crate::{Error, Scope};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{num::NonZeroUsize, sync::Arc};
pub use work::{AttentionResult, WorkCursor, WorkPage};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_directory (scope TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL)";
const READ: &str = "SELECT record FROM org_directory WHERE scope = $1";
const SAVE: &str = "WITH args(scope,base,revision,record) AS (VALUES ($1,$2,$3,$4)) INSERT INTO org_directory (scope,revision,record) SELECT scope,revision,record FROM args WHERE (base = '0' AND NOT EXISTS (SELECT 1 FROM org_directory d WHERE d.scope = args.scope)) OR EXISTS (SELECT 1 FROM org_directory d WHERE d.scope = args.scope AND d.revision = args.base) ON CONFLICT(scope) DO UPDATE SET revision = excluded.revision, record = excluded.record WHERE org_directory.revision = (SELECT base FROM args) RETURNING revision";

#[derive(Clone)]
pub struct OrganizationStore {
    sql: Arc<dyn Sql + Send + Sync>,
    owner: Scope,
    max_bytes: NonZeroUsize,
}

impl OrganizationStore {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        owner: Scope,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "organization.schema",
            &[
                SqlStatement {
                    sql: SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: work::RESULTS,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self {
            sql,
            owner,
            max_bytes,
        })
    }
    pub async fn load(&self) -> Result<Organization, Error> {
        let scope = self.owner.organization().as_str();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "organization.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&scope],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            let state = Organization::new(&self.owner);
            self.validate_owner(&state)?;
            return Ok(state);
        };
        let encoded = row
            .first()
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        let state: Organization = serde_json::from_str(encoded)?;
        if state.format != 1
            || state.organization != *self.owner.organization()
            || state.owner != *self.owner.principal()
        {
            return Err(Error::InvalidRecord);
        }
        self.validate_owner(&state)?;
        Ok(state)
    }
    pub async fn save(&self, state: &Organization) -> Result<Organization, Error> {
        if state.organization != *self.owner.organization()
            || state.owner != *self.owner.principal()
            || state.format != 1
        {
            return Err(Error::AccessDenied);
        }
        self.validate_owner(state)?;
        let mut updated = state.clone();
        updated.revision = state.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        let encoded = serde_json::to_string(&updated)?;
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let scope = self.owner.organization().as_str();
        let base = state.revision.to_string();
        let revision = updated.revision.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Write,
                "organization.save",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![&scope, &base, &revision, &encoded],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::RevisionConflict);
        }
        Ok(updated)
    }
    fn validate_owner(&self, state: &Organization) -> Result<(), Error> {
        let expected = Membership::Active {
            project: self.owner.project().clone(),
            project_access: Access::Write,
            organization_access: Access::Write,
        };
        if state.members.iter().any(|(principal, member)| principal.as_str().starts_with("space:")
            || matches!(member, Membership::Active { project, .. } if project.as_str().starts_with("space:")))
            || state.members.get(self.owner.principal()) != Some(&expected)
            || state.spaces.iter().any(|(id, space)| {
                state.members.iter().any(|(principal, membership)| {
                    principal == &id.principal()
                        || matches!(membership, Membership::Active { project, .. } if project == &id.project())
                }) || (space.state != SpaceState::Deleted
                    && space.members.get(&space.owner) != Some(&SpaceRole::Contributor))
            })
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
}
