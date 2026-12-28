use crate::{
    ActionTools, ArtifactTools, Error, Scope, SessionBinding, SessionRegistry,
    actions::ActionStore,
    artifacts::ScopedArtifacts,
    memory::{MemoryLimits, MemoryScope, MemoryStore, MemoryTools, ScopedMemory},
    organization::OrganizationStore,
    prompt::{ScopeContextSource, TurnAuthorization, TurnContext, TurnContextSource},
    records::{CurrentTurn, RecordStore, learning_tools_with_memory, sources},
    spaces::{SpaceTurn, SpaceTurns},
    tasks::{ScopedTasks, TaskBindingFactory, TaskCatalog},
};
use nanocode_durability_core::Sql;
use nanocode_tool_host::{FunctionTool, embedded::HostFuture};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Clone, Copy)]
pub struct BrainLimits {
    pub state_bytes: NonZeroUsize,
    pub memory: MemoryLimits,
}

pub struct Brain {
    sql: Arc<dyn Sql + Send + Sync>,
    catalog: crate::catalog::CatalogStore,
    installed_catalog: Option<crate::catalog::CatalogRecord>,
    binding: SessionBinding,
    directory: OrganizationStore,
    records: RecordStore,
    memory: ScopedMemory,
    actions: ActionStore,
    artifacts: ScopedArtifacts,
    tasks: ScopedTasks,
    turns: SpaceTurns,
    request: Option<crate::RequestId>,
    turn: Option<CurrentTurn>,
    limits: BrainLimits,
}

impl Brain {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        owner: Scope,
        binding: SessionBinding,
        limits: BrainLimits,
    ) -> Result<Self, Error> {
        let directory = OrganizationStore::open(sql.clone(), owner, limits.state_bytes).await?;
        let access = directory.load().await?.authorize_session(&binding)?;
        let scope = access.scope().clone();
        let memory = MemoryStore::open(sql.clone()).await?.scoped(access);
        let records = RecordStore::open(
            sql.clone(),
            scope.clone(),
            binding.context().read_account().clone(),
            limits.state_bytes,
        )
        .await?;
        let actions = ActionStore::open(sql.clone()).await?;
        let artifacts = ScopedArtifacts::open(
            sql.clone(),
            scope.clone(),
            binding.context().read_account().clone(),
            limits.state_bytes.min(limits.memory.result_bytes),
        )
        .await?;
        let tasks = ScopedTasks::open(sql.clone(), scope, limits.state_bytes).await?;
        let turns = SpaceTurns::open(sql.clone()).await?;
        SessionRegistry::open(sql.clone())
            .await?
            .register(&binding)
            .await?;
        let catalog = crate::catalog::CatalogStore::open(
            sql.clone(),
            binding.context().scope().clone(),
            binding.context().read_account().clone(),
            limits.state_bytes,
        )
        .await?;
        let installed_catalog = catalog.read().await?;
        Ok(Self {
            catalog,
            installed_catalog,
            sql,
            binding,
            directory,
            records,
            memory,
            actions,
            artifacts,
            tasks,
            turns,
            request: None,
            turn: None,
            limits,
        })
    }

    pub fn catalog(&self) -> Option<&crate::catalog::CatalogRecord> {
        self.installed_catalog.as_ref()
    }

    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }

    pub fn artifacts(&self) -> &ScopedArtifacts {
        &self.artifacts
    }

    pub fn records(&self) -> &RecordStore {
        &self.records
    }

    pub(crate) fn actions(&self) -> crate::actions::ScopedActions {
        self.actions.scoped(self.binding.context().scope().clone())
    }

    pub fn tasks(&self) -> &ScopedTasks {
        &self.tasks
    }

    pub fn limits(&self) -> BrainLimits {
        self.limits
    }

    pub fn for_space_turn(mut self, request: crate::RequestId) -> Self {
        self.request = Some(request);
        self
    }

    /// Lets `org_learning_propose` cite the member's message that started this turn.
    /// In a space it must be the admitted turn's request.
    pub fn with_turn(mut self, turn: CurrentTurn) -> Result<Self, Error> {
        if self
            .request
            .as_ref()
            .is_some_and(|request| request != &turn.request)
        {
            return Err(Error::AccessDenied);
        }
        self.turn = Some(turn);
        Ok(self)
    }

    pub fn request(&self) -> Option<&crate::RequestId> {
        self.request.as_ref()
    }

    async fn authorized_turn(&self) -> Result<Option<SpaceTurn>, Error> {
        self.catalog.check(&self.binding).await?;
        let organization = self.directory.load().await?;
        let turn = self.turns.authorize(&organization, &self.binding).await?;
        if self.directory.load().await?.revision != organization.revision {
            return Err(Error::RevisionConflict);
        }
        match (&turn, &self.request) {
            (None, None) => {}
            (Some(turn), Some(request)) if &turn.request == request => {}
            _ => return Err(Error::AccessDenied),
        }
        Ok(turn)
    }

    pub async fn authorize(&self) -> Result<(), Error> {
        self.authorized_turn().await.map(drop)
    }

    pub fn discovery_tool(&self) -> FunctionTool {
        crate::history::remote::RemoteHistory::new(
            self.binding.clone(),
            self.sql.clone(),
            self.directory.clone(),
            self.limits.memory.result_bytes,
        )
        .find_tool(self.limits)
    }

    pub fn history_tool(
        &self,
        gates: nanocode_gates::SharedGates,
        bounds: nanocode_log_query_runtime::QueryBounds,
    ) -> Result<FunctionTool, Error> {
        crate::history::member_history_tool(
            self.binding.clone(),
            self.sql.clone(),
            self.directory.clone(),
            gates,
            bounds,
            self.limits.state_bytes,
        )
    }

    pub fn tools(&self, factory: Arc<dyn TaskBindingFactory>) -> Result<Vec<FunctionTool>, Error> {
        self.tools_with_default_memory_scope(
            factory,
            MemoryScope::organization(self.binding.context().scope()),
        )
    }

    pub fn tools_with_default_memory_scope(
        &self,
        factory: Arc<dyn TaskBindingFactory>,
        default_memory_scope: MemoryScope,
    ) -> Result<Vec<FunctionTool>, Error> {
        let binding = &self.binding;
        let limits = self.limits.memory;
        let mut tools = MemoryTools::new(binding.clone(), self.memory.clone(), limits)?
            .with_default_memory_scope(default_memory_scope)?
            .with_membership(self.directory.clone())
            .with_recall_context()
            .into_tools();
        tools.extend(sources(
            binding.clone(),
            self.records.clone(),
            limits.page_items,
            limits.result_bytes,
            Some(self.directory.clone()),
        ));
        tools.extend(learning_tools_with_memory(
            binding.clone(),
            self.records.clone(),
            limits.result_bytes,
            self.memory.clone(),
            self.directory.clone(),
            self.turn.clone(),
        )?);
        tools.extend(
            ActionTools::new(binding.clone(), &self.actions, limits.result_bytes)
                .with_pages(limits.page_items)
                .into_tools(),
        );
        tools.extend(
            ArtifactTools::new(
                binding.clone(),
                self.artifacts.clone(),
                self.directory.clone(),
                limits.page_items,
                limits.result_bytes,
            )?
            .into_tools(),
        );
        tools.extend(
            TaskCatalog::new(
                binding.clone(),
                self.tasks.clone(),
                factory,
                limits.page_items,
                limits.result_bytes,
            )?
            .with_membership(self.directory.clone())
            .with_sources(self.records.clone())
            .with_start(self.turns.clone())
            .into_tools(),
        );
        tools.extend(
            crate::catalog::CatalogTools::new(
                binding.clone(),
                self.catalog.clone(),
                self.directory.clone(),
                limits,
            )
            .into_tools(),
        );
        Ok(tools)
    }
}

impl TurnContextSource for Brain {
    fn load<'a>(
        &'a self,
        binding: &'a SessionBinding,
    ) -> HostFuture<'a, Result<TurnContext, Error>> {
        Box::pin(async move {
            if binding != &self.binding {
                return Err(Error::BindingConflict);
            }
            let turn = self.authorized_turn().await?;
            let organization = self.directory.load().await?;
            let space = organization
                .space_of(binding.context().scope())
                .map(|(_, space)| (space.name.clone(), space.goal.clone()));
            let context = ScopeContextSource::new(
                self.directory.clone(),
                self.records.clone(),
                self.memory.clone(),
                self.limits.memory,
            )
            .with_actions(
                self.actions.scoped(binding.context().scope().clone()),
                self.limits.state_bytes,
            )
            .load(binding)
            .await?;
            let record = self.catalog.check(binding).await?;
            let context = context
                .with_catalog_page(binding, record.as_ref(), self.limits.memory.page_items)?
                .with_session_work(binding, self.sql.as_ref(), self.limits.memory.page_items)
                .await?;
            self.authorize().await?;
            match (turn, space) {
                (Some(turn), Some((name, goal))) => {
                    context.with_space_turn(binding, name, goal, turn)
                }
                (None, None) => match (&self.turn, record.as_ref()) {
                    (Some(input), Some(record)) => {
                        context.with_invocation(binding, record, &input.prompt)
                    }
                    _ => Ok(context),
                },
                _ => Err(Error::InvalidRecord),
            }
        })
    }
}

impl TurnAuthorization for Brain {
    fn check<'a>(&'a self, binding: &'a SessionBinding) -> HostFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            if binding != &self.binding {
                return Err(Error::BindingConflict);
            }
            self.authorize().await.map(drop)
        })
    }
}
