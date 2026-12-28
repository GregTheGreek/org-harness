use super::Policy;
use crate::{Result, roles};
use nanocode_durability_core::Sql;
use remorse_runtime::{memory::*, organization::OrganizationStore, *};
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

pub async fn refresh(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
    pin: catalog::CatalogPin,
    from: Option<catalog::CatalogPin>,
    exclude: Option<SessionId>,
) -> Result<Value> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let org = directory.load().await?;
    let scope = org.access(principal)?.scope().clone();
    let account = AccountId::new("local-imports")?;
    let store = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let record = store.read().await?.ok_or(Error::NotFound)?;
    if record.pin()? != pin {
        return Err(Error::RevisionConflict.into());
    }
    let registry = SessionRegistry::open(sql.clone()).await?;
    let roles = roles::open(sql.clone(), policy).await?;
    let mut review = Vec::new();
    for id in registry.sessions(&scope, policy.workspace_bytes).await? {
        if exclude.as_ref() == Some(&id) {
            continue;
        }
        let binding = registry.load(&scope, &id).await?;
        let context = binding.context();
        if context.read_account() != &account
            || context.catalog() == Some(&pin)
            || from.as_ref().is_some_and(|p| Some(p) != context.catalog())
            || !roles::is_operator_binding(&roles, &binding).await?
            || registry.archived(&scope, &id).await?
        {
            continue;
        }
        review.push(json!({"previous":id,"from":context.catalog(),"role":roles::for_binding(&roles,&binding).await?.id}));
    }
    let current = store.read().await?.ok_or(Error::RevisionConflict)?;
    if current.pin()? != pin || directory.load().await?.revision != org.revision {
        return Err(Error::RevisionConflict.into());
    }
    let available = record.catalog.available();
    let tools = record
        .catalog
        .capabilities
        .iter()
        .filter(|c| available.contains(&c.id))
        .map(|c| &c.tool.name)
        .collect::<Vec<_>>();
    bounded(
        json!({"pin":pin,"review":review,"expected_tools":tools,"rebound":false}),
        policy,
    )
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
        entries.push(json!({"session":session,"role":roles::for_binding(&role_store, &binding).await?.id,"digest":binding.context_digest()?,"preference_drift":pinned.map(|p| p != current),"catalog_drift":binding.context().catalog() != current_catalog.as_ref(),"preference_count":binding.context().memories().len(),"start":registry.start_state(&scope, &session).await?,"archived":registry.archived(&scope, &session).await?,"prompt_revision":binding.context().revision()}));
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
    attachments: &[String],
    expected: Option<String>,
) -> Result<Value> {
    Box::pin(selection(
        sql,
        policy,
        principal,
        session,
        role,
        previous,
        attachments,
        expected,
        None,
    ))
    .await
}

pub async fn recover(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
    source: SessionBinding,
    command: conversation::RecoveryCommand,
    evidence: conversation::RecoveryEvidence,
) -> Result<Value> {
    let store = roles::open(sql.clone(), policy).await?;
    let role = roles::for_binding(&store, &source).await?.id;
    Box::pin(selection(
        sql,
        policy,
        principal,
        command.destination.clone(),
        role,
        Some(source.session().clone()),
        &command.attachments,
        command.digest.clone(),
        Some(Continuation::Recovery(&command, evidence)),
    ))
    .await
}

pub(super) async fn branch(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
    source: SessionBinding,
    command: conversation::BranchCommand,
    evidence: conversation::BranchCut,
    local: bool,
) -> Result<Value> {
    let store = roles::open(sql.clone(), policy).await?;
    let role = roles::for_binding(&store, &source).await?.id;
    let mut result = Box::pin(selection(
        sql.clone(),
        policy,
        principal,
        command.destination.clone(),
        role,
        Some(source.session().clone()),
        &[],
        command.digest.clone(),
        Some(Continuation::Branch(&command, evidence.point.clone())),
    ))
    .await?;
    if command.digest.is_none() {
        result["branch"]["transcript"] = json!(evidence.transcript);
        return bounded(result, policy);
    }
    if local {
        let binding = SessionRegistry::open(sql.clone())
            .await?
            .load(source.context().scope(), &command.destination)
            .await?;
        evidence.install(&*sql, &binding).await?;
    }
    Ok(result)
}

enum Continuation<'a> {
    Recovery(
        &'a conversation::RecoveryCommand,
        conversation::RecoveryEvidence,
    ),
    Branch(&'a conversation::BranchCommand, conversation::Branch),
}

#[allow(clippy::too_many_arguments)]
async fn selection(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    principal: &PrincipalId,
    session: SessionId,
    role: RoleId,
    previous: Option<SessionId>,
    attachments: &[String],
    expected: Option<String>,
    recovery: Option<Continuation<'_>>,
) -> Result<Value> {
    let parsed = nanocode_platform::Uuid::parse_str(session.as_str())
        .map_err(|_| "New sessions require a canonical UUID")?;
    if parsed.to_string() != session.as_str() {
        return Err("New sessions require a canonical UUID".into());
    }
    let (scope, records, revision) = profile(sql.clone(), policy, principal).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let role_store = roles::open(sql.clone(), policy).await?;
    let predecessor = if let Some(previous) = &previous {
        if previous == &session {
            return Err("A replacement must have a new session ID".into());
        }
        let old = registry.load(&scope, previous).await?;
        if !roles::is_operator_binding(&role_store, &old).await? {
            return Err("Task sessions cannot be rebound as foreground sessions".into());
        }
        Some(old)
    } else {
        None
    };
    if recovery.is_some() && parsed.get_version_num() != 7 {
        return Err(Error::InvalidInput("continuation requires a new UUIDv7".into()).into());
    }
    if let Some(expected) = &expected
        && recovery.is_none()
    {
        match registry.load(&scope, &session).await {
            Ok(existing) => {
                if existing.recovery().is_some()
                    || existing.branch().is_some()
                    || existing.context_digest()? != *expected
                    || !existing
                        .context()
                        .attachments()
                        .iter()
                        .map(|pin| pin.id())
                        .eq(attachments.iter().map(String::as_str))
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
    let account = AccountId::new("local-imports")?;
    let catalog = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let pinned = roles::latest(&role_store, &role).await?;
    let mut context = ContextSnapshot::new(
        scope.clone(),
        TaskId::new(session.as_str())?,
        account.clone(),
        pinned.revision.clone(),
        vec![],
        pinned.policy,
    )?
    .with_preference_profile(records.clone(), policy.request_bytes)?;
    if !attachments.is_empty() {
        context =
            records::RecordStore::open(sql.clone(), scope.clone(), account, policy.workspace_bytes)
                .await?
                .load()
                .await?
                .select_attachments(context, attachments, policy.request_bytes)?;
    }
    let binding = SessionBinding::new(
        session.clone(),
        catalog.prepare(context, policy.request_bytes).await?,
    );
    let binding = if let Some(continuation) = recovery {
        let source = predecessor.ok_or(Error::InvalidRecord)?;
        let candidate = match continuation {
            Continuation::Branch(command, evidence) => {
                binding.with_branch(&source, command, evidence)?
            }
            Continuation::Recovery(command, evidence) => {
                let files = artifacts::ScopedArtifacts::open(
                    sql.clone(),
                    scope.clone(),
                    binding.context().read_account().clone(),
                    policy.request_bytes,
                )
                .await?;
                binding
                    .with_recovery(&source, evidence, command, &files)
                    .await?
            }
        };
        match registry.load(&scope, &session).await {
            Ok(existing) if existing == candidate && expected.is_some() => (),
            Ok(_) => return Err(Error::BindingConflict.into()),
            Err(Error::NotFound) => (),
            Err(error) => return Err(error.into()),
        }
        candidate
    } else {
        binding
    };
    if let Some(branch) = binding.branch() {
        bounded(json!(branch), policy)?;
    }
    let digest = binding.context_digest()?;
    if let Some(expected) = expected {
        if expected != digest {
            return Err("Preferences, role, attachments or effective catalog changed after review. Review a new session; nothing was rebound.".into());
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
        let mut value = json!({"session":session,"previous":previous,"role":role,"digest":digest,"preferences":records,"attachments":binding.context().attachments(),"catalog":catalog.read().await?,"scope":scope,"account":"local-imports","prompt_revision":pinned.revision});
        if let Some(branch) = binding.branch() {
            value["branch"] = json!(branch);
        }
        if let Some(handoff) = binding.recovery() {
            value["recovery"] = json!(handoff);
        }
        bounded(value, policy)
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
