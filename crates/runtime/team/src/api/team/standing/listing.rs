use super::*;
use nanocode_durability_core::{SqlAccess, SqlStatement};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub(super) limit: NonZeroU32,
    pub(super) after: Option<TaskId>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Last {
    status: String,
    at_ms: i64,
}

impl Last {
    pub(super) fn from_receipt(receipt: &Value, at_ms: i64) -> Result<Self> {
        let status = receipt["result"]["status"]
            .as_str()
            .ok_or(Error::InvalidRecord)?
            .to_owned();
        Ok(Self { status, at_ms })
    }
}

const LIST: &str = "SELECT scope,json_object(
    'status',json_extract(record,'$.phase.status'),
    'origin',json_extract(record,'$.origin'),
    'revision',json_extract(record,'$.revision'),
    'runs',json_extract(record,'$.runs'),
    'next_ms',json_extract(record,'$.phase.due_ms'),
    'last',json_extract(record,'$.last'))
    FROM org_attention WHERE scope>$1 AND scope<$2 ORDER BY scope LIMIT $3";

impl Team {
    pub async fn standing_list(
        &self,
        principal: &PrincipalId,
        project: &ProjectId,
        page: Page,
    ) -> Result<Value> {
        let directory = self.directory.load().await?;
        let access = directory.access(principal)?;
        let scope = access.scope();
        if !matches!(self.admission, Admission::Hosted)
            || scope.project() != project
            || page.limit > self.policy.memory_page_items
        {
            return Err(Error::AccessDenied.into());
        }
        let mut prefix = serde_json::to_string(&("standing", scope))?;
        prefix.pop();
        prefix.push(',');
        let lower = match page.after {
            Some(after) => serde_json::to_string(&("standing", scope, after))?,
            None => prefix.clone(),
        };
        let upper = prefix + "\u{10ffff}";
        let count = page.limit.get();
        let limit = (u64::from(count) + 1).to_string();
        source::schema(self).await?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "standing.list",
                &[SqlStatement {
                    sql: LIST,
                    params: vec![&lower, &upper, &limit],
                }],
            )
            .await?;
        let mut items = Vec::new();
        let mut next = Value::Null;
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(key), Some(body)] = row.as_slice() else {
                return Err(Error::InvalidRecord.into());
            };
            let (kind, owner, id): (String, Scope, TaskId) = serde_json::from_str(key)?;
            if kind != "standing" || &owner != scope {
                return Err(Error::AccessDenied.into());
            }
            if items.len() == count as usize {
                next = items
                    .last()
                    .map(|v: &Value| v["assignment"].clone())
                    .ok_or(Error::InvalidRecord)?;
                break;
            }
            let mut entry: Value = serde_json::from_str(body)?;
            entry["assignment"] = json!(id);
            items.push(entry);
        }
        let result = json!({"items":items,"next":next});
        let allowed = self.policy.request_bytes.get();
        let required = serde_json::to_vec(&result)?.len();
        if required > allowed {
            return Err(Error::BudgetExceeded { required, allowed }.into());
        }
        Ok(result)
    }
}
