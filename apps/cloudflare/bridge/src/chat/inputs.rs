use super::*;

/// Only sizes and wire boundaries cross the bridge: the full history can exceed
/// the command limit too. Dispatch still checks the final, encoded request.
#[derive(Deserialize)]
pub struct Item {
    kind: Kind,
    bytes: u32,
    saving: u32,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Fixed,
    User,
    Prompt,
    Answer,
    Call,
    Other,
}

pub(super) fn fit(
    items: &[Item],
    bytes: u64,
    notice: u32,
    limit: u32,
    rejected: Option<u32>,
) -> Value {
    // A provider can reject a summary below the host limit. Aim for half
    // the rejected size, keeping the newest exchange even if it needs more.
    let target = rejected.map_or(limit, |n| limit.min(n / 2));
    let mut need = bytes.saturating_sub(u64::from(target));
    if need == 0 {
        return Value::Null;
    }
    // Keep the newest possible suffix. A summary request can precede the new
    // prompt; cut only between exchanges, never between a call and its result.
    let mut saved = 0_u64;
    let mut cut = 0;
    let current = items.iter().rposition(|item| item.kind == Kind::Prompt);
    for (i, item) in items.iter().enumerate() {
        if current == Some(i)
            || (i > 0
                && items[i - 1].kind == Kind::Answer
                && matches!(item.kind, Kind::User | Kind::Prompt))
        {
            cut = i;
            if saved.saturating_sub(u64::from(notice)) >= need || current == Some(i) {
                break;
            }
        }
        if item.kind != Kind::Fixed {
            saved += u64::from(item.bytes);
        }
    }
    let omit: Vec<_> = (0..cut).filter(|&i| items[i].kind != Kind::Fixed).collect();
    saved = omit.iter().map(|&i| u64::from(items[i].bytes)).sum();
    if !omit.is_empty() {
        need = need.saturating_add(u64::from(notice));
    }
    // In one long exchange retain call IDs and the newest batch of results.
    let mut shorten = Vec::new();
    if let Some(last) = items.iter().rposition(|item| item.kind == Kind::Call) {
        for (i, item) in items.iter().enumerate().take(last).skip(cut) {
            if saved >= need {
                break;
            }
            if item.saving > 0 {
                shorten.push(i);
                saved += u64::from(item.saving);
            }
        }
    }
    if saved < need && rejected.is_none() {
        return Value::Null;
    }
    json!({"omit":omit,"shorten":shorten})
}

async fn schema(sql: &dyn Sql) -> Result<(), Error> {
    sql.run(SqlAccess::Schema,"turn_inputs.schema",&[SqlStatement{
        sql:"CREATE TABLE IF NOT EXISTS org_turn_inputs (session TEXT NOT NULL, request TEXT NOT NULL, evidence TEXT NOT NULL, PRIMARY KEY (session,request))",
        params:vec![],
    }]).await?;
    Ok(())
}

pub(super) async fn observe(
    sql: &dyn Sql,
    state: &State,
    request: &RequestId,
    log: &ConversationLog,
    input: Option<remorse::prompt::TurnInputs>,
    limit: std::num::NonZeroUsize,
) -> Result<Value, Error> {
    let conversation = log.load().await?;
    let turn = conversation
        .turns
        .last()
        .filter(|t| &t.request == request)
        .ok_or(Error::RevisionConflict)?;
    if turn.programmatic() || !state.binding.context().scope().is_member() {
        return Ok(json!({"recorded":false}));
    }
    let Some(mut data) = (match input {
        None => Some(json!({"incomplete":"input projection unavailable"})),
        Some(input) => input.project(
            &state.binding,
            state.selection.provider.name(),
            &turn.prompt,
        )?,
    }) else {
        return Ok(json!({"recorded":false}));
    };
    if serde_json::to_vec(&data)?.len() > limit.get() {
        data = json!({"incomplete":"input metadata exceeds receipt budget"});
    }
    schema(sql).await?;
    let encoded = serde_json::to_string(&data)?;
    sql.transaction("turn_inputs.record",&[SqlStatement{
        sql:"INSERT INTO org_turn_inputs(session,request,evidence) VALUES($1,$2,$3) ON CONFLICT(session,request) DO NOTHING",
        params:vec![state.binding.session().as_str(),request.as_str(),&encoded],
    }]).await?;
    Ok(json!({"recorded":true}))
}

pub(super) async fn attach(
    sql: &dyn Sql,
    session: &SessionId,
    request: &RequestId,
    receipt: &mut Value,
    limit: std::num::NonZeroUsize,
) -> Result<(), Error> {
    schema(sql).await?;
    let rows = sql
        .run(
            SqlAccess::Read,
            "turn_inputs.read",
            &[SqlStatement {
                sql: "SELECT evidence FROM org_turn_inputs WHERE session=$1 AND request=$2",
                params: vec![session.as_str(), request.as_str()],
            }],
        )
        .await?;
    if let Some(data) = rows
        .first()
        .and_then(|r| r.first())
        .and_then(|r| r.first())
        .and_then(Option::as_deref)
    {
        receipt["inputs"] = serde_json::from_str(data)?;
        if serde_json::to_vec(receipt)?.len() > limit.get() {
            receipt
                .as_object_mut()
                .ok_or(Error::InvalidRecord)?
                .remove("inputs");
        }
    }
    Ok(())
}
