pub mod attention;
mod deferred;
mod discovery;
pub mod learning;
mod source;
mod transfer;
pub use transfer::Transfer;
pub mod standing;
use super::{
    Policy,
    backend::{Backend, Operation},
};
use crate::Result;
use nanocode_durability_core::Sql;
use remorse_runtime::{memory::*, organization::*, *};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadbackWatch {
    window_ms: String,
    route: Option<tasks::ReadbackRoute>,
}

pub struct Team {
    host: Box<dyn super::host::Host>,
    admission: Admission,
    automatic_tasks: Option<PrincipalId>,
    directory: OrganizationStore,
    memory: MemoryStore,
    sql: Arc<dyn Sql + Send + Sync>,
    policy: Policy,
    tokens: BTreeMap<String, PrincipalId>,
    backends: BTreeMap<PrincipalId, Backend>,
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
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.state_bytes).await?;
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
            backends: BTreeMap::new(),
        };
        let org = this.directory.load().await?;
        for (principal, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                let backend = this.backend(principal, &org).await?.records.clone();
                this.host.recover(&backend, &this.policy).await?;
            }
        }
        this.maintain(false).await?;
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

    async fn backend(
        &mut self,
        principal: &PrincipalId,
        org: &Organization,
    ) -> Result<&mut Backend> {
        let access = org.access(principal)?;
        let scope = access.scope().clone();
        if self
            .backends
            .get(principal)
            .is_some_and(|backend| backend.actions.scope() != &scope)
        {
            self.backends.remove(principal);
        }
        if !self.backends.contains_key(principal) {
            let backend = Backend::open(
                self.sql.clone(),
                scope,
                self.policy.state_bytes,
                self.policy.memory_page_items,
            )
            .await?;
            self.backends.insert(principal.clone(), backend);
        }
        let backend = self.backends.get_mut(principal).ok_or(Error::NotFound)?;
        backend.memory = self.memory.scoped(access);
        Ok(backend)
    }

    pub async fn sweep(&mut self) -> Result<()> {
        self.maintain(true).await
    }

    async fn maintain(&mut self, tick: bool) -> Result<()> {
        let org = self.directory.load().await?;
        for (principal, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                let task_error = if matches!(self.admission, Admission::Hosted)
                    || self.automatic_tasks.as_ref() == Some(principal)
                {
                    let tasks = remorse_runtime::tasks::ScopedTasks::open(
                        self.sql.clone(),
                        org.access(principal)?.scope().clone(),
                        self.policy.state_bytes,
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
                let backend = self.backend(principal, &org).await?;
                let sweep_error = if tick {
                    backend.sweep().await
                } else {
                    backend.refresh_imports().await
                }
                .err();
                let errors: Vec<_> = task_error
                    .into_iter()
                    .chain(sweep_error)
                    .map(|error| error.to_string())
                    .collect();
                backend.background_error = (!errors.is_empty()).then(|| errors.join("; "));
            }
        }
        Ok(())
    }

    /// One step of a hosted space agent turn. See `spaces::AgentCommand`.
    pub async fn space_agent(
        &self,
        principal: &PrincipalId,
        space: &remorse_runtime::SpaceId,
        command: super::AgentCommand,
    ) -> Result<Value> {
        let org = self.directory.load().await?;
        super::spaces::hosted(
            self.sql.clone(),
            &self.policy,
            &org,
            principal,
            space,
            command,
        )
        .await
    }

    /// The registered binding of a member's foreground session, for a host that runs the conversation itself.
    pub async fn foreground_binding(
        &self,
        principal: &PrincipalId,
        session: &remorse_runtime::SessionId,
    ) -> Result<remorse_runtime::SessionBinding> {
        let org = self.directory.load().await?;
        let access = org.access(principal)?;
        let binding = remorse_runtime::SessionRegistry::open(self.sql.clone())
            .await?
            .load(access.scope(), session)
            .await?;
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        if !crate::roles::is_operator_binding(&roles, &binding).await? {
            return Err("task sessions cannot run foreground messages".into());
        }
        Ok(binding)
    }

    pub async fn branch_session(
        &self,
        principal: &PrincipalId,
        session: SessionId,
        command: conversation::BranchCommand,
        evidence: conversation::BranchCut,
    ) -> Result<Value> {
        let source = self.foreground_binding(principal, &session).await?;
        super::sessions::branch(
            self.sql.clone(),
            &self.policy,
            principal,
            source,
            command,
            evidence,
            !matches!(self.admission, Admission::Hosted),
        )
        .await
    }

    pub async fn recover_session(
        &self,
        principal: &PrincipalId,
        session: SessionId,
        command: conversation::RecoveryCommand,
        evidence: conversation::RecoveryEvidence,
    ) -> Result<Value> {
        let source = self.foreground_binding(principal, &session).await?;
        super::sessions::recover(
            self.sql.clone(),
            &self.policy,
            principal,
            source,
            command,
            evidence,
        )
        .await
    }

    pub async fn action_readback(
        &self,
        principal: &PrincipalId,
        id: &ActionId,
        expected: u64,
        observed_connection: &Revision,
        readback: actions::Readback,
    ) -> Result<Value> {
        use actions::{ActionState, ActionStore};
        let org = self.directory.load().await?;
        let access = org.access(principal)?;
        let actions = ActionStore::open(self.sql.clone())
            .await?
            .scoped(access.scope().clone());
        let mut current = actions.read(id).await?;
        if let ActionState::Accepted { dispatch, .. } = &current.state
            && dispatch.review.actor == *principal
            && &dispatch.review.connection_revision == observed_connection
        {
            match actions.verify(id, expected, readback.clone()).await {
                Ok(action) => {
                    return self.readback_receipt(principal, &action, false).await;
                }
                Err(Error::RevisionConflict) => current = actions.read(id).await?,
                Err(error) => return Err(error.into()),
            }
        }
        let ActionState::Verified {
            readback: old,
            dispatch,
            ..
        } = &current.state
        else {
            return Err(Error::RevisionConflict.into());
        };
        if *old != readback
            || dispatch.review.actor != *principal
            || &dispatch.review.connection_revision != observed_connection
            || expected.checked_add(1) != Some(current.revision)
        {
            return Err(Error::RevisionConflict.into());
        }

        self.readback_receipt(principal, &current, true).await
    }

    async fn readback_receipt(
        &self,
        principal: &PrincipalId,
        action: &actions::Action,
        duplicate: bool,
    ) -> Result<Value> {
        let mut result =
            json!({"action":action.id,"verified_revision":action.revision,"duplicate":duplicate});
        if action.origin.as_str() == action.task.as_str() && principal.is_member() {
            let binding = self.foreground_binding(principal, &action.origin).await?;
            if binding.context().read_account() == &action.message.account {
                result["wake_session"] = json!(action.origin);
            }
        }
        Ok(result)
    }

    pub async fn enroll_readback(
        &self,
        principal: &PrincipalId,
        action: &ActionId,
        receipt: &Value,
        policy: ReadbackWatch,
    ) -> Value {
        use actions::{WatchControl, WatchStep};
        let Some(origin) = receipt["wake_session"].as_str() else {
            return json!({"status":"not_applicable"});
        };
        let degraded = || json!({"status":"degraded","action":action});
        let Ok(session) = SessionId::new(origin) else {
            return degraded();
        };
        let Some(verified_revision) = receipt["verified_revision"].as_u64() else {
            return degraded();
        };
        let command = match receipt["duplicate"].as_bool() {
            Some(true) => WatchControl::Read {
                action: action.clone(),
            },
            Some(false) => {
                let Some(expires_at_ms) = policy
                    .window_ms
                    .parse::<i64>()
                    .ok()
                    .filter(|ms| (1..=720 * 60 * 60 * 1000).contains(ms))
                    .and_then(|ms| super::now().ok()?.checked_add(ms))
                else {
                    return degraded();
                };
                WatchControl::Arm {
                    action: action.clone(),
                    revision: 0,
                    verified_revision,
                    expires_at_ms,
                }
            }
            None => return degraded(),
        };
        match self
            .conversation_watch(
                principal,
                &session,
                policy.route.as_ref(),
                WatchStep::Member { command },
            )
            .await
        {
            Ok(view) if view["status"] != "absent" => view,
            _ => degraded(),
        }
    }

    pub async fn conversation_watch(
        &self,
        principal: &PrincipalId,
        session: &SessionId,
        route: Option<&tasks::ReadbackRoute>,
        step: actions::WatchStep,
    ) -> Result<Value> {
        let binding = self.foreground_binding(principal, session).await?;
        let scope = binding.context().scope().clone();
        if !matches!(
            &step,
            actions::WatchStep::Member {
                command: actions::WatchControl::Cancel { .. } | actions::WatchControl::Read { .. }
            }
        ) {
            catalog::CatalogStore::open(
                self.sql.clone(),
                scope.clone(),
                binding.context().read_account().clone(),
                self.policy.state_bytes,
            )
            .await?
            .check(&binding)
            .await?;
        }
        let watches = actions::ActionStore::open(self.sql.clone())
            .await?
            .scoped(scope);
        Ok(watches
            .conversation_watch(&binding, route, step, super::now()?)
            .await?)
    }

    pub async fn observe_reply(
        &self,
        principal: &PrincipalId,
        route: &tasks::ReadbackRoute,
        observation: &tasks::ReplyObservation,
    ) -> Result<Value> {
        let directory = self.directory.load().await?;
        let scope = directory.access(principal)?.scope().clone();
        if scope != route.scope {
            return Err(Error::AccessDenied.into());
        }
        let tasks =
            tasks::ScopedTasks::open(self.sql.clone(), scope.clone(), self.policy.state_bytes)
                .await?;
        let (event, duplicate) = tasks
            .observe_reply(route, observation, super::now()?)
            .await?;
        if self.directory.load().await?.access(principal)?.scope() != &scope {
            return Err(Error::AccessDenied.into());
        }
        let (request, _) = tasks::task_event_turn(&scope, &event)?;
        Ok(json!({"request":request, "revision":event.revision, "duplicate":duplicate}))
    }

    pub async fn task_admit(&self, principal: &PrincipalId) -> Result<Value> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        if self.automatic_tasks.as_ref() == Some(principal)
            || crate::task::quota::status(&*self.sql, &scope)
                .await?
                .is_some()
        {
            return Err(Error::AccessDenied.into());
        }
        crate::task::admit(
            self.sql.clone(),
            scope,
            self.policy.state_bytes,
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

    /// The scopes the host runs tasks for, the owner's first: every active member's
    /// private tasks, then every open space's.
    async fn scheduler_scopes(&self, principal: &PrincipalId) -> Result<Vec<Scope>> {
        let owner = self.scheduler_scope(principal).await?;
        let org = self.directory.load().await?;
        let mut scopes = vec![owner];
        let members = org
            .members
            .keys()
            .filter_map(|member| org.access(member).ok());
        let spaces = org
            .spaces
            .keys()
            .map(|id| Scope::space(org.organization.clone(), id));
        for scope in members.map(|access| access.scope().clone()).chain(spaces) {
            if org.authorize_scope(&scope).is_ok() && !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
        Ok(scopes)
    }

    /// The scope of a task turn the host runs, which must be one of `scheduler_scopes`.
    async fn task_scope(&self, principal: &PrincipalId, binding: &SessionBinding) -> Result<Scope> {
        let scope = binding.context().scope();
        if !self.scheduler_scopes(principal).await?.contains(scope) {
            return Err(Error::AccessDenied.into());
        }
        Ok(scope.clone())
    }

    /// The member a task turn runs as. A private task runs as its member. A space
    /// task runs as the member who last started, followed up or answered it, in a space turn
    /// admitted for them, so every check of the turn rechecks that they still
    /// contribute to the space.
    async fn task_sender(
        &self,
        binding: &SessionBinding,
        request: &RequestId,
    ) -> Result<PrincipalId> {
        use remorse_runtime::{spaces::SpaceTurns, tasks::ResumeCause};
        let scope = binding.context().scope();
        let org = self.directory.load().await?;
        if org.space_of(scope).is_none() {
            return Ok(scope.principal().clone());
        }
        let tasks =
            tasks::ScopedTasks::open(self.sql.clone(), scope.clone(), self.policy.state_bytes)
                .await?;
        let mut sender = None;
        let task = tasks.read(binding.context().task()).await?;
        let mut revision = task.revision();
        while sender.is_none() && revision > 0 {
            sender = match tasks.event_at(binding, revision).await {
                Ok(event) => match event.cause {
                    ResumeCause::Start { started_by } => started_by,
                    ResumeCause::InputAnswered { answered_by, .. } => answered_by,
                    ResumeCause::UserFollowup { followed_by, .. } => followed_by,
                    _ => None,
                },
                Err(Error::NotFound) => None,
                Err(error) => return Err(error.into()),
            };
            revision -= 1;
        }
        let sender = sender
            .or_else(|| task.reminder().map(|(member, _)| member.clone()))
            .ok_or("No member started this space task")?;
        let turns = SpaceTurns::open(self.sql.clone()).await?;
        // A turn a restart left open in this task's session belongs to an earlier, settled attempt.
        if let Some(open) = turns.open_turn(binding.session()).await?
            && &open.request != request
        {
            turns.finish(binding, &open.request).await?;
        }
        turns
            .admit(
                &org,
                binding,
                request.clone(),
                sender.clone(),
                super::now()?,
            )
            .await?;
        Ok(sender)
    }

    pub async fn task_active(&self, principal: &PrincipalId) -> Result<Option<SessionId>> {
        for scope in self.scheduler_scopes(principal).await? {
            let attempts = remorse_runtime::tasks::TaskAttempts::open(
                self.sql.clone(),
                scope,
                self.policy.state_bytes,
            )
            .await?;
            if let Some((attempt, _)) = crate::task::reservation(&attempts.list().await?) {
                return Ok(Some(attempt.session.clone()));
            }
        }
        Ok(None)
    }

    /// The sessions among `sessions` whose task is still open: not completed,
    /// cancelled or archived. A session that holds no task is not open.
    pub async fn task_open(
        &self,
        principal: &PrincipalId,
        sessions: &[SessionId],
    ) -> Result<Vec<SessionId>> {
        let mut open = Vec::new();
        for scope in self.scheduler_scopes(principal).await? {
            let tasks =
                tasks::ScopedTasks::open(self.sql.clone(), scope, self.policy.state_bytes).await?;
            let archived = tasks.archived().await?;
            for task in tasks.list().await? {
                let session = task.binding().session();
                if sessions.contains(session)
                    && !task.state().terminal()
                    && !archived.contains(task.binding().context().task())
                {
                    open.push(session.clone());
                }
            }
        }
        Ok(open)
    }

    pub async fn task_pass(
        &self,
        principal: &PrincipalId,
        now: i64,
        stale_ms: std::num::NonZeroU32,
    ) -> Result<Value> {
        self.task_pass_with_quota(principal, now, stale_ms, None)
            .await
    }

    pub async fn task_pass_with_quota(
        &self,
        principal: &PrincipalId,
        now: i64,
        stale_ms: std::num::NonZeroU32,
        quota: Option<&str>,
    ) -> Result<Value> {
        self.task_pass_parallel(principal, now, stale_ms, quota, std::num::NonZeroU32::MIN)
            .await
    }

    /// One scheduling pass that lets up to `parallel` task turns run at once, each in its own task's session.
    pub async fn task_pass_parallel(
        &self,
        principal: &PrincipalId,
        now: i64,
        stale_ms: std::num::NonZeroU32,
        quota: Option<&str>,
        parallel: std::num::NonZeroU32,
    ) -> Result<Value> {
        let scopes = self.scheduler_scopes(principal).await?;
        let mut pass = crate::task::schedule(
            self.sql.clone(),
            &scopes,
            &crate::task::Limits {
                quota_scope: &self.policy.scope,
                bytes: self.policy.state_bytes,
                stale_ms,
                quota,
                parallel,
            },
            now,
        )
        .await?;
        // A settling turn reports the member it ran as, as its start did.
        if let crate::task::Pass::Settle { task } = &mut pass {
            let scope = task.binding.context().scope();
            task.sender = match self.directory.load().await?.space_of(scope) {
                None => Some(scope.principal().clone()),
                Some(_) => remorse_runtime::spaces::SpaceTurns::open(self.sql.clone())
                    .await?
                    .open_turn(task.binding.session())
                    .await?
                    .filter(|turn| turn.request == task.request)
                    .map(|turn| turn.sender),
            };
        }
        if let crate::task::Pass::Start { task, .. } = &mut pass {
            match self.task_sender(&task.binding, &task.request).await {
                Ok(sender) => task.sender = Some(sender),
                Err(error) => {
                    // The turn cannot run as anyone, so its attempt fails with the reason and the next pass goes on.
                    tasks::TaskAttempts::open(
                        self.sql.clone(),
                        task.binding.context().scope().clone(),
                        self.policy.state_bytes,
                    )
                    .await?
                    .finish(&task.binding, &task.attempt, Err(error.to_string()), now)
                    .await?;
                    return Ok(json!({"state":"idle","next_due_ms":now}));
                }
            }
        }
        Ok(serde_json::to_value(pass)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn task_dispatch(
        &self,
        principal: &PrincipalId,
        binding: &SessionBinding,
        request: &RequestId,
        attempt: &tasks::TaskAttempt,
        now: i64,
        timeout_ms: std::num::NonZeroU32,
        quota: Option<&str>,
    ) -> Result<()> {
        use crate::task::quota::{Charge, charge};
        let scope = self.task_scope(principal, binding).await?;
        let tasks =
            tasks::ScopedTasks::open(self.sql.clone(), scope.clone(), self.policy.state_bytes)
                .await?;
        let task = tasks.read(&attempt.task).await?;
        task.authorize(binding)?;
        self.catalog_for(binding).await?.check(binding).await?;
        let org = self.directory.load().await?;
        if org.space_of(&scope).is_some()
            && remorse_runtime::spaces::SpaceTurns::open(self.sql.clone())
                .await?
                .authorize(&org, binding)
                .await?
                .is_none_or(|turn| &turn.request != request)
        {
            return Err(Error::AccessDenied.into());
        }
        let event = tasks.event_at(binding, attempt.revision).await?;
        if binding.session() != &attempt.session
            || task.state().terminal()
            || tasks.latest_event(binding).await?.as_ref() != Some(&event)
            || &tasks::task_event_turn(&scope, &event)?.0 != request
        {
            return Err(Error::RevisionConflict.into());
        }
        let attempts =
            tasks::TaskAttempts::open(self.sql.clone(), scope.clone(), self.policy.state_bytes)
                .await?;
        let started = attempts.reserved_at(binding, attempt.revision).await?;
        if attempt.state
            != (tasks::AttemptState::Reserved {
                started_at_ms: started,
            })
            || now < started
            || now - started >= i64::from(timeout_ms.get())
        {
            return Err(Error::RevisionConflict.into());
        }
        if charge(&*self.sql, &self.policy.scope, quota, now, Charge::Request)
            .await?
            .is_some()
        {
            return Err("Hosted task request quota exhausted".into());
        }
        Ok(())
    }

    /// Queue a fresh event under the same binding. Admission rechecks the sender and quota.
    pub async fn task_continue(
        &self,
        principal: &PrincipalId,
        binding: &SessionBinding,
        revision: u64,
        limit: tasks::TurnLimit,
    ) -> Result<bool> {
        let scope = self.task_scope(principal, binding).await?;
        self.catalog_for(binding).await?.check(binding).await?;
        let tasks =
            tasks::ScopedTasks::open(self.sql.clone(), scope, self.policy.state_bytes).await?;
        Ok(tasks.continue_after_limit(binding, revision, limit).await?)
    }

    /// Records how an admitted task turn ended. `error` is the reason when the turn did not confirm cleanly.
    pub async fn task_finish(
        &self,
        principal: &PrincipalId,
        binding: &SessionBinding,
        attempt: &remorse_runtime::tasks::TaskAttempt,
        error: Option<String>,
    ) -> Result<Value> {
        let org = self.directory.load().await?;
        // The host's task member settles any scope it runs; a member, only their own.
        let scope = match self.task_scope(principal, binding).await {
            Ok(scope) => scope,
            Err(_) => org.access(principal)?.scope().clone(),
        };
        if binding.context().scope() != &scope {
            return Err(Error::AccessDenied.into());
        }
        let attempts =
            tasks::TaskAttempts::open(self.sql.clone(), scope.clone(), self.policy.state_bytes)
                .await?;
        let mut result = error.map_or(Ok(()), Err);
        if result.is_ok() && matches!(self.admission, Admission::Hosted) {
            let current = attempts
                .at(binding, attempt.revision)
                .await?
                .ok_or(Error::RevisionConflict)?;
            if !matches!(current.state, tasks::AttemptState::Finished { .. }) {
                let catalog = self.catalog_for(binding).await?;
                let tasks = tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.state_bytes,
                )
                .await?;
                let task = tasks.read(&attempt.task).await?;
                task.authorize(binding)?;
                let authorized = match catalog.check(binding).await {
                    Ok(_) => true,
                    Err(Error::AccessDenied | Error::InvalidInput(_)) => false,
                    Err(error) => return Err(error.into()),
                };
                if task.state().terminal()
                    || !authorized
                    || tasks.latest_event(binding).await?.map(|e| e.revision)
                        != Some(attempt.revision)
                {
                    result = Err("Task authority changed before settlement".into());
                }
            }
        }
        attempts
            .finish(binding, attempt, result, super::now()?)
            .await?;
        if org.space_of(&scope).is_some() {
            let turns = remorse_runtime::spaces::SpaceTurns::open(self.sql.clone()).await?;
            if let Some(open) = turns.open_turn(binding.session()).await? {
                turns.finish(binding, &open.request).await?;
            }
        }
        Ok(json!({"finished":true}))
    }

    /// The catalog of a task's own scope and account.
    async fn catalog_for(&self, binding: &SessionBinding) -> Result<catalog::CatalogStore> {
        Ok(catalog::CatalogStore::open(
            self.sql.clone(),
            binding.context().scope().clone(),
            binding.context().read_account().clone(),
            self.policy.state_bytes,
        )
        .await?)
    }

    async fn catalog(&self, scope: &Scope) -> Result<catalog::CatalogStore> {
        Ok(catalog::CatalogStore::open(
            self.sql.clone(),
            scope.clone(),
            AccountId::new("local-imports")?,
            self.policy.state_bytes,
        )
        .await?)
    }

    async fn diagnostic(
        &self,
        principal: &PrincipalId,
        scope: &Scope,
        op: Operation,
    ) -> Result<Value> {
        let store = self.catalog(scope).await?;
        let limit = self.policy.request_bytes;
        match op {
            Operation::HostHealth {} => {
                let record = store.read().await?;
                Ok(super::health::report(
                    record.as_ref(),
                    self.host.hand_health(principal),
                    limit,
                )?)
            }
            Operation::AccountRecovery {
                account,
                configuration,
                pin,
                session,
            } => {
                let binding = match session {
                    Some(id) => Some(self.foreground_binding(principal, &id).await?),
                    None => None,
                };
                let record = store.read().await?.ok_or(Error::NotFound)?;
                Ok(super::health::recovery(
                    &record,
                    &pin,
                    &account,
                    &configuration,
                    binding.as_ref(),
                    limit,
                )?)
            }
            _ => Err(Error::InvalidInput("expected a diagnostic operation".into()).into()),
        }
    }

    pub async fn handle(&mut self, principal: &PrincipalId, op: Operation) -> Result<Value> {
        Box::pin(self.handle_with_space_writers(principal, op, None)).await
    }

    pub async fn handle_with_space_writers(
        &mut self,
        principal: &PrincipalId,
        op: Operation,
        writers: Option<&str>,
    ) -> Result<Value> {
        let mut org = self.directory.load().await?;
        org.access(principal)?;
        let owner = principal == &org.owner;
        match op {
            op @ (Operation::HostHealth {} | Operation::AccountRecovery { .. }) => {
                let scope = org.access(principal)?.scope().clone();
                let value = Box::pin(self.diagnostic(principal, &scope, op)).await?;
                if self.directory.load().await?.access(principal)?.scope() != &scope {
                    return Err(Error::AccessDenied.into());
                }
                Ok(value)
            }
            Operation::ProcedureTransfer { pin, command } => {
                let scope = org.access(principal)?.scope().clone();
                let value = Box::pin(self.transfer(principal, &scope, pin, *command)).await?;
                if self.directory.load().await?.access(principal)?.scope() != &scope {
                    return Err(Error::AccessDenied.into());
                }
                Ok(value)
            }
            Operation::CatalogRefresh { pin, from, exclude } => {
                super::sessions::refresh(
                    self.sql.clone(),
                    &self.policy,
                    principal,
                    pin,
                    from,
                    exclude,
                )
                .await
            }
            Operation::CatalogRead {} => {
                let store = self.catalog(org.access(principal)?.scope()).await?;
                Ok(serde_json::to_value(store.read().await?)?)
            }
            Operation::CatalogReplace { expected, catalog } => {
                let store = self.catalog(org.access(principal)?.scope()).await?;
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
                    self.backends.remove(principal);
                    self.host.revoke(principal).await?;
                    return Err(Error::AccessDenied.into());
                }
                result
            }
            Operation::ConversationBranch { session, command } => {
                Box::pin(async {
                    if matches!(self.admission, Admission::Hosted) {
                        return Err(Error::AccessDenied.into());
                    }
                    let source = self.foreground_binding(principal, &session).await?;
                    let evidence = conversation::ConversationLog::open(
                        self.sql.clone(),
                        source,
                        self.policy.state_bytes,
                    )
                    .await?
                    .branch(&command, &[])
                    .await?;
                    self.branch_session(principal, session, *command, evidence)
                        .await
                })
                .await
            }
            Operation::ConversationRecovery { session, command } => {
                Box::pin(async {
                    if matches!(self.admission, Admission::Hosted) {
                        return Err(Error::AccessDenied.into());
                    }
                    let source = self.foreground_binding(principal, &session).await?;
                    let evidence = conversation::ConversationLog::open(
                        self.sql.clone(),
                        source,
                        self.policy.state_bytes,
                    )
                    .await?
                    .recovery_evidence()
                    .await?;
                    self.recover_session(principal, session, *command, evidence)
                        .await
                })
                .await
            }
            Operation::Conversation { .. }
            | Operation::ConversationReceipt { .. }
            | Operation::ConversationPage { .. }
            | Operation::ConversationQueue { .. }
            | Operation::ConversationSend { .. }
            | Operation::ConversationStop { .. } => {
                Err("Conversation operations require the foreground host".into())
            }
            Operation::Settings {}
            | Operation::SettingsSignIn {}
            | Operation::SettingsSignOut {} => {
                Err("Settings operations require the backend host".into())
            }
            Operation::GuidancePreview { id, restore } => {
                if !owner {
                    return Err(Error::AccessDenied.into());
                }
                let memory = self.memory.scoped(org.access(principal)?);
                let offer = memory.preview_guidance(&starter(id)?, restore).await?;
                let limits = MemoryLimits {
                    page_items: self.policy.memory_page_items,
                    result_bytes: self.policy.state_bytes,
                };
                limits.check_result(&offer)?;
                Ok(serde_json::to_value(offer)?)
            }
            Operation::GuidanceApprove {
                approval,
                review,
                request,
                at_ms,
            } => {
                if !owner {
                    return Err(Error::AccessDenied.into());
                }
                let memory = self.memory.scoped(org.access(principal)?);
                let guidance = starter(approval.id.clone())?;
                let receipt = memory
                    .approve_guidance(&guidance, &approval, request, at_ms, review)
                    .await?;
                Ok(serde_json::to_value(receipt)?)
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
                    &[],
                    None,
                )
                .await
            }
            Operation::Sessions {} => {
                super::sessions::list(self.sql.clone(), &self.policy, principal).await
            }
            Operation::SessionFiles {
                session,
                role,
                previous,
                attachments,
                digest,
            } => {
                if attachments.is_empty() {
                    return Err("Select at least one imported document".into());
                }
                super::sessions::review(
                    self.sql.clone(),
                    &self.policy,
                    principal,
                    session,
                    role,
                    previous,
                    &attachments,
                    digest,
                )
                .await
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
                    &[],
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
                    &[],
                    Some(digest),
                )
                .await
            }
            Operation::ArchiveSession { session, archived } => {
                self.foreground_binding(principal, &session).await?;
                SessionRegistry::open(self.sql.clone())
                    .await?
                    .set_archived(org.access(principal)?.scope(), &session, archived)
                    .await?;
                Ok(json!({"session":session,"archived":archived}))
            }
            Operation::DeleteSession { session } => {
                let scope = org.access(principal)?.scope().clone();
                let registry = SessionRegistry::open(self.sql.clone()).await?;
                // Only a member's own chat; task sessions belong to their task.
                // A deleted chat passes again, so the host can finish erasing it.
                match self.foreground_binding(principal, &session).await {
                    Ok(_) => {}
                    Err(error) if registry.load(&scope, &session).await.is_ok() => {
                        return Err(error);
                    }
                    Err(_) => {}
                }
                // Suggestions captured from the chat's own messages go with it.
                let backend = self.backend(principal, &org).await?;
                let mut state = backend.records.load().await?;
                let captured: Vec<_> = state
                    .sources
                    .values()
                    .filter(|source| {
                        matches!(&source.origin,
                            Some(remorse_runtime::records::SourceOrigin::UserTurn { session: from, .. }
                                | remorse_runtime::records::SourceOrigin::HistoricalUserTurn { session: from, .. })
                                if from == &session)
                    })
                    .map(|source| source.id.clone())
                    .collect();
                if !captured.is_empty() || state.history.contains_key(&session) {
                    for id in captured {
                        state.apply(
                            remorse_runtime::records::Command::RemoveSource { id },
                            super::now()?,
                        )?;
                    }
                    state.history.remove(&session);
                    backend.records.save(&state).await?;
                }
                registry.delete(&scope, &session).await?;
                Ok(json!({"deleted":true,"sessions":[session]}))
            }
            Operation::Tasks { command } => {
                if matches!(self.admission, Admission::Hosted)
                    && matches!(
                        command,
                        crate::task::Command::Admit { .. } | crate::task::Command::Tick {}
                    )
                {
                    return Err("Native inbox commands are unavailable in the hosted backend; the host owns task admission and execution".into());
                }
                if self.automatic_tasks.as_ref() == Some(principal)
                    && matches!(
                        command,
                        crate::task::Command::Admit { .. } | crate::task::Command::Tick {}
                    )
                {
                    return Err("Automatic worker owns task admission while this backend is running; use task state and execution receipts instead".into());
                }
                Box::pin(crate::task::apply(
                    &self.policy,
                    self.sql.clone(),
                    principal,
                    command,
                    super::now()?,
                ))
                .await
            }
            Operation::Activity {} => {
                super::activity::read(self.sql.clone(), &self.policy, principal).await
            }
            Operation::ArchiveTask {
                space,
                id,
                archived,
            } => {
                let scope = match &space {
                    Some(space) => {
                        let scope = Scope::space(org.organization.clone(), space);
                        org.space_contributor(&scope, principal)?;
                        scope
                    }
                    None => org.access(principal)?.scope().clone(),
                };
                remorse_runtime::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope,
                    self.policy.state_bytes,
                )
                .await?
                .set_archived(&id, archived)
                .await?;
                Ok(json!({"id":id,"archived":archived}))
            }
            Operation::Morning { command } => {
                let scope = org.access(principal)?.scope().clone();
                let tasks = remorse_runtime::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.state_bytes,
                )
                .await?
                .list()
                .await?;
                let store = remorse_runtime::planning::PlanningStore::open(
                    self.sql.clone(),
                    &scope,
                    self.policy.state_bytes,
                )
                .await?;
                let backend = self.backend(principal, &org).await?;
                let state = backend.records.load().await?;
                let actions = backend.actions.list(backend.max_bytes).await?;
                let inputs = super::morning::Inputs {
                    tasks: &tasks,
                    records: &state,
                    actions: &actions,
                    now_ms: super::now()?,
                };
                Ok(super::morning::apply(&store, &inputs, command).await?)
            }
            Operation::Workflows {} => {
                let scope = org.access(principal)?.scope().clone();
                let tasks = remorse_runtime::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.state_bytes,
                )
                .await?
                .list()
                .await?;
                let attempts = remorse_runtime::tasks::TaskAttempts::open(
                    self.sql.clone(),
                    scope,
                    self.policy.state_bytes,
                )
                .await?
                .list()
                .await?;
                let task_worker = self.automatic_tasks.as_ref() == Some(principal);
                let backend = self.backend(principal, &org).await?;
                let state = backend.records.load().await?;
                let workflows = crate::workflows::list(&crate::workflows::Inputs {
                    records: &state,
                    background_error: backend.background_error.as_deref(),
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
                let backend = self.backend(principal, &org).await?;
                let command =
                    crate::workflows::toggle(&backend.records.load().await?, &id, enabled)?;
                Box::pin(backend.handle(Operation::Change { revision, command })).await
            }
            Operation::OrganizationWork { after, before } => {
                let viewer = org.access(principal)?;
                Ok(serde_json::to_value(
                    self.directory
                        .work_page(
                            viewer.scope(),
                            after.as_ref(),
                            before,
                            MemoryLimits {
                                page_items: self.policy.memory_page_items,
                                result_bytes: self.policy.state_bytes,
                            },
                        )
                        .await?,
                )?)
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
                self.backends.remove(&target);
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
                self.backends.remove(&target);
                self.host.revoke(&target).await?;
                let token = token();
                self.tokens.insert(token.clone(), target);
                Ok(
                    json!({"token":token,"expires":"process_restart_or_reissue_or_membership_change"}),
                )
            }
            Operation::ProfileSet { name } => {
                org.set_name(principal, &name)?;
                let saved = self.directory.save(&org).await?;
                Ok(json!({"name":saved.names.get(principal),"revision":saved.revision}))
            }
            Operation::SpaceCreate { name, goal } => {
                super::spaces::create(&self.directory, org, principal, name, goal).await
            }
            Operation::SpaceMember {
                space,
                principal: target,
                role,
            } => super::spaces::member(&self.directory, org, principal, space, target, role).await,
            Operation::ArchiveSpace {
                id,
                revision,
                archived,
            } => {
                if org.revision != revision {
                    return Err(Error::RevisionConflict.into());
                }
                org.archive_space(principal, &id, archived)
                    .map_err(super::spaces::refused)?;
                let saved = self.directory.save(&org).await?;
                Ok(json!({"revision":saved.revision}))
            }
            Operation::DeleteSpace { id, revision } => {
                let deleted = org
                    .spaces
                    .get(&id)
                    .map(|space| (space.state == SpaceState::Deleted, space.owner.clone()));
                match deleted {
                    // A tombstone keeps its owner, so they can finish a purge a lost reply hid.
                    Some((true, space_owner)) if &space_owner == principal || owner => {}
                    Some((true, _)) | None => {
                        return Err(super::spaces::refused(Error::NotFound).into());
                    }
                    Some((false, _)) => {
                        if org.revision != revision {
                            return Err(Error::RevisionConflict.into());
                        }
                        org.delete_space(principal, &id)
                            .map_err(super::spaces::refused)?;
                        org = self.directory.save(&org).await?;
                    }
                }
                let scope = Scope::space(org.organization.clone(), &id);
                let bytes = self.policy.state_bytes;
                remorse_runtime::spaces::purge(self.sql.clone(), &org, &scope, bytes).await?;
                let sessions = SessionRegistry::open(self.sql.clone())
                    .await?
                    .retired_space_sessions(&org, &scope, bytes)
                    .await?;
                Ok(json!({"deleted":true,"revision":org.revision,"sessions":sessions}))
            }
            Operation::SpaceWriter { space, command } => {
                Box::pin(super::spaces::writer(
                    self.sql.clone(),
                    &self.policy,
                    &self.directory,
                    principal,
                    space,
                    *command,
                    writers,
                ))
                .await
            }
            Operation::SpaceHistory {
                space,
                after,
                limit,
            } => {
                Box::pin(super::spaces::history(
                    self.sql.clone(),
                    &self.policy,
                    &self.directory,
                    principal,
                    space,
                    after,
                    limit,
                ))
                .await
            }
            Operation::SpaceLearning { space, command } => {
                Box::pin(super::spaces::learning(
                    self.sql.clone(),
                    &self.policy,
                    &self.directory,
                    principal,
                    space,
                    *command,
                ))
                .await
            }
            Operation::SpaceTaskChange {
                space,
                id,
                revision,
                change,
            } => {
                let member = super::spaces::TaskDecision {
                    space,
                    id,
                    revision,
                    change,
                };
                Box::pin(member.apply(self.sql.clone(), &self.policy, &self.directory, principal))
                    .await
            }
            Operation::SpaceArtifact { space, command } => {
                Box::pin(super::spaces::artifact(
                    self.sql.clone(),
                    &self.policy,
                    &self.directory,
                    principal,
                    &space,
                    command,
                ))
                .await
            }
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
                attached,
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
                    attached,
                    after,
                )
                .await
            }
            op => {
                let snapshot = matches!(op, Operation::Snapshot {});
                let tasks = if snapshot {
                    Some(
                        Box::pin(crate::task::apply(
                            &self.policy,
                            self.sql.clone(),
                            principal,
                            crate::task::Command::List {},
                            super::now()?,
                        ))
                        .await?,
                    )
                } else {
                    None
                };
                let backend = self.backend(principal, &org).await?;
                let mut result = Box::pin(backend.handle(op)).await?;
                if let Some(tasks) = tasks {
                    result["tasks"] = tasks;
                }
                if snapshot {
                    let attempts = remorse_runtime::tasks::TaskAttempts::open(
                        self.sql.clone(),
                        org.access(principal)?.scope().clone(),
                        self.policy.state_bytes,
                    )
                    .await?;
                    let attempts = attempts.list().await?;
                    if matches!(self.admission, Admission::Hosted)
                        && self.automatic_tasks.as_ref() == Some(principal)
                    {
                        let active = crate::task::reservation(&attempts)
                            .map(|(attempt, _)| &attempt.session);
                        result["task_worker"] = json!({"enabled":true,"active":active.is_some(),"active_session":active,"scheduling_failed":false});
                        if let Some(window) =
                            crate::task::quota::status(&*self.sql, &self.policy.scope).await?
                        {
                            result["task_worker"]["quota"] = serde_json::to_value(window)?;
                        }
                    }
                    result["task_attempts"] = serde_json::to_value(attempts)?;
                    let host = self.host.snapshot(principal);
                    result["hand_host"] = host.hand_host;
                    result["hand"] = host.hand;
                    result["member"] = json!({"principal":principal,"name":org.names.get(principal),"owner":owner,"directory_revision":org.revision,"membership":org.members[principal]});
                    result["people"] = json!(org.active_names());
                    result["spaces"] = super::spaces::list(&org, principal);
                }
                Ok(result)
            }
        }
    }
}

fn starter(id: MemoryId) -> Result<Guidance> {
    match id.as_str() {
        "prepare-followup" => Ok(Guidance {
            pack: MemoryId::new("executive")?,
            id,
            title: "Prepare a follow-up".into(),
            summary: "Verify the source and destination before drafting a follow-up for review."
                .into(),
            document: include_str!("../../../../../packs/executive/prepare-followup.md").into(),
        }),
        _ => Err(Error::NotFound.into()),
    }
}
