use super::*;
#[path = "plans.rs"]
mod plans;

const SEARCH: [&str; 2] = [
    "WITH headings AS (
       SELECT id,revision,group_id,link_revision,json_extract(record,'$.details.title') AS title,
              json_extract(record,'$.state.status') AS status,
              CASE WHEN $1='yes' THEN (SELECT json_group_array(json_extract(value,'$.run_at_ms')) FROM json_each(record,'$.queued')) END AS queued,
              CASE WHEN EXISTS (SELECT 1 FROM org_task_proposals p WHERE p.scope=org_tasks.scope AND p.id=org_tasks.id AND p.revision=org_tasks.revision)
                   THEN 'yes' ELSE 'no' END AS review_only,
              CASE json_extract(record,'$.state.status')
                   WHEN 'waiting_for_followup' THEN json_extract(record,'$.state.run_at_ms')
                   WHEN 'waiting_for_reply' THEN json_extract(record,'$.state.wait.expires_at_ms') END AS due
       FROM org_tasks LEFT JOIN org_task_assignments a ON a.scope=org_tasks.scope AND a.account=json_extract(record,'$.binding.context.read_account') AND a.task=org_tasks.id
       WHERE org_tasks.scope=$2 AND json_extract(record,'$.binding.context.read_account')=$3 AND id>$4
     ), selected AS (
       SELECT * FROM headings
       WHERE ($5='' OR status=$5)
         AND ((($6='' OR due>=CAST($6 AS INTEGER)) AND ($7='' OR due<CAST($7 AS INTEGER)))
           OR EXISTS (SELECT 1 FROM json_each(queued)
             WHERE ($6='' OR value>=CAST($6 AS INTEGER)) AND ($7='' OR value<CAST($7 AS INTEGER))))
         AND ($8='' OR review_only=$8) AND ($9='' OR group_id=$9)
       ORDER BY id LIMIT CAST($10 AS INTEGER)
     ), sized AS (
       SELECT *,sum(length(CAST(title AS BLOB))) OVER (ORDER BY id) AS total FROM selected
     )
     SELECT id,revision,status,review_only,group_id,link_revision,CAST(due AS TEXT),queued,CASE WHEN total<=CAST($11 AS INTEGER) THEN title END,CAST(total AS TEXT) FROM sized ORDER BY id",
    r#"WITH headings AS (
       SELECT id COLLATE "C" AS id,revision,group_id,link_revision,record::jsonb#>>'{details,title}' AS title,
              record::jsonb#>>'{state,status}' AS status,
              CASE WHEN $1='yes' THEN (SELECT jsonb_agg((item->>'run_at_ms')::bigint ORDER BY pos)
                FROM jsonb_array_elements(record::jsonb->'queued') WITH ORDINALITY AS q(item,pos)) END AS queued,
              CASE WHEN EXISTS (SELECT 1 FROM org_task_proposals p WHERE p.scope=org_tasks.scope AND p.id=org_tasks.id AND p.revision=org_tasks.revision)
                   THEN 'yes' ELSE 'no' END AS review_only,
              CASE record::jsonb#>>'{state,status}'
                   WHEN 'waiting_for_followup' THEN (record::jsonb#>>'{state,run_at_ms}')::bigint
                   WHEN 'waiting_for_reply' THEN (record::jsonb#>>'{state,wait,expires_at_ms}')::bigint END AS due
       FROM org_tasks LEFT JOIN org_task_assignments a ON a.scope=org_tasks.scope AND a.account=record::jsonb#>>'{binding,context,read_account}' AND a.task=org_tasks.id
       WHERE org_tasks.scope=$2 AND record::jsonb#>>'{binding,context,read_account}'=$3 AND id COLLATE "C">$4
     ), selected AS (
       SELECT * FROM headings
       WHERE ($5='' OR status=$5)
         AND ((($6='' OR due>=NULLIF($6,'')::bigint) AND ($7='' OR due<NULLIF($7,'')::bigint))
           OR EXISTS (SELECT 1 FROM jsonb_array_elements_text(queued)
             WHERE ($6='' OR value::bigint>=NULLIF($6,'')::bigint) AND ($7='' OR value::bigint<NULLIF($7,'')::bigint)))
         AND ($8='' OR review_only=$8) AND ($9='' OR group_id=$9)
       ORDER BY id LIMIT $10::text::bigint
     ), sized AS (
       SELECT *,sum(octet_length(title)) OVER (ORDER BY id) AS total FROM selected
     )
     SELECT id,revision,status,review_only,group_id,link_revision,due::text,queued::text,CASE WHEN total<=$11::text::numeric THEN title END,total::text FROM sized ORDER BY id"#,
];

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSearch {
    status: Option<String>,
    group_id: Option<String>,
    review_only: Option<bool>,
    #[serde(default)]
    include_queued: bool,
    plans: Option<Vec<serde_json::Value>>,
    #[serde(default, deserialize_with = "milliseconds::optional")]
    scheduled_at_from_ms: Option<i64>,
    #[serde(default, deserialize_with = "milliseconds::optional")]
    scheduled_at_before_ms: Option<i64>,
    limit: Option<NonZeroU32>,
}

impl TaskSearch {
    pub const STATUSES: &[&str] = &[
        "recorded",
        "running",
        "waiting_for_input",
        "waiting_for_followup",
        "waiting_for_reply",
        "waiting_for_action",
        "waiting_for_event",
        "reviewable",
        "completed",
        "cancelled",
    ];

    fn validate(&self, host_limit: NonZeroU32) -> Result<NonZeroU32, Error> {
        if self
            .status
            .as_ref()
            .is_some_and(|s| !Self::STATUSES.contains(&s.as_str()))
        {
            return Err(Error::InvalidInput("unknown task status".into()));
        }
        if let Some(group) = &self.group_id {
            text(group)?;
        }
        if let Some(from) = self.scheduled_at_from_ms {
            time(from)?;
        }
        if let Some(before) = self.scheduled_at_before_ms {
            time(before)?;
            if self.scheduled_at_from_ms.is_some_and(|from| from >= before) {
                return Err(Error::InvalidInput(
                    "task schedule range must have increasing bounds".into(),
                ));
            }
        }
        let limit = self.limit.unwrap_or(host_limit);
        if limit > host_limit {
            return Err(Error::InvalidInput(
                "requested task page exceeds the host limit".into(),
            ));
        }
        Ok(limit)
    }
}

#[derive(Debug, Serialize)]
struct Heading {
    id: TaskId,
    revision: u64,
    title: String,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assignment_revision: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    review_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    scheduled_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    queued_at_ms: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct TaskSearchPage {
    entries: Vec<Heading>,
    next: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_review: Option<plans::Review>,
}

impl TaskSearchPage {
    pub fn next(&self) -> Option<&TaskId> {
        self.next.as_ref()
    }
}

impl ScopedTasks {
    pub async fn search(
        &self,
        binding: &SessionBinding,
        search: TaskSearch,
        after: Option<&TaskId>,
        limits: crate::memory::MemoryLimits,
    ) -> Result<TaskSearchPage, Error> {
        binding.authorize(&self.scope)?;
        let limit = search.validate(limits.page_items)?;
        let scope = serde_json::to_string(&self.scope)?;
        let from = search
            .scheduled_at_from_ms
            .map(|ms| ms.to_string())
            .unwrap_or_default();
        let before = search
            .scheduled_at_before_ms
            .map(|ms| ms.to_string())
            .unwrap_or_default();
        let count = (u64::from(limit.get()) + 1).to_string();
        let bounds = crate::memory::MemoryLimits {
            page_items: limit,
            result_bytes: self.max_bytes.min(limits.result_bytes),
        };
        let size = bounds.result_bytes.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "tasks.search",
                &[SqlStatement {
                    sql: self.sql.dialect().pick(&SEARCH),
                    params: vec![
                        if search.include_queued { "yes" } else { "no" },
                        &scope,
                        binding.context().read_account().as_str(),
                        after.map_or("", TaskId::as_str),
                        search.status.as_deref().unwrap_or_default(),
                        &from,
                        &before,
                        match search.review_only {
                            Some(true) => "yes",
                            Some(false) => "no",
                            None => "",
                        },
                        search.group_id.as_deref().unwrap_or_default(),
                        &count,
                        &size,
                    ],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut page = TaskSearchPage {
            entries: Vec::new(),
            next: None,
            plan_review: None,
        };
        for row in rows.iter().take(limit.get() as usize) {
            let [
                Some(id),
                Some(revision),
                Some(status),
                Some(review_only),
                group_id,
                link_revision,
                due,
                queued,
                title,
                Some(size),
            ] = row.as_slice()
            else {
                return Err(Error::InvalidRecord);
            };
            let Some(title) = title else {
                if page.entries.is_empty() {
                    return Err(Error::BudgetExceeded {
                        required: size.parse().map_err(|_| Error::InvalidRecord)?,
                        allowed: bounds.result_bytes.get(),
                    });
                }
                break;
            };
            let id = TaskId::new(id)?;
            if !TaskSearch::STATUSES.contains(&status.as_str())
                || page
                    .next
                    .as_ref()
                    .or(after)
                    .is_some_and(|cursor| &id <= cursor)
            {
                return Err(Error::InvalidRecord);
            }
            let next = (page.entries.len() + 1 < rows.len()).then(|| id.clone());
            let previous = std::mem::replace(&mut page.next, next);
            page.entries.push(Heading {
                id,
                revision: revision.parse().map_err(|_| Error::InvalidRecord)?,
                title: title.clone(),
                status: status.clone(),
                group_id: group_id.clone().filter(|id| !id.is_empty()),
                assignment_revision: link_revision
                    .as_deref()
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| Error::InvalidRecord)?,
                review_only: match review_only.as_str() {
                    "yes" if status == "recorded" => true,
                    "no" => false,
                    _ => return Err(Error::InvalidRecord),
                },
                queued_at_ms: queued
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?
                    .unwrap_or_default(),
                scheduled_at_ms: due
                    .as_deref()
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| Error::InvalidRecord)?,
            });
            if let Err(error) = bounds.check_result(&page) {
                if page.entries.len() == 1 {
                    return Err(error);
                }
                page.entries.pop();
                page.next = previous;
                break;
            }
        }
        if let Some(plans) = search.plans {
            self.budget(&plans)?;
            let groups = if !self.scope.principal().as_str().starts_with("space:")
                && plans.iter().any(|plan| {
                    plan["ops"]
                        .as_array()
                        .is_some_and(|ops| ops.iter().any(|op| op.get("group").is_some()))
                }) {
                self.groups(binding.context().read_account(), false).await?
            } else {
                Vec::new()
            };
            page.plan_review = Some(plans::review(plans, &page.entries, &groups)?);
        }
        bounds.check_result(&page)?;
        Ok(page)
    }
}
