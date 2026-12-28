//! Organization roles stored as data.
//!
//! A role is a named set of operating instructions. Each save creates a new
//! immutable revision; sessions and tasks pin one exact revision through their
//! context revision (`role2.<revision>.<id>`), so editing a role never changes
//! work that already started.
use crate::{Error, OrganizationId, PrincipalId, Revision, RoleId, organization::Organization};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, sync::Arc};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_roles (organization TEXT NOT NULL, role TEXT NOT NULL, revision INTEGER NOT NULL, record TEXT NOT NULL, PRIMARY KEY(organization, role, revision))";
const PUBLISH: &str = "INSERT INTO org_roles (organization, role, revision, record) SELECT $1, $2, CAST($3 AS INTEGER), $4 WHERE COALESCE((SELECT MAX(revision) FROM org_roles WHERE organization = $1 AND role = $2), 0) = CAST($3 AS INTEGER) - 1 ON CONFLICT DO NOTHING RETURNING revision";
const READ: &str = "SELECT record FROM org_roles WHERE organization = $1 AND role = $2 AND revision = CAST($3 AS INTEGER)";
const LATEST: &str = "SELECT record FROM org_roles WHERE organization = $1 AND role = $2 ORDER BY revision DESC LIMIT 1";
const LIST: &str = "SELECT r.record FROM org_roles r WHERE r.organization = $1 AND r.revision = (SELECT MAX(revision) FROM org_roles l WHERE l.organization = r.organization AND l.role = r.role) ORDER BY r.role";
const PIN_PREFIX: &str = "role2.";
const ORIGINAL_PIN_PREFIX: &str = "role.";
const NAME_BYTES: usize = 120;

/// One immutable revision of a role.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleRevision {
    pub format: u32,
    pub organization: OrganizationId,
    pub id: RoleId,
    pub revision: u64,
    pub name: String,
    pub instructions: String,
    pub author: PrincipalId,
    pub at_ms: i64,
}

impl RoleRevision {
    /// The context revision that pins a session or task to this exact role revision.
    pub fn pin(&self) -> Result<Revision, Error> {
        Revision::new(format!(
            "{PIN_PREFIX}{}.{}",
            self.revision,
            self.id.as_str()
        ))
    }
}

/// Parses a context revision created by [`RoleRevision::pin`].
pub fn parse_pin(revision: &Revision) -> Option<(RoleId, u64)> {
    let value = revision.as_str();
    let (number, id) = value
        .strip_prefix(PIN_PREFIX)
        .or_else(|| value.strip_prefix(ORIGINAL_PIN_PREFIX))?
        .split_once('.')?;
    let parsed: u64 = number.parse().ok()?;
    if parsed == 0 || i64::try_from(parsed).is_err() || parsed.to_string() != number {
        return None;
    }
    Some((RoleId::new(id).ok()?, parsed))
}

/// A requested role change. `expected` is `None` to create the role, or the
/// current revision to replace it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleDraft {
    pub id: RoleId,
    pub expected: Option<u64>,
    pub name: String,
    pub instructions: String,
}

#[derive(Clone)]
pub struct RoleStore {
    sql: Arc<dyn Sql + Send + Sync>,
    organization: OrganizationId,
    max_bytes: NonZeroUsize,
}

impl RoleStore {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        organization: OrganizationId,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "roles.schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self {
            sql,
            organization,
            max_bytes,
        })
    }

    /// The latest revision of every role, ordered by ID.
    pub async fn list(&self) -> Result<Vec<RoleRevision>, Error> {
        let organization = self.organization.as_str();
        let rows = self.query("roles.list", LIST, vec![organization]).await?;
        let roles = rows
            .iter()
            .map(|record| self.decode(record))
            .collect::<Result<Vec<_>, _>>()?;
        let required = serde_json::to_vec(&roles)?.len();
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            });
        }
        Ok(roles)
    }

    /// One revision of a role, or its latest revision when `revision` is `None`.
    pub async fn read(&self, id: &RoleId, revision: Option<u64>) -> Result<RoleRevision, Error> {
        let organization = self.organization.as_str();
        let role = id.as_str();
        let rows = match revision {
            Some(revision) => {
                let revision = revision.to_string();
                self.query("roles.read", READ, vec![organization, role, &revision])
                    .await?
            }
            None => {
                self.query("roles.latest", LATEST, vec![organization, role])
                    .await?
            }
        };
        let record = self.decode(rows.first().ok_or(Error::NotFound)?)?;
        if &record.id != id || revision.is_some_and(|revision| revision != record.revision) {
            return Err(Error::InvalidRecord);
        }
        Ok(record)
    }

    /// Saves a new revision. Only the organization owner can publish roles.
    pub async fn publish(
        &self,
        organization: &Organization,
        actor: &PrincipalId,
        draft: RoleDraft,
        at_ms: i64,
    ) -> Result<RoleRevision, Error> {
        organization.access(actor)?;
        if organization.organization != self.organization || actor != &organization.owner {
            return Err(Error::AccessDenied);
        }
        if draft.expected == Some(0) {
            return Err(Error::InvalidInput(
                "use null to create a role or its exact current revision to replace it".into(),
            ));
        }
        if at_ms < 0 {
            return Err(Error::InvalidInput("negative host time".into()));
        }
        let name = draft.name.trim();
        if name.is_empty() || name.len() > NAME_BYTES || name.contains('\n') {
            return Err(Error::InvalidInput(format!(
                "role name must be one nonempty line of at most {NAME_BYTES} bytes"
            )));
        }
        if draft.instructions.trim().is_empty() {
            return Err(Error::InvalidInput(
                "role instructions cannot be empty".into(),
            ));
        }
        let record = RoleRevision {
            format: 1,
            organization: self.organization.clone(),
            id: draft.id,
            revision: draft
                .expected
                .unwrap_or(0)
                .checked_add(1)
                .filter(|revision| i64::try_from(*revision).is_ok())
                .ok_or(Error::RevisionConflict)?,
            name: name.to_owned(),
            instructions: draft.instructions,
            author: actor.clone(),
            at_ms,
        };
        record.pin()?;
        let encoded = serde_json::to_string(&record)?;
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let organization = self.organization.as_str();
        let role = record.id.as_str();
        let revision = record.revision.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Write,
                "roles.publish",
                &[SqlStatement {
                    sql: PUBLISH,
                    params: vec![organization, role, &revision, &encoded],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::RevisionConflict);
        }
        Ok(record)
    }

    async fn query(
        &self,
        name: &'static str,
        sql: &'static str,
        params: Vec<&str>,
    ) -> Result<Vec<String>, Error> {
        let rows = self
            .sql
            .run(SqlAccess::Read, name, &[SqlStatement { sql, params }])
            .await?;
        rows.first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                row.first()
                    .and_then(Option::clone)
                    .ok_or(Error::InvalidRecord)
            })
            .collect()
    }

    fn decode(&self, encoded: &str) -> Result<RoleRevision, Error> {
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let record: RoleRevision = serde_json::from_str(encoded)?;
        if record.format != 1
            || record.organization != self.organization
            || record.revision == 0
            || i64::try_from(record.revision).is_err()
            || record.at_ms < 0
        {
            return Err(Error::InvalidRecord);
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_round_trip_and_reject_lookalikes() {
        let pin = Revision::new("role.12.business-development").unwrap();
        assert_eq!(
            parse_pin(&pin),
            Some((RoleId::new("business-development").unwrap(), 12))
        );
        assert_eq!(
            parse_pin(&Revision::new("role.3.ops.v2").unwrap()),
            Some((RoleId::new("ops.v2").unwrap(), 3))
        );
        for other in [
            "host-v1",
            "task-v1",
            "role2.0.x",
            "role2.01.x",
            "role3.1.x",
            "role.0.x",
            "role.01.x",
            "role.1.",
            "role.x.y",
        ] {
            assert_eq!(parse_pin(&Revision::new(other).unwrap()), None, "{other}");
        }
    }
}
