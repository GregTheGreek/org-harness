use super::*;
use crate::{TaskId, tasks};

pub(super) const RESULTS: &str = "CREATE TABLE IF NOT EXISTS org_attention_results (scope TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,revision))";

const TASKS: [&str; 2] = [
    "SELECT m.key,t.id,t.revision,json_extract(t.record,'$.details.title'),json_extract(t.record,'$.state.status')
     FROM json_each($1) m JOIN org_tasks t ON t.scope=m.value
     WHERE json_extract(t.record,'$.listing')='organization' AND (m.key,t.id)>($2,$3)
     ORDER BY m.key,t.id LIMIT CAST($4 AS INTEGER)",
    r#"SELECT m.key,t.id,t.revision,t.record::jsonb->'details'->>'title',t.record::jsonb->'state'->>'status'
     FROM jsonb_each_text($1::jsonb) m JOIN org_tasks t ON t.scope=m.value
     WHERE t.record::jsonb->>'listing'='organization' AND (m.key COLLATE "C",t.id COLLATE "C")>($2,$3)
     ORDER BY m.key COLLATE "C",t.id COLLATE "C" LIMIT CAST($4 AS INTEGER)"#,
];

const ATTENTION: &str = "SELECT record FROM org_attention_results WHERE scope=$1 AND ($2='' OR (LENGTH(revision),revision)<(LENGTH($2),$2)) ORDER BY LENGTH(revision) DESC,revision DESC LIMIT CAST($3 AS INTEGER)";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkCursor {
    member: PrincipalId,
    task: TaskId,
}

#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    key: WorkCursor,
    revision: u64,
    title: String,
    status: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Quiet,
    Drafted,
    NeedsAttention,
    Briefed,
    Proposed,
    Dismissed,
    Deferred,
    PossibleDuplicate,
    Incomplete,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttentionResult {
    pub revision: u64,
    pub at_ms: i64,
    pub outcome: Outcome,
    pub drafts: usize,
    pub waiting: usize,
}

#[derive(Serialize)]
pub struct WorkPage {
    entries: Vec<Entry>,
    next: Option<WorkCursor>,
    attention: Vec<AttentionResult>,
    next_before: Option<u64>,
}

impl OrganizationStore {
    pub async fn work_page(
        &self,
        viewer: &Scope,
        after: Option<&WorkCursor>,
        before: Option<u64>,
        limits: MemoryLimits,
    ) -> Result<WorkPage, Error> {
        let org = self.load().await?;
        if org.access(viewer.principal())?.scope() != viewer {
            return Err(Error::AccessDenied);
        }
        let mut scopes = BTreeMap::new();
        for (member, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                scopes.insert(member, serde_json::to_string(org.access(member)?.scope())?);
            }
        }
        let before = before
            .map(|revision| revision.to_string())
            .unwrap_or_default();
        let active = serde_json::to_string(&scopes)?;
        let owner = serde_json::to_string(&self.owner)?;
        let (member, id) = after.map_or(("", ""), |key| (key.member.as_str(), key.task.as_str()));
        let limit = (u64::from(limits.page_items.get()) + 1).to_string();
        self.sql
            .run(
                SqlAccess::Schema,
                "organization.work.schema",
                &[SqlStatement {
                    sql: tasks::TABLE,
                    params: vec![],
                }],
            )
            .await?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "organization.work",
                &[
                    SqlStatement {
                        sql: self.sql.dialect().pick(&TASKS),
                        params: vec![&active, member, id, &limit],
                    },
                    SqlStatement {
                        sql: ATTENTION,
                        params: vec![&owner, &before, &limit],
                    },
                ],
            )
            .await?;
        let [tasks, result] = rows.as_slice() else {
            return Err(Error::InvalidRecord);
        };
        let mut attention: Vec<AttentionResult> = Vec::new();
        for row in result.iter().take(limits.page_items.get() as usize) {
            let [Some(record)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            attention.push(serde_json::from_str(record)?);
        }
        let next_before = if result.len() > attention.len() {
            Some(attention.last().ok_or(Error::InvalidRecord)?.revision)
        } else {
            None
        };
        let mut entries = Vec::new();
        for row in tasks.iter().take(limits.page_items.get() as usize) {
            let [
                Some(member),
                Some(id),
                Some(revision),
                Some(title),
                Some(status),
            ] = row.as_slice()
            else {
                return Err(Error::InvalidRecord);
            };
            entries.push(Entry {
                key: WorkCursor {
                    member: PrincipalId::new(member)?,
                    task: TaskId::new(id)?,
                },
                revision: revision.parse().map_err(|_| Error::InvalidRecord)?,
                title: title.clone(),
                status: status.clone(),
            });
        }
        let next = if tasks.len() > entries.len() {
            let last = &entries.last().ok_or(Error::InvalidRecord)?.key;
            Some(WorkCursor {
                member: last.member.clone(),
                task: last.task.clone(),
            })
        } else {
            None
        };
        let page = WorkPage {
            entries,
            next,
            attention,
            next_before,
        };
        limits.check_result(&page)?;
        if self.load().await?.revision != org.revision {
            return Err(Error::RevisionConflict);
        }
        Ok(page)
    }
}
