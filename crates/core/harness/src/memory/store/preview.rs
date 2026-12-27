use super::*;
use serde::{Deserialize, Serialize};

const PREVIEW_UNITS: usize = 240;

pub(super) fn opening(document: &str) -> (String, bool) {
    let excerpt: Vec<_> = document
        .split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|part| !part.is_empty())
        .enumerate()
        .flat_map(|(i, part)| {
            (i != 0)
                .then_some(u16::from(b' '))
                .into_iter()
                .chain(part.encode_utf16())
        })
        .take(PREVIEW_UNITS + 1)
        .collect();
    let visible = if excerpt.len() > PREVIEW_UNITS {
        &excerpt[..PREVIEW_UNITS - "...".len()]
    } else {
        &excerpt
    };
    let truncated = visible.len() != excerpt.len();
    let mut text = String::from_utf16_lossy(visible);
    if truncated {
        text.push_str("...");
    }
    (text, truncated)
}

const BROWSE: [&str; 2] = [
    "SELECT id,revision,record FROM org_memory WHERE space=$1 AND state='active' AND id >= $2 ORDER BY id LIMIT CAST($3 AS INTEGER)",
    r#"SELECT id,revision,record FROM org_memory WHERE space=$1 AND state='active' AND id COLLATE "C" >= $2 ORDER BY id COLLATE "C" LIMIT $3::text::bigint"#,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewCursor {
    space: MemorySpace,
    id: MemoryId,
    revision: NoteRevision,
}

impl ScopedMemory {
    pub async fn organization_previews(
        &self,
        space: &MemorySpace,
        after: Option<&str>,
        limits: MemoryLimits,
    ) -> Result<PreviewPage, Error> {
        self.access.check(space, false)?;
        if !matches!(space, MemorySpace::Organization { .. }) {
            return Err(Error::AccessDenied);
        }
        let cursor = after
            .map(serde_json::from_str::<PreviewCursor>)
            .transpose()?;
        if cursor.as_ref().is_some_and(|c| c.space != *space) {
            return Err(Error::RevisionConflict);
        }
        let key = serde_json::to_string(space)?;
        let start = cursor.as_ref().map_or("", |c| c.id.as_str());
        let count =
            (u64::from(limits.page_items.get()) + 1 + u64::from(cursor.is_some())).to_string();
        let sql = &self.store.sql;
        let rows = sql
            .run(
                SqlAccess::Read,
                "memory.organization_previews",
                &[SqlStatement {
                    sql: sql.dialect().pick(&BROWSE),
                    params: vec![&key, start, &count],
                }],
            )
            .await?;
        let mut rows = rows.first().ok_or(Error::InvalidRecord)?.iter();
        if let Some(c) = cursor {
            let row = rows.next().ok_or(Error::RevisionConflict)?;
            if text(row, 0)? != c.id.as_str() || text(row, 1)? != c.revision.get().to_string() {
                return Err(Error::RevisionConflict);
            }
        }
        let mut page = PreviewPage {
            space: space.clone(),
            entries: vec![],
            next: None,
        };
        while let Some(row) = rows.next() {
            let record = decode(text(row, 2)?, space)?;
            let NoteState::Active { note } = record.state else {
                return Err(Error::InvalidRecord);
            };
            if text(row, 0)? != record.id.as_str()
                || text(row, 1)? != record.revision.get().to_string()
            {
                return Err(Error::InvalidRecord);
            }
            let (preview, truncated) = opening(&note.document);
            let next = if rows.len() > 0 {
                Some(serde_json::to_string(&PreviewCursor {
                    space: space.clone(),
                    id: record.id.clone(),
                    revision: record.revision,
                })?)
            } else {
                None
            };
            page.entries.push(PreviewEntry {
                hint: MemoryHint {
                    id: record.id,
                    revision: record.revision,
                    title: note.title,
                    summary: note.summary,
                    kind: note.kind,
                    modified_at_ms: record.modified_at_ms,
                },
                preview,
                truncated,
            });
            let previous = std::mem::replace(&mut page.next, next);
            if let Err(error) = limits.check_result(&page) {
                if previous.is_none() || !matches!(error, Error::BudgetExceeded { .. }) {
                    return Err(error);
                }
                page.entries.pop();
                page.next = previous;
                break;
            }
            if page.entries.len() == limits.page_items.get() as usize {
                break;
            }
        }
        limits.check_result(&page)?;
        Ok(page)
    }
}
