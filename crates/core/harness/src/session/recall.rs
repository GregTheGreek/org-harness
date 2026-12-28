use super::{SessionRegistry, decode};
use crate::{Error, SessionBinding, SessionId};
use nanocode_durability_core::{SqlAccess, SqlStatement};
use std::num::{NonZeroU32, NonZeroUsize};

pub(super) const INDEX: &str = "CREATE TABLE IF NOT EXISTS org_session_recall (scope TEXT NOT NULL, account TEXT NOT NULL, prepared INTEGER NOT NULL, session_id TEXT NOT NULL, PRIMARY KEY(scope,account,prepared,session_id))";
pub(super) const PROGRESS: &str = "CREATE TABLE IF NOT EXISTS org_session_backfill (id INTEGER PRIMARY KEY, through_id TEXT NOT NULL, last_id TEXT NOT NULL)";
pub(super) const START: &str = "INSERT INTO org_session_backfill (id,through_id,last_id) VALUES (1,'',COALESCE((SELECT MAX(session_id) FROM org_session_bindings),'')) ON CONFLICT(id) DO NOTHING";
const PAGE: &str = "SELECT session_id FROM org_session_recall WHERE scope=$1 AND account=$2 AND prepared=CAST($3 AS INTEGER) AND session_id>$4 ORDER BY session_id LIMIT CAST($5 AS INTEGER)";
const LEGACY: [&str; 2] = [
    "SELECT session_id,CAST(length(CAST(binding AS BLOB)) AS TEXT) FROM org_session_bindings WHERE session_id>$1 AND session_id<=$2 ORDER BY session_id LIMIT CAST($3 AS INTEGER)",
    "SELECT session_id,CAST(octet_length(binding) AS TEXT) FROM org_session_bindings WHERE session_id>$1 AND session_id<=$2 ORDER BY session_id LIMIT CAST($3 AS INTEGER)",
];

pub(super) fn index<'a>(
    scope: &'a str,
    binding: &'a SessionBinding,
    encoded: &'a str,
) -> SqlStatement<'a> {
    SqlStatement {
        sql: "INSERT INTO org_session_recall (scope,account,prepared,session_id) SELECT $1,$2,CASE WHEN EXISTS (SELECT 1 FROM org_session_starts WHERE session_id=$3) THEN 1 ELSE 0 END,session_id FROM org_session_bindings WHERE session_id=$3 AND binding=$4 ON CONFLICT DO NOTHING",
        params: vec![
            scope,
            binding.context().read_account().as_str(),
            binding.session().as_str(),
            encoded,
        ],
    }
}

pub enum RecallPage {
    Indexing,
    Ready {
        sessions: Vec<SessionId>,
        more: bool,
    },
}

impl SessionRegistry {
    pub async fn recall_page(
        &self,
        caller: &SessionBinding,
        after: Option<&SessionId>,
        limit: NonZeroU32,
        migration_rows: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<RecallPage, Error> {
        let prepared = self
            .start_state(caller.context().scope(), caller.session())
            .await?
            .is_some();
        self.indexed_page(
            (caller.context().scope(), caller.context().read_account()),
            prepared,
            after,
            limit,
            migration_rows,
            bytes,
        )
        .await
    }

    pub async fn space_foreground_page(
        &self,
        organization: &crate::organization::Organization,
        member: &crate::PrincipalId,
        space: &crate::SpaceId,
        after: Option<&SessionId>,
        limit: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<RecallPage, Error> {
        let scope = crate::Scope::space(organization.organization.clone(), space);
        organization.space_member(&scope, member)?;
        let account = &organization
            .space_of(&scope)
            .ok_or(Error::AccessDenied)?
            .1
            .account;
        self.indexed_page((&scope, account), true, after, limit, limit, bytes)
            .await
    }

    async fn indexed_page(
        &self,
        (scope, account): (&crate::Scope, &crate::AccountId),
        prepared: bool,
        after: Option<&SessionId>,
        limit: NonZeroU32,
        migration_rows: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<RecallPage, Error> {
        let scope = serde_json::to_string(scope)?;
        let account = account.as_str();
        let prepared = if prepared { "1" } else { "0" };
        if !self.backfill(migration_rows, bytes).await? {
            return Ok(RecallPage::Indexing);
        }
        let count = (u64::from(limit.get()) + 1).to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "recall.page",
                &[SqlStatement {
                    sql: PAGE,
                    params: vec![
                        &scope,
                        account,
                        prepared,
                        after.map_or("", SessionId::as_str),
                        &count,
                    ],
                }],
            )
            .await?;
        let mut ids = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(id)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let id = SessionId::new(id.clone())?;
            if ids.last().or(after).is_some_and(|last| last >= &id) {
                return Err(Error::InvalidRecord);
            }
            ids.push(id);
        }
        let more = ids.len() > limit.get() as usize;
        if more {
            ids.pop();
        }
        Ok(RecallPage::Ready {
            sessions: ids,
            more,
        })
    }

    async fn backfill(&self, limit: NonZeroU32, bytes: NonZeroUsize) -> Result<bool, Error> {
        let state = self
            .sql
            .run(
                SqlAccess::Read,
                "recall.progress",
                &[SqlStatement {
                    sql: "SELECT through_id,last_id FROM org_session_backfill WHERE id=1",
                    params: vec![],
                }],
            )
            .await?;
        let [Some(after), Some(end)] = state
            .first()
            .and_then(|s| s.first())
            .ok_or(Error::InvalidRecord)?
            .as_slice()
        else {
            return Err(Error::InvalidRecord);
        };
        if after == end {
            return Ok(true);
        }
        let count = limit.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "recall.legacy",
                &[SqlStatement {
                    sql: self.sql.dialect().pick(&LEGACY),
                    params: vec![after, end, &count],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut remaining = bytes.get();
        let mut through = after;
        for row in rows {
            let [Some(id), Some(len)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let len = len.parse().map_err(|_| Error::InvalidRecord)?;
            if len > remaining {
                if through == after {
                    return Err(Error::BudgetExceeded {
                        required: len,
                        allowed: remaining,
                    });
                }
                break;
            }
            remaining -= len;
            let stored = self
                .sql
                .run(
                    SqlAccess::Read,
                    "recall.binding",
                    &[SqlStatement {
                        sql: super::SELECT,
                        params: vec![id],
                    }],
                )
                .await?;
            let encoded = stored
                .first()
                .and_then(|s| s.first())
                .and_then(|r| r.first())
                .and_then(Option::as_deref)
                .ok_or(Error::RevisionConflict)?;
            let binding = decode(encoded)?;
            if binding.session().as_str() != id || encoded.len() != len {
                return Err(Error::InvalidRecord);
            }
            let scope = serde_json::to_string(binding.context().scope())?;
            self.sql
                .transaction("recall.index", &[index(&scope, &binding, encoded)])
                .await?;
            through = id;
        }
        if rows.is_empty() {
            through = end;
        }
        let (cursor, ceiling) = if through == end {
            ("", "")
        } else {
            (through.as_str(), end.as_str())
        };
        self.sql.transaction("recall.advance", &[SqlStatement {
            sql: "UPDATE org_session_backfill SET through_id=$1,last_id=$2 WHERE id=1 AND through_id=$3 AND last_id=$4", params: vec![cursor, ceiling, after, end],
        }]).await?;
        Ok(through == end)
    }
}
