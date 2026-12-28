pub(super) mod guidance;
mod preview;
mod related;
use super::*;
use crate::{Error, MemoryId};
use nanocode_durability_core::{Sql, SqlAccess, SqlDialect, SqlRow, SqlStatement};
pub use related::{RelatedEntry, RelatedPage};
use std::sync::Arc;

const NOTES: &str = "CREATE TABLE IF NOT EXISTS org_memory (space TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, state TEXT NOT NULL, search_text TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY (space,id))";
const RECEIPTS: &str = "CREATE TABLE IF NOT EXISTS org_memory_receipts (space TEXT NOT NULL, request TEXT NOT NULL, digest TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, PRIMARY KEY(space,request))";
const CITATIONS: &str = "CREATE TABLE IF NOT EXISTS org_memory_citations (space TEXT NOT NULL, source TEXT NOT NULL, first_byte BIGINT NOT NULL, past_byte BIGINT NOT NULL, request TEXT NOT NULL, PRIMARY KEY(space,source,request))";
const CITE: &str = "INSERT INTO org_memory_citations (space,request,source,first_byte,past_byte) SELECT $1,$2,$3,CAST($4 AS BIGINT),CAST($5 AS BIGINT) FROM org_memory_receipts WHERE space=$1 AND request=$2 AND digest=$6 ON CONFLICT DO NOTHING";
const CLAIM: &str = "INSERT INTO org_memory_receipts (space,request,digest,id,revision) SELECT $1,$2,$3,$4,$5 WHERE (($6 = '0' AND NOT EXISTS (SELECT 1 FROM org_memory WHERE space = $1 AND id = $4)) OR EXISTS (SELECT 1 FROM org_memory WHERE space = $1 AND id = $4 AND revision = $6)) ON CONFLICT(space,request) DO NOTHING";
const LOCK_REVIEW: &str = "SELECT 'locked' FROM pg_advisory_xact_lock(hashtextextended($1::text,hashtextextended($2::text,0)))";
const CLAIM_REVIEW: [&str; 2] = [
    "WITH a(space,request,digest,id,revision,search,record) AS (VALUES ($1,$2,$3,$4,$5,$6,$7))
     INSERT INTO org_memory_receipts (space,request,digest,id,revision)
     SELECT space,request,digest,id,revision FROM a WHERE NOT EXISTS (
       SELECT 1 FROM org_memory_citations c
       JOIN org_memory_receipts r ON r.space=c.space AND r.request=c.request
       JOIN org_memory n ON n.space=c.space AND n.id=r.id
       WHERE c.space=a.space AND c.source=$8
         AND c.past_byte > CAST($9 AS BIGINT) AND c.first_byte < CAST($10 AS BIGINT)
         AND (n.state <> 'active' OR n.revision <> r.revision OR lower(json_extract(n.record,'$.state.note.title')) = lower(json_extract(a.record,'$.state.note.title'))))
       AND NOT EXISTS (
       SELECT 1 FROM org_memory n WHERE n.space=a.space AND (n.id=a.id OR (
         n.state='active' AND n.search_text=a.search AND
         json_extract(n.record,'$.state.note.kind','$.state.note.title','$.state.note.summary','$.state.note.document') =
         json_extract(a.record,'$.state.note.kind','$.state.note.title','$.state.note.summary','$.state.note.document'))))
     ON CONFLICT(space,request) DO NOTHING",
    "WITH a(space,request,digest,id,revision,search,record) AS (VALUES ($1,$2,$3,$4,$5,$6,$7))
     INSERT INTO org_memory_receipts (space,request,digest,id,revision)
     SELECT space,request,digest,id,revision FROM a WHERE NOT EXISTS (
       SELECT 1 FROM org_memory_citations c
       JOIN org_memory_receipts r ON r.space=c.space AND r.request=c.request
       JOIN org_memory n ON n.space=c.space AND n.id=r.id
       WHERE c.space=a.space AND c.source=$8
         AND c.past_byte > CAST($9 AS BIGINT) AND c.first_byte < CAST($10 AS BIGINT)
         AND (n.state <> 'active' OR n.revision <> r.revision OR lower(n.record::jsonb #>> '{state,note,title}') = lower(a.record::jsonb #>> '{state,note,title}')))
       AND NOT EXISTS (
       SELECT 1 FROM org_memory n WHERE n.space=a.space AND (n.id=a.id OR (
         n.state='active' AND n.search_text=a.search AND
         (n.record::jsonb #> '{state,note}') - 'provenance' =
         (a.record::jsonb #> '{state,note}') - 'provenance')))
     ON CONFLICT(space,request) DO NOTHING",
];
const COMMIT: &str = "WITH args(space,request,digest,id,revision,base,state,search,record) AS (VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)) INSERT INTO org_memory (space,id,revision,state,search_text,record) SELECT space,id,revision,state,search,record FROM args WHERE EXISTS (SELECT 1 FROM org_memory_receipts r WHERE r.space = args.space AND r.request = args.request AND r.digest = args.digest AND r.id = args.id AND r.revision = args.revision) AND ((base = '0' AND NOT EXISTS (SELECT 1 FROM org_memory n WHERE n.space = args.space AND n.id = args.id)) OR EXISTS (SELECT 1 FROM org_memory n WHERE n.space = args.space AND n.id = args.id AND n.revision = args.base)) ON CONFLICT(space,id) DO UPDATE SET revision = excluded.revision, state = excluded.state, search_text = excluded.search_text, record = excluded.record WHERE org_memory.revision = (SELECT base FROM args)";
const RECEIPT: &str =
    "SELECT digest,id,revision FROM org_memory_receipts WHERE space = $1 AND request = $2";
const READ: &str = "SELECT record FROM org_memory WHERE space = $1 AND id = $2";
const PREFERENCES: [&str; 2] = [
    "SELECT record FROM org_memory WHERE space = $1 AND state = 'active' AND json_extract(record, '$.state.note.kind') = 'preference' ORDER BY id",
    r#"SELECT record FROM org_memory WHERE space = $1 AND state = 'active' AND record::jsonb #>> '{state,note,kind}' = 'preference' ORDER BY id COLLATE "C""#,
];
const BY_EDIT: [&str; 2] = [
    "CREATE INDEX IF NOT EXISTS org_memory_edits ON org_memory(space,json_extract(record,'$.modified_at_ms') DESC,id) WHERE state = 'active' AND revision <> '1'",
    r#"CREATE INDEX IF NOT EXISTS org_memory_edits ON org_memory(space,((record::jsonb->>'modified_at_ms')::bigint) DESC,id COLLATE "C") WHERE state = 'active' AND revision <> '1'"#,
];
const SEARCH: [&str; 2] = [
    "SELECT id, revision, CASE WHEN json_type(record,'$.state.note.document') = 'text' THEN json_replace(record,'$.state.note.document','') END
     FROM org_memory WHERE space = $1 AND state = 'active' AND id > $2 AND LOWER(search_text) LIKE LOWER($3) ESCAPE '!' ORDER BY id LIMIT CAST($4 AS INTEGER)",
    r#"SELECT id, revision, CASE WHEN jsonb_typeof(record::jsonb #> '{state,note,document}') = 'string' THEN jsonb_set(record::jsonb,'{state,note,document}','""'::jsonb)::text END
     FROM org_memory WHERE space = $1 AND state = 'active' AND id COLLATE "C" > $2 AND LOWER(search_text) LIKE LOWER($3) ESCAPE '!' ORDER BY id COLLATE "C" LIMIT $4::text::bigint"#,
];
const EDIT: [&str; 2] = [
    "SELECT id, revision, CASE WHEN json_type(record,'$.state.note.document') = 'text' THEN json_replace(record,'$.state.note.document','') END
     FROM org_memory WHERE space = $1 AND state = 'active' AND revision <> '1' AND id > $2
     ORDER BY json_extract(record,'$.modified_at_ms') DESC,id LIMIT 1",
    r#"SELECT id, revision, CASE WHEN jsonb_typeof(record::jsonb #> '{state,note,document}') = 'string' THEN jsonb_set(record::jsonb,'{state,note,document}','""'::jsonb)::text END
     FROM org_memory WHERE space = $1 AND state = 'active' AND revision <> '1' AND id COLLATE "C" > $2
     ORDER BY (record::jsonb->>'modified_at_ms')::bigint DESC,id COLLATE "C" LIMIT 1"#,
];

#[derive(Clone)]
pub struct MemoryStore {
    sql: Arc<dyn Sql + Send + Sync>,
}

impl MemoryStore {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        crate::migration::apply(sql.as_ref()).await?;
        sql.run(
            SqlAccess::Schema,
            "memory.schema",
            &[
                SqlStatement {
                    sql: NOTES,
                    params: vec![],
                },
                SqlStatement {
                    sql: sql.dialect().pick(&BY_EDIT),
                    params: vec![],
                },
                SqlStatement {
                    sql: related::TERMS,
                    params: vec![],
                },
                SqlStatement {
                    sql: related::BY_TERM,
                    params: vec![],
                },
                SqlStatement {
                    sql: guidance::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: RECEIPTS,
                    params: vec![],
                },
                SqlStatement {
                    sql: CITATIONS,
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
        let space = MemoryScope::personal(self.access.scope());
        self.access.check(&space, false)?;
        let key = serde_json::to_string(&space)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.preferences",
                &[SqlStatement {
                    sql: self.store.sql.dialect().pick(&PREFERENCES),
                    params: vec![&key],
                }],
            )
            .await?;
        let mut records = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let record = decode(text(row, 0)?, &space)?;
            if record.note()?.kind != MemoryKind::Preference {
                return Err(Error::InvalidRecord);
            }
            records.push(record);
            check_bytes(&records, max_bytes)?;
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
        Box::pin(self.commit_note(mutation, None, None)).await
    }

    pub async fn commit_cited(
        &self,
        mutation: &MemoryMutation,
        source: &str,
        span: std::ops::Range<usize>,
    ) -> Result<MemoryReceipt, Error> {
        if source.is_empty() || span.is_empty() {
            return Err(Error::InvalidRecord);
        }
        self.commit_note(mutation, None, Some((source, span))).await
    }

    async fn commit_note(
        &self,
        mutation: &MemoryMutation,
        marker: Option<&guidance::Marker>,
        citation: Option<(&str, std::ops::Range<usize>)>,
    ) -> Result<MemoryReceipt, Error> {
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
        let postings = related::postings(&search, &mutation.replacement)?;
        let mut statements = Vec::new();
        let dialect = self.store.sql.dialect();
        let (source, span) = citation.unwrap_or(("", 0..0));
        let first = span.start.to_string();
        let past = span.end.to_string();
        let claim = if marker.is_none()
            && mutation.expected.is_none()
            && matches!(&mutation.replacement, NoteState::Active { note } if match &note.provenance {
                Provenance::MemberReview { .. } => true,
                Provenance::Inference { sources, .. } => sources.iter().any(|s| s.reference.starts_with("message:") || s.reference.starts_with("connection:")),
                _ => false,
            }) {
            if dialect == SqlDialect::Postgres {
                statements.push(SqlStatement {
                    sql: LOCK_REVIEW,
                    params: vec![&space, &search],
                });
                statements.push(SqlStatement {
                    sql: LOCK_REVIEW,
                    params: vec![&space, source],
                });
            }
            SqlStatement {
                sql: dialect.pick(&CLAIM_REVIEW),
                params: vec![
                    &space,
                    mutation.request.as_str(),
                    &digest,
                    mutation.id.as_str(),
                    &next,
                    &search,
                    &encoded,
                    source,
                    &first,
                    &past,
                ],
            }
        } else {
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
            }
        };
        statements.extend([
            claim,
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
                sql: related::REMOVE,
                params: vec![&space, mutation.id.as_str()],
            },
            SqlStatement {
                sql: self.store.sql.dialect().pick(&related::INSERT),
                params: vec![&space, mutation.id.as_str(), &next, &encoded, &postings],
            },
        ]);
        if !source.is_empty() {
            statements.push(SqlStatement {
                sql: CITE,
                params: vec![
                    &space,
                    mutation.request.as_str(),
                    source,
                    &first,
                    &past,
                    &digest,
                ],
            });
        }
        if let Some(marker) = marker {
            statements.push(SqlStatement {
                sql: guidance::ACCEPT,
                params: vec![
                    &space,
                    mutation.id.as_str(),
                    &next,
                    &encoded,
                    marker.pack.as_str(),
                    &marker.source,
                    &marker.review,
                    mutation.request.as_str(),
                    &digest,
                ],
            });
        } else if matches!(mutation.replacement, NoteState::Forgotten)
            && matches!(mutation.space, MemoryScope::Organization { .. })
        {
            statements.push(SqlStatement {
                sql: guidance::WITHDRAW,
                params: vec![&space, mutation.id.as_str(), &next],
            });
        }
        statements.push(SqlStatement {
            sql: RECEIPT,
            params: vec![&space, mutation.request.as_str()],
        });
        let rows = self
            .store
            .sql
            .transaction("memory.commit", &statements)
            .await?;
        let receipt = rows
            .last()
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
        let Some(receipt) = self.receipt_for(&mutation.space, &mutation.request).await? else {
            return Ok(None);
        };
        if receipt != mutation.receipt()? {
            return Err(Error::RequestConflict);
        }
        Ok(Some(receipt))
    }

    pub async fn receipt_for(
        &self,
        audience: &MemoryScope,
        request: &crate::RequestId,
    ) -> Result<Option<MemoryReceipt>, Error> {
        self.access.check(audience, false)?;
        let space = serde_json::to_string(audience)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.receipt",
                &[SqlStatement {
                    sql: RECEIPT,
                    params: vec![&space, request.as_str()],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(None);
        };
        Ok(Some(MemoryReceipt {
            space: audience.clone(),
            request: request.clone(),
            mutation_digest: text(row, 0)?.to_owned(),
            id: MemoryId::new(text(row, 1)?)?,
            revision: NoteRevision::new(text(row, 2)?.parse().map_err(|_| Error::InvalidRecord)?)?,
        }))
    }

    pub async fn read(&self, space: &MemoryScope, id: &MemoryId) -> Result<MemoryRecord, Error> {
        let record = self.inspect(space, id).await?;
        record.note()?;
        Ok(record)
    }

    pub async fn inspect(&self, space: &MemoryScope, id: &MemoryId) -> Result<MemoryRecord, Error> {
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
        space: &MemoryScope,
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
                    sql: self.store.sql.dialect().pick(&SEARCH),
                    params: vec![&key, after.map_or("", MemoryId::as_str), &pattern, &count],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut entries = Vec::new();
        for row in rows.iter().take(limits.page_items.get() as usize) {
            entries.push(entry(row, space, after)?);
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

    pub(crate) async fn latest_edit_after(
        &self,
        space: &MemoryScope,
        after: &MemoryId,
    ) -> Result<Option<MemoryEntry>, Error> {
        self.access.check(space, false)?;
        let key = serde_json::to_string(space)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "memory.latest_edit",
                &[SqlStatement {
                    sql: self.store.sql.dialect().pick(&EDIT),
                    params: vec![&key, after.as_str()],
                }],
            )
            .await?;
        match rows.first().ok_or(Error::InvalidRecord)?.as_slice() {
            [] => Ok(None),
            [row] => {
                let edit = entry(row, space, Some(after))?;
                if edit.revision.get() == 1 {
                    return Err(Error::InvalidRecord);
                }
                Ok(Some(edit))
            }
            _ => Err(Error::InvalidRecord),
        }
    }
}

fn entry(
    row: &SqlRow,
    space: &MemoryScope,
    after: Option<&MemoryId>,
) -> Result<MemoryEntry, Error> {
    let record = decode(text(row, 2)?, space)?;
    let NoteState::Active { note } = record.state else {
        return Err(Error::InvalidRecord);
    };
    if !note.document.is_empty()
        || record.id.as_str() != text(row, 0)?
        || record.revision.get().to_string() != text(row, 1)?
        || after.is_some_and(|cursor| &record.id <= cursor)
    {
        return Err(Error::InvalidRecord);
    }
    Ok(MemoryEntry {
        id: record.id,
        revision: record.revision,
        title: note.title,
        summary: note.summary,
        kind: note.kind,
        provenance: note.provenance,
        modified_at_ms: record.modified_at_ms,
    })
}

fn text(row: &SqlRow, index: usize) -> Result<&str, Error> {
    row.get(index)
        .and_then(Option::as_deref)
        .ok_or(Error::InvalidRecord)
}

fn decode(encoded: &str, space: &MemoryScope) -> Result<MemoryRecord, Error> {
    let record: MemoryRecord = serde_json::from_str(encoded)?;
    record.validate()?;
    if &record.space != space {
        return Err(Error::InvalidRecord);
    }
    Ok(record)
}
