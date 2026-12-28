use super::*;
use crate::{PrincipalId, SessionBinding, organization::Organization};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRevision {
    info: ArtifactInfo,
    document: ArtifactDocument,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contributor: Option<PrincipalId>,
}

#[derive(Clone)]
pub struct ScopedArtifacts {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    account: AccountId,
    max_bytes: NonZeroUsize,
}

const HEADS: &str = "CREATE TABLE IF NOT EXISTS org_artifact_heads (scope TEXT NOT NULL,account TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,account,id))";
const BY_SESSION: [&str; 2] = [
    "CREATE INDEX IF NOT EXISTS org_artifact_heads_session ON org_artifact_heads(scope,account,json_extract(record,'$.session'),json_extract(record,'$.task'),id)",
    "CREATE INDEX IF NOT EXISTS org_artifact_heads_session ON org_artifact_heads(scope,account,(record::jsonb->>'session'),(record::jsonb->>'task'),id)",
];
const VERSIONS: &str = "CREATE TABLE IF NOT EXISTS org_artifact_versions (scope TEXT NOT NULL,account TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,account,id,revision))";
const FILE_INDEX: [&str; 2] = [
    "CREATE INDEX IF NOT EXISTS org_artifact_session_files ON org_artifact_versions(scope,account,json_extract(record,'$.info.session'),id,revision)",
    "CREATE INDEX IF NOT EXISTS org_artifact_session_files ON org_artifact_versions(scope,account,(record::jsonb#>>'{info,session}'),id,revision)",
];
const FILES: [&str; 2] = [
    "SELECT json_extract(record,'$.info') FROM org_artifact_versions WHERE scope=$1 AND account=$2 AND json_extract(record,'$.info.session')=$3 AND (id,revision)>($4,$5) ORDER BY id,revision LIMIT CAST($6 AS INTEGER)",
    "SELECT (record::jsonb->'info')::text FROM org_artifact_versions WHERE scope=$1 AND account=$2 AND record::jsonb#>>'{info,session}'=$3 AND (id,revision)>($4,$5) ORDER BY id,revision LIMIT CAST($6 AS BIGINT)",
];
const SAVE: &str = "INSERT INTO org_artifact_heads (scope,account,id,revision,record) SELECT $1,$2,$3,$4,$5 WHERE $6 = '0' OR EXISTS (SELECT 1 FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND id=$3 AND revision=$6) ON CONFLICT(scope,account,id) DO UPDATE SET revision=excluded.revision,record=excluded.record WHERE org_artifact_heads.revision=$6 RETURNING record";
const VERSION: &str = "INSERT INTO org_artifact_versions (scope,account,id,revision,record) SELECT $1,$2,$3,$4,$5 WHERE EXISTS (SELECT 1 FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND id=$3 AND revision=$4 AND record=$6) ON CONFLICT(scope,account,id,revision) DO NOTHING";
const READ: &str = "SELECT record FROM org_artifact_versions WHERE scope=$1 AND account=$2 AND id=$3 AND revision=$4";
const CURRENT: &str =
    "SELECT record FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND id=$3";
const LIST: &str = "SELECT record FROM org_artifact_heads WHERE scope=$1 AND account=$2 AND id>$3 ORDER BY id LIMIT CAST($4 AS INTEGER)";

impl ScopedArtifacts {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        account: AccountId,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "artifacts.schema",
            &[
                SqlStatement {
                    sql: HEADS,
                    params: vec![],
                },
                SqlStatement {
                    sql: sql.dialect().pick(&BY_SESSION),
                    params: vec![],
                },
                SqlStatement {
                    sql: VERSIONS,
                    params: vec![],
                },
                SqlStatement {
                    sql: sql.dialect().pick(&FILE_INDEX),
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self {
            sql,
            scope,
            account,
            max_bytes,
        })
    }

    pub fn authorize(&self, binding: &SessionBinding) -> Result<(), Error> {
        binding.authorize(&self.scope)?;
        if binding.context().read_account() != &self.account {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }

    pub async fn write(
        &self,
        binding: &SessionBinding,
        write: ArtifactWrite,
        at_ms: i64,
    ) -> Result<ArtifactInfo, Error> {
        self.write_revision(binding, write, at_ms, None).await
    }

    pub async fn write_in_space(
        &self,
        organization: &Organization,
        contributor: &PrincipalId,
        binding: &SessionBinding,
        write: ArtifactWrite,
        at_ms: i64,
    ) -> Result<ArtifactInfo, Error> {
        organization.space_contributor(&self.scope, contributor)?;
        let (_, space) = organization
            .space_of(&self.scope)
            .ok_or(Error::AccessDenied)?;
        if space.account != self.account {
            return Err(Error::AccessDenied);
        }
        self.write_revision(binding, write, at_ms, Some(contributor.clone()))
            .await
    }

    async fn write_revision(
        &self,
        binding: &SessionBinding,
        write: ArtifactWrite,
        at_ms: i64,
        contributor: Option<PrincipalId>,
    ) -> Result<ArtifactInfo, Error> {
        self.authorize(binding)?;
        if write.expected == Some(0) {
            return Err(Error::InvalidInput(
                "use null to create or the exact positive revision to replace".into(),
            ));
        }
        let expected = write.expected.unwrap_or(0);
        let revision = expected.checked_add(1).ok_or(Error::RevisionConflict)?;
        budget(&write.document, self.max_bytes)?;
        let bytes = write.document.bytes()?;
        let record = Artifact {
            info: ArtifactInfo {
                format: write.document.kind.format(),
                scope: self.scope.clone(),
                account: self.account.clone(),
                id: write.id,
                revision,
                session: binding.session().clone(),
                task: binding.context().task().clone(),
                title: write.document.title.clone(),
                summary: write.document.summary.clone(),
                kind: write.document.kind,
                bytes: bytes.len(),
                body_digest: nanocode_digest::blake3(bytes.as_ref()).to_hex().to_string(),
                at_ms,
            },
            document: write.document,
        };
        record.validate()?;
        let record = StoredRevision {
            info: record.info,
            document: record.document,
            contributor,
        };
        budget(&record, self.max_bytes)?;
        let scope = serde_json::to_string(&self.scope)?;
        let base = expected.to_string();
        let next = revision.to_string();
        let info = serde_json::to_string(&record.info)?;
        let encoded = serde_json::to_string(&record)?;
        let rows = self
            .sql
            .transaction(
                "artifacts.write",
                &[
                    SqlStatement {
                        sql: SAVE,
                        params: vec![
                            &scope,
                            self.account.as_str(),
                            record.info.id.as_str(),
                            &next,
                            &info,
                            &base,
                        ],
                    },
                    SqlStatement {
                        sql: VERSION,
                        params: vec![
                            &scope,
                            self.account.as_str(),
                            record.info.id.as_str(),
                            &next,
                            &encoded,
                            &info,
                        ],
                    },
                ],
            )
            .await?;
        if rows.first().and_then(|rows| rows.first()).is_none() {
            return Err(Error::RevisionConflict);
        }
        let (saved, contributor) = self.read_revision(&record.info.id, Some(revision)).await?;
        if saved.info != record.info
            || saved.document != record.document
            || contributor != record.contributor
        {
            return Err(Error::InvalidRecord);
        }
        Ok(saved.info)
    }

    pub async fn read(&self, id: &ArtifactId, revision: Option<u64>) -> Result<Artifact, Error> {
        Ok(self.read_revision(id, revision).await?.0)
    }

    pub(crate) async fn head(&self, id: &ArtifactId) -> Result<ArtifactInfo, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "artifacts.current",
                &[SqlStatement {
                    sql: CURRENT,
                    params: vec![&scope, self.account.as_str(), id.as_str()],
                }],
            )
            .await?;
        let info = self.decode_info(first(&rows)?)?;
        if &info.id != id {
            return Err(Error::InvalidRecord);
        }
        Ok(info)
    }

    pub async fn read_revision(
        &self,
        id: &ArtifactId,
        revision: Option<u64>,
    ) -> Result<(Artifact, Option<PrincipalId>), Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let mut current = None;
        let expected = match revision {
            Some(0) => return Err(Error::InvalidInput("revision must be positive".into())),
            Some(revision) => revision,
            None => {
                let info = self.head(id).await?;
                let revision = info.revision;
                current = Some(info);
                revision
            }
        };
        let version = expected.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "artifacts.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&scope, self.account.as_str(), id.as_str(), &version],
                }],
            )
            .await?;
        let encoded = first(&rows)?;
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let StoredRevision {
            info,
            document,
            contributor,
        } = serde_json::from_str(encoded)?;
        let record = Artifact { info, document };
        record.validate()?;
        self.check_info(&record.info)?;
        if &record.info.id != id || record.info.revision != expected {
            return Err(Error::InvalidRecord);
        }
        if current.as_ref().is_some_and(|info| info != &record.info) {
            return Err(Error::InvalidRecord);
        }
        budget(&record, self.max_bytes)?;
        Ok((record, contributor))
    }

    pub async fn files(
        &self,
        session: &SessionId,
        after: Option<(ArtifactId, u64)>,
        page_items: NonZeroU32,
        result_bytes: NonZeroUsize,
    ) -> Result<ArtifactPage<(ArtifactId, u64)>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let count = (u64::from(page_items.get()) + 1).to_string();
        let (id, revision) = after.as_ref().map_or_else(
            || ("", String::new()),
            |(id, n)| (id.as_str(), n.to_string()),
        );
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "artifacts.files",
                &[SqlStatement {
                    sql: self.sql.dialect().pick(&FILES),
                    params: vec![
                        &scope,
                        self.account.as_str(),
                        session.as_str(),
                        id,
                        &revision,
                        &count,
                    ],
                }],
            )
            .await?;
        self.page(
            rows.first().ok_or(Error::InvalidRecord)?,
            page_items,
            result_bytes,
            |info| (info.id.clone(), info.revision),
        )
    }

    pub async fn list(
        &self,
        after: Option<&ArtifactId>,
        page_items: NonZeroU32,
        result_bytes: NonZeroUsize,
    ) -> Result<ArtifactPage, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let count = (u64::from(page_items.get()) + 1).to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "artifacts.list",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![
                        &scope,
                        self.account.as_str(),
                        after.map_or("", ArtifactId::as_str),
                        &count,
                    ],
                }],
            )
            .await?;
        self.page(
            rows.first().ok_or(Error::InvalidRecord)?,
            page_items,
            result_bytes,
            |info| info.id.clone(),
        )
    }

    fn page<C: Serialize>(
        &self,
        rows: &[nanocode_durability_core::SqlRow],
        page_items: NonZeroU32,
        result_bytes: NonZeroUsize,
        cursor: impl Fn(&ArtifactInfo) -> C,
    ) -> Result<ArtifactPage<C>, Error> {
        let mut page = ArtifactPage {
            entries: Vec::new(),
            next: None,
        };
        for (index, row) in rows.iter().take(page_items.get() as usize).enumerate() {
            let encoded = row
                .first()
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?;
            page.entries.push(self.decode_info(encoded)?);
            page.next = if index + 1 < rows.len() {
                page.entries.last().map(&cursor)
            } else {
                None
            };
            if let Err(error) = budget(&page, result_bytes) {
                page.entries.pop();
                if page.entries.is_empty() {
                    return Err(error);
                }
                page.next = page.entries.last().map(&cursor);
                budget(&page, result_bytes)?;
                return Ok(page);
            }
        }
        budget(&page, result_bytes)?;
        Ok(page)
    }

    fn check_info(&self, info: &ArtifactInfo) -> Result<(), Error> {
        if info.format != info.kind.format()
            || info.revision == 0
            || info.scope != self.scope
            || info.account != self.account
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
    fn decode_info(&self, encoded: &str) -> Result<ArtifactInfo, Error> {
        let info = serde_json::from_str(encoded)?;
        self.check_info(&info)?;
        budget(&info, self.max_bytes)?;
        Ok(info)
    }
}

fn first(rows: &[Vec<nanocode_durability_core::SqlRow>]) -> Result<&str, Error> {
    rows.first()
        .and_then(|rows| rows.first())
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
        .ok_or(Error::NotFound)
}

fn budget(value: &impl Serialize, max_bytes: NonZeroUsize) -> Result<(), Error> {
    let required = serde_json::to_vec(value)?.len();
    if required > max_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: max_bytes.get(),
        });
    }
    Ok(())
}
