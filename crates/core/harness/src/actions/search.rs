use super::*;
use crate::SessionBinding;
use std::num::{NonZeroU32, NonZeroUsize};

pub(super) const CREATED: &str = "CREATE TABLE IF NOT EXISTS org_action_created (scope TEXT NOT NULL,id TEXT NOT NULL,created TEXT NOT NULL,PRIMARY KEY(scope,id))";

pub(super) fn stamp<'a>(scope: &'a str, id: &'a ActionId, created: &'a str) -> SqlStatement<'a> {
    SqlStatement {
        sql: "INSERT INTO org_action_created (scope,id,created) SELECT $1,$2,$3 WHERE NOT EXISTS (SELECT 1 FROM org_actions WHERE scope=$1 AND id=$2) ON CONFLICT(scope,id) DO NOTHING",
        params: vec![scope, id.as_str(), created],
    }
}

const SEARCH: [&str; 2] = [
    "WITH eligible AS (
    SELECT a.id, COALESCE(CAST(c.created AS INTEGER), -1) AS stamp,
           COALESCE(json_extract(a.record,'$.message.destination.recipient'),json_extract(a.record,'$.message.destination.conversation')) AS target,
           json_object('id',a.id,'revision',CAST(a.revision AS INTEGER),'origin',json_extract(a.record,'$.origin'),
                       'task',json_extract(a.record,'$.task'),'destination',json_extract(a.record,'$.message.destination'),
                       'status',json_extract(a.record,'$.state.status'),'created_at_ms',CAST(c.created AS INTEGER)) AS metadata
    FROM org_actions a LEFT JOIN org_action_created c ON c.scope=a.scope AND c.id=a.id
    WHERE a.scope=$1 AND json_extract(a.record,'$.message.account')=$2
          AND json_extract(a.record,'$.state.status') IN (SELECT value FROM json_each($3))
          AND ($4='' OR json_extract(a.record,'$.message.destination.kind')=$4 OR ($4='reply' AND json_extract(a.record,'$.message.destination.kind')='addressed_reply'))
          AND (c.created IS NULL OR CAST(c.created AS INTEGER)>=CAST($5 AS INTEGER))
), candidates AS (
    SELECT id,stamp,metadata FROM eligible
    WHERE (stamp<CAST($6 AS INTEGER) OR (stamp=CAST($6 AS INTEGER) AND id>$7))
          AND ($8='' OR instr(lower(target),$8)>0 OR length(target)<>length(CAST(target AS BLOB))
               OR EXISTS (
                   SELECT 1 FROM (
                       SELECT value FROM json_each(eligible.metadata,'$.destination.envelope.source.to')
                       UNION ALL SELECT value FROM json_each(eligible.metadata,'$.destination.envelope.cc')
                   ) WHERE instr(lower(value),$8)>0 OR length(value)<>length(CAST(value AS BLOB))
               ))
    ORDER BY stamp DESC,id LIMIT $9
), sized AS (
    SELECT *,sum(length(CAST(metadata AS BLOB))) OVER (ORDER BY stamp DESC,id) AS total FROM candidates
)
SELECT CASE WHEN total<=CAST($10 AS INTEGER) THEN metadata END, CAST(total AS TEXT) FROM sized ORDER BY stamp DESC,id",
    r#"WITH eligible AS (
    SELECT a.id COLLATE "C" AS id, COALESCE(c.created::bigint, -1) AS stamp,
           COALESCE(a.record::jsonb#>>'{message,destination,recipient}',a.record::jsonb#>>'{message,destination,conversation}') AS target,
           jsonb_build_object('id',a.id,'revision',a.revision::numeric,'origin',a.record::jsonb->>'origin',
                              'task',a.record::jsonb->>'task','destination',a.record::jsonb#>'{message,destination}',
                              'status',a.record::jsonb#>>'{state,status}','created_at_ms',c.created::bigint)::text AS metadata
    FROM org_actions a LEFT JOIN org_action_created c ON c.scope=a.scope AND c.id=a.id
    WHERE a.scope=$1 AND a.record::jsonb->'message'->>'account'=$2
          AND a.record::jsonb#>>'{state,status}' IN (SELECT jsonb_array_elements_text($3::text::jsonb))
          AND ($4='' OR a.record::jsonb#>>'{message,destination,kind}'=$4 OR ($4='reply' AND a.record::jsonb#>>'{message,destination,kind}'='addressed_reply'))
          AND (c.created IS NULL OR c.created::bigint>=$5::text::bigint)
), candidates AS (
    SELECT id,stamp,metadata FROM eligible
    WHERE (stamp<$6::text::bigint OR (stamp=$6::text::bigint AND id>$7))
          AND ($8='' OR strpos(lower(target COLLATE "C"),$8)>0 OR char_length(target)<>octet_length(target)
               OR EXISTS (
                   SELECT 1 FROM jsonb_array_elements_text((metadata::jsonb#>'{destination,envelope,source,to}') ||
                       (metadata::jsonb#>'{destination,envelope,cc}')) AS recipient(value)
                   WHERE strpos(lower(value COLLATE "C"),$8)>0 OR char_length(value)<>octet_length(value)
               ))
    ORDER BY stamp DESC,id LIMIT $9::text::bigint
), sized AS (
    SELECT *,sum(octet_length(metadata)) OVER (ORDER BY stamp DESC,id) AS total FROM candidates
)
SELECT CASE WHEN total<=$10::text::numeric THEN metadata END, total::text FROM sized ORDER BY stamp DESC,id"#,
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    PendingReview,
    Approved,
    Executing,
    OutcomeUnknown,
    Rejected,
    Accepted,
    Verified,
    Dismissed,
    Expired,
}

const OUTSTANDING: &[Status] = &[
    Status::PendingReview,
    Status::Approved,
    Status::Executing,
    Status::OutcomeUnknown,
    Status::Rejected,
];

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    NewMessage,
    Reply,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSearch {
    statuses: Option<Vec<Status>>,
    kind: Option<Kind>,
    recipient: Option<String>,
    since_hours: Option<NonZeroU32>,
    limit: Option<NonZeroU32>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: ActionId,
    revision: u64,
    origin: SessionId,
    task: TaskId,
    destination: Destination,
    status: Status,
    created_at_ms: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct SearchPage {
    account: AccountId,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    at: i64,
    id: ActionId,
    since: i64,
    query: String,
}

impl Cursor {
    fn encode(&self) -> Result<String, Error> {
        Ok(serde_json::to_string(self)?)
    }
}

impl ScopedActions {
    pub async fn search(
        &self,
        binding: &SessionBinding,
        search: ActionSearch,
        after: Option<&str>,
        max_items: NonZeroU32,
        bytes: NonZeroUsize,
    ) -> Result<SearchPage, Error> {
        binding.authorize(&self.scope)?;
        let scope = serde_json::to_string(&self.scope)?;
        let account = binding.context().read_account();
        let limit = search.limit.unwrap_or(max_items);
        let statuses = search.statuses.as_deref().unwrap_or(OUTSTANDING);
        let needle = search
            .recipient
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if limit > max_items
            || statuses.is_empty()
            || (search.recipient.is_some() && needle.is_empty())
        {
            return Err(transition(
                "specify nonempty filters and a limit within the account page size",
            ));
        }
        let query = nanocode_digest::blake3(&serde_json::to_vec(&(&scope, account, &search))?)
            .to_hex()
            .to_string();
        let cursor = after.map(serde_json::from_str::<Cursor>).transpose()?;
        if cursor.as_ref().is_some_and(|c| c.query != query) {
            return Err(transition(
                "use the same account and search for the next page",
            ));
        }
        let since = match (&cursor, search.since_hours) {
            (Some(c), _) => c.since,
            (_, Some(hours)) => {
                i64::try_from(nanocode_platform::unix_millis()).map_err(|_| Error::InvalidRecord)?
                    - i64::from(hours.get()) * 3_600_000
            }
            _ => 0,
        };
        let statuses = serde_json::to_string(statuses)?;
        let kind = match search.kind {
            Some(Kind::NewMessage) => "new_message",
            Some(Kind::Reply) => "reply",
            None => "",
        };
        let at = cursor.as_ref().map_or(i64::MAX, |c| c.at).to_string();
        let count = (u64::from(limit.get()) + 1).to_string();
        let cutoff = since.to_string();
        let size = bytes.to_string();
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "actions.search",
                &[SqlStatement {
                    sql: self.store.sql.dialect().pick(&SEARCH),
                    params: vec![
                        &scope,
                        account.as_str(),
                        &statuses,
                        kind,
                        &cutoff,
                        &at,
                        cursor.as_ref().map_or("", |c| c.id.as_str()),
                        &needle,
                        &count,
                        &size,
                    ],
                }],
            )
            .await?;
        let rows = rows.first().ok_or(Error::InvalidRecord)?;
        let mut page = SearchPage {
            account: account.clone(),
            entries: Vec::new(),
            next: None,
        };
        for (index, row) in rows.iter().take(limit.get() as usize).enumerate() {
            let [record, Some(size)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let Some(record) = record else {
                if index == 0 {
                    return Err(Error::BudgetExceeded {
                        required: size.parse().map_err(|_| Error::InvalidRecord)?,
                        allowed: bytes.get(),
                    });
                }
                break;
            };
            let mut entry: Entry = serde_json::from_str(record)?;
            let contains = |s: &String| s.to_lowercase().contains(&needle);
            let matched = match &entry.destination {
                Destination::NewMessage { recipient } => contains(recipient),
                Destination::Reply { conversation, .. } => contains(conversation),
                Destination::AddressedReply {
                    conversation,
                    envelope,
                    ..
                } => {
                    contains(conversation) || envelope.to().iter().chain(&envelope.cc).any(contains)
                }
            };
            entry.destination = entry.destination.heading();
            let next = if index + 1 < rows.len() {
                Some(
                    Cursor {
                        at: entry.created_at_ms.unwrap_or(-1),
                        id: entry.id.clone(),
                        since,
                        query: query.clone(),
                    }
                    .encode()?,
                )
            } else {
                None
            };
            let previous = std::mem::replace(&mut page.next, next);
            if matched {
                page.entries.push(entry);
            }
            if let Err(e) = budget(&page, bytes) {
                if index == 0 {
                    return Err(e);
                }
                if matched {
                    page.entries.pop();
                }
                page.next = previous;
                break;
            }
        }
        budget(&page, bytes)?;
        Ok(page)
    }
}
