use super::*;
use serde_json::{Value, json};

pub(super) const GROUPS: &str = "CREATE TABLE IF NOT EXISTS org_task_groups (scope TEXT NOT NULL, account TEXT NOT NULL, id TEXT NOT NULL, revision TEXT NOT NULL, name TEXT NOT NULL, normalized TEXT NOT NULL, archived TEXT NOT NULL, PRIMARY KEY(scope,account,id), UNIQUE(scope,account,normalized))";
pub(super) const LINKS: &str = "CREATE TABLE IF NOT EXISTS org_task_assignments (scope TEXT NOT NULL, account TEXT NOT NULL, task TEXT NOT NULL, link_revision TEXT NOT NULL, group_id TEXT NOT NULL, PRIMARY KEY(scope,account,task))";
const LIST: &str = "SELECT id,revision,name,archived FROM org_task_groups WHERE scope=$1 AND account=$2 AND ($3='yes' OR archived='no') ORDER BY normalized";
const READ: &str = "SELECT revision,link_revision,group_id FROM org_tasks t LEFT JOIN org_task_assignments a ON a.scope=t.scope AND a.task=t.id AND a.account=$1 WHERE t.scope=$2 AND t.id=$3";
const CREATE: &str = "INSERT INTO org_task_groups(scope,account,id,revision,name,normalized,archived) VALUES ($1,$2,$3,'1',$4,$5,'no') ON CONFLICT DO NOTHING RETURNING id";
const RENAME: &str = "UPDATE org_task_groups SET revision=$1,name=$2,normalized=$3 WHERE scope=$4 AND account=$5 AND id=$6 AND revision=$7 AND NOT EXISTS (SELECT 1 FROM org_task_groups WHERE scope=$4 AND account=$5 AND id<>$6 AND normalized=$3) RETURNING id";
const ARCHIVE: &str = "UPDATE org_task_groups SET revision=$1,archived=$2 WHERE scope=$3 AND account=$4 AND id=$5 AND revision=$6 AND archived<>$2 RETURNING id";
const ASSIGN: &str = "INSERT INTO org_task_assignments(scope,account,task,link_revision,group_id)
    SELECT $1,$2,$3,$4,$5 WHERE EXISTS (SELECT 1 FROM org_tasks WHERE scope=$1 AND id=$3 AND revision=$6)
    AND ($5='' OR EXISTS (SELECT 1 FROM org_task_groups WHERE scope=$1 AND account=$2 AND id=$5 AND revision=$7 AND archived='no'))
    AND ($8='0' OR EXISTS (SELECT 1 FROM org_task_assignments WHERE scope=$1 AND account=$2 AND task=$3 AND link_revision=$8))
    ON CONFLICT(scope,account,task) DO UPDATE SET link_revision=excluded.link_revision,group_id=excluded.group_id
    WHERE org_task_assignments.link_revision=$8 RETURNING task";
const SUGGEST: &str = "INSERT INTO org_task_assignments(scope,account,task,link_revision,group_id)
    VALUES ($1,$2,$3,'1',(SELECT id FROM org_task_groups WHERE scope=$1 AND account=$2 AND id=$4 AND revision=$5 AND archived='no'))";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupCommand {
    List {
        #[serde(default)]
        include_archived: bool,
    },
    Read {
        task: TaskId,
    },
    Create {
        name: String,
    },
    Rename {
        id: String,
        revision: u64,
        name: String,
    },
    Archive {
        id: String,
        revision: u64,
    },
    Restore {
        id: String,
        revision: u64,
    },
    Assign {
        task: TaskId,
        task_revision: u64,
        expected: u64,
        group: GroupRef,
    },
    Clear {
        task: TaskId,
        task_revision: u64,
        expected: u64,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
pub struct GroupRef {
    pub id: String,
    pub revision: u64,
}

#[derive(Serialize)]
pub struct TaskGroup {
    pub id: String,
    pub revision: u64,
    pub name: String,
    pub archived: bool,
}

fn valid_name(name: &str) -> Result<String, Error> {
    if name.trim() != name
        || name.is_empty()
        || name.chars().any(char::is_control)
        || name.encode_utf16().count() > 80
    {
        return Err(Error::InvalidInput(
            "Use a trimmed task group name of 1 to 80 UTF-16 units without control characters"
                .into(),
        ));
    }
    Ok(name.to_lowercase())
}

fn next(revision: u64) -> Result<u64, Error> {
    revision.checked_add(1).ok_or(Error::RevisionConflict)
}

impl ScopedTasks {
    pub async fn groups(
        &self,
        account: &AccountId,
        include_archived: bool,
    ) -> Result<Vec<TaskGroup>, Error> {
        if self.scope.principal().as_str().starts_with("space:") {
            return Err(Error::AccessDenied);
        }
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.groups",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![
                        &scope,
                        account.as_str(),
                        if include_archived { "yes" } else { "no" },
                    ],
                }],
            )
            .await?;
        let mut groups = Vec::new();
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(id), Some(revision), Some(name), Some(archived)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            groups.push(TaskGroup {
                id: id.clone(),
                revision: revision.parse().map_err(|_| Error::InvalidRecord)?,
                name: name.clone(),
                archived: match archived.as_str() {
                    "yes" => true,
                    "no" => false,
                    _ => return Err(Error::InvalidRecord),
                },
            });
        }
        self.budget(&groups)?;
        Ok(groups)
    }

    pub async fn group_command(
        &self,
        account: &AccountId,
        command: GroupCommand,
        result_bytes: NonZeroUsize,
    ) -> Result<Value, Error> {
        if self.scope.principal().as_str().starts_with("space:") {
            return Err(Error::AccessDenied);
        }
        let key = serde_json::to_string(&self.scope)?;
        let scope = key.as_str();
        let owner = account.as_str();
        let archive = matches!(command, GroupCommand::Archive { .. });
        let limit = self.max_bytes.min(result_bytes);
        let receipt = |id: &str, revision: u64| -> Result<Value, Error> {
            let value = json!({"id":id,"revision":revision});
            crate::memory::check_bytes(&value, limit)?;
            Ok(value)
        };
        match command {
            GroupCommand::List { include_archived } => {
                let groups = self.groups(account, include_archived).await?;
                crate::memory::check_bytes(&groups, limit)?;
                Ok(json!(groups))
            }
            GroupCommand::Read { task } => {
                if self.read(&task).await?.binding().context().read_account() != account {
                    return Err(Error::AccessDenied);
                }
                let rows = self
                    .sql
                    .run(
                        SqlAccess::Read,
                        "tasks.assignment",
                        &[SqlStatement {
                            sql: READ,
                            params: vec![owner, scope, task.as_str()],
                        }],
                    )
                    .await?;
                let [Some(revision), link, group] = rows
                    .first()
                    .and_then(|r| r.first())
                    .ok_or(Error::NotFound)?
                    .as_slice()
                else {
                    return Err(Error::InvalidRecord);
                };
                let revision = revision.parse::<u64>().map_err(|_| Error::InvalidRecord)?;
                let expected = link
                    .as_deref()
                    .unwrap_or("0")
                    .parse::<u64>()
                    .map_err(|_| Error::InvalidRecord)?;
                let result = json!({"task":task,"task_revision":revision,"group_id":group.as_deref().filter(|v|!v.is_empty()),"assignment_revision":expected});
                crate::memory::check_bytes(&result, limit)?;
                Ok(result)
            }
            GroupCommand::Create { name } => {
                let normalized = valid_name(&name)?;
                let id = nanocode_platform::uuid_v7().to_string();
                let result = receipt(&id, 1)?;
                self.group_write(CREATE, vec![scope, owner, &id, &name, &normalized], &id)
                    .await?;
                Ok(result)
            }
            GroupCommand::Rename { id, revision, name } => {
                let normalized = valid_name(&name)?;
                let new = next(revision)?;
                let result = receipt(&id, new)?;
                self.group_write(
                    RENAME,
                    vec![
                        &new.to_string(),
                        &name,
                        &normalized,
                        scope,
                        owner,
                        &id,
                        &revision.to_string(),
                    ],
                    &id,
                )
                .await?;
                Ok(result)
            }
            GroupCommand::Archive { id, revision } | GroupCommand::Restore { id, revision } => {
                let new = next(revision)?;
                let result = receipt(&id, new)?;
                self.group_write(
                    ARCHIVE,
                    vec![
                        &new.to_string(),
                        if archive { "yes" } else { "no" },
                        scope,
                        owner,
                        &id,
                        &revision.to_string(),
                    ],
                    &id,
                )
                .await?;
                Ok(result)
            }
            GroupCommand::Assign {
                task,
                task_revision,
                expected,
                group,
            } => {
                self.assign_group(account, &task, task_revision, expected, Some(group), limit)
                    .await
            }
            GroupCommand::Clear {
                task,
                task_revision,
                expected,
            } => {
                self.assign_group(account, &task, task_revision, expected, None, limit)
                    .await
            }
        }
    }

    async fn group_write(
        &self,
        sql: &'static str,
        params: Vec<&str>,
        id: &str,
    ) -> Result<(), Error> {
        let rows = self
            .sql
            .transaction("tasks.group", &[SqlStatement { sql, params }])
            .await?;
        if first(&rows) != Some(id) {
            return Err(Error::InvalidInput("Task group conflict. Check the name, active groups, task and assignment revisions before retrying.".into()));
        }
        Ok(())
    }

    async fn assign_group(
        &self,
        account: &AccountId,
        task: &TaskId,
        revision: u64,
        expected: u64,
        group: Option<GroupRef>,
        limit: NonZeroUsize,
    ) -> Result<Value, Error> {
        let current = self.read(task).await?;
        if current.binding().context().read_account() != account {
            return Err(Error::AccessDenied);
        }
        let (id, version) = match &group {
            Some(g) if !g.id.is_empty() => (g.id.as_str(), g.revision),
            None if expected > 0 => ("", 0),
            _ => return Err(Error::InvalidRecord),
        };
        let link = next(expected)?;
        let receipt =
            json!({"task":task,"assignment_revision":link,"group_id":group.as_ref().map(|g|&g.id)});
        crate::memory::check_bytes(&receipt, limit)?;
        let scope = serde_json::to_string(&self.scope)?;
        self.group_write(
            ASSIGN,
            vec![
                &scope,
                account.as_str(),
                task.as_str(),
                &link.to_string(),
                id,
                &revision.to_string(),
                &version.to_string(),
                &expected.to_string(),
            ],
            task.as_str(),
        )
        .await?;
        Ok(receipt)
    }
}

pub struct ProposalGroup {
    scope: String,
    account: AccountId,
    task: TaskId,
    group: String,
    version: String,
}

impl ProposalGroup {
    pub(super) fn new(scope: String, account: AccountId, task: TaskId, group: GroupRef) -> Self {
        Self {
            scope,
            account,
            task,
            group: group.id,
            version: group.revision.to_string(),
        }
    }

    pub fn statement(&self) -> SqlStatement<'_> {
        SqlStatement {
            sql: SUGGEST,
            params: vec![
                &self.scope,
                self.account.as_str(),
                self.task.as_str(),
                &self.group,
                &self.version,
            ],
        }
    }
}
