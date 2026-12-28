mod inputs;
pub use inputs::TurnInputs;
mod policy;
pub(crate) use policy::task_start;
pub use policy::{
    HarnessPolicy, PolicyDecision, PolicyEvent, PolicyHooks, PolicyInvocation, PolicyOutcome,
};
mod resolutions;
pub use resolutions::{ResolutionInput, confirms_resolutions, observe_procedure_input};
mod requests;
pub use requests::{AuthorizedRequests, authorize_requests, guard_requests};
mod workspace;
use nanocode_tool_host::embedded::HostFuture;
use remorse_core::{
    Error, SessionBinding,
    memory::{Access, MemoryLimits, MemorySpace, ScopedMemory},
    organization::OrganizationStore,
    records::RecordStore,
};
pub use workspace::WorkspaceContextSource;

pub trait TurnAuthorization: Send + Sync {
    fn check<'a>(&'a self, binding: &'a SessionBinding) -> HostFuture<'a, Result<(), Error>>;
}

pub trait TurnContextSource: Send + Sync {
    fn load<'a>(
        &'a self,
        binding: &'a SessionBinding,
    ) -> HostFuture<'a, Result<TurnContext, Error>>;
}

pub async fn memory_indices(
    memory: &ScopedMemory,
    limits: MemoryLimits,
) -> Result<Vec<MemoryIndex>, Error> {
    let scope = memory.access().scope();
    let mut indices = Vec::new();
    for space in [
        MemorySpace::organization(scope),
        MemorySpace::project(scope),
        MemorySpace::personal(scope),
    ] {
        if memory.access().check(&space, false).is_err() {
            continue;
        }
        let access = if memory.access().check(&space, true).is_ok() {
            Access::Write
        } else {
            Access::Read
        };
        indices.push(MemoryIndex::load(memory, &space, access, limits).await?);
    }
    Ok(indices)
}

pub async fn assemble_turn_context(
    binding: &SessionBinding,
    observed_at_ms: i64,
    directory: &OrganizationStore,
    records: &RecordStore,
    memory: &ScopedMemory,
    limits: MemoryLimits,
) -> Result<TurnContext, Error> {
    let scope = binding.context().scope();
    binding.authorize(memory.access().scope())?;
    let organization = directory.load().await?;
    let current = organization.authorize_scope(scope)?;
    let state = records.load().await?;
    binding.authorize(&state.scope)?;
    if state.account != *binding.context().read_account() {
        return Err(Error::AccessDenied);
    }
    let indices = memory_indices(&memory.restrict(&current)?, limits).await?;
    let mut pins = Vec::new();
    for pin in binding.context().memories() {
        current.check(&pin.space, false)?;
        memory.access().check(&pin.space, false)?;
        pins.push(match memory.inspect(&pin.space, &pin.id).await {
            Ok(record) => Some(record),
            Err(Error::NotFound) => None,
            Err(error) => return Err(error),
        });
    }
    let preferences = if binding.context().preference_profile().is_some() {
        Some(remorse_core::preferences::load(memory, limits.result_bytes).await?)
    } else {
        None
    };
    let context = TurnContext::new(
        binding,
        observed_at_ms,
        organization.revision,
        WorkspaceContext::LocalImports {
            revision: state.revision,
            source_count: state.sources.len(),
            learning_enabled: state.learning_enabled,
            attention_enabled: state.attention_enabled,
        },
        indices,
    )?
    .with_pinned_memory_review(binding, pins)?
    .with_attachment_review(binding, &state, limits.result_bytes)?
    .with_member_clock(records)
    .await?;
    let latest = directory.load().await?;
    latest.authorize_scope(scope)?;
    if latest.revision != organization.revision || records.load().await?.revision != state.revision
    {
        return Err(Error::RevisionConflict);
    }
    match preferences {
        Some(records) => context.with_preference_review(binding, &records),
        None => Ok(context),
    }
}

pub use remorse_core::prompt::*;
