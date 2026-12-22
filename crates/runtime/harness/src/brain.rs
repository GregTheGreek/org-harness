use crate::{
    ActionTools, ArtifactTools, Error, Scope, SessionBinding, SessionRegistry,
    actions::ActionStore,
    artifacts::ScopedArtifacts,
    desk::{DeskStore, learning_tools_with_memory, source_tools},
    memory::{MemoryLimits, MemorySpace, MemoryStore, MemoryTools, ScopedMemory},
    organization::OrganizationStore,
    prompt::{TurnAuthorization, TurnContext, TurnContextSource, WorkspaceContextSource},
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
    desk: DeskStore,
    memory: ScopedMemory,
    actions: ActionStore,
    artifacts: ScopedArtifacts,
    tasks: ScopedTasks,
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
        let access = directory
            .load()
            .await?
            .authorize_scope(binding.context().scope())?;
        let scope = access.scope().clone();
        let memory = MemoryStore::open(sql.clone()).await?.scoped(access);
        let desk = DeskStore::open(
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
            desk,
            memory,
            actions,
            artifacts,
            tasks,
            limits,
        })
    }

    pub fn catalog(&self) -> Option<&crate::catalog::CatalogRecord> {
        self.installed_catalog.as_ref()
    }

    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }

    pub fn desk(&self) -> &DeskStore {
        &self.desk
    }

    pub fn tasks(&self) -> &ScopedTasks {
        &self.tasks
    }

    pub fn limits(&self) -> BrainLimits {
        self.limits
    }

    pub async fn authorize(&self) -> Result<(), Error> {
        self.catalog.check(&self.binding).await?;
        self.directory
            .load()
            .await?
            .authorize_scope(self.binding.context().scope())?;
        Ok(())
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
        let binding = &self.binding;
        let limits = self.limits.memory;
        let mut tools = MemoryTools::new(binding.clone(), self.memory.clone(), limits)?
            .with_default_space(MemorySpace::organization(binding.context().scope()))?
            .with_membership(self.directory.clone())
            .with_recall_context()
            .into_tools();
        tools.extend(source_tools(
            binding.clone(),
            self.desk.clone(),
            limits.page_items,
            limits.result_bytes,
        ));
        tools.extend(learning_tools_with_memory(
            binding.clone(),
            self.desk.clone(),
            limits.result_bytes,
            self.memory.clone(),
            self.directory.clone(),
        )?);
        tools.extend(
            ActionTools::new(binding.clone(), &self.actions, limits.result_bytes).into_tools(),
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
            self.authorize().await?;
            let context = WorkspaceContextSource::new(
                self.directory.clone(),
                self.desk.clone(),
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
            context.with_catalog(binding, record.as_ref())
        })
    }
}

impl TurnAuthorization for Brain {
    fn check<'a>(&'a self, binding: &'a SessionBinding) -> HostFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            if binding != &self.binding {
                return Err(Error::BindingConflict);
            }
            self.authorize().await
        })
    }
}
