mod scopes;
use crate::Error;
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement, StoreFuture};

const TABLES: [&str; 2] = [
    "SELECT name FROM sqlite_master WHERE type='table' AND name IN ($1,$2,$3,$4)",
    "SELECT relname::text FROM pg_catalog.pg_class WHERE relkind IN ('r','p') AND pg_catalog.pg_table_is_visible(oid) AND relname::text IN ($1,$2,$3,$4)",
];

pub fn apply(sql: &dyn Sql) -> StoreFuture<'_, Result<(), Error>> {
    Box::pin(async move {
        let rows = sql
            .run(
                SqlAccess::Read,
                "org.previous_tables",
                &[SqlStatement {
                    sql: sql.dialect().pick(&TABLES),
                    params: vec![
                        "org_harness_sessions",
                        "org_desk",
                        "org_retired_space_sessions",
                        "org_scope_version",
                    ],
                }],
            )
            .await?;
        let [tables] = rows.as_slice() else {
            return Err(Error::InvalidRecord);
        };
        let mut current = false;
        let mut changes = Vec::new();
        for row in tables {
            let statement = match row.first().and_then(Option::as_deref) {
                Some("org_scope_version") => {
                    current = true;
                    continue;
                }
                Some("org_harness_sessions") => {
                    "ALTER TABLE org_harness_sessions RENAME TO org_session_bindings"
                }
                Some("org_desk") => "ALTER TABLE org_desk RENAME TO org_scope_records",
                Some("org_retired_space_sessions") => {
                    "ALTER TABLE org_retired_space_sessions RENAME TO org_retired_sessions"
                }
                _ => return Err(Error::InvalidRecord),
            };
            changes.push(SqlStatement {
                sql: statement,
                params: vec![],
            });
        }
        if !changes.is_empty() {
            sql.run(SqlAccess::Schema, "org.rename_tables", &changes)
                .await?;
        }
        if current {
            Ok(())
        } else {
            scopes::upgrade_scopes(sql).await
        }
    })
}
