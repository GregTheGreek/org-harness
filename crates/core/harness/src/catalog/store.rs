use super::*;
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone)]
pub struct CatalogStore {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    account: AccountId,
    max_bytes: NonZeroUsize,
}
impl CatalogStore {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        account: AccountId,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(SqlAccess::Schema, "catalog.schema", &[SqlStatement { sql: "CREATE TABLE IF NOT EXISTS org_catalog (scope TEXT NOT NULL, account TEXT NOT NULL, revision TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY(scope,account))", params: vec![] }]).await?;
        Ok(Self {
            sql,
            scope,
            account,
            max_bytes,
        })
    }
    pub async fn read(&self) -> Result<Option<CatalogRecord>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "catalog.read",
                &[SqlStatement {
                    sql: "SELECT record FROM org_catalog WHERE scope=$1 AND account=$2",
                    params: vec![&scope, self.account.as_str()],
                }],
            )
            .await?;
        rows.first()
            .ok_or(Error::InvalidRecord)?
            .first()
            .map(|row| {
                let text = row
                    .first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?;
                self.bound(text.len())?;
                let record: CatalogRecord = serde_json::from_str(text)?;
                if record.scope != self.scope || record.account != self.account {
                    return Err(Error::AccessDenied);
                }
                record.pin()?;
                Ok(record)
            })
            .transpose()
    }
    pub async fn replace(
        &self,
        expected: Option<u64>,
        catalog: Catalog,
    ) -> Result<CatalogRecord, Error> {
        catalog.validate()?;
        if expected == Some(0) {
            return Err(Error::InvalidRecord);
        }
        let revision = expected
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::InvalidRecord)?;
        let record = CatalogRecord {
            scope: self.scope.clone(),
            account: self.account.clone(),
            revision,
            catalog,
        };
        let text = serde_json::to_string(&record)?;
        self.bound(text.len())?;
        let scope = serde_json::to_string(&self.scope)?;
        let version = revision.to_string();
        let old = expected.unwrap_or(0).to_string();
        let write = match expected {
            None => SqlStatement {
                sql: "INSERT INTO org_catalog(scope,account,revision,record) VALUES($1,$2,$3,$4) ON CONFLICT(scope,account) DO NOTHING RETURNING record",
                params: vec![&scope, self.account.as_str(), &version, &text],
            },
            Some(_) => SqlStatement {
                sql: "UPDATE org_catalog SET revision=$1,record=$2 WHERE scope=$3 AND account=$4 AND revision=$5 RETURNING record",
                params: vec![&version, &text, &scope, self.account.as_str(), &old],
            },
        };
        let rows = self.sql.transaction("catalog.replace", &[write]).await?;
        if rows.first().ok_or(Error::InvalidRecord)?.len() != 1 {
            return Err(Error::RevisionConflict);
        }
        if self.read().await?.as_ref() != Some(&record) {
            return Err(Error::RevisionConflict);
        }
        Ok(record)
    }
    pub async fn prepare(
        &self,
        context: crate::ContextSnapshot,
        max_bytes: NonZeroUsize,
    ) -> Result<crate::ContextSnapshot, Error> {
        if context.scope() != &self.scope || context.read_account() != &self.account {
            return Err(Error::AccessDenied);
        }
        match self.read().await? {
            Some(record) => context.with_catalog(&record, max_bytes),
            None if context.catalog().is_some() => Err(Error::InvalidRecord),
            None => Ok(context),
        }
    }
    pub async fn check(&self, binding: &SessionBinding) -> Result<Option<CatalogRecord>, Error> {
        binding.authorize(&self.scope)?;
        if binding.context().read_account() != &self.account {
            return Err(Error::AccessDenied);
        }
        let current = self.read().await?;
        match &current {
            Some(record) => record.authorize(binding)?,
            None if binding.context().catalog().is_some() => {
                return Err(Error::InvalidInput(
                    "reviewed catalog is unavailable".into(),
                ));
            }
            None => (),
        }
        Ok(current)
    }
    fn bound(&self, required: usize) -> Result<(), Error> {
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            });
        }
        Ok(())
    }
}
