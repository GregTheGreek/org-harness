use super::BoundHistory;
use crate::{Error, SessionBinding, SessionId, SessionRegistry, organization::OrganizationStore};
use nanocode_durability_core::Sql;
use nanocode_gates::SharedGates;
use nanocode_log_query_runtime::{GateLogIndex, LogQueryTools, QueryBounds};
use nanocode_tool_host::{FunctionTool, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryRead {
    caller: SessionBinding,
    target: SessionBinding,
    revision: u64,
    query: Value,
}

impl HistoryRead {
    pub fn caller(&self) -> &SessionBinding {
        &self.caller
    }

    pub fn target(&self) -> &SessionBinding {
        &self.target
    }

    pub fn query(&self) -> &Value {
        &self.query
    }

    pub fn tool(&self, gates: SharedGates, bounds: QueryBounds) -> Result<FunctionTool, Error> {
        if self.caller.context().scope() != self.target.context().scope()
            || self.caller.context().read_account() != self.target.context().read_account()
        {
            return Err(Error::AccessDenied);
        }
        bounds
            .validate()
            .map_err(|error| Error::InvalidInput(error.to_string()))?;
        let index = GateLogIndex::new(
            gates,
            Arc::new(vec![self.target.session().as_str().to_owned()]),
        );
        Ok(
            LogQueryTools::new(Arc::new(index), Arc::new(BoundHistory(self.caller.clone())))
                .with_bounds(bounds)
                .into_tool(),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    session: SessionId,
    query: Value,
}

pub struct RemoteHistory {
    caller: SessionBinding,
    sql: Arc<dyn Sql + Send + Sync>,
    directory: OrganizationStore,
    catalog_bytes: NonZeroUsize,
}

impl RemoteHistory {
    pub fn new(
        caller: SessionBinding,
        sql: Arc<dyn Sql + Send + Sync>,
        directory: OrganizationStore,
        catalog_bytes: NonZeroUsize,
    ) -> Self {
        Self {
            caller,
            sql,
            directory,
            catalog_bytes,
        }
    }

    async fn revision(&self) -> Result<u64, Error> {
        let directory = self.directory.load().await?;
        directory.authorize_scope(self.caller.context().scope())?;
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        if registry
            .load(self.caller.context().scope(), self.caller.session())
            .await?
            != self.caller
        {
            return Err(Error::BindingConflict);
        }
        Ok(directory.revision)
    }

    async fn target(&self, session: &SessionId) -> Result<SessionBinding, Error> {
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        let target = registry
            .load(self.caller.context().scope(), session)
            .await?;
        if target.context().read_account() != self.caller.context().read_account() {
            return Err(Error::AccessDenied);
        }
        Ok(target)
    }

    pub async fn sessions(&self) -> Result<Vec<SessionId>, Error> {
        let revision = self.revision().await?;
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        let mut visible = Vec::new();
        for session in registry
            .sessions(self.caller.context().scope(), self.catalog_bytes)
            .await?
        {
            let binding = registry
                .load(self.caller.context().scope(), &session)
                .await?;
            if binding.context().read_account() == self.caller.context().read_account() {
                visible.push(session);
            }
        }
        if self.revision().await? != revision {
            return Err(Error::RevisionConflict);
        }
        Ok(visible)
    }

    pub async fn prepare(&self, input: Value) -> Result<HistoryRead, Error> {
        let request: Request = serde_json::from_value(input)?;
        let read = HistoryRead {
            revision: self.revision().await?,
            caller: self.caller.clone(),
            target: self.target(&request.session).await?,
            query: request.query,
        };
        self.validate(&read).await?;
        Ok(read)
    }

    pub async fn validate(&self, read: &HistoryRead) -> Result<(), Error> {
        if read.caller != self.caller {
            return Err(Error::BindingConflict);
        }
        if self.revision().await? != read.revision {
            return Err(Error::RevisionConflict);
        }
        if self.target(read.target.session()).await? != read.target {
            return Err(Error::BindingConflict);
        }
        if self.revision().await? != read.revision {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }
}

pub fn definitions() -> Vec<Value> {
    let query = LogQueryTools::memory(Default::default()).into_tool();
    let definition = query.definition();
    vec![
        json!({"name":"history_sessions","description":"List registered private history sessions in this member, project and bound account. Registration does not prove retained transcript coverage. A catalog budget error requires host policy adjustment, not an empty result.","parameters":{"type":"object","properties":{},"additionalProperties":false}}),
        json!({"name":"history_query","description":format!("Read one authorized private session's retained native history. Use history_sessions for discovery. This never publishes memory or authorizes actions. Compaction and text projection can omit content. Queries use nanocode's gate-log SQL subset, not arbitrary SQLite. {} The native gate-log projector bounds rows and output bytes but does not currently enforce a preemptive scan timeout; timeout_ms is not a deadline guarantee.", definition.description()),"parameters":{"type":"object","required":["session","query"],"additionalProperties":false,"properties":{"session":{"type":"string"},"query":definition.parameters()}}}),
    ]
}
