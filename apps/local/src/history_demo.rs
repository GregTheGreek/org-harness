use crate::{Result, fixture};
use nanocode::{code_mode::remote::SocketPolicy, gates, log_query::QueryBounds};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput, contract::ToolOutputBody};
use org_harness::{actions::ActionStore, history::history_tool, *};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, path::Path, sync::Arc};

async fn query(tool: &FunctionTool, session: &str, args: Value) -> Result<(bool, Value)> {
    let result = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&args)?),
            ToolContext::new("history-demo", session, "call", &[], usize::MAX),
        )
        .await?;
    let ToolOutputBody::Text(text) = result.output else {
        return Err("history query did not return text".into());
    };
    Ok((
        result.success,
        if result.success {
            serde_json::from_str(&text)?
        } else {
            json!(text)
        },
    ))
}

pub async fn phase(root: &Path, policy: SocketPolicy) -> Result<()> {
    let sql = Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?);
    let registry = SessionRegistry::open(sql.clone()).await?;
    let scope = fixture::scope("demo-user")?;
    let action = ActionStore::open(sql)
        .await?
        .scoped(scope.clone())
        .read(&ActionId::new("followup-example")?)
        .await?;
    let binding = registry.load(&scope, &action.origin).await?;
    let gates = gates::home_gates(&root.join("runtime")).await?;
    let bounds = QueryBounds {
        max_bytes: policy.max_frame_bytes.try_into()?,
        statement_timeout: policy.request_timeout,
        ..QueryBounds::default()
    };
    let bytes = NonZeroUsize::new(policy.max_frame_bytes).ok_or("zero bytes")?;
    let tool = history_tool(binding.clone(), &registry, gates.clone(), bounds, bytes).await?;
    let (success, turns) = query(
        &tool,
        binding.session().as_str(),
        json!({"sql":"SELECT scope, turn_id, prompt, response FROM nanocode_log_turns"}),
    )
    .await?;
    if !success || turns["truncated"] != false {
        return Err(format!("history query failed or incomplete: {turns}").into());
    }
    let recalled = turns["rows"].as_array().is_some_and(|rows| {
        rows.iter().any(|row| {
            row[1] == "user-correction"
                && row[2]
                    .as_str()
                    .is_some_and(|text| text.contains("Use short, warm messages."))
                && row[3]
                    .as_str()
                    .is_some_and(|text| text.contains("revision 2"))
        })
    });
    if !recalled {
        return Err(format!("historical correction was not recalled: {turns}").into());
    }
    let (denied, _) = query(
        &tool,
        "foreign-session",
        json!({"sql":"SELECT scope FROM nanocode_log_sessions"}),
    )
    .await?;
    if denied {
        return Err("foreign session could use bound history tool".into());
    }
    let (writable, _) = query(
        &tool,
        binding.session().as_str(),
        json!({"sql":"DELETE FROM nanocode_log_turns"}),
    )
    .await?;
    if writable {
        return Err("history query allowed mutation".into());
    }
    let stranger = SessionBinding::new(
        SessionId::new("history-stranger")?,
        ContextSnapshot::new(
            fixture::scope("other-user")?,
            TaskId::new("private-task")?,
            AccountId::new(fixture::ACCOUNT)?,
            Revision::new("v1")?,
            vec![],
            "Read only your own history.".into(),
        )?,
    );
    registry.register(&stranger).await?;
    let other = history_tool(stranger.clone(), &registry, gates, bounds, bytes).await?;
    let (success,foreign) = query(&other,stranger.session().as_str(),json!({"sql":"SELECT scope, prompt, response FROM nanocode_log_turns WHERE scope = $1","params":[binding.session().as_str()]})).await?;
    if !success || foreign["row_count"] != 0 {
        return Err(format!("history scope isolation failed: {foreign}").into());
    }
    let limited = QueryBounds {
        max_rows: 1,
        ..bounds
    };
    let limited = history_tool(
        binding.clone(),
        &registry,
        gates::home_gates(&root.join("runtime")).await?,
        limited,
        bytes,
    )
    .await?;
    let (success, partial) = query(
        &limited,
        binding.session().as_str(),
        json!({"sql":"SELECT scope, prompt, response FROM nanocode_log_turns"}),
    )
    .await?;
    if !success || partial["truncated"] != true || partial["row_count"] != 1 {
        return Err(format!("history limits hid incomplete coverage: {partial}").into());
    }
    let report = json!({"mode":"native-gate-log-query","turns":turns,"wrong_session_denied":true,"foreign_scope_empty":true,"mutation_denied":true,"row_limit_explicitly_truncated":true});
    nanocode_executor::fs::write(
        root.join("history-result.json"),
        serde_json::to_vec_pretty(&report)?,
    )
    .await?;
    println!(
        "Queried native historical turns after restart. Prior correction recalled; foreign principal and session denied; partial query explicitly marked truncated."
    );
    Ok(())
}
