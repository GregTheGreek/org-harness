use super::{
    Policy,
    backend::{Backend, Operation},
};
use crate::Result;
use nanocode_durability_core::Sql;
use org_harness::{memory::*, organization::*, *};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub struct Team {
    #[cfg(not(target_family = "wasm"))]
    crm: Option<crate::crm::Config>,
    automatic_tasks: Option<PrincipalId>,
    #[cfg(not(target_family = "wasm"))]
    hands: BTreeMap<PrincipalId, super::hands::Attachment>,
    #[cfg(not(target_family = "wasm"))]
    hand_hosts: BTreeMap<PrincipalId, super::hand_host::Host>,
    directory: OrganizationStore,
    memory: MemoryStore,
    sql: Arc<dyn Sql + Send + Sync>,
    policy: Policy,
    tokens: BTreeMap<String, PrincipalId>,
    desks: BTreeMap<PrincipalId, Backend>,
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
        let directory =
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?;
        let org = directory.load().await?;
        if org.revision == 0 {
            directory.save(&org).await?;
        }
        let mut this = Self {
            #[cfg(not(target_family = "wasm"))]
            crm: crate::crm::Config::load().await?,
            automatic_tasks: None,
            #[cfg(not(target_family = "wasm"))]
            hands: BTreeMap::new(),
            #[cfg(not(target_family = "wasm"))]
            hand_hosts: BTreeMap::new(),
            directory,
            memory: MemoryStore::open(sql.clone()).await?,
            sql,
            tokens: BTreeMap::from([(owner_token, policy.scope.principal().clone())]),
            policy,
            desks: BTreeMap::new(),
        };
        let org = this.directory.load().await?;
        #[cfg(not(target_family = "wasm"))]
        let timeout = this.policy.request_timeout_ms;
        for (principal, membership) in &org.members {
            if matches!(membership, Membership::Active { .. }) {
                let desk = this.desk(principal, &org).await?;
                // An interrupted local memory review exists only where the native reviewer runs.
                #[cfg(target_family = "wasm")]
                let _ = desk;
                #[cfg(not(target_family = "wasm"))]
                crate::review::recover(&desk.desk, timeout).await?;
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
                let task_error = if self.automatic_tasks.as_ref() == Some(principal) {
                    let tasks = org_harness::tasks::ScopedTasks::open(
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
        session: &org_harness::SessionId,
    ) -> Result<org_harness::SessionBinding> {
        let org = self.directory.load().await?;
        let access = org.access(principal)?;
        let binding = org_harness::SessionRegistry::open(self.sql.clone())
            .await?
            .load(access.scope(), session)
            .await?;
        let roles = crate::roles::open(self.sql.clone(), &self.policy).await?;
        if !crate::roles::is_operator_binding(&roles, &binding).await? {
            return Err("task sessions cannot run foreground messages".into());
        }
        Ok(binding)
    }

    /// Admits at most one runnable task of `principal` for a host-run turn. The rules are the native task worker's:
    /// a running task, no attempt at its revision, and one reserved attempt. A reserved attempt is never replayed.
    pub async fn task_admit(&self, principal: &PrincipalId) -> Result<Value> {
        use org_harness::tasks::{ScopedTasks, TaskAttempts, TaskState};
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        let bytes = self.policy.workspace_bytes;
        let tasks = ScopedTasks::open(self.sql.clone(), scope.clone(), bytes).await?;
        let attempts = TaskAttempts::open(self.sql.clone(), scope.clone(), bytes).await?;
        let now = super::now()?;
        crate::task::advance_due(&tasks, now).await?;
        let previous = attempts.list().await?;
        let listed = tasks.list().await?;
        // The next time a waiting follow-up becomes due. The host wakes then; it does not poll.
        let next_due_ms = listed
            .iter()
            .filter_map(|task| match task.state() {
                TaskState::WaitingForFollowup { run_at_ms, .. } => Some(*run_at_ms),
                _ => None,
            })
            .min();
        let Some(task) = listed.into_iter().find(|task| {
            matches!(task.state(), TaskState::Running { .. })
                && !previous.iter().any(|attempt| {
                    &attempt.task == task.binding().context().task()
                        && attempt.revision >= task.revision()
                })
        }) else {
            return Ok(json!({"task":null,"next_due_ms":next_due_ms}));
        };
        let event = tasks
            .latest_event(task.binding())
            .await?
            .ok_or(Error::NotFound)?;
        if event.revision != task.revision() {
            return Err(Error::RevisionConflict.into());
        }
        let attempt = match attempts.reserve(&tasks, &task, now).await {
            Ok(Some(attempt)) => attempt,
            Ok(None) | Err(Error::RevisionConflict) => {
                return Ok(json!({"task":null,"next_due_ms":next_due_ms}));
            }
            Err(error) => return Err(error.into()),
        };
        for pending in tasks.pending_events(task.binding()).await? {
            tasks.acknowledge_event(task.binding(), &pending).await?;
        }
        let (request, prompt) = org_harness::tasks::task_event_turn(&scope, &event)?;
        Ok(
            json!({"task":{"binding":task.binding(),"event":event,"attempt":attempt,"request":request,"prompt":prompt},"next_due_ms":next_due_ms}),
        )
    }

    /// Records how an admitted task turn ended. `error` is the reason when the turn did not confirm cleanly.
    pub async fn task_finish(
        &self,
        principal: &PrincipalId,
        binding: &SessionBinding,
        attempt: &org_harness::tasks::TaskAttempt,
        error: Option<String>,
    ) -> Result<Value> {
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        org_harness::tasks::TaskAttempts::open(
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

            // CRM egress and local hands need the native host.
            #[cfg(target_family = "wasm")]
            Operation::Crm { .. }
            | Operation::HandHostConnect { .. }
            | Operation::HandHostForget { .. }
            | Operation::HandHostCommand { .. }
            | Operation::HandAttach { .. }
            | Operation::HandDisconnect { .. } => {
                Err("This operation needs the native desk host".into())
            }
            #[cfg(not(target_family = "wasm"))]
            Operation::Crm { command } => {
                let config=self.crm.as_ref().ok_or("CRM is not configured. Select a reviewed account, procedure, memories and writer route on the host.")?;
                let scope = org.access(principal)?.scope().clone();
                let service = config
                    .service(
                        self.sql.clone(),
                        self.policy.scope.clone(),
                        scope,
                        self.policy.workspace_bytes,
                    )
                    .await?
                    .ok_or(Error::AccessDenied)?;
                let result = crate::crm::command(&service, principal, command).await?;
                self.directory.load().await?.access(principal)?;
                Ok(result)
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
            #[cfg(not(target_family = "wasm"))]
            Operation::HandHostConnect {
                endpoint,
                credential,
            } => {
                let host =
                    super::hand_host::Host::connect(endpoint, credential, &self.policy).await?;
                let snapshot = host.snapshot();
                self.hand_hosts.insert(principal.clone(), host);
                Ok(snapshot)
            }
            #[cfg(not(target_family = "wasm"))]
            Operation::HandHostForget { id } => {
                self.hand_hosts
                    .get(principal)
                    .ok_or(Error::NotFound)?
                    .check(&id)?;
                self.hand_hosts.remove(principal);
                Ok(json!({"forgotten":true,"revoked":false}))
            }
            #[cfg(not(target_family = "wasm"))]
            Operation::HandHostCommand { id, command } => {
                use org_harness_workbench::control::Command;
                if matches!(command, Command::Issue { .. })
                    && self.hands.get(principal).is_some_and(|hand| hand.active())
                {
                    return Err(
                        "Disconnect the active local hand before issuing another grant.".into(),
                    );
                }
                let revoke = matches!(command, Command::Revoke { .. });
                let host = self.hand_hosts.get_mut(principal).ok_or(Error::NotFound)?;
                let issued = host.execute(&id, command).await?;
                let snapshot = host.snapshot();
                if revoke
                    && let Some(hand) = self
                        .hands
                        .get(principal)
                        .filter(|hand| hand.bound_to(host.binding()))
                {
                    hand.stop().await;
                }
                if let Some((url, grant)) = issued {
                    let hand = super::hands::Attachment::start(
                        url,
                        grant,
                        &self.policy,
                        org.access(principal)?.scope().clone(),
                        self.sql.clone(),
                    )
                    .await?;
                    self.hands.insert(principal.clone(), hand);
                }
                Ok(snapshot)
            }
            #[cfg(not(target_family = "wasm"))]
            Operation::HandAttach { endpoint, grant } => {
                if self.hands.get(principal).is_some_and(|hand| hand.active()) {
                    return Err("A hand is already connecting or connected. Disconnect it explicitly before attaching another.".into());
                }
                let hand = super::hands::Attachment::start(
                    endpoint,
                    *grant,
                    &self.policy,
                    org.access(principal)?.scope().clone(),
                    self.sql.clone(),
                )
                .await?;
                let snapshot = hand.snapshot();
                self.hands.insert(principal.clone(), hand);
                Ok(snapshot)
            }
            #[cfg(not(target_family = "wasm"))]
            Operation::HandDisconnect { id } => {
                let hand = self.hands.get(principal).ok_or(Error::NotFound)?;
                hand.disconnect(&id).await?;
                Ok(hand.snapshot())
            }
            Operation::Tasks { command } => {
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
            Operation::Morning { command } => {
                let scope = org.access(principal)?.scope().clone();
                let tasks = org_harness::tasks::ScopedTasks::open(
                    self.sql.clone(),
                    scope.clone(),
                    self.policy.workspace_bytes,
                )
                .await?
                .list()
                .await?;
                let store = org_harness::planning::PlanningStore::open(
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
                #[cfg(not(target_family = "wasm"))]
                if let Some(hand) = self.hands.remove(&target) {
                    hand.stop().await;
                }
                #[cfg(not(target_family = "wasm"))]
                self.hand_hosts.remove(&target);
                self.tokens.retain(|_, p| p != &target);
                self.desks.remove(&target);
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
                #[cfg(not(target_family = "wasm"))]
                if let Some(hand) = self.hands.remove(&target) {
                    hand.stop().await;
                }
                #[cfg(not(target_family = "wasm"))]
                self.hand_hosts.remove(&target);
                self.tokens.retain(|_, p| p != &target);
                let token = token();
                self.tokens.insert(token.clone(), target);
                Ok(
                    json!({"token":token,"expires":"process_restart_or_reissue_or_membership_change"}),
                )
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
                    let attempts = org_harness::tasks::TaskAttempts::open(
                        self.sql.clone(),
                        org.access(principal)?.scope().clone(),
                        self.policy.workspace_bytes,
                    )
                    .await?;
                    result["task_attempts"] = serde_json::to_value(attempts.list().await?)?;
                    #[cfg(target_family = "wasm")]
                    {
                        result["hand_host"] = Value::Null;
                        result["hand"] = Value::Null;
                    }
                    #[cfg(not(target_family = "wasm"))]
                    {
                        result["hand_host"] = self
                            .hand_hosts
                            .get(principal)
                            .map(|host| host.snapshot())
                            .unwrap_or(Value::Null);
                        result["hand"] = self
                            .hands
                            .get(principal)
                            .map(|hand| hand.snapshot())
                            .unwrap_or(Value::Null);
                    }
                    result["member"] = json!({"principal":principal,"owner":owner,"directory_revision":org.revision,"membership":org.members[principal]});
                }
                Ok(result)
            }
        }
    }
}
