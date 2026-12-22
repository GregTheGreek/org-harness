use super::Policy;
use crate::{Result, roles};
use nanocode_durability_core::Sql;
use org_harness::{memory::*, organization::OrganizationStore, *};
use serde_json::{Value, json};
use std::sync::Arc;

async fn profile(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
) -> Result<(Scope, Vec<MemoryRecord>, u64)> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let org = directory.load().await?;
    let access = org.access(principal)?;
    let scope = access.scope().clone();
    let memory = MemoryStore::open(sql).await?.scoped(access);
    Ok((
        scope,
        preferences::load(&memory, policy.request_bytes).await?,
        org.revision,
    ))
}

pub async fn list(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
) -> Result<Value> {
    let (scope, records, _) = profile(sql.clone(), policy, principal).await?;
    let current = preferences::fingerprint(&scope, &records)?;
    let catalog = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?
    .read()
    .await?;
    let current_catalog = catalog.as_ref().map(|r| r.pin()).transpose()?;
    let role_store = roles::open(sql.clone(), policy).await?;
    let registry = SessionRegistry::open(sql).await?;
    let mut entries = Vec::new();
    for session in registry.sessions(&scope, policy.workspace_bytes).await? {
        let binding = registry.load(&scope, &session).await?;
        if !roles::is_operator_binding(&role_store, &binding).await? {
            continue;
        }
        let pinned = binding.context().preference_profile();
        entries.push(json!({"session":session,"role":roles::for_binding(&role_store, &binding).await?.id,"digest":binding.context_digest()?,"preference_drift":pinned.map(|p| p != current),"catalog_drift":binding.context().catalog() != current_catalog.as_ref(),"preference_count":binding.context().memories().len(),"start":registry.start_state(&scope, &session).await?,"prompt_revision":binding.context().revision()}));
    }
    bounded(
        json!({"entries":entries,"preferences":records,"profile":current}),
        policy,
    )
}

#[allow(clippy::too_many_arguments)]
pub async fn review(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
    session: SessionId,
    role: RoleId,
    previous: Option<SessionId>,
    expected: Option<String>,
) -> Result<Value> {
    let parsed = nanocode_platform::Uuid::parse_str(session.as_str())
        .map_err(|_| "New sessions require a canonical UUID")?;
    if parsed.to_string() != session.as_str() {
        return Err("New sessions require a canonical UUID".into());
    }
    let (scope, records, revision) = profile(sql.clone(), policy, principal).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let role_store = roles::open(sql.clone(), policy).await?;
    if let Some(previous) = &previous {
        if previous == &session {
            return Err("A replacement must have a new session ID".into());
        }
        let old = registry.load(&scope, previous).await?;
        if !roles::is_operator_binding(&role_store, &old).await? {
            return Err("Task sessions cannot be rebound as foreground sessions".into());
        }
    }
    if let Some(expected) = &expected {
        match registry.load(&scope, &session).await {
            Ok(existing) => {
                if existing.context_digest()? != *expected
                    || roles::for_binding(&role_store, &existing).await?.id != role
                    || registry.start_state(&scope, &session).await?.is_none()
                {
                    return Err(Error::BindingConflict.into());
                }
                return Ok(json!({"created":true,"session":session,"digest":expected}));
            }
            Err(Error::NotFound) => (),
            Err(error) => return Err(error.into()),
        }
    }
    let pinned = roles::latest(&role_store, &role).await?;
    let catalog = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let binding = SessionBinding::new(
        session.clone(),
        catalog
            .prepare(
                ContextSnapshot::new(
                    scope.clone(),
                    TaskId::new(session.as_str())?,
                    AccountId::new("local-imports")?,
                    pinned.revision.clone(),
                    vec![],
                    pinned.policy,
                )?
                .with_preference_profile(records.clone(), policy.request_bytes)?,
                policy.request_bytes,
            )
            .await?,
    );
    let digest = binding.context_digest()?;
    if let Some(expected) = expected {
        if expected != digest {
            return Err("Preferences, the role or the effective catalog changed after review. Close this dialog and review a new session; nothing was rebound.".into());
        }
        let latest = OrganizationStore::open(sql, policy.scope.clone(), policy.workspace_bytes)
            .await?
            .load()
            .await?;
        latest.authorize_scope(&scope)?;
        if latest.revision != revision {
            return Err(Error::RevisionConflict.into());
        }
        catalog.check(&binding).await?;
        registry.prepare(&binding).await?;
        Ok(json!({"created":true,"session":session,"digest":digest}))
    } else {
        bounded(
            json!({"session":session,"previous":previous,"role":role,"digest":digest,"preferences":records,"catalog":catalog.read().await?,"scope":scope,"account":"local-imports","prompt_revision":pinned.revision}),
            policy,
        )
    }
}

fn bounded(value: Value, policy: &Policy) -> Result<Value> {
    let required = serde_json::to_vec(&value)?.len();
    if required > policy.request_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: policy.request_bytes.get(),
        }
        .into());
    }
    Ok(value)
}
