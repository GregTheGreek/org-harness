pub use remorse_core::records::hosted::*;

use crate::{
    AccountId, Error, Scope, SessionBinding, SessionId, SessionRegistry, TaskId,
    catalog::CatalogStore,
    memory::{MemoryLimits, MemoryStore},
    organization::{Organization, OrganizationStore},
    preferences,
};
use nanocode_durability_core::Sql;
use serde_json::{Value, json};
use std::{collections::BTreeSet, num::NonZeroUsize, sync::Arc};

pub struct Workspace {
    sql: Arc<dyn Sql + Send + Sync>,
    directory: OrganizationStore,
    scope: Scope,
    choices: Vec<Choice>,
    state_bytes: NonZeroUsize,
    memory: MemoryLimits,
}

impl Workspace {
    pub fn new(
        sql: Arc<dyn Sql + Send + Sync>,
        directory: OrganizationStore,
        scope: Scope,
        choices: Vec<Choice>,
        state_bytes: NonZeroUsize,
        memory: MemoryLimits,
    ) -> Result<Self, Error> {
        let mut ids = BTreeSet::new();
        for choice in &choices {
            if choice.context.scope() != &scope
                || choice.context.catalog().is_some()
                || choice.context.preference_profile().is_some()
                || !choice.context.preferences().is_empty()
                || !choice.context.memories().is_empty()
                || !choice.context.attachments().is_empty()
                || choice.id.trim().is_empty()
                || choice.label.trim().is_empty()
                || choice.execution.provider.trim().is_empty()
                || choice.execution.model.trim().is_empty()
                || !ids.insert(&choice.id)
            {
                return Err(Error::InvalidInput("invalid hosted session choices".into()));
            }
        }
        Ok(Self {
            sql,
            directory,
            scope,
            choices,
            state_bytes,
            memory,
        })
    }

    async fn organization(&self) -> Result<Organization, Error> {
        if self.scope.principal().as_str().starts_with("space:")
            || self.scope.project().as_str().starts_with("space:")
        {
            return Err(Error::AccessDenied);
        }
        let organization = self.directory.load().await?;
        organization.authorize_scope(&self.scope)?;
        Ok(organization)
    }

    async fn catalog(&self, account: &AccountId) -> Result<CatalogStore, Error> {
        CatalogStore::open(
            self.sql.clone(),
            self.scope.clone(),
            account.clone(),
            self.state_bytes,
        )
        .await
    }

    async fn context(&self, choice: &str, session: &SessionId) -> Result<SessionBinding, Error> {
        let organization = self.organization().await?;
        let choice = self
            .choices
            .iter()
            .find(|c| c.id == choice)
            .ok_or(Error::NotFound)?;
        let memory = MemoryStore::open(self.sql.clone())
            .await?
            .scoped(organization.authorize_scope(&self.scope)?);
        let context = choice
            .context
            .clone()
            .with_task(TaskId::new(session.as_str())?)
            .with_preference_profile(
                preferences::load(&memory, self.memory.result_bytes).await?,
                self.memory.result_bytes,
            )?;
        let catalog = self.catalog(context.read_account()).await?;
        let record = catalog.read().await?.ok_or_else(|| {
            Error::InvalidInput("hosted sessions require an admitted catalog".into())
        })?;
        if record.catalog.execution != choice.execution {
            return Err(Error::InvalidInput(
                "catalog differs from the host's enabled backend/model".into(),
            ));
        }
        Ok(SessionBinding::new(
            session.clone(),
            context.with_catalog(&record, self.memory.result_bytes)?,
        ))
    }

    async fn foreground(&self, session: &SessionId) -> Result<SessionBinding, Error> {
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        let binding = registry.load(&self.scope, session).await?;
        if registry.start_state(&self.scope, session).await?.is_none()
            || binding.context().task().as_str() != session.as_str()
        {
            return Err(Error::InvalidInput(
                "not a prepared foreground session".into(),
            ));
        }
        let tasks =
            crate::tasks::ScopedTasks::open(self.sql.clone(), self.scope.clone(), self.state_bytes)
                .await?;
        match tasks.read(binding.context().task()).await {
            Err(Error::NotFound) => Ok(binding),
            Ok(_) => Err(Error::AccessDenied),
            Err(error) => Err(error),
        }
    }

    pub async fn execute(&self, command: Command) -> Result<Value, Error> {
        let mut organization = self.organization().await?;
        let result = match command {
            Command::Read {} => {
                let access = organization.authorize_scope(&self.scope)?;
                let memory = MemoryStore::open(self.sql.clone()).await?.scoped(access);
                let profile = preferences::fingerprint(
                    &self.scope,
                    &preferences::load(&memory, self.memory.result_bytes).await?,
                )?;
                let registry = SessionRegistry::open(self.sql.clone()).await?;
                let mut entries = vec![];
                for session in registry
                    .sessions(&self.scope, self.memory.result_bytes)
                    .await?
                {
                    let binding = match self.foreground(&session).await {
                        Ok(binding) => binding,
                        Err(Error::InvalidInput(_) | Error::AccessDenied) => continue,
                        Err(error) => return Err(error),
                    };
                    let catalog = self
                        .catalog(binding.context().read_account())
                        .await?
                        .read()
                        .await?;
                    let pin = catalog.as_ref().map(|c| c.pin()).transpose()?;
                    entries.push(json!({"session":session,"digest":binding.context_digest()?,"account":binding.context().read_account(),"prompt_revision":binding.context().revision(),"start":registry.start_state(&self.scope,&session).await?,"preference_drift":binding.context().preference_profile()!=Some(profile.as_str()),"catalog_drift":binding.context().catalog()!=pin.as_ref(),"execution":catalog.map(|c|c.catalog.execution)}));
                }
                let mut choices = vec![];
                for choice in &self.choices {
                    let catalog = self
                        .catalog(choice.context.read_account())
                        .await?
                        .read()
                        .await?;
                    choices.push(json!({"id":choice.id,"label":choice.label,"account":choice.context.read_account(),"prompt_revision":choice.context.revision(),"execution":choice.execution,"catalog_available":catalog.is_some_and(|c|c.catalog.execution==choice.execution)}));
                }
                let spaces = organization.member_spaces(self.scope.principal()).into_iter().map(|(scope,space)| json!({"scope":scope,"space":space,"can_manage":space.owner==*self.scope.principal() || organization.owner==*self.scope.principal(),"execution_available":false})).collect::<Vec<_>>();
                json!({"scope":self.scope,"revision":organization.revision,"choices":choices,"sessions":entries,"spaces":spaces})
            }
            Command::NewSession { choice, previous } => {
                let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
                self.review(session, choice, previous, None).await?
            }
            Command::ReviewSession {
                session,
                choice,
                previous,
            } => self.review(session, choice, previous, None).await?,
            Command::CreateSession {
                session,
                choice,
                previous,
                digest,
            } => self.review(session, choice, previous, Some(digest)).await?,
            Command::OpenSession { session, digest } => {
                let binding = self.foreground(&session).await?;
                if binding.context_digest()? != digest {
                    return Err(Error::BindingConflict);
                }
                let access = organization.authorize_scope(&self.scope)?;
                let memory = MemoryStore::open(self.sql.clone()).await?.scoped(access);
                let records = preferences::load(&memory, self.memory.result_bytes).await?;
                let profile = preferences::fingerprint(&self.scope, &records)?;
                if binding.context().preference_profile() != Some(profile.as_str()) {
                    return Err(Error::RevisionConflict);
                }
                let catalog = self
                    .catalog(binding.context().read_account())
                    .await?
                    .check(&binding)
                    .await?
                    .ok_or(Error::NotFound)?;
                if !self.choices.iter().any(|choice| {
                    matches_context(choice, &binding)
                        && choice.execution == catalog.catalog.execution
                }) {
                    return Err(Error::AccessDenied);
                }
                json!({"open":{"binding":binding,"execution":catalog.catalog.execution}})
            }
            command => {
                let revision = match &command {
                    Command::CreateSpace { revision, .. }
                    | Command::SpaceMember { revision, .. }
                    | Command::ArchiveSpace { revision, .. } => *revision,
                    _ => unreachable!(),
                };
                if revision != organization.revision {
                    return Err(Error::RevisionConflict);
                }
                match command {
                    Command::CreateSpace { id, name, goal, .. } => {
                        let account = AccountId::new(format!("space-{}", id.as_str()))?;
                        organization.create_space(
                            self.scope.principal(),
                            id,
                            name,
                            goal,
                            account,
                        )?;
                    }
                    Command::SpaceMember {
                        id,
                        principal,
                        role,
                        ..
                    } => organization.set_space_member(
                        self.scope.principal(),
                        &id,
                        principal,
                        role,
                    )?,
                    Command::ArchiveSpace { id, archived, .. } => {
                        organization.archive_space(self.scope.principal(), &id, archived)?
                    }
                    _ => unreachable!(),
                }
                let saved = self.directory.save(&organization).await?;
                json!({"revision":saved.revision})
            }
        };
        self.organization().await?;
        self.bounded(result)
    }

    async fn review(
        &self,
        session: SessionId,
        choice: String,
        previous: Option<SessionId>,
        expected: Option<String>,
    ) -> Result<Value, Error> {
        let uuid = nanocode_platform::Uuid::parse_str(session.as_str())
            .map_err(|_| Error::InvalidInput("new sessions require UUIDv7".into()))?;
        if uuid.to_string() != session.as_str() || uuid.get_version_num() != 7 {
            return Err(Error::InvalidInput(
                "new sessions require canonical UUIDv7".into(),
            ));
        }
        if let Some(old) = &previous {
            if old == &session {
                return Err(Error::BindingConflict);
            }
            self.foreground(old).await?;
        }
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        let selected = self
            .choices
            .iter()
            .find(|c| c.id == choice)
            .ok_or(Error::NotFound)?;
        if let Some(digest) = &expected {
            match self.foreground(&session).await {
                Ok(existing) => {
                    if existing.context_digest()? != *digest
                        || !matches_context(selected, &existing)
                    {
                        return Err(Error::BindingConflict);
                    }
                    return self.bounded(json!({"created":true,"session":session,"digest":digest}));
                }
                Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        let binding = self.context(&choice, &session).await?;
        let digest = binding.context_digest()?;
        if let Some(expected) = expected {
            if expected != digest {
                return Err(Error::BindingConflict);
            }
            self.organization().await?;
            self.catalog(binding.context().read_account())
                .await?
                .check(&binding)
                .await?;
            self.bounded(json!({"created":true,"session":session,"digest":digest}))?;
            registry.prepare(&binding).await?;
            self.bounded(json!({"created":true,"session":session,"digest":digest}))
        } else {
            self.bounded(json!({"session":session,"previous":previous,"choice":choice,"digest":digest,"binding":binding}))
        }
    }

    fn bounded(&self, value: Value) -> Result<Value, Error> {
        let required = serde_json::to_vec(&value)?.len();
        if required > self.memory.result_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.memory.result_bytes.get(),
            });
        }
        Ok(value)
    }
}

fn matches_context(choice: &Choice, binding: &SessionBinding) -> bool {
    let context = binding.context();
    choice.context.scope() == context.scope()
        && choice.context.read_account() == context.read_account()
        && choice.context.revision() == context.revision()
        && choice.context.operating_policy() == context.operating_policy()
}
