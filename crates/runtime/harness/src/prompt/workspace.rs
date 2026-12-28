use crate::{
    Error, SessionBinding,
    actions::ScopedActions,
    memory::{MemoryLimits, ScopedMemory},
    organization::OrganizationStore,
    prompt::{TurnContext, TurnContextSource, assemble_turn_context},
    records::RecordStore,
};
use nanocode_tool_host::embedded::HostFuture;

pub struct WorkspaceContextSource {
    directory: OrganizationStore,
    records: RecordStore,
    memory: ScopedMemory,
    limits: MemoryLimits,
    actions: Option<(ScopedActions, std::num::NonZeroUsize)>,
}

impl WorkspaceContextSource {
    pub fn new(
        directory: OrganizationStore,
        records: RecordStore,
        memory: ScopedMemory,
        limits: MemoryLimits,
    ) -> Self {
        Self {
            directory,
            records,
            memory,
            limits,
            actions: None,
        }
    }

    pub fn with_actions(
        mut self,
        actions: ScopedActions,
        max_bytes: std::num::NonZeroUsize,
    ) -> Self {
        self.actions = Some((actions, max_bytes));
        self
    }
}

impl TurnContextSource for WorkspaceContextSource {
    fn load<'a>(
        &'a self,
        binding: &'a SessionBinding,
    ) -> HostFuture<'a, Result<TurnContext, Error>> {
        Box::pin(async move {
            let now = i64::try_from(nanocode_platform::unix_millis())
                .map_err(|error| Error::InvalidInput(error.to_string()))?;
            let actions = match &self.actions {
                Some((actions, max_bytes)) => {
                    binding.authorize(actions.scope())?;
                    Some(
                        actions
                            .account_page(binding, None, self.limits.page_items, *max_bytes)
                            .await?,
                    )
                }
                None => None,
            };
            let context = assemble_turn_context(
                binding,
                now,
                &self.directory,
                &self.records,
                &self.memory,
                self.limits,
            )
            .await?;
            match actions {
                Some(actions) => context.with_action_page(binding, actions),
                None => Ok(context),
            }
        })
    }
}
