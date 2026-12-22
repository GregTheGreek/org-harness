use super::*;
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone)]
pub struct Store {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    bytes: NonZeroUsize,
}
impl Store {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(SqlAccess::Schema, "crm.schema", &[
            SqlStatement { sql: "CREATE TABLE IF NOT EXISTS org_crm_runs (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))", params: vec![] },
            SqlStatement { sql: "CREATE TABLE IF NOT EXISTS org_crm_sources (scope TEXT NOT NULL,id TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))", params: vec![] },
            SqlStatement { sql: "CREATE TABLE IF NOT EXISTS org_crm_semantic (scope TEXT NOT NULL,id TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))", params: vec![] },
            SqlStatement { sql: "CREATE TABLE IF NOT EXISTS org_crm_claims (target TEXT PRIMARY KEY,owner TEXT NOT NULL)", params: vec![] },
        ]).await?;
        Ok(Self { sql, scope, bytes })
    }
    pub async fn semantic(&self, id: &RequestId) -> Result<semantic::Receipt, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "crm.semantic",
                &[SqlStatement {
                    sql: "SELECT record FROM org_crm_semantic WHERE scope=$1 AND id=$2",
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let body = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        let receipt: semantic::Receipt = serde_json::from_str(body)?;
        receipt.validate()?;
        if receipt.observation.scope != self.scope || &receipt.observation.scan.request.id != id {
            return Err(Error::InvalidRecord);
        }
        self.budget(&receipt)?;
        Ok(receipt)
    }
    pub async fn save_semantic(
        &self,
        receipt: semantic::Receipt,
    ) -> Result<semantic::Receipt, Error> {
        receipt.validate()?;
        if receipt.observation.scope != self.scope {
            return Err(Error::AccessDenied);
        }
        self.budget(&receipt)?;
        let scope = serde_json::to_string(&self.scope)?;
        let body = serde_json::to_string(&receipt)?;
        let id = &receipt.observation.scan.request.id;
        self.sql.run(SqlAccess::Write,"crm.semantic.save",&[SqlStatement{sql:"INSERT INTO org_crm_semantic (scope,id,record) VALUES ($1,$2,$3) ON CONFLICT(scope,id) DO NOTHING",params:vec![&scope,id.as_str(),&body]}]).await?;
        let saved = self.semantic(id).await?;
        if saved != receipt {
            return Err(Error::RequestConflict);
        }
        Ok(saved)
    }
    pub async fn source(&self, id: &RequestId) -> Result<collection::Receipt, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "crm.source",
                &[SqlStatement {
                    sql: "SELECT record FROM org_crm_sources WHERE scope=$1 AND id=$2",
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let body = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        let receipt: collection::Receipt = serde_json::from_str(body)?;
        if receipt.format != 1 || receipt.scope != self.scope || &receipt.scan.request.id != id {
            return Err(Error::InvalidRecord);
        }
        self.budget(&receipt)?;
        Ok(receipt)
    }
    pub async fn save_source(
        &self,
        receipt: collection::Receipt,
    ) -> Result<collection::Receipt, Error> {
        if receipt.scope != self.scope {
            return Err(Error::AccessDenied);
        }
        self.budget(&receipt)?;
        let scope = serde_json::to_string(&self.scope)?;
        let body = serde_json::to_string(&receipt)?;
        self.sql.run(SqlAccess::Write,"crm.source.save",&[SqlStatement {sql:"INSERT INTO org_crm_sources (scope,id,record) VALUES ($1,$2,$3) ON CONFLICT(scope,id) DO NOTHING",params:vec![&scope,receipt.scan.request.id.as_str(),&body]}]).await?;
        let saved = self.source(&receipt.scan.request.id).await?;
        if saved != receipt {
            return Err(Error::RequestConflict);
        }
        Ok(saved)
    }
    pub async fn sources(
        &self,
        after: &str,
        limit: NonZeroU32,
    ) -> Result<serde_json::Value, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let count = (u64::from(limit.get()) + 1).to_string();
        let rows=self.sql.run(SqlAccess::Read,"crm.sources",&[SqlStatement {sql:"SELECT record,kind,key FROM (SELECT record,'metadata' AS kind,'live:' || id AS key FROM org_crm_sources WHERE scope=$1 UNION ALL SELECT record,'semantic' AS kind,'semantic:' || id AS key FROM org_crm_semantic WHERE scope=$1) WHERE key>$2 ORDER BY key LIMIT CAST($3 AS INTEGER)",params:vec![&scope,after,&count]}]).await?;
        let mut entries = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let body = row
                .first()
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?;
            let kind = row
                .get(1)
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?;
            let key = row
                .get(2)
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?;
            let receipt: collection::Receipt = if kind == "semantic" {
                serde_json::from_str::<semantic::Receipt>(body)?.observation
            } else {
                serde_json::from_str(body)?
            };
            if receipt.scope != self.scope || receipt.format != 1 {
                return Err(Error::InvalidRecord);
            }
            entries.push(serde_json::json!({"key":key,"kind":kind,"id":receipt.scan.request.id,"target":receipt.scan.request.target,"since":receipt.scan.request.since,"until":receipt.scan.request.until,"collected_at_ms":receipt.collected_at_ms}));
        }
        let next = if entries.len() > limit.get() as usize {
            entries.pop();
            entries.last().map(|r| r["key"].clone())
        } else {
            None
        };
        let value = serde_json::json!({"entries":entries,"next":next});
        self.budget(&value)?;
        Ok(value)
    }
    pub async fn read(&self, id: &RequestId) -> Result<Run, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "crm.read",
                &[SqlStatement {
                    sql: "SELECT record FROM org_crm_runs WHERE scope=$1 AND id=$2",
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let body = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        let run: Run = serde_json::from_str(body)?;
        if run.format != 1 || run.scope != self.scope || &run.proposal.id != id {
            return Err(Error::InvalidRecord);
        }
        Ok(run)
    }
    pub async fn list(&self, after: &str, limit: NonZeroU32) -> Result<serde_json::Value, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let count = u64::from(limit.get())
            .checked_add(1)
            .ok_or(Error::InvalidRecord)?
            .to_string();
        let rows = self.sql.run(SqlAccess::Read, "crm.list", &[SqlStatement {
            sql: "SELECT record FROM org_crm_runs WHERE scope=$1 AND id>$2 ORDER BY id LIMIT CAST($3 AS INTEGER)", params: vec![&scope,after,&count],
        }]).await?;
        let mut runs = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let run: Run = serde_json::from_str(
                row.first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?,
            )?;
            runs.push(serde_json::json!({"id":run.proposal.id,"company":run.observation.name,"state":run.state,"revision":run.revision}));
        }
        let next = if runs.len() > limit.get() as usize {
            runs.pop();
            runs.last().map(|r| r["id"].clone())
        } else {
            None
        };
        let value = serde_json::json!({"entries":runs,"next":next});
        self.budget(&value)?;
        Ok(value)
    }
    pub async fn save(&self, mut run: Run, expected: Option<u64>) -> Result<Run, Error> {
        if run.scope != self.scope {
            return Err(Error::AccessDenied);
        }
        let old = expected.unwrap_or(0).to_string();
        run.revision = expected
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::InvalidRecord)?;
        self.budget(&run)?;
        let scope = serde_json::to_string(&self.scope)?;
        let revision = run.revision.to_string();
        let body = serde_json::to_string(&run)?;
        let target = run.target_key()?;
        let owner = digest(&(&self.scope, &run.proposal.id))?;
        let mut statements = Vec::new();
        let claiming = matches!(run.state, State::OutcomeUnknown { .. });
        if claiming {
            statements.push(SqlStatement { sql: "INSERT INTO org_crm_claims (target,owner) SELECT $1,$2 WHERE EXISTS (SELECT 1 FROM org_crm_runs WHERE scope=$3 AND id=$4 AND revision=$5) ON CONFLICT(target) DO NOTHING", params: vec![&target,&owner,&scope,run.proposal.id.as_str(),&old] });
        }
        let save = if claiming {
            "UPDATE org_crm_runs SET revision=$1,record=$2 WHERE scope=$3 AND id=$4 AND revision=$5 AND EXISTS (SELECT 1 FROM org_crm_claims WHERE target=$6 AND owner=$7) RETURNING record"
        } else {
            "INSERT INTO org_crm_runs (scope,id,revision,record) SELECT $1,$2,$3,$4 WHERE $5='0' OR EXISTS (SELECT 1 FROM org_crm_runs WHERE scope=$1 AND id=$2 AND revision=$5) ON CONFLICT(scope,id) DO UPDATE SET revision=excluded.revision,record=excluded.record WHERE org_crm_runs.revision=$5 RETURNING record"
        };
        let mut params: Vec<&str> = if claiming {
            vec![&revision, &body, &scope, run.proposal.id.as_str(), &old]
        } else {
            vec![&scope, run.proposal.id.as_str(), &revision, &body, &old]
        };
        if claiming {
            params.extend([target.as_str(), owner.as_str()]);
        }
        let index = statements.len();
        statements.push(SqlStatement { sql: save, params });
        if matches!(run.state, State::Verified { .. }) {
            statements.push(SqlStatement { sql: "DELETE FROM org_crm_claims WHERE target=$1 AND owner=$2 AND EXISTS (SELECT 1 FROM org_crm_runs WHERE scope=$3 AND id=$4 AND revision=$5 AND record=$6)", params: vec![&target,&owner,&scope,run.proposal.id.as_str(),&revision,&body] });
        }
        let rows = self.sql.transaction("crm.save", &statements).await?;
        if rows.get(index).and_then(|r| r.first()).is_none() {
            return Err(Error::RevisionConflict);
        }
        Ok(run)
    }
    fn budget(&self, value: &impl Serialize) -> Result<(), Error> {
        let required = serde_json::to_vec(value)?.len();
        if required > self.bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.bytes.get(),
            });
        }
        Ok(())
    }
}
