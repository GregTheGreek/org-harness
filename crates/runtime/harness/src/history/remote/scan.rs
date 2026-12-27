use super::HistoryRead;
use crate::{
    Error,
    brain::BrainLimits,
    history::export::{self, TextProjection},
};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_gatelog::{GateStore, Session, SqlGates};
use nanocode_log_query_runtime::QueryBounds;
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

struct ScanSql {
    sql: Arc<dyn Sql + Send + Sync>,
    remaining: AtomicUsize,
}

impl Sql for ScanSql {
    fn call_bound(&self) -> Option<Duration> {
        self.sql.call_bound()
    }

    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            let rows = self.sql.transaction(operation, statements).await?;
            for value in rows.iter().flatten().flatten().flatten() {
                self.remaining
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                        left.checked_sub(value.len())
                    })
                    .map_err(|_| {
                        StoreError::Backend(
                            "history scan exceeds storage byte policy; request a smaller gate page"
                                .into(),
                        )
                    })?;
            }
            Ok(rows)
        })
    }
}

impl HistoryRead {
    pub async fn project(
        &self,
        sql: Arc<dyn Sql + Send + Sync>,
        limits: BrainLimits,
        tool_output_tokens: NonZeroUsize,
        projection: Option<&dyn TextProjection>,
    ) -> Result<Value, Error> {
        self.check_scope()?;
        if let Some(result) = self.locate(sql.clone(), limits).await? {
            return Ok(result);
        }
        let store = Arc::new(ScanSql {
            sql,
            remaining: AtomicUsize::new(limits.state_bytes.get()),
        });
        let gates = Arc::new(SqlGates::sole(store).await?);
        let id = self.target().session();
        let key = Session::new(id.as_str());
        let tip = gates.tip(&key).await?.ok_or(Error::NotFound)?;
        if let Some(page) = &self.page {
            if page.gates > limits.memory.page_items {
                return Err(Error::InvalidInput(format!(
                    "request at most {} gates per page",
                    limits.memory.page_items
                )));
            }
            let projection = projection.ok_or_else(|| {
                Error::InvalidInput("gate pages require the target provider".into())
            })?;
            let result = export::read(
                &*gates,
                id.clone(),
                page.after,
                page.gates,
                limits.memory.result_bytes,
                projection,
            )
            .await?;
            return Ok(json!({"success":true,"output":result}));
        }
        let head = tip.head;
        let retained = head
            .last
            .checked_sub(head.first() - 1)
            .ok_or(Error::InvalidRecord)?;
        if retained > u64::from(limits.memory.page_items.get()) {
            return Err(Error::InvalidInput(format!(
                "history scan exceeds the gate limit ({}). Use page with after and gates instead of query",
                limits.memory.page_items
            )));
        }
        export::check_query(&*gates, &key, head, limits.state_bytes).await?;
        let bounds = QueryBounds {
            max_rows: limits.memory.page_items.get(),
            max_bytes: u32::try_from(limits.memory.result_bytes.get())
                .map_err(|error| Error::InvalidInput(error.to_string()))?,
            ..QueryBounds::default()
        };
        let tool = self.tool(gates.clone(), bounds)?;
        let session = self.caller().session().as_str();
        let result = tool
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(self.query())?),
                ToolContext::new("history", session, "history", &[], tool_output_tokens.get())
                    .with_root_session_id(Some(session)),
            )
            .await
            .map_err(|error| Error::InvalidInput(error.to_string()))?;
        if gates.tip(&key).await? != Some(tip) {
            return Err(Error::RevisionConflict);
        }
        let mut output = result.output.structured_result();
        if head.root > 0 && result.success {
            let mut fields: Value =
                serde_json::from_str(output.as_str().ok_or(Error::InvalidRecord)?)?;
            fields
                .as_object_mut()
                .ok_or(Error::InvalidRecord)?
                .insert("compacted_before".into(), json!(head.root));
            output = Value::String(serde_json::to_string(&fields)?);
        }
        Ok(json!({"success":result.success,"output":output}))
    }
}
