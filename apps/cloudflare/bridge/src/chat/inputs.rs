use super::*;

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
    input: Option<org_harness::prompt::TurnInputs>,
    limit: std::num::NonZeroUsize,
) -> Result<Value, Error> {
    let conversation = log.load().await?;
    let turn = conversation
        .turns
        .last()
        .filter(|t| &t.request == request)
        .ok_or(Error::RevisionConflict)?;
    if turn.programmatic()
        || state
            .binding
            .context()
            .scope()
            .principal()
            .as_str()
            .starts_with("space:")
    {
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
