use super::{Progress, ReviewTools};
use crate::{Error, SessionRegistry, records::SourceOrigin};
use nanocode_durability_core::{Sql, SqlDialect, StoreFuture};
use nanocode_gates::SharedGates;
use nanocode_log_query_runtime::{
    GateLogIndex, LogQueryError, LogQueryTools, QueryBounds, QueryContext, QueryResult,
    ReadOnlySql, ReadPolicy, SessionSetup,
};
use nanocode_tool_host::FunctionTool;
use std::sync::Arc;

struct History {
    control: Arc<ReviewTools>,
    sql: Arc<dyn Sql + Send + Sync>,
    gates: SharedGates,
}
impl ReviewTools {
    pub fn history_tool(
        self: &Arc<Self>,
        sql: Arc<dyn Sql + Send + Sync>,
        gates: SharedGates,
        bounds: QueryBounds,
    ) -> Result<FunctionTool, Error> {
        bounds
            .validate()
            .map_err(|e| Error::InvalidInput(e.to_string()))?;
        Ok(LogQueryTools::new(
            Arc::new(History {
                control: self.clone(),
                sql,
                gates,
            }),
            self.clone(),
        )
        .with_bounds(bounds)
        .into_tool())
    }
}
impl ReadPolicy for ReviewTools {
    fn session(&self, context: &QueryContext<'_>) -> Result<SessionSetup, LogQueryError> {
        self.binding
            .check_call(context.session_id)
            .and_then(|()| {
                self.binding
                    .check_call(context.root_session_id.ok_or(Error::WrongSession)?)
            })
            .map_err(|e| LogQueryError::Policy(e.to_string()))?;
        Ok(SessionSetup::default())
    }
}
impl History {
    async fn index(&self) -> Result<(GateLogIndex, u64), Error> {
        if !matches!(*self.control.progress.get(), Progress::Read) {
            return Err(Error::InvalidInput(
                "read the review source before querying its context; finished reviews cannot query"
                    .into(),
            ));
        }
        let state = self.control.authorize().await?;
        let source = state
            .sources
            .get(self.control.permit.source())
            .ok_or(Error::NotFound)?;
        let session = match &source.origin {
            Some(SourceOrigin::UserTurn { session, .. } | SourceOrigin::HistoricalUserTurn { session, .. }) => session,
            None => return Err(Error::InvalidInput("source has no authenticated session provenance; conversation coverage is unavailable".into())),
        };
        if session == self.control.binding.session() {
            return Err(Error::AccessDenied);
        }
        let scope = self.control.binding.context().scope();
        let registered = SessionRegistry::open(self.sql.clone())
            .await?
            .load(scope, session)
            .await?;
        if registered.context().read_account() != self.control.binding.context().read_account() {
            return Err(Error::AccessDenied);
        }
        let directory = self.control.directory.load().await?;
        directory.authorize_scope(scope)?;
        Ok((
            GateLogIndex::new(self.gates.clone(), Arc::new(vec![session.as_str().into()])),
            directory.revision,
        ))
    }
}
impl ReadOnlySql for History {
    fn dialect(&self) -> SqlDialect {
        SqlDialect::Sqlite
    }
    fn query<'a>(
        &'a self,
        setup: &'a SessionSetup,
        bounds: QueryBounds,
        sql: &'a str,
        params: &'a [&'a str],
    ) -> StoreFuture<'a, Result<QueryResult, LogQueryError>> {
        Box::pin(async move {
            let policy_error = |e: Error| LogQueryError::Policy(e.to_string());
            let (index, revision) = self.index().await.map_err(policy_error)?;
            let result = index.query(setup, bounds, sql, params).await?;
            if self.index().await.map_err(policy_error)?.1 != revision {
                return Err(policy_error(Error::RevisionConflict));
            }
            Ok(result)
        })
    }
}
