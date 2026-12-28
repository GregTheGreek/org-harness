use super::*;
use nanocode_durability_core::{SqlAccess, SqlStatement};
use remorse_runtime::{
    catalog::{CatalogRecord, ExecutionProfile},
    evidence::github::Source,
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_attention (scope TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL)";
const COMMIT_REVIEW: &str = "INSERT INTO org_attention(scope,revision,record) VALUES ($1,$2,(SELECT $3 FROM org_attention WHERE scope=$1 AND revision=$4)) ON CONFLICT(scope) DO UPDATE SET revision=CASE WHEN org_attention.revision=$4 THEN excluded.revision END,record=excluded.record RETURNING revision";
const READ: &str = "SELECT record FROM org_attention WHERE scope=$1";
const WRITE: &str = "INSERT INTO org_attention(scope,revision,record) SELECT $1,$2,$3 WHERE $4='0' OR EXISTS (SELECT 1 FROM org_attention WHERE scope=$1 AND revision=$4) ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision,record=excluded.record WHERE org_attention.revision=$4 RETURNING revision";

pub(super) async fn schema(team: &Team) -> Result<()> {
    team.sql
        .run(
            SqlAccess::Schema,
            "attention.schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
    Ok(())
}

pub(super) async fn load<T: serde::de::DeserializeOwned + Default>(
    team: &Team,
    scope: &impl Serialize,
) -> Result<T> {
    let scope = serde_json::to_string(scope)?;
    schema(team).await?;
    let rows = team
        .sql
        .run(
            SqlAccess::Read,
            "attention.read",
            &[SqlStatement {
                sql: READ,
                params: vec![&scope],
            }],
        )
        .await?;
    match rows.first().ok_or(Error::InvalidRecord)?.as_slice() {
        [] => Ok(T::default()),
        [row] => {
            let encoded = row
                .first()
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?;
            if encoded.len() > team.policy.workspace_bytes.get() {
                return Err(Error::InvalidRecord.into());
            }
            Ok(serde_json::from_str(encoded)?)
        }
        _ => Err(Error::InvalidRecord.into()),
    }
}

pub(super) async fn save(
    team: &Team,
    scope: &impl Serialize,
    version: u64,
    state: &impl Serialize,
) -> Result<()> {
    save_review(team, scope, version, state, &Writes::default(), None).await
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    pub(super) id: MemoryId,
    pub(super) revision: NoteRevision,
}

impl Pin {
    pub(super) async fn read(
        &self,
        memory: &ScopedMemory,
        space: &MemorySpace,
    ) -> Result<MemoryRecord> {
        let record = memory.read(space, &self.id).await?;
        if record.revision != self.revision {
            return Err(Error::RevisionConflict.into());
        }
        if !matches!(record.note()?.provenance, Provenance::MemberReview { .. }) {
            return Err(Error::AccessDenied.into());
        }
        Ok(record)
    }

    pub(super) fn guard(&self, space: &MemorySpace, writes: &mut Writes) -> Result<()> {
        writes.notes.insert(
            (serde_json::to_string(space)?, self.id.clone()),
            self.revision.get().to_string(),
        );
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Writes {
    pub append: Option<(String, String)>,
    pub notes: BTreeMap<(String, MemoryId), String>,
    pub drafts: Vec<actions::PendingInsert>,
    pub tasks: Vec<tasks::StagedProposal>,
    pub groups: Vec<tasks::ProposalGroup>,
}

pub(super) async fn save_review(
    team: &Team,
    scope: &impl Serialize,
    version: u64,
    state: &impl Serialize,
    writes: &Writes,
    result: Option<AttentionResult>,
) -> Result<()> {
    let key = serde_json::to_string(scope)?;
    let prior = version
        .checked_sub(1)
        .ok_or(Error::InvalidRecord)?
        .to_string();
    let revision = version.to_string();
    let record = serde_json::to_string(state)?;
    let allowed = team.policy.workspace_bytes.get();
    if record.len() > allowed {
        return Err(Error::BudgetExceeded {
            required: record.len(),
            allowed,
        }
        .into());
    }
    let mut statements = vec![SqlStatement {
        sql: if writes.append.is_none()
            && writes.notes.is_empty()
            && writes.drafts.is_empty()
            && writes.tasks.is_empty()
            && result.is_none()
        {
            WRITE
        } else {
            COMMIT_REVIEW
        },
        params: vec![&key, &revision, &record, &prior],
    }];
    if let Some((name, body)) = &writes.append {
        if body.len() > allowed {
            return Err(Error::BudgetExceeded {
                required: body.len(),
                allowed,
            }
            .into());
        }
        statements.push(SqlStatement {
            sql: "INSERT INTO org_attention(scope,revision,record) VALUES ($1,$2,$3)",
            params: vec![name, &revision, body],
        });
    }
    for ((space, id), expected) in &writes.notes {
        statements.push(SqlStatement {
            sql: "UPDATE org_attention SET revision=(SELECT $1 FROM org_memory WHERE space=$2 AND id=$3 AND revision=$4 AND state='active') WHERE scope=$5",
            params: vec![&revision, space, id.as_str(), expected, &key],
        });
    }
    let receipt = result.map(|r| serde_json::to_string(&r)).transpose()?;
    if let Some(receipt) = &receipt {
        statements.push(SqlStatement {
            sql: "INSERT INTO org_attention_results(scope,revision,record) VALUES ($1,$2,$3)",
            params: vec![&key, &revision, receipt],
        });
    }
    statements.extend(
        writes
            .tasks
            .iter()
            .flat_map(tasks::StagedProposal::statements),
    );
    statements.extend(writes.groups.iter().map(tasks::ProposalGroup::statement));
    statements.extend(
        writes
            .drafts
            .iter()
            .flat_map(actions::PendingInsert::indexed_statements),
    );
    let rows = team.sql.transaction("attention.write", &statements).await?;
    if rows
        .first()
        .and_then(|r| r.first())
        .and_then(|r| r.first())
        .and_then(Option::as_deref)
        != Some(&revision)
    {
        return Err(Error::RevisionConflict.into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub(super) source: Option<Source>,
    pub(super) reader: Option<String>,
    pub(super) execution: ExecutionProfile,
    pub(super) timeout_ms: NonZeroU32,
}

pub(super) fn digest(value: &impl Serialize) -> Result<String> {
    Ok(nanocode_digest::blake3(&serde_json::to_vec(value)?)
        .to_hex()
        .to_string())
}

impl Team {
    pub(super) async fn reviewed_source<'a>(
        &self,
        scope: &Scope,
        host: &'a Host,
    ) -> Result<(&'a Source, CatalogRecord, records::ScopeRecords)> {
        let source = host.source.as_ref().ok_or(Error::AccessDenied)?;
        let (record, records) = self.reviewed_catalog(scope, host).await?;
        source.reviewed(&record)?;
        Ok((source, record, records))
    }
    pub(super) async fn reviewed_catalog(
        &self,
        scope: &Scope,
        host: &Host,
    ) -> Result<(CatalogRecord, records::ScopeRecords)> {
        let record = self
            .catalog(scope)
            .await?
            .read()
            .await?
            .ok_or(Error::NotFound)?;
        if record.catalog.execution != host.execution {
            return Err(Error::AccessDenied.into());
        }
        let records = records::RecordStore::open(
            self.sql.clone(),
            scope.clone(),
            record.account.clone(),
            self.policy.workspace_bytes,
        )
        .await?
        .load()
        .await?;

        Ok((record, records))
    }
}
