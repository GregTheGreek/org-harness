use crate::{
    Result, operator, run,
    service::{self, Policy},
    task,
};
#[cfg(test)]
use nanocode::ClaudeClient;
use nanocode_http::layer::{BoxFuture, Error as HttpError, Layer, Next, Request, Response};
use nanocode_store_sqlite::Sqlite;
use remorse::{
    Error, PrincipalId, SessionId,
    organization::{Membership, OrganizationStore},
    prompt::AuthorizedRequests,
    tasks::*,
};
use serde_json::{Value, json};
use std::{
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

#[cfg(test)]
mod checks;

pub(crate) struct Config {
    readback: Option<ReadbackRoute>,
    model: operator::Config,
    member: PrincipalId,
    turns: NonZeroU64,
    requests: NonZeroU64,
}
impl Config {
    pub(crate) fn from_env() -> Result<Self> {
        crate::backend::authorize("TASK_WORKER_AUTHORIZE", true)?;
        let config = Self {
            readback: std::env::var_os("TASK_WRITER_READBACK")
                .map(|value| serde_json::from_slice(value.as_encoded_bytes()))
                .transpose()?,
            model: operator::Config::from_env()?,
            member: PrincipalId::new(std::env::var("TASK_WORKER_MEMBER")?)?,
            turns: std::env::var("TASK_WORKER_MAX_TURNS_PER_PROCESS")?.parse()?,
            requests: std::env::var("TASK_WORKER_MAX_REQUESTS_PER_PROCESS")?.parse()?,
        };
        std::time::Instant::now()
            .checked_add(Duration::from_millis(config.model.timeout_ms.get()))
            .ok_or("task timeout exceeds host clock range")?;
        Ok(config)
    }
}

pub(crate) struct Status {
    member: PrincipalId,
    remaining: AtomicU64,
    requests: Arc<AtomicU64>,
    request_limit: u64,
    active: nanocode_sync::Atom<Option<SessionId>>,
    scheduling_failed: AtomicBool,
}
impl Status {
    pub(crate) fn snapshot(&self, member: &PrincipalId) -> Value {
        if member != &self.member {
            return json!({"enabled":false});
        }
        json!({"enabled":true,"turns_remaining":self.remaining.load(Ordering::SeqCst),"requests_attempted":self.requests.load(Ordering::SeqCst),"request_limit":self.request_limit,"active":self.active.read(Option::is_some),"active_session":self.active.get().as_ref(),"scheduling_failed":self.scheduling_failed.load(Ordering::SeqCst)})
    }
}

struct Egress {
    requests: Arc<AtomicU64>,
    limit: NonZeroU64,
    turn: crate::backend::Budget,
}
impl Layer for Egress {
    fn send<'a>(
        &'a self,
        request: Request,
        next: Next<'a>,
    ) -> BoxFuture<'a, std::result::Result<Response, HttpError>> {
        Box::pin(async move {
            self.requests
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                    (n < self.limit.get()).then(|| n + 1)
                })
                .map_err(|_| {
                    HttpError::new("automatic task process request limit reached").unsent(true)
                })?;
            self.turn.send(request, next).await
        })
    }
}

struct Worker {
    root: PathBuf,
    policy: Policy,
    sql: Arc<Sqlite>,
    directory: OrganizationStore,
    membership: Membership,
    tasks: ScopedTasks,
    attempts: TaskAttempts,
    config: Config,
    status: Arc<Status>,
}
impl Worker {
    async fn open(root: &Path, policy: Policy, sql: Arc<Sqlite>, config: Config) -> Result<Self> {
        let directory =
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?;
        let org = directory.load().await?;
        let scope = org.access(&config.member)?.scope().clone();
        let membership = org
            .members
            .get(&config.member)
            .ok_or(Error::AccessDenied)?
            .clone();
        let tasks = ScopedTasks::open(sql.clone(), scope.clone(), policy.workspace_bytes).await?;
        let attempts = TaskAttempts::open(sql.clone(), scope, policy.workspace_bytes).await?;
        let status = Arc::new(Status {
            member: config.member.clone(),
            remaining: AtomicU64::new(config.turns.get()),
            requests: Arc::new(AtomicU64::new(0)),
            request_limit: config.requests.get(),
            active: nanocode_sync::Atom::new(None),
            scheduling_failed: AtomicBool::new(false),
        });
        Ok(Self {
            root: root.to_owned(),
            policy,
            sql,
            directory,
            membership,
            tasks,
            attempts,
            config,
            status,
        })
    }
    async fn step(
        &mut self,
        client: impl FnOnce() -> Result<crate::backend::Client>,
    ) -> Result<bool> {
        let org = self.directory.load().await?;
        org.authorize_scope(self.tasks.scope())?;
        if org.members.get(&self.config.member) != Some(&self.membership) {
            return Err(Error::AccessDenied.into());
        }
        task::advance_due(&self.tasks, service::now()?).await?;
        if self.status.remaining.load(Ordering::SeqCst) == 0
            || self.status.requests.load(Ordering::SeqCst) >= self.config.requests.get()
        {
            return Ok(false);
        }
        let previous = self.attempts.list().await?;
        let listed = self.tasks.list().await?;
        let Some(task) = task::next_runnable(&listed, &previous) else {
            return Ok(false);
        };
        let reserved = match self
            .attempts
            .reserve(&self.tasks, task, service::now()?)
            .await
        {
            Ok(Some(reserved)) => reserved,
            Ok(None) | Err(Error::RevisionConflict) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        self.status.remaining.fetch_sub(1, Ordering::SeqCst);
        self.status
            .active
            .set(Some(task.binding().session().clone()));
        let result = Box::pin(self.execute(task, client)).await;
        let result = result.map_err(|error| {
            eprintln!("automatic task turn stopped; inspect task and native history before recovery: {error}");
            "Task turn did not confirm cleanly. Inspect task, drafts and native history before requesting a new follow-up; dispatched effects may already have occurred. This event will not retry automatically.".to_owned()
        });
        let finished = self
            .attempts
            .finish(task.binding(), &reserved, result, service::now()?)
            .await;
        self.status.active.set(None);
        finished?;
        Ok(true)
    }
    async fn execute(
        &self,
        task: &Task,
        client: impl FnOnce() -> Result<crate::backend::Client>,
    ) -> Result<()> {
        let event = self
            .tasks
            .latest_event(task.binding())
            .await?
            .ok_or(Error::NotFound)?;
        if event.revision != task.revision() {
            return Err(Error::RevisionConflict.into());
        }
        let permit = Arc::new(
            TaskPermit::admit(
                self.directory.clone(),
                self.membership.clone(),
                self.tasks.clone(),
                task.binding().clone(),
                event,
                nanocode_platform::Instant::now()
                    .checked_add(Duration::from_millis(self.config.model.timeout_ms.get()))
                    .ok_or("task timeout exceeds host clock range")?,
            )
            .await?,
        );
        let model = &self.config.model;
        let client = client()?.with_http_layer(AuthorizedRequests::new(
            task.binding().clone(),
            permit.clone(),
            Egress {
                requests: self.status.requests.clone(),
                limit: self.config.requests,
                turn: model.budget()?,
            },
        ));
        operator::execute_open(
            &self.root,
            self.policy.clone(),
            self.config.member.clone(),
            operator::Execution::AutomaticTask {
                readback: self.config.readback.clone().map(Box::new),
                binding: Box::new(task.binding().clone()),
                authorization: permit,
                timeout: Duration::from_millis(model.timeout_ms.get()),
            },
            client,
            model.model.clone(),
            model.output_tokens,
            run::policy(model.timeout_ms.get(), model.request_bytes.get())?,
            self.sql.clone(),
        )
        .await
    }
}

pub(crate) struct Launch {
    config: Config,
    client: Arc<dyn Fn() -> Result<crate::backend::Client> + Send + Sync>,
}
impl Launch {
    pub(crate) fn member(&self) -> &PrincipalId {
        &self.config.member
    }
}
impl From<Config> for Launch {
    fn from(config: Config) -> Self {
        let model = config.model.clone();
        Self {
            config,
            client: Arc::new(move || model.client_base()),
        }
    }
}

pub(crate) async fn launch(
    root: &Path,
    policy: Policy,
    sql: Arc<Sqlite>,
    launch: Launch,
) -> Result<Arc<Status>> {
    let Launch { config, client } = launch;
    eprintln!(
        "Automatic task execution explicitly enabled for {}: {} turns and {} request attempts in this process; each turn additionally limited to {} requests, {} output tokens/request, {} bytes/request and {} ms. Not a dollar cap. Tasks, answers and selected accessible data may reach the explicitly configured provider. No provider-send tools. Failed/reserved events never silently retry.",
        config.member.as_str(),
        config.turns,
        config.requests,
        config.model.requests,
        config.model.output_tokens,
        config.model.request_bytes,
        config.model.timeout_ms
    );
    let mut worker = Worker::open(root, policy, sql, config).await?;
    let status = worker.status.clone();
    nanocode_executor::spawn(async move {
        loop {
            let result = worker.step(|| client()).await;
            match result {
                Ok(worked) => {
                    worker
                        .status
                        .scheduling_failed
                        .store(false, Ordering::SeqCst);
                    if worked {
                        continue;
                    }
                }
                Err(error) => {
                    worker
                        .status
                        .scheduling_failed
                        .store(true, Ordering::SeqCst);
                    eprintln!("automatic task scheduling stopped: {error}");
                    return;
                }
            }
            nanocode_executor::sleep(Duration::from_millis(worker.policy.sweep_interval_ms.get()))
                .await;
        }
    });
    Ok(status)
}
