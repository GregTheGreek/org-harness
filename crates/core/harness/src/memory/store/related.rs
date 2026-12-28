use super::*;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

pub(super) const TERMS: &str = "CREATE TABLE IF NOT EXISTS org_memory_terms (space TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, term TEXT NOT NULL, PRIMARY KEY(space,id,revision,term))";
pub(super) const BY_TERM: &str =
    "CREATE INDEX IF NOT EXISTS org_memory_lookup ON org_memory_terms(space,term,id,revision)";
pub(super) const REMOVE: &str = "DELETE FROM org_memory_terms WHERE space=$1 AND id=$2 AND revision <> (SELECT revision FROM org_memory WHERE space=$1 AND id=$2)";
pub(super) const INSERT: [&str; 2] = [
    "WITH args AS (SELECT $1 AS space,$2 AS id,$3 AS revision,$4 AS record,$5 AS terms)
     INSERT INTO org_memory_terms(space,id,revision,term)
     SELECT n.space,n.id,n.revision,t.value FROM args CROSS JOIN org_memory n CROSS JOIN json_each(args.terms) t
     WHERE n.space=args.space AND n.id=args.id AND n.revision=args.revision AND n.record=args.record AND n.state='active'
     ON CONFLICT(space,id,revision,term) DO NOTHING",
    r#"INSERT INTO org_memory_terms(space,id,revision,term)
     SELECT n.space,n.id,n.revision,t.value FROM org_memory n CROSS JOIN jsonb_array_elements_text($5::text::jsonb) t
     WHERE n.space=$1 AND n.id=$2 AND n.revision=$3 AND n.record=$4 AND n.state='active'
     ON CONFLICT(space,id,revision,term) DO NOTHING"#,
];

const ANCHOR: &str = "SELECT revision FROM org_memory WHERE space=$1 AND id=$2 AND state='active'";
const RANK: [&str; 2] = [
    "WITH hits AS (
        SELECT t.id,t.revision,count(*) AS score,json_group_array(t.term) AS matched FROM (SELECT $1 AS space) a CROSS JOIN json_each($2) q CROSS JOIN org_memory_terms t ON t.space=a.space AND t.term=q.value
        GROUP BY t.id,t.revision
     ), page AS (
        SELECT h.id,h.revision,h.score,h.matched FROM hits h CROSS JOIN org_memory n ON n.space=$1 AND n.id=h.id AND n.revision=h.revision AND n.state='active'
        WHERE score < CAST($3 AS INTEGER) OR (score = CAST($3 AS INTEGER) AND h.id > $4)
        ORDER BY score DESC,h.id LIMIT CAST($5 AS INTEGER)
     )
     SELECT n.id,n.revision,CASE WHEN json_type(record,'$.state.note.document')='text' THEN json_replace(record,'$.state.note.document','') END,p.matched
     FROM page p CROSS JOIN org_memory n ON n.space=$1 AND n.id=p.id ORDER BY p.score DESC,p.id",
    r#"WITH hits AS (
        SELECT id,revision,count(*) AS score,json_agg(term)::text AS matched FROM org_memory_terms
        WHERE space=$1 AND term IN (SELECT value FROM jsonb_array_elements_text($2::text::jsonb))
        GROUP BY id,revision
     ), page AS (
        SELECT h.id,h.revision,h.score,h.matched FROM hits h JOIN org_memory n ON n.space=$1 AND n.id=h.id AND n.revision=h.revision AND n.state='active'
        WHERE score < $3::text::bigint OR (score = $3::text::bigint AND h.id COLLATE "C" > $4)
        ORDER BY score DESC,h.id COLLATE "C" LIMIT $5::text::bigint
     )
     SELECT n.id,n.revision,CASE WHEN jsonb_typeof(record::jsonb #> '{state,note,document}')='string' THEN jsonb_set(record::jsonb,'{state,note,document}','""'::jsonb)::text END,p.matched
     FROM page p JOIN org_memory n ON n.space=$1 AND n.id=p.id ORDER BY p.score DESC,p.id COLLATE "C""#,
];
const UNINDEXED: [&str; 2] = [
    "WITH args AS (SELECT $1 AS space,$2 AS cursor,$3 AS size,$4 AS mode)
     SELECT id,revision,CASE WHEN json_type(record,'$.state.note.document')='text' THEN json_replace(record,'$.state.note.document','') END,CASE WHEN (SELECT mode FROM args)='p' THEN json_extract(record,'$.state.note.document') ELSE '' END
     FROM org_memory n WHERE space=$1 AND state='active' AND id>$2
       AND NOT EXISTS (SELECT 1 FROM org_memory_terms t WHERE t.space=n.space AND t.id=n.id AND t.revision=n.revision AND ($4='' OR t.term=$4))
     ORDER BY id LIMIT CAST($3 AS INTEGER)",
    r#"SELECT id,revision,CASE WHEN jsonb_typeof(record::jsonb #> '{state,note,document}')='string' THEN jsonb_set(record::jsonb,'{state,note,document}','""'::jsonb)::text END,CASE WHEN $4::text='p' THEN record::jsonb #>> '{state,note,document}' ELSE '' END
     FROM org_memory n WHERE space=$1 AND state='active' AND id COLLATE "C">$2
       AND NOT EXISTS (SELECT 1 FROM org_memory_terms t WHERE t.space=n.space AND t.id=n.id AND t.revision=n.revision AND ($4='' OR t.term=$4))
     ORDER BY id COLLATE "C" LIMIT $3::text::bigint"#,
];

fn words(input: &str) -> BTreeSet<String> {
    input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn digest(s: &str) -> String {
    nanocode_digest::blake3(s.as_bytes()).to_hex().to_string()
}

const PREVIEW: &str = "p";

fn preview_words(document: &str) -> BTreeSet<String> {
    words(&preview::opening(document).0)
}

pub(super) fn postings(input: &str, state: &NoteState) -> Result<String, Error> {
    let mut hashes = vec![];
    if let NoteState::Active { note } = state {
        let metadata = words(input);
        hashes.extend(metadata.iter().map(|word| digest(word)));
        hashes.push(PREVIEW.to_owned());
        hashes.extend(
            metadata
                .union(&preview_words(&note.document))
                .map(|word| format!("{PREVIEW}{}", digest(word))),
        );
    }
    Ok(serde_json::to_string(&hashes)?)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    query: String,
    matches: usize,
    id: MemoryId,
    revision: NoteRevision,
}

#[derive(Serialize)]
pub struct RelatedEntry {
    #[serde(flatten)]
    pub entry: MemoryHint,
    pub matched: Vec<String>,
}

#[derive(Serialize)]
pub struct RelatedPage {
    pub space: MemoryScope,
    pub entries: Vec<RelatedEntry>,
    pub next: Option<String>,
}

impl ScopedMemory {
    pub async fn related(
        &self,
        space: &MemoryScope,
        query: &str,
        after: Option<&str>,
        limits: MemoryLimits,
    ) -> Result<RelatedPage, Error> {
        self.rank(space, query, after, limits, "").await
    }

    pub async fn related_with_preview(
        &self,
        space: &MemoryScope,
        query: &str,
        after: Option<&str>,
        limits: MemoryLimits,
    ) -> Result<RelatedPage, Error> {
        self.rank(space, query, after, limits, PREVIEW).await
    }

    async fn rank(
        &self,
        space: &MemoryScope,
        query: &str,
        after: Option<&str>,
        limits: MemoryLimits,
        prefix: &str,
    ) -> Result<RelatedPage, Error> {
        self.access.check(space, false)?;
        let terms = words(query);
        if terms.is_empty() {
            return Err(Error::InvalidInput("related search requires words".into()));
        }
        let key = serde_json::to_string(space)?;
        let hashes: Vec<_> = terms
            .iter()
            .map(|s| format!("{prefix}{}", digest(s)))
            .collect();
        let encoded = serde_json::to_string(&hashes)?;
        let fingerprint = digest(&format!("{key}\n{encoded}"));
        let cursor = after.map(serde_json::from_str::<Cursor>).transpose()?;
        if let Some(c) = &cursor {
            if c.query != fingerprint || c.matches == 0 || c.matches > terms.len() {
                return Err(Error::InvalidInput(
                    "restart related search for this space and query".into(),
                ));
            }
            let rows = self
                .store
                .sql
                .run(
                    SqlAccess::Read,
                    "memory.anchor",
                    &[SqlStatement {
                        sql: ANCHOR,
                        params: vec![&key, c.id.as_str()],
                    }],
                )
                .await?;
            if !matches!(rows.first().map(Vec::as_slice),Some([row]) if text(row,0)? == c.revision.get().to_string())
            {
                return Err(Error::RevisionConflict);
            }
        }
        let score = cursor.as_ref().map_or(terms.len(), |c| c.matches);
        let id = cursor.as_ref().map_or("", |c| c.id.as_str());
        let maximum = limits.page_items.get() as usize;
        let count = (u64::from(limits.page_items.get()) + 1).to_string();
        let sql = &self.store.sql;
        let mut best = BTreeMap::new();
        let mut consider = |item: MemoryEntry, matched: Vec<String>| {
            let n = matched.len();
            if n > 0 && (n < score || (n == score && item.id.as_str() > id)) {
                best.insert(
                    (Reverse(n), item.id.clone()),
                    RelatedEntry {
                        entry: item.into(),
                        matched,
                    },
                );
                if best.len() > maximum.saturating_add(1) {
                    best.pop_last();
                }
            }
        };
        let rows = sql
            .run(
                SqlAccess::Read,
                "memory.related",
                &[SqlStatement {
                    sql: sql.dialect().pick(&RANK),
                    params: vec![&key, &encoded, &score.to_string(), id, &count],
                }],
            )
            .await?;
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let hits: BTreeSet<String> = serde_json::from_str(text(row, 3)?)?;
            let matched: Vec<_> = terms
                .iter()
                .zip(&hashes)
                .filter(|(_, hash)| hits.contains(*hash))
                .map(|(word, _)| word.clone())
                .collect();
            if matched.is_empty() || hits.len() != matched.len() {
                return Err(Error::InvalidRecord);
            }
            consider(entry(row, space, None)?, matched);
        }
        let mut last = None;
        loop {
            let rows = sql
                .run(
                    SqlAccess::Read,
                    if prefix == PREVIEW {
                        "memory.legacy_preview"
                    } else {
                        "memory.unindexed"
                    },
                    &[SqlStatement {
                        sql: sql.dialect().pick(&UNINDEXED),
                        params: vec![
                            &key,
                            last.as_ref().map_or("", MemoryId::as_str),
                            &count,
                            prefix,
                        ],
                    }],
                )
                .await?;
            let page = rows.first().ok_or(Error::InvalidRecord)?;
            for row in page {
                let item = entry(row, space, last.as_ref())?;
                last = Some(item.id.clone());
                let mut tokens = words(&format!("{}\n{}", item.title, item.summary));
                if prefix == PREVIEW {
                    tokens.extend(preview_words(text(row, 3)?));
                }
                consider(item, tokens.intersection(&terms).cloned().collect());
            }
            if page.len() <= maximum {
                break;
            }
        }
        let next = if best.len() > maximum {
            best.pop_last();
            let (_, tail) = best.last_key_value().ok_or(Error::InvalidRecord)?;
            Some(serde_json::to_string(&Cursor {
                query: fingerprint,
                matches: tail.matched.len(),
                id: tail.entry.id.clone(),
                revision: tail.entry.revision,
            })?)
        } else {
            None
        };
        let page = RelatedPage {
            space: space.clone(),
            entries: best.into_values().collect(),
            next,
        };
        limits.check_result(&page)?;
        Ok(page)
    }
}
