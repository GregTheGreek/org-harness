pub mod export;
mod operator;
pub use operator::OperatorInputs;
pub mod remote;

use crate::{Error, SessionBinding, SessionRegistry, organization::OrganizationStore};
use nanocode_durability_core::{Sql, SqlDialect, StoreFuture};
use nanocode_gates::SharedGates;
use nanocode_log_query_runtime::{
    GateLogIndex, LogQueryError, LogQueryTools, QueryBounds, QueryContext, QueryResult,
    ReadOnlySql, ReadPolicy, SessionSetup,
};
use nanocode_tool_host::FunctionTool;
use std::{num::NonZeroUsize, sync::Arc};

fn authorize_recall(binding: &SessionBinding) -> Result<(), Error> {
    if binding.branch().is_some() {
        return Err(Error::AccessDenied);
    }
    Ok(())
}

pub async fn history_tool(
    binding: SessionBinding,
    registry: &SessionRegistry,
    gates: SharedGates,
    bounds: QueryBounds,
    catalog_bytes: NonZeroUsize,
) -> Result<FunctionTool, Error> {
    authorize_recall(&binding)?;
    bounds
        .validate()
        .map_err(|error| Error::InvalidInput(error.to_string()))?;
    let registered = registry
        .load(binding.context().scope(), binding.session())
        .await?;
    if registered != binding {
        return Err(Error::BindingConflict);
    }
    let visible = registry
        .sessions(binding.context().scope(), catalog_bytes)
        .await?
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let index = GateLogIndex::new(gates, Arc::new(visible));
    Ok(
        LogQueryTools::new(Arc::new(index), Arc::new(BoundHistory(binding)))
            .with_bounds(bounds)
            .into_tool(),
    )
}

struct BoundHistory(SessionBinding);
impl ReadPolicy for BoundHistory {
    fn session(&self, context: &QueryContext<'_>) -> Result<SessionSetup, LogQueryError> {
        authorize_recall(&self.0)
            .and_then(|()| self.0.check_call(context.session_id))
            .map_err(|error| LogQueryError::Policy(error.to_string()))?;
        self.0
            .check_call(context.root_session_id.ok_or_else(|| {
                LogQueryError::Policy("history requires a bound root session".into())
            })?)
            .map_err(|error| LogQueryError::Policy(error.to_string()))?;
        Ok(SessionSetup::default())
    }
}

pub fn member_history_tool(
    binding: SessionBinding,
    sql: Arc<dyn Sql + Send + Sync>,
    directory: OrganizationStore,
    gates: SharedGates,
    bounds: QueryBounds,
    catalog_bytes: NonZeroUsize,
) -> Result<FunctionTool, Error> {
    bounds
        .validate()
        .map_err(|error| Error::InvalidInput(error.to_string()))?;
    let source = MemberHistory {
        binding: binding.clone(),
        sql,
        directory,
        gates,
        catalog_bytes,
    };
    Ok(
        LogQueryTools::new(Arc::new(source), Arc::new(BoundHistory(binding)))
            .with_bounds(bounds)
            .into_tool(),
    )
}

struct MemberHistory {
    binding: SessionBinding,
    sql: Arc<dyn Sql + Send + Sync>,
    directory: OrganizationStore,
    gates: SharedGates,
    catalog_bytes: NonZeroUsize,
}

impl MemberHistory {
    /// The caller's own sessions in its scope and account, plus the sessions of
    /// every space its member currently belongs to. A space session's scope is
    /// the space, so it sees only that space's sessions.
    async fn query_index(&self) -> Result<GateLogIndex, Error> {
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        let scope = self.binding.context().scope();
        if registry.load(scope, self.binding.session()).await? != self.binding {
            return Err(Error::BindingConflict);
        }
        let organization = self.directory.load().await?;
        organization.authorize_session(&self.binding)?;
        let mut sources = vec![(scope.clone(), self.binding.context().read_account().clone())];
        sources.extend(
            organization
                .member_spaces(scope.principal())
                .into_iter()
                .map(|(scope, space)| (scope, space.account.clone())),
        );
        let mut visible = Vec::new();
        for (scope, account) in sources {
            for session in registry.sessions(&scope, self.catalog_bytes).await? {
                let registered = registry.load(&scope, &session).await?;
                if registered.context().read_account() == &account {
                    visible.push(String::from(session));
                }
            }
        }
        let required = serde_json::to_vec(&visible)?.len();
        if required > self.catalog_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.catalog_bytes.get(),
            });
        }
        Ok(GateLogIndex::new(self.gates.clone(), Arc::new(visible)))
    }

    async fn revision(&self) -> Result<u64, Error> {
        let directory = self.directory.load().await?;
        directory.authorize_scope(self.binding.context().scope())?;
        Ok(directory.revision)
    }
}

impl ReadOnlySql for MemberHistory {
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
            let policy_error = |error: Error| LogQueryError::Policy(error.to_string());
            let revision = self.revision().await.map_err(policy_error)?;
            let index = self.query_index().await.map_err(policy_error)?;
            let result = index.query(setup, bounds, sql, params).await?;
            if self.revision().await.map_err(policy_error)? != revision {
                return Err(policy_error(Error::RevisionConflict));
            }
            Ok(result)
        })
    }
}
