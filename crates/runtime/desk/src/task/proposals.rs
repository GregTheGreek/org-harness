use super::*;

type Store = Arc<dyn nanocode_durability_core::Sql + Send + Sync>;

async fn authorized(
    policy: &Policy,
    sql: Store,
    scope: &Scope,
) -> Result<(memory::MemoryAccess, ScopedTasks)> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let access = directory.load().await?.access(scope.principal())?;
    if access.scope() != scope {
        return Err(Error::AccessDenied.into());
    }
    let tasks = ScopedTasks::open(sql, scope.clone(), policy.workspace_bytes).await?;
    Ok((access, tasks))
}

pub(crate) async fn stage_proposal(
    policy: &Policy,
    sql: Store,
    scope: &Scope,
    id: TaskId,
    details: TaskDetails,
) -> Result<StagedProposal> {
    let (access, tasks) = authorized(policy, sql.clone(), scope).await?;
    let binding = bind_task(policy, sql, &access, id, &RoleId::new("executive")?).await?;
    Ok(tasks.stage_proposal(binding, details)?)
}

pub(crate) async fn stage_revision(
    policy: &Policy,
    sql: Store,
    scope: &Scope,
    id: &TaskId,
    revision: u64,
    change: TaskChange,
    now: i64,
) -> Result<StagedProposal> {
    let (_, tasks) = authorized(policy, sql, scope).await?;
    Ok(tasks.stage_revision(id, revision, change, now).await?)
}

pub(crate) async fn stage_adoption(
    policy: &Policy,
    sql: Store,
    scope: &Scope,
    id: &TaskId,
    revision: u64,
) -> Result<StagedProposal> {
    let (_, tasks) = authorized(policy, sql, scope).await?;
    Ok(tasks.stage_adoption(id, revision).await?)
}
