use super::*;
use crate::{Error, MemoryId};
use nanocode_durability_core::{Sql, SqlAccess, SqlRow, SqlStatement};
use std::sync::Arc;

const NOTES: &str = "CREATE TABLE IF NOT EXISTS org_memory (space TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, state TEXT NOT NULL, search_text TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY (space,id))";
const RECEIPTS: &str = "CREATE TABLE IF NOT EXISTS org_memory_receipts (space TEXT NOT NULL, request TEXT NOT NULL, digest TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, PRIMARY KEY(space,request))";
const CLAIM: &str = "INSERT INTO org_memory_receipts (space,request,digest,id,revision) SELECT $1,$2,$3,$4,$5 WHERE (($6 = '0' AND NOT EXISTS (SELECT 1 FROM org_memory WHERE space = $1 AND id = $4)) OR EXISTS (SELECT 1 FROM org_memory WHERE space = $1 AND id = $4 AND revision = $6)) ON CONFLICT(space,request) DO NOTHING";
const COMMIT: &str = "WITH args(space,request,digest,id,revision,base,state,search,record) AS (VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)) INSERT INTO org_memory (space,id,revision,state,search_text,record) SELECT space,id,revision,state,search,record FROM args WHERE EXISTS (SELECT 1 FROM org_memory_receipts r WHERE r.space = args.space AND r.request = args.request AND r.digest = args.digest AND r.id = args.id AND r.revision = args.revision) AND ((base = '0' AND NOT EXISTS (SELECT 1 FROM org_memory n WHERE n.space = args.space AND n.id = args.id)) OR EXISTS (SELECT 1 FROM org_memory n WHERE n.space = args.space AND n.id = args.id AND n.revision = args.base)) ON CONFLICT(space,id) DO UPDATE SET revision = excluded.revision, state = excluded.state, search_text = excluded.search_text, record = excluded.record WHERE org_memory.revision = (SELECT base FROM args)";
const RECEIPT: &str =
    "SELECT digest,id,revision FROM org_memory_receipts WHERE space = $1 AND request = $2";
const READ: &str = "SELECT record FROM org_memory WHERE space = $1 AND id = $2";
const SEARCH: &str = "SELECT record FROM org_memory WHERE space = $1 AND state = 'active' AND id > $2 AND LOWER(search_text) LIKE LOWER($3) ESCAPE '!' ORDER BY id LIMIT CAST($4 AS INTEGER)";

#[derive(Clone)]
pub struct MemoryStore {
    sql: Arc<dyn Sql + Send + Sync>,
}

impl MemoryStore {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "memory.schema",
            &[
                SqlStatement {
                    sql: NOTES,
                    params: vec![],
                },
                SqlStatement {
                    sql: RECEIPTS,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self { sql })
    }
    pub fn scoped(&self, access: MemoryAccess) -> ScopedMemory {
        ScopedMemory {
            store: self.clone(),
            access,
        }
    }
}

#[derive(Clone)]
pub struct ScopedMemory {
    store: MemoryStore,
    access: MemoryAccess,
}

impl ScopedMemory {
    pub async fn preferences(
        &self,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<MemoryRecord>, Error> {
        let space = MemorySpace::personal(self.access.scope());
        self.access.check(&space, false)?;
        let key = serde_json::to_string(&space)?;
        let rows = self.store.sql.run(SqlAccess::Read, "memory.preferences", &[SqlStatement {
            sql: "SELECT record FROM org_memory WHERE space = $1 AND state = 'active' ORDER BY id",
            params: vec![&key],
        }]).await?;
        let mut records = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let record = decode(text(row, 0)?, &space)?;
            if record.note()?.kind == MemoryKind::Preference {
                records.push(record);
                check_bytes(&records, max_bytes)?;
            }
        }
        Ok(records)
    }

    pub fn restrict(&self, current: &MemoryAccess) -> Result<Self, Error> {
        Ok(self.with_access(self.access.intersect(current)?))
    }

    pub(crate) fn with_access(&self, access: MemoryAccess) -> Self {
        self.store.scoped(access)
    }

    pub fn access(&self) -> &MemoryAccess {
        &self.access
    }

    pub async fn commit(&self, mutation: &MemoryMutation) -> Result<MemoryReceipt, Error> {
        self.access.check(&mutation.space, true)?;
        if matches!(mutation.replacement, NoteState::Forgotten) && mutation.expected.is_none() {
            return Err(Error::InvalidInput(
                "forget requires the current revision".into(),
            ));
        }
        let revision = NoteRevision::after(mutation.expected)?;
        let record = MemoryRecord {
            format: 1,
            space: mutation.space.clone(),
            id: mutation.id.clone(),
            revision,
            modified_at_ms: mutation.at_ms,
            state: mutation.replacement.clone(),
        };
        record.validate()?;
        let space = serde_json::to_string(&mutation.space)?;
        let digest = nanocode_digest::blake3(&serde_json::to_vec(mutation)?)
            .to_hex()
            .to_string();
        let base = mutation.expected.map_or(0, NoteRevision::get).to_string();
        let next = revision.get().to_string();
        let encoded = serde_json::to_string(&record)?;
        let (state, search) = match &mutation.replacement {
            NoteState::Active { note } => ("active", format!("{}\n{}", note.title, note.summary)),
            NoteState::Forgotten => ("forgotten", String::new()),
        };
        let rows = self
            .store
            .sql
            .transaction(
                "memory.commit",
                &[
                    SqlStatement {
                        sql: CLAIM,
                        params: vec![
                            &space,
                            mutation.request.as_str(),
                            &digest,
                            mutation.id.as_str(),
                            &next,
                            &base,
                        ],
                    },
                    SqlStatement {
                        sql: COMMIT,
                        params: vec![
                            &space,
                            mutation.request.as_str(),
                            &digest,
                            mutation.id.as_str(),
                            &next,
                            &base,
                            state,
                            &search,
                            &encoded,
                        ],
                    },
                    SqlStatement {
                        sql: RECEIPT,
                        params: vec![&space, mutation.request.as_str()],
                    },
                ],
            )
            .await?;
        let receipt = rows
            .get(2)
            .and_then(|rows| rows.first())
            .ok_or(Error::RevisionConflict)?;
        if text(receipt, 0)? != digest
            || text(receipt, 1)? != mutation.id.as_str()
            || text(receipt, 2)? != next
        {
            return Err(Error::RequestConflict);
        }
        Ok(MemoryReceipt {
            space: mutation.space.clone(),
            id: mutation.id.clone(),
            revision,
            request: mutation.request.clone(),
            mutation_digest: digest,
        })
    }

    pub async fn receipt(&self, mutation: &MemoryMutation) -> Result<Option<MemoryReceipt>, Error> {
        self.access.check(&mutation.space, false)?;
        let space = serde_json::to_string(&mutation.space)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.receipt",
                &[SqlStatement {
                    sql: RECEIPT,
                    params: vec![&space, mutation.request.as_str()],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(None);
        };
        let expected = mutation.receipt()?;
        if text(row, 0)? != expected.mutation_digest
            || text(row, 1)? != expected.id.as_str()
            || text(row, 2)? != expected.revision.get().to_string()
        {
            return Err(Error::RequestConflict);
        }
        Ok(Some(expected))
    }

    pub async fn read(&self, space: &MemorySpace, id: &MemoryId) -> Result<MemoryRecord, Error> {
        let record = self.inspect(space, id).await?;
        record.note()?;
        Ok(record)
    }

    pub async fn inspect(&self, space: &MemorySpace, id: &MemoryId) -> Result<MemoryRecord, Error> {
        self.access.check(space, false)?;
        let key = serde_json::to_string(space)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&key, id.as_str()],
                }],
            )
            .await?;
        let row = rows
            .first()
            .and_then(|rows| rows.first())
            .ok_or(Error::NotFound)?;
        let record = decode(text(row, 0)?, space)?;
        if &record.id != id {
            return Err(Error::InvalidRecord);
        }
        Ok(record)
    }

    pub async fn search(
        &self,
        space: &MemorySpace,
        query: &str,
        after: Option<&MemoryId>,
        limits: MemoryLimits,
    ) -> Result<MemoryPage, Error> {
        self.access.check(space, false)?;
        let key = serde_json::to_string(space)?;
        let count = (u64::from(limits.page_items.get()) + 1).to_string();
        let pattern = format!(
            "%{}%",
            query
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_")
        );
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.search",
                &[SqlStatement {
                    sql: SEARCH,
                    params: vec![&key, after.map_or("", MemoryId::as_str), &pattern, &count],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut entries = Vec::new();
        for row in rows.iter().take(limits.page_items.get() as usize) {
            let record = decode(text(row, 0)?, space)?;
            let note = record.note()?;
            entries.push(MemoryEntry {
                id: record.id.clone(),
                revision: record.revision,
                title: note.title.clone(),
                summary: note.summary.clone(),
                kind: note.kind.clone(),
                provenance: note.provenance.clone(),
                modified_at_ms: record.modified_at_ms,
            });
        }
        let next = if rows.len() > entries.len() {
            entries.last().map(|entry| entry.id.clone())
        } else {
            None
        };
        let page = MemoryPage {
            space: space.clone(),
            entries,
            next,
        };
        check_bytes(&page, limits.result_bytes)?;
        Ok(page)
    }
}

fn text(row: &SqlRow, index: usize) -> Result<&str, Error> {
    row.get(index)
        .and_then(Option::as_deref)
        .ok_or(Error::InvalidRecord)
}

fn decode(encoded: &str, space: &MemorySpace) -> Result<MemoryRecord, Error> {
    let record: MemoryRecord = serde_json::from_str(encoded)?;
    record.validate()?;
    if &record.space != space {
        return Err(Error::InvalidRecord);
    }
    Ok(record)
}
