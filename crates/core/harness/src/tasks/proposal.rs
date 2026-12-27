use super::*;
use std::collections::BTreeMap;

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_task_proposals (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,PRIMARY KEY(scope,id))";
const ELIGIBLE: &str = "SELECT p.id,p.revision FROM org_task_proposals p JOIN org_tasks t ON t.scope=p.scope AND t.id=p.id AND t.revision=p.revision WHERE p.scope=$1 ORDER BY p.id";
const READ_PROPOSAL: &str = "SELECT t.record FROM org_tasks t JOIN org_task_proposals p ON p.scope=t.scope AND p.id=t.id AND p.revision=t.revision WHERE t.scope=$1 AND t.id=$2";
const INSERT: &str = "INSERT INTO org_tasks (scope,id,revision,record) VALUES ($1,$2,$3,$4)";
const CLAIM: &str = "INSERT INTO org_task_proposals (scope,id,revision) VALUES ($1,$2,$3)";
// Compare each revision both on lookup and on the row locked by ON CONFLICT.
// A lost race must violate NOT NULL and roll back the entire review, not update zero rows.
const ADVANCE: &str = "INSERT INTO org_task_proposals (scope,id,revision) VALUES ($1,$2,(SELECT $3 FROM org_task_proposals WHERE scope=$1 AND id=$2 AND revision=$4)) ON CONFLICT(scope,id) DO UPDATE SET revision=CASE WHEN org_task_proposals.revision=$4 THEN excluded.revision END";
const REVISE: &str = "INSERT INTO org_tasks (scope,id,revision,record) VALUES ($1,$2,$3,(SELECT $4 FROM org_tasks WHERE scope=$1 AND id=$2 AND revision=$5)) ON CONFLICT(scope,id) DO UPDATE SET revision=CASE WHEN org_tasks.revision=$5 THEN excluded.revision END,record=excluded.record";

enum Write {
    Insert,
    Edit(String),
    Release(String),
}

pub struct StagedProposal {
    scope: String,
    id: TaskId,
    revision: u64,
    version: String,
    record: String,
    write: Write,
}

impl StagedProposal {
    pub fn id(&self) -> &TaskId {
        &self.id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn assign_group(&self, group: GroupRef) -> Result<ProposalGroup, Error> {
        if !matches!(self.write, Write::Insert) {
            return Err(Error::AccessDenied);
        }
        let task: Task = serde_json::from_str(&self.record)?;
        Ok(ProposalGroup::new(
            self.scope.clone(),
            task.binding().context().read_account().clone(),
            self.id.clone(),
            group,
        ))
    }

    pub fn statements(&self) -> [SqlStatement<'_>; 2] {
        let scope = self.scope.as_str();
        let id = self.id.as_str();
        let revision = self.version.as_str();
        match &self.write {
            Write::Insert => [
                SqlStatement {
                    sql: CLAIM,
                    params: vec![scope, id, revision],
                },
                SqlStatement {
                    sql: INSERT,
                    params: vec![scope, id, revision, &self.record],
                },
            ],
            Write::Edit(previous) | Write::Release(previous) => {
                let proof = if matches!(self.write, Write::Edit(_)) {
                    revision
                } else {
                    "released"
                };
                [
                    SqlStatement {
                        sql: ADVANCE,
                        params: vec![scope, id, proof, previous],
                    },
                    SqlStatement {
                        sql: REVISE,
                        params: vec![scope, id, revision, &self.record, previous],
                    },
                ]
            }
        }
    }
}

impl ScopedTasks {
    pub fn stage_proposal(
        &self,
        binding: SessionBinding,
        details: TaskDetails,
    ) -> Result<StagedProposal, Error> {
        self.stage(Task::recorded(binding, details), Write::Insert)
    }

    pub async fn stage_revision(
        &self,
        id: &TaskId,
        expected: u64,
        change: TaskChange,
        now_ms: i64,
    ) -> Result<StagedProposal, Error> {
        let write = match change {
            TaskChange::Edit { .. } => Write::Edit(expected.to_string()),
            TaskChange::Cancel { .. } => Write::Release(expected.to_string()),
            _ => return Err(Error::AccessDenied),
        };
        let current = self.proposal(id, expected).await?;
        self.stage(current.preview(expected, change, now_ms)?, write)
    }

    pub async fn stage_adoption(
        &self,
        id: &TaskId,
        expected: u64,
    ) -> Result<StagedProposal, Error> {
        self.stage(
            self.proposal(id, expected).await?,
            Write::Release(expected.to_string()),
        )
    }

    pub async fn proposals(&self) -> Result<BTreeMap<TaskId, u64>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.proposals",
                &[SqlStatement {
                    sql: ELIGIBLE,
                    params: vec![&scope],
                }],
            )
            .await?;
        let mut proposals = BTreeMap::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(id), Some(version)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let revision = version.parse().map_err(|_| Error::InvalidRecord)?;
            proposals.insert(TaskId::new(id.as_str())?, revision);
        }
        self.budget(&proposals)?;
        Ok(proposals)
    }

    async fn proposal(&self, id: &TaskId, expected: u64) -> Result<Task, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.proposal",
                &[SqlStatement {
                    sql: READ_PROPOSAL,
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let current = self.decode(first(&rows).ok_or(Error::AccessDenied)?)?;
        if current.binding.context().task() != id
            || !matches!(current.state, TaskState::Recorded {})
        {
            return Err(Error::AccessDenied);
        }
        if current.revision != expected {
            return Err(Error::RevisionConflict);
        }
        self.budget(&current)?;
        Ok(current)
    }

    fn stage(&self, task: Task, write: Write) -> Result<StagedProposal, Error> {
        task.validate()?;
        task.binding.authorize(&self.scope)?;
        self.budget(&task)?;
        Ok(StagedProposal {
            scope: serde_json::to_string(&self.scope)?,
            id: task.binding.context().task().clone(),
            revision: task.revision,
            version: task.revision.to_string(),
            record: serde_json::to_string(&task)?,
            write,
        })
    }
}
