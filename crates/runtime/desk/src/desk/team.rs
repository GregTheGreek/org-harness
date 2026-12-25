use super::{
    Policy,
    backend::{Backend, Operation},
};
use crate::Result;
use nanocode_durability_core::Sql;
use org_harness_runtime::{memory::*, organization::*, *};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub struct Team {
    host: Box<dyn super::host::Host>,
    admission: Admission,
    automatic_tasks: Option<PrincipalId>,
    directory: OrganizationStore,
    memory: MemoryStore,
    sql: Arc<dyn Sql + Send + Sync>,
    policy: Policy,
    tokens: BTreeMap<String, PrincipalId>,
    desks: BTreeMap<PrincipalId, Backend>,
}

enum Admission {
    NativeInbox,
    Hosted,
}

pub fn token() -> String {
    format!(
        "{}{}",
        nanocode_platform::uuid_v4().simple(),
        nanocode_platform::uuid_v4().simple()
    )
}

impl Team {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        policy: Policy,
        owner_token: String,
    ) -> Result<Self> {
        Self::with_host(sql, policy, owner_token, Box::new(super::host::Unavailable)).await
    }

    pub async fn open_hosted(
        sql: Arc<dyn Sql + Send + Sync>,
        policy: Policy,
        owner_token: String,
    ) -> Result<Self> {
        Self::initialize(
            sql,
            policy,
            owner_token,
            Box::new(super::host::Unavailable),
            Admission::Hosted,
        )
        .await
    }

    pub async fn with_host(
        sql: Arc<dyn Sql + Send + Sync>,
        policy: Policy,
        owner_token: String,
        host: Box<dyn super::host::Host>,
    ) -> Result<Self> {
        Self::initialize(sql, policy, owner_token, host, Admission::NativeInbox).await
    }

    async fn initialize(
        sql: Arc<dyn Sql + Send + Sync>,
        policy: Policy,
        owner_token: String,
        host: Box<dyn super::host::Host>,
        admission: Admission,
    ) -> Result<Self> {
        let directory =
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?;
        let org = directory.load().await?;
        if org.revision == 0 {
            directory.save(&org).await?;
        }
        let mut this = Self {
            host,
            admission,
            automatic_tasks: None,
            directory,
            memory: MemoryStore::open(sql.clone()).await?,
            sql,
            tokens: BTreeMap::from([(owner_token, policy.scope.principal().clone())]),
            policy,
            desks: BTreeMap::new(),
        };
        let org = this.directory.load().await?;
        for (principal, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                let desk = this.desk(principal, &org).await?.desk.clone();
                this.host.recover(&desk, &this.policy).await?;
            }
        }
        this.sweep().await?;
        Ok(this)
    }

    pub fn automatic_tasks(&mut self, member: Option<PrincipalId>) {
        self.automatic_tasks = member;
    }

    pub async fn authenticate(&self, token: &str) -> Result<PrincipalId> {
        let principal = self.tokens.get(token).ok_or(Error::AccessDenied)?;
        self.directory.load().await?.access(principal)?;
        Ok(principal.clone())
    }

    async fn desk(&mut self, principal: &PrincipalId, org: &Organization) -> Result<&mut Backend> {
        let access = org.access(principal)?;
        let scope = access.scope().clone();
        if self
            .desks
            .get(principal)
            .is_some_and(|desk| desk.actions.scope() != &scope)
        {
            self.desks.remove(principal);
        }
        if !self.desks.contains_key(principal) {
            let desk = Backend::open(
                self.sql.clone(),
                scope,
                self.policy.workspace_bytes,
                self.policy.memory_page_items,
            )
            .await?;
            self.desks.insert(principal.clone(), desk);
        }
        let desk = self.desks.get_mut(principal).ok_or(Error::NotFound)?;
        desk.memory = self.memory.scoped(access);
        Ok(desk)
    }

    pub async fn sweep(&mut self) -> Result<()> {
        let org = self.directory.load().await?;
        for (principal, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                let task_error = if matches!(self.admission, Admission::Hosted)
                    || self.automatic_tasks.as_ref() == Some(principal)
                {
                    let tasks = org_harness_runtime::tasks::ScopedTasks::open(
                        self.sql.clone(),
                        org.access(principal)?.scope().clone(),
                        self.policy.workspace_bytes,
                    )
                    .await?;
                    crate::task::advance_due(&tasks, super::now()?).await.err()
                } else {
                    crate::task::apply(
                        &self.policy,
                        self.sql.clone(),
                        principal,
                        crate::task::Command::Tick {},
                        super::now()?,
                    )
                    .await
                    .err()
                };
                let desk = self.desk(principal, &org).await?;
                let sweep_error = desk.sweep().await.err();
                let errors: Vec<_> = task_error
                    .into_iter()
                    .chain(sweep_error)
                    .map(|error| error.to_string())
                    .collect();
                desk.background_error = (!errors.is_empty()).then(|| errors.join("; "));
            }
        }
        Ok(())
    }

    /// The registered binding of a member's foreground session, for a host that runs the conversation itself.
    pub async fn foreground_binding(
        &self,
        principal: &PrincipalId,
        session: &org_harness_runtime::SessionId,
    ) -> Result<org_harness_runtime::SessionBinding> {
        let org = self.directory.load().await?;
        let access = org.access(principal)?;
        let binding = org_harness_runtime::SessionRegistry::open(self.sql.clone())
            .await?
            .load(access.scope(), session)
            .await?;
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        if !crate::roles::is_operator_binding(&roles, &binding).await? {
            return Err("task sessions cannot run foreground messages".into());
        }
        Ok(binding)
    }

    pub async fn task_admit(&self, principal: &PrincipalId) -> Result<Value> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        if self.automatic_tasks.as_ref() == Some(principal) {
            return Err(Error::AccessDenied.into());
        }
        crate::task::admit(
            self.sql.clone(),
            scope,
            self.policy.workspace_bytes,
            super::now()?,
        )
        .await
    }

    async fn scheduler_scope(&self, principal: &PrincipalId) -> Result<Scope> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        if !matches!(self.admission, Admission::Hosted)
            || self.automatic_tasks.as_ref() != Some(principal)
            || scope != self.policy.scope
        {
            return Err(Error::AccessDenied.into());
        }
        Ok(scope)
    }

    pub async fn task_active(&self, principal: &PrincipalId) -> Result<Option<SessionId>> {
        let scope = self.scheduler_scope(principal).await?;
        let attempts = org_harness_runtime::tasks::TaskAttempts::open(
            self.sql.clone(),
            scope,
            self.policy.workspace_bytes,
        )
        .await?;
        Ok(crate::task::reservation(&attempts.list().await?)
            .map(|(attempt, _)| attempt.session.clone()))
    }

    pub async fn task_pass(
        &self,
        principal: &PrincipalId,
        now: i64,
        stale_ms: std::num::NonZeroU32,
    ) -> Result<Value> {
        let scope = self.scheduler_scope(principal).await?;
        let pass = crate::task::schedule(
            self.sql.clone(),
            scope,
            self.policy.workspace_bytes,
            now,
            stale_ms,
        )
        .await?;
        Ok(serde_json::to_value(pass)?)
    }

    /// Records how an admitted task turn ended. `error` is the reason when the turn did not confirm cleanly.
    pub async fn task_finish(
        &self,
        principal: &PrincipalId,
        binding: &SessionBinding,
        attempt: &org_harness_runtime::tasks::TaskAttempt,
        error: Option<String>,
    ) -> Result<Value> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        org_harness_runtime::tasks::TaskAttempts::open(
            self.sql.clone(),
            scope,
            self.policy.workspace_bytes,
        )
        .await?
        .finish(binding, attempt, error.map_or(Ok(()), Err), super::now()?)
        .await?;
        Ok(json!({"finished":true}))
    }

    pub async fn handle(&mut self, principal: &PrincipalId, op: Operation) -> Result<Value> {
        let mut org = self.directory.load().await?;
        org.access(principal)?;
        let owner = principal == &org.owner;
        match op {
            Operation::CatalogRead {} => {
                let scope = org.access(principal)?.scope().clone();
                Ok(serde_json::to_value(
                    catalog::CatalogStore::open(
                        self.sql.clone(),
                        scope,
                        AccountId::new("local-imports")?,
                        self.policy.workspace_bytes,
                    )
                    .await?
                    .read()
                    .await?,
                )?)
            }
            Operation::CatalogReplace { expected, catalog } => {
                let scope = org.access(principal)?.scope().clone();
                let store = catalog::CatalogStore::open(
                    self.sql.clone(),
                    scope,
                    AccountId::new("local-imports")?,
                    self.policy.workspace_bytes,
                )
                .await?;
                Ok(serde_json::to_value(
                    store.replace(expected, *catalog).await?,
                )?)
            }

            op @ (Operation::Crm { .. }
            | Operation::HandHostConnect { .. }
            | Operation::HandHostForget { .. }
            | Operation::HandHostCommand { .. }
            | Operation::HandAttach { .. }
            | Operation::HandDisconnect { .. }) => {
                let scope = org.access(principal)?.scope().clone();
                let context = super::host::Context {
                    sql: self.sql.clone(),
                    policy: self.policy.clone(),
                    principal: principal.clone(),
                    scope: scope.clone(),
                };
                let result = self.host.handle(context, op).await;
                let current = self.directory.load().await?;
                if !current
                    .access(principal)
                    .is_ok_and(|access| access.scope() == &scope)
                {
                    self.tokens.retain(|_, p| p != principal);
                    self.desks.remove(principal);
                    self.host.revoke(principal).await?;
                    return Err(Error::AccessDenied.into());
                }
                result
            }
            Operation::Conversation { .. }
            | Operation::ConversationSend { .. }
            | Operation::ConversationStop { .. } => {
                Err("Conversation operations require the foreground host".into())
            }
            Operation::Settings {}
            | Operation::SettingsSignIn {}
            | Operation::SettingsSignOut {} => {
                Err("Settings operations require the desk host".into())
            }
            Operation::Roles {} => {
                let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
                Ok(json!({"roles":roles.list().await?,"editable":owner}))
            }
            Operation::RoleRead { id, revision } => {
                let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
                Ok(serde_json::to_value(roles.read(&id, revision).await?)?)
            }
            Operation::RoleSave { role } => {
                let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
                let saved = roles.publish(&org, principal, role, super::now()?).await?;
                Ok(serde_json::to_value(saved)?)
            }
            Operation::SessionNew { role, previous } => {
                super::sessions::review(
                    self.sql.clone(),
                    &self.policy,
                    principal,
                    SessionId::new(nanocode_platform::uuid_v7().to_string())?,
                    role,
                    previous,
                    None,
                )
                .await
            }
            Operation::Sessions {} => {
                super::sessions::list(self.sql.clone(), &self.policy, principal).await
            }
            Operation::SessionReview {
                session,
                role,
                previous,
            } => {
                super::sessions::review(
                    self.sql.clone(),
                    &self.policy,
                    principal,
                    session,
                    role,
                    previous,
                    None,
                )
                .await
            }
            Operation::SessionCreate {
                session,
                role,
                previous,
                digest,
            } => {
                super::sessions::review(
                    self.sql.clone(),
                    &self.policy,
                    principal,
                    session,
                    role,
                    previous,
                    Some(digest),
                )
                .await
            }
            Operation::Tasks { command } => {
                if matches!(self.admission, Admission::Hosted)
                    && matches!(
                        command,
                        crate::task::Command::Admit { .. } | crate::task::Command::Tick {}
                    )
                {
                    return Err("Native inbox commands are unavailable in the hosted desk; the host owns task admission and execution".into());
                }
                if self.automatic_tasks.as_ref() == Some(principal)
                    && matches!(
                        command,
                        crate::task::Command::Admit { .. } | crate::task::Command::Tick {}
                    )
                {
                    return Err("Automatic worker owns task admission while this desk is running; use task state and execution receipts instead".into());
                }
                crate::task::apply(
                    &self.policy,
                    self.sql.clone(),
                    principal,
                    command,
                    super::now()?,
                )
                .await
            }
            Operation::Activity {} => {
                super::activity::read(self.sql.clone(), &self.policy, principal).await
            }
            Operation::Morning { command } => {
                let scope = org.access(principal)?.scope().clone();
                let tasks = org_harness_runtime::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.workspace_bytes,
                )
                .await?
                .list()
                .await?;
                let store = org_harness_runtime::planning::PlanningStore::open(
                    self.sql.clone(),
                    &scope,
                    self.policy.workspace_bytes,
                )
                .await?;
                let desk = self.desk(principal, &org).await?;
                let state = desk.desk.load().await?;
                let actions = desk.actions.list(desk.max_bytes).await?;
                let inputs = super::morning::Inputs {
                    tasks: &tasks,
                    desk: &state,
                    actions: &actions,
                    now_ms: super::now()?,
                };
                Ok(super::morning::apply(&store, &inputs, command).await?)
            }
            Operation::Workflows {} => {
                let scope = org.access(principal)?.scope().clone();
                let tasks = org_harness_runtime::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.workspace_bytes,
                )
                .await?
                .list()
                .await?;
                let attempts = org_harness_runtime::tasks::TaskAttempts::open(
                    self.sql.clone(),
                    scope,
                    self.policy.workspace_bytes,
                )
                .await?
                .list()
                .await?;
                let task_worker = self.automatic_tasks.as_ref() == Some(principal);
                let desk = self.desk(principal, &org).await?;
                let state = desk.desk.load().await?;
                let workflows = crate::workflows::list(&crate::workflows::Inputs {
                    desk: &state,
                    background_error: desk.background_error.as_deref(),
                    tasks: &tasks,
                    attempts: &attempts,
                    task_worker,
                });
                Ok(json!({"workflows":workflows,"now_ms":super::now()?}))
            }
            Operation::WorkflowSet {
                id,
                enabled,
                revision,
            } => {
                let desk = self.desk(principal, &org).await?;
                let command = crate::workflows::toggle(&desk.desk.load().await?, &id, enabled)?;
                desk.handle(Operation::Change { revision, command }).await
            }
            Operation::Team {} => {
                if !owner {
                    return Err(Error::AccessDenied.into());
                }
                Ok(serde_json::to_value(org)?)
            }
            Operation::TeamSet {
                revision,
                principal: target,
                membership,
            } => {
                if !owner {
                    return Err(Error::AccessDenied.into());
                }
                if revision != org.revision {
                    return Err(Error::RevisionConflict.into());
                }
                org.set_member(principal, target.clone(), membership)?;
                self.directory.save(&org).await?;
                self.tokens.retain(|_, p| p != &target);
                self.desks.remove(&target);
                self.host.revoke(&target).await?;
                Ok(json!({"ok":true,"previous_links_revoked":true}))
            }
            Operation::TeamInvite {
                revision,
                principal: target,
            } => {
                if !owner {
                    return Err(Error::AccessDenied.into());
                }
                if revision != org.revision {
                    return Err(Error::RevisionConflict.into());
                }
                if target == org.owner {
                    return Err(Error::AccessDenied.into());
                }
                org.access(&target)?;
                self.tokens.retain(|_, p| p != &target);
                self.desks.remove(&target);
                self.host.revoke(&target).await?;
                let token = token();
                self.tokens.insert(token.clone(), target);
                Ok(
                    json!({"token":token,"expires":"process_restart_or_reissue_or_membership_change"}),
                )
            }
            Operation::SpaceCreate { name, goal } => {
                super::spaces::create(&self.directory, org, principal, name, goal).await
            }
            Operation::SpaceMember {
                space,
                principal: target,
                role,
            } => super::spaces::member(&self.directory, org, principal, space, target, role).await,
            Operation::SpaceMessages { space, after } => {
                super::spaces::messages(
                    self.sql.clone(),
                    &self.policy,
                    &org,
                    principal,
                    &space,
                    after,
                )
                .await
            }
            Operation::SpaceStop { .. } => {
                Err("Stopping the agent in a space requires a host that runs it".into())
            }
            Operation::SpaceSend {
                space,
                request,
                text,
                after,
            } => {
                super::spaces::send(
                    self.sql.clone(),
                    &self.policy,
                    &org,
                    principal,
                    &space,
                    request,
                    text,
                    after,
                )
                .await
            }
            op => {
                let snapshot = matches!(op, Operation::Snapshot {});
                let tasks = if snapshot {
                    Some(
                        crate::task::apply(
                            &self.policy,
                            self.sql.clone(),
                            principal,
                            crate::task::Command::List {},
                            super::now()?,
                        )
                        .await?,
                    )
                } else {
                    None
                };
                let desk = self.desk(principal, &org).await?;
                let mut result = desk.handle(op).await?;
                if let Some(tasks) = tasks {
                    result["tasks"] = tasks;
                }
                if snapshot {
                    let attempts = org_harness_runtime::tasks::TaskAttempts::open(
                        self.sql.clone(),
                        org.access(principal)?.scope().clone(),
                        self.policy.workspace_bytes,
                    )
                    .await?;
                    let attempts = attempts.list().await?;
                    if matches!(self.admission, Admission::Hosted)
                        && self.automatic_tasks.as_ref() == Some(principal)
                    {
                        let active = crate::task::reservation(&attempts)
                            .map(|(attempt, _)| &attempt.session);
                        result["task_worker"] = json!({"enabled":true,"active":active.is_some(),"active_session":active,"scheduling_failed":false});
                    }
                    result["task_attempts"] = serde_json::to_value(attempts)?;
                    let host = self.host.snapshot(principal);
                    result["hand_host"] = host.hand_host;
                    result["hand"] = host.hand;
                    result["member"] = json!({"principal":principal,"owner":owner,"directory_revision":org.revision,"membership":org.members[principal]});
                    result["spaces"] = super::spaces::list(&org, principal);
                }
                Ok(result)
            }
        }
    }
}
