use super::*;
use nanocode_durability_core::{SqlAccess, SqlStatement};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Policy {
    #[default]
    All,
    Latest {
        keep: NonZeroU32,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    History {
        archived: bool,
        limit: NonZeroU32,
        before: Option<NonZeroU32>,
    },
    Preview {
        policy: Policy,
    },
    Apply {
        policy: Policy,
        proof: String,
    },
    Pin {
        revision: u64,
        number: NonZeroU32,
        pinned: bool,
    },
}

#[derive(Default, Deserialize, Serialize)]
struct Settings {
    revision: u64,
    policy: Policy,
    pins: BTreeSet<NonZeroU32>,
}

const COUNTS: &str = "WITH receipts AS (
 SELECT record FROM org_attention WHERE scope>$1 AND scope<$2
)
SELECT CAST(COUNT(*) AS TEXT),CAST(COUNT(*) FILTER (WHERE json_extract(record,'$.result.status')='completed' AND json_extract(record,'$.number') NOT IN (SELECT value FROM json_each($3))) AS TEXT) FROM receipts";

const PAGE: &str = "WITH bucket AS (
 SELECT record FROM org_attention WHERE scope>$1 AND scope<$2
), receipts AS (
 SELECT json_extract(record,'$.number') AS number,
        json_extract(record,'$.result.status') AS status,
        json_extract(record,'$.scheduled_ms') AS scheduled_ms,
        json_extract(record,'$.ended_ms') AS ended_ms,
        json_extract(record,'$.number') IN (SELECT value FROM json_each($3)) AS pinned
 FROM bucket
), ranked AS (
 SELECT *, CASE WHEN status='completed' AND NOT pinned
      THEN COUNT(*) FILTER (WHERE status='completed' AND NOT pinned) OVER (ORDER BY number DESC)
      ELSE 0 END AS rank
 FROM receipts
)
SELECT json_object('number',number,'status',status,'scheduled_ms',scheduled_ms,
                   'ended_ms',ended_ms,'pinned',json(CASE WHEN pinned THEN 'true' ELSE 'false' END))
FROM ranked
WHERE (rank>CAST($4 AS INTEGER))=CAST($5 AS INTEGER)
      AND ($6='' OR number<CAST($6 AS INTEGER))
ORDER BY number DESC LIMIT CAST($7 AS INTEGER)";

const CURRENT: &str = "SELECT COALESCE((SELECT revision FROM org_attention WHERE scope=$1),'0')
 WHERE EXISTS(SELECT 1 FROM org_attention WHERE scope=$2 AND revision=$3)
 AND EXISTS(SELECT 1 FROM org_directory WHERE scope=$4 AND revision=$5)";

const SAVE: &str = "INSERT INTO org_attention(scope,revision,record)
 SELECT $1,$2,$3 WHERE ($4='0' OR EXISTS(SELECT 1 FROM org_attention WHERE scope=$1 AND revision=$4))
 AND EXISTS(SELECT 1 FROM org_attention WHERE scope=$5 AND revision=$6)
 AND EXISTS(SELECT 1 FROM org_directory WHERE scope=$7 AND revision=$8)
 ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision,record=excluded.record
 WHERE org_attention.revision=$4 RETURNING revision";

struct Archive<'a> {
    team: &'a Team,
    scope: &'a Scope,
    id: &'a TaskId,
    assignment: &'a State,
    directory: u64,
    key: String,
    lower: String,
    upper: String,
    settings: Settings,
}

impl Archive<'_> {
    async fn current(&self) -> Result<()> {
        let assignment = serde_json::to_string(&("standing", self.scope, self.id))?;
        let current = self.assignment.revision.to_string();
        let directory = self.directory.to_string();
        let rows = self
            .team
            .sql
            .run(
                SqlAccess::Read,
                "standing.retention.current",
                &[SqlStatement {
                    sql: CURRENT,
                    params: vec![
                        &self.key,
                        &assignment,
                        &current,
                        self.scope.organization().as_str(),
                        &directory,
                    ],
                }],
            )
            .await?;
        let revision = self.settings.revision.to_string();
        if rows
            .first()
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            != Some(&revision)
        {
            return Err(Error::RevisionConflict.into());
        }
        Ok(())
    }
    async fn preview(&self, policy: Policy) -> Result<Value> {
        let pins = serde_json::to_string(&self.settings.pins)?;
        let rows = self
            .team
            .sql
            .run(
                SqlAccess::Read,
                "standing.retention.preview",
                &[SqlStatement {
                    sql: COUNTS,
                    params: vec![&self.lower, &self.upper, &pins],
                }],
            )
            .await?;
        let [Some(total), Some(eligible)] = rows
            .first()
            .and_then(|rows| rows.first())
            .ok_or(Error::InvalidRecord)?
            .as_slice()
        else {
            return Err(Error::InvalidRecord.into());
        };
        let total: u32 = total.parse().map_err(|_| Error::InvalidRecord)?;
        let eligible: u32 = eligible.parse().map_err(|_| Error::InvalidRecord)?;
        let archived = match policy {
            Policy::All => 0,
            Policy::Latest { keep } => eligible.saturating_sub(keep.get()),
        };
        let mut review = json!({
            "policy":policy, "revision":self.settings.revision,
            "assignment_revision":self.assignment.revision,
            "protected":total-eligible, "visible":total-archived, "archived":archived,
        });
        review["proof"] = json!(source::digest(&(
            &self.key,
            self.directory,
            &self.settings,
            &review
        ))?);
        self.current().await?;
        Ok(review)
    }

    async fn page(
        &self,
        archived: bool,
        limit: NonZeroU32,
        before: Option<NonZeroU32>,
    ) -> Result<Value> {
        if limit > self.team.policy.memory_page_items {
            return Err(Error::AccessDenied.into());
        }
        let pins = serde_json::to_string(&self.settings.pins)?;
        let keep = match self.settings.policy {
            Policy::All => u32::MAX,
            Policy::Latest { keep } => keep.get(),
        }
        .to_string();
        let before = before.map(|n| n.to_string()).unwrap_or_default();
        let count = (u64::from(limit.get()) + 1).to_string();
        let rows = self
            .team
            .sql
            .run(
                SqlAccess::Read,
                "standing.retention.page",
                &[SqlStatement {
                    sql: PAGE,
                    params: vec![
                        &self.lower,
                        &self.upper,
                        &pins,
                        &keep,
                        if archived { "1" } else { "0" },
                        &before,
                        &count,
                    ],
                }],
            )
            .await?;
        let mut items = Vec::new();
        let mut next = Value::Null;
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            if items.len() == limit.get() as usize {
                next = items
                    .last()
                    .map(|v: &Value| v["number"].clone())
                    .ok_or(Error::InvalidRecord)?;
                break;
            }
            let [Some(body)] = row.as_slice() else {
                return Err(Error::InvalidRecord.into());
            };
            items.push(serde_json::from_str::<Value>(body)?);
        }
        let response = json!({"policy":self.settings.policy,"revision":self.settings.revision,
            "assignment_revision":self.assignment.revision,"archived":archived,"items":items,"next":next});
        let allowed = self.team.policy.request_bytes.get();
        let required = serde_json::to_vec(&response)?.len();
        if required > allowed {
            return Err(Error::BudgetExceeded { required, allowed }.into());
        }
        self.current().await?;
        Ok(response)
    }

    async fn commit(mut self) -> Result<Value> {
        let prior = self.settings.revision.to_string();
        self.settings.revision = self
            .settings
            .revision
            .checked_add(1)
            .ok_or(Error::InvalidRecord)?;
        let revision = self.settings.revision.to_string();
        let record = serde_json::to_string(&self.settings)?;
        let allowed = self.team.policy.workspace_bytes.get();
        if record.len() > allowed {
            return Err(Error::BudgetExceeded {
                required: record.len(),
                allowed,
            }
            .into());
        }
        let assignment = serde_json::to_string(&("standing", self.scope, self.id))?;
        let current = self.assignment.revision.to_string();
        let directory = self.directory.to_string();
        let rows = self
            .team
            .sql
            .transaction(
                "standing.retention.save",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![
                        &self.key,
                        &revision,
                        &record,
                        &prior,
                        &assignment,
                        &current,
                        self.scope.organization().as_str(),
                        &directory,
                    ],
                }],
            )
            .await?;
        if rows
            .first()
            .and_then(|r| r.first())
            .and_then(|r| r.first())
            .and_then(Option::as_deref)
            != Some(&revision)
        {
            return Err(Error::RevisionConflict.into());
        }
        Ok(json!({"revision":self.settings.revision,"policy":self.settings.policy}))
    }
}

pub(super) async fn handle(
    team: &Team,
    scope: &Scope,
    id: &TaskId,
    assignment: &State,
    directory: u64,
    command: Command,
) -> Result<Value> {
    if matches!(assignment.phase, Phase::Empty) {
        return Err(Error::NotFound.into());
    }
    let key = ("retention", scope, id);
    let mut lower = serde_json::to_string(&("occurrence", scope, id))?;
    lower.pop();
    lower.push(',');
    let mut archive = Archive {
        team,
        scope,
        id,
        assignment,
        directory,
        key: serde_json::to_string(&key)?,
        upper: format!("{lower}\u{10ffff}"),
        lower,
        settings: source::load(team, &key).await?,
    };
    match command {
        Command::History {
            archived,
            limit,
            before,
        } => archive.page(archived, limit, before).await,
        Command::Preview { policy } => archive.preview(policy).await,
        Command::Apply { policy, proof } => {
            if archive.preview(policy).await?["proof"] != proof {
                return Err(Error::RevisionConflict.into());
            }
            archive.settings.policy = policy;
            archive.commit().await
        }
        Command::Pin {
            revision,
            number,
            pinned,
        } => {
            if revision != archive.settings.revision {
                return Err(Error::RevisionConflict.into());
            }
            let receipt: Value = source::load(team, &("occurrence", scope, id, number)).await?;
            if receipt["result"]["status"] != "completed" {
                return Err(Error::AccessDenied.into());
            }
            if pinned {
                archive.settings.pins.insert(number);
            } else {
                archive.settings.pins.remove(&number);
            }
            archive.commit().await
        }
    }
}
