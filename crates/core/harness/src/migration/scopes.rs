use crate::{
    AccountId, Error, OrganizationId, PrincipalId, Scope, SpaceId,
    memory::MemoryScope,
    organization::{Organization, SpaceRole},
};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement, StoreFuture};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const TABLES: [&str; 2] = [
    "SELECT name FROM sqlite_master WHERE type='table' AND (name LIKE 'org_%' OR name='planning')",
    "SELECT relname::text FROM pg_class WHERE relkind IN ('r','p') AND pg_table_is_visible(oid) AND (relname LIKE 'org_%' OR relname='planning')",
];

struct Column {
    table: &'static str,
    read: &'static str,
    write: &'static str,
}

macro_rules! columns {
    ($($name:literal => $($field:literal),+;)+) => { &[$($(Column {
        table: $name,
        read: concat!("SELECT DISTINCT ", $field, " FROM ", $name, " WHERE ", $field, " LIKE '%\"project\":%'"),
        write: concat!("UPDATE ", $name, " SET ", $field, "=$1 WHERE ", $field, "=$2"),
    },)+)+] };
}

const COLUMNS: &[Column] = columns! {
    "org_cloud_host" => "owner";
    "org_chat_host" => "state";
    "org_history_host" => "binding";
    "org_review_host" => "state";
    "org_hand_host" => "state";
    "org_memory" => "space","record";
    "org_memory_receipts" => "space";
    "org_memory_citations" => "space";
    "org_memory_guidance" => "space","review";
    "org_memory_terms" => "space";
    "org_scope_records" => "scope","record";
    "org_session_bindings" => "binding";
    "org_retired_sessions" => "scope";
    "org_session_recall" => "scope";
    "org_session_starts" => "state";
    "org_conversations" => "body";
    "org_deferred_reads" => "record";
    "org_procedure_review" => "body";
    "org_turn_queue" => "body";
    "org_private_reply" => "scope","record";
    "org_tasks" => "scope","record";
    "org_archived_tasks" => "scope";
    "org_task_input" => "scope";
    "org_task_origins" => "scope";
    "org_task_delegations" => "scope","intent";
    "org_task_proposals" => "scope";
    "org_task_outbox" => "scope","event";
    "org_task_attempts" => "scope","record";
    "org_task_attempt_finishes" => "scope","record";
    "org_task_assignments" => "scope";
    "org_task_groups" => "scope";
    "org_task_quota" => "caller","record";
    "org_actions" => "scope","record";
    "org_action_outbox" => "scope","event";
    "org_action_input" => "scope";
    "org_action_created" => "scope";
    "org_artifact_heads" => "scope","record";
    "org_artifact_versions" => "scope","record";
    "org_member_clock" => "scope";
    "org_catalog" => "scope","record";
    "org_attention" => "scope","record";
    "org_attention_results" => "scope","record";
    "org_space_turns" => "record";
    "org_space_messages" => "space","record";
    "org_space_refusals" => "space";
    "org_space_steers" => "record";
    "org_space_triage" => "space","record";
    "org_crm_runs" => "scope","record";
    "org_crm_sources" => "scope","record";
    "org_crm_semantic" => "scope","record";
    "org_crm_claims" => "owner";
};

#[derive(Default)]
struct Upgrade {
    directory: BTreeMap<OrganizationId, Organization>,
    bootstrap: BTreeMap<OrganizationId, PrincipalId>,
    grants: BTreeMap<(OrganizationId, String), BTreeMap<PrincipalId, SpaceRole>>,
    members: BTreeMap<(OrganizationId, PrincipalId), String>,
    notes: BTreeSet<(OrganizationId, String)>,
}

fn conflict() -> Error {
    Error::InvalidInput("scope upgrade would merge private histories or change note access; reconcile the original directory before retrying".into())
}

impl Upgrade {
    fn member(&mut self, org: &OrganizationId, who: PrincipalId, group: &str) -> Result<(), Error> {
        if !who.is_member() {
            return if who.as_str() == group {
                Ok(())
            } else {
                Err(conflict())
            };
        }
        SpaceId::new(group)?;
        if self
            .members
            .insert((org.clone(), who), group.to_owned())
            .is_some_and(|p| p != group)
        {
            return Err(conflict());
        }
        Ok(())
    }

    fn load(&mut self, row: &str) -> Result<(), Error> {
        let mut record: Value = serde_json::from_str(row)?;
        let org: OrganizationId = serde_json::from_value(record["organization"].clone())?;
        for (name, membership) in record["members"]
            .as_object_mut()
            .ok_or(Error::InvalidRecord)?
        {
            if membership["status"] != "active" {
                continue;
            }
            let who = PrincipalId::new(name)?;
            let fields = membership.as_object_mut().ok_or(Error::InvalidRecord)?;
            let Value::String(group) = fields.remove("project").ok_or(Error::InvalidRecord)? else {
                return Err(Error::InvalidRecord);
            };
            let role = match fields
                .remove("project_access")
                .as_ref()
                .and_then(Value::as_str)
            {
                Some("write") => SpaceRole::Contributor,
                Some("read") => SpaceRole::Viewer,
                _ => return Err(Error::InvalidRecord),
            };
            self.member(&org, who.clone(), &group)?;
            self.grants
                .entry((org.clone(), group))
                .or_default()
                .insert(who, role);
        }
        self.directory.insert(org, serde_json::from_value(record)?);
        Ok(())
    }

    fn visit(&mut self, value: &Value, encoded: &mut String) -> Result<(), Error> {
        if let Value::Object(map) = value {
            if map.len() == 3
                && let Some(group) = value["project"].as_str()
                && let Some(id) = value["organization"].as_str()
            {
                let org = OrganizationId::new(id)?;
                let (old, new) = if let Some(name) = value["principal"].as_str() {
                    let who = PrincipalId::new(name)?;
                    self.member(&org, who.clone(), group)?;
                    (
                        serde_json::to_string(value)?,
                        serde_json::to_string(&Scope::new(org, who))?,
                    )
                } else if value["visibility"] == "project" {
                    let space = if let Some(name) = group.strip_prefix("space:") {
                        SpaceId::new(name)?
                    } else {
                        SpaceId::new(group)?;
                        self.notes.insert((org.clone(), group.to_owned()));
                        SpaceId::new(format!("notes-{group}"))?
                    };
                    (
                        format!(
                            r#"{{"visibility":"project","organization":"{id}","project":"{group}"}}"#
                        ),
                        serde_json::to_string(&MemoryScope::Space {
                            organization: org,
                            space,
                        })?,
                    )
                } else {
                    return Ok(());
                };
                let sorted = serde_json::to_string(value)?;
                if encoded.contains(&old) {
                    *encoded = encoded.replace(&old, &new);
                }
                if old != sorted && encoded.contains(&sorted) {
                    *encoded = encoded.replace(&sorted, &new);
                }
                return Ok(());
            }
            for item in map.values() {
                self.visit(item, encoded)?
            }
        } else if let Value::Array(items) = value {
            for item in items {
                self.visit(item, encoded)?
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<Organization>, Error> {
        for (org, group) in self.notes {
            let key = (org.clone(), group.clone());
            if !self.directory.contains_key(&org) {
                let owner = self.bootstrap.remove(&org).ok_or_else(conflict)?;
                if self.members.get(&(org.clone(), owner.clone())) != Some(&group) {
                    return Err(conflict());
                }
                self.directory.insert(
                    org.clone(),
                    Organization::new(&Scope::new(org.clone(), owner.clone())),
                );
                self.grants.insert(
                    key.clone(),
                    BTreeMap::from([(owner, SpaceRole::Contributor)]),
                );
            }
            let members = self.grants.remove(&key).ok_or_else(conflict)?;
            let directory = self.directory.get_mut(&org).ok_or_else(conflict)?;
            let owner = if members.get(&directory.owner) == Some(&SpaceRole::Contributor) {
                directory.owner.clone()
            } else {
                members
                    .iter()
                    .find(|(_, role)| **role == SpaceRole::Contributor)
                    .ok_or_else(conflict)?
                    .0
                    .clone()
            };
            let id = SpaceId::new(format!("notes-{group}"))?;
            let account = AccountId::new(format!("space-{}", id.as_str()))?;
            directory.create_space(
                &owner,
                id.clone(),
                format!("Notes · {group}"),
                String::new(),
                account,
            )?;
            directory
                .spaces
                .get_mut(&id)
                .ok_or(Error::InvalidRecord)?
                .members = members;
        }
        Ok(self.directory.into_values().collect())
    }
}

fn attention(record: &mut Value) -> Result<(), Error> {
    for phase in ["Running", "Waiting"] {
        let Some(settings) = record
            .pointer_mut(&format!("/phase/{phase}/grant/policy/priorities"))
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        if settings.remove("project").is_some_and(|pin| !pin.is_null()) {
            record["phase"] = Value::from("Paused");
            record["priority"] = Value::Null;
            let revision = record["revision"].as_u64().ok_or(Error::InvalidRecord)?;
            record["revision"] = Value::from(revision.checked_add(1).ok_or(Error::InvalidRecord)?);
        }
    }
    Ok(())
}

async fn column(sql: &dyn Sql, statement: &'static str) -> Result<Vec<String>, Error> {
    let data = sql
        .run(
            SqlAccess::Read,
            "org.scope_column",
            &[SqlStatement {
                sql: statement,
                params: vec![],
            }],
        )
        .await?;
    data.into_iter()
        .next()
        .ok_or(Error::InvalidRecord)?
        .into_iter()
        .map(|row| row.into_iter().next().flatten().ok_or(Error::InvalidRecord))
        .collect()
}

fn planning(old: &str) -> Result<String, Error> {
    let mut value: Value = serde_json::from_str(old)?;
    let groups = value["suppressed"]
        .as_object_mut()
        .ok_or(Error::InvalidRecord)?;
    let mut all = serde_json::Map::new();
    for group in groups.values() {
        for (id, item) in group.as_object().ok_or(Error::InvalidRecord)? {
            if all
                .insert(id.clone(), item.clone())
                .is_some_and(|prev| prev != *item)
            {
                return Err(conflict());
            }
        }
    }
    *groups = all;
    let plan: crate::planning::Planning = serde_json::from_value(value)?;
    Ok(serde_json::to_string(&plan)?)
}

const DIRECTORY: &str =
    "SELECT record FROM org_directory WHERE record LIKE '%\"project_access\":%'";
const PLANS: &str = "SELECT record FROM planning WHERE record LIKE '%\"suppressed\":%'";
const STORE:&str="INSERT INTO org_directory(scope,revision,record) VALUES ($1,$2,$3)
 ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision, record=CASE WHEN org_directory.revision=$4 THEN excluded.record END";

pub(super) fn upgrade_scopes(sql: &dyn Sql) -> StoreFuture<'_, Result<(), Error>> {
    Box::pin(async move {
        let tables: BTreeSet<_> = column(sql, sql.dialect().pick(&TABLES))
            .await?
            .into_iter()
            .collect();
        if tables.contains("org_scope_version") {
            return Ok(());
        }
        let mut upgrade = Upgrade::default();
        let mut updates = Vec::new();
        if tables.contains("org_directory") {
            for row in column(sql, DIRECTORY).await? {
                upgrade.load(&row)?
            }
        }
        for col in COLUMNS.iter().filter(|c| tables.contains(c.table)) {
            for old in column(sql, col.read).await? {
                let mut value: Value = serde_json::from_str(&old)?;
                let mut new = old.clone();
                if col.table == "org_cloud_host" {
                    upgrade.bootstrap.insert(
                        serde_json::from_value(value["organization"].clone())?,
                        serde_json::from_value(value["principal"].clone())?,
                    );
                }
                let revision = value["revision"].clone();
                if col.table == "org_attention" && value.get("phase").is_some() {
                    attention(&mut value)?;
                    new = serde_json::to_string(&value)?;
                }
                upgrade.visit(&value, &mut new)?;
                if old == new {
                    continue;
                }
                if col.table == "org_attention" && value["revision"] != revision {
                    updates.push((
                        "UPDATE org_attention SET record=$1,revision=$2 WHERE record=$3",
                        vec![new, value["revision"].to_string(), old],
                    ));
                } else {
                    updates.push((col.write, vec![new, old]));
                }
            }
        }
        if tables.contains("planning") {
            for old in column(sql, PLANS).await? {
                updates.push((
                    "UPDATE planning SET record=$1 WHERE record=$2",
                    vec![planning(&old)?, old],
                ));
            }
        }
        let directories = upgrade.finish()?;
        if !directories.is_empty() {
            updates.push((crate::organization::SCHEMA, vec![]));
        }
        for mut org in directories {
            let base = org.revision;
            org.revision = base.checked_add(1).ok_or(Error::InvalidRecord)?;
            updates.push((
                STORE,
                vec![
                    org.organization.as_str().to_owned(),
                    org.revision.to_string(),
                    serde_json::to_string(&org)?,
                    base.to_string(),
                ],
            ));
        }
        updates.push((
            "CREATE TABLE IF NOT EXISTS org_scope_version (version TEXT PRIMARY KEY)",
            vec![],
        ));
        updates.push((
            "INSERT INTO org_scope_version(version) VALUES ('1') ON CONFLICT DO NOTHING",
            vec![],
        ));
        let changes: Vec<_> = updates
            .iter()
            .map(|(sql, values)| SqlStatement {
                sql,
                params: values.iter().map(String::as_str).collect(),
            })
            .collect();
        sql.run(SqlAccess::Schema, "org.upgrade_scopes", &changes)
            .await?;
        Ok(())
    })
}
