use crate::{
    Result,
    desk::Policy,
    roles::{self, BoundRole},
};
#[cfg(not(target_family = "wasm"))]
use crate::{desk, operator};
use nanocode::session_host::SessionLog;
#[cfg(not(target_family = "wasm"))]
use nanocode::session_host::{Attach, Driven, InboxHost, LoggedEvent, TurnInbox, TurnState};
#[cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
#[cfg(not(target_family = "wasm"))]
use nanocode_tool_host::embedded::HostFuture;
use org_harness::{organization::OrganizationStore, tasks::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(not(target_family = "wasm"))]
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use std::{num::NonZeroUsize, sync::Arc};

#[cfg(test)]
mod checks;

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Create {
        id: TaskId,
        role: RoleId,
        details: TaskDetails,
    },
    Delegate {
        id: TaskId,
        role: RoleId,
        details: TaskDetails,
    },
    List {},
    Read {
        id: TaskId,
    },
    Change {
        id: TaskId,
        revision: u64,
        change: TaskChange,
    },
    Tick {},
    Admit {
        id: TaskId,
    },
}

pub(crate) struct BindingFactory {
    pub(crate) scope: Scope,
    pub(crate) role: BoundRole,
}
impl TaskBindingFactory for BindingFactory {
    fn bind(&self, task: TaskId, session: SessionId) -> std::result::Result<SessionBinding, Error> {
        Ok(SessionBinding::new(
            session,
            ContextSnapshot::new(
                self.scope.clone(),
                task,
                AccountId::new("local-imports")?,
                self.role.revision.clone(),
                vec![],
                self.role.policy.clone(),
            )?,
        ))
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) struct PinnedBindingFactory(pub(crate) ContextSnapshot);
#[cfg(not(target_family = "wasm"))]
impl TaskBindingFactory for PinnedBindingFactory {
    fn bind(&self, task: TaskId, session: SessionId) -> std::result::Result<SessionBinding, Error> {
        Ok(SessionBinding::new(session, self.0.clone().with_task(task)))
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn run(root: &Path, member: &str) -> Result<()> {
    let policy: Policy = serde_json::from_slice(&std::fs::read(root.join("desk-config.json"))?)?;
    let mut input = String::new();
    std::io::stdin()
        .take(
            u64::try_from(policy.request_bytes.get())?
                .checked_add(1)
                .ok_or("request budget overflow")?,
        )
        .read_to_string(&mut input)?;
    if input.len() > policy.request_bytes.get() {
        return Err("task command exceeds request budget".into());
    }
    let command: Command = serde_json::from_str(&input)?;
    let member = PrincipalId::new(member)?;
    let _lock = lock(root)?;
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let sql = Arc::new(Sqlite::exclusive(
                &root.join("desk.sqlite"),
                Synchronous::Full,
            )?);
            let result = apply(&policy, sql.clone(), &member, command, desk::now()?).await;
            let close = sql.close().await;
            let value = result?;
            close?;
            writeln!(
                std::io::stdout(),
                "{}",
                serde_json::to_string_pretty(&value)?
            )?;
            Ok(())
        })
}

#[cfg(not(target_family = "wasm"))]
fn lock(root: &Path) -> Result<std::fs::File> {
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".desk.lock"))?;
    lock.try_lock().map_err(|error| {
        format!("stop the desk and other operators before accessing tasks: {error}")
    })?;
    Ok(lock)
}

pub(crate) async fn apply(
    policy: &Policy,
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    member: &PrincipalId,
    command: Command,
    now: i64,
) -> Result<Value> {
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let access = directory.load().await?.access(member)?;
    let tasks =
        ScopedTasks::open(sql.clone(), access.scope().clone(), policy.workspace_bytes).await?;
    let delegate = matches!(&command, Command::Delegate { .. });
    let value = match command {
        Command::Create { id, role, details } | Command::Delegate { id, role, details } => {
            let intent = TaskDelegation {
                role: role.clone(),
                details: details.clone(),
            };
            if delegate && let Some(task) = tasks.delegated(&id, &intent).await? {
                let value = serde_json::to_value(task)?;
                budget(&value, policy.workspace_bytes)?;
                return Ok(value);
            }
            let role = roles::latest(&roles::open(sql.clone(), policy).await?, &role).await?;
            let scope = access.scope().clone();
            let catalog = catalog::CatalogStore::open(
                sql.clone(),
                scope.clone(),
                AccountId::new("local-imports")?,
                policy.workspace_bytes,
            )
            .await?;
            let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
            let binding = if let Some(record) = catalog.read().await? {
                let memory = memory::MemoryStore::open(sql.clone())
                    .await?
                    .scoped(access.clone());
                let context = ContextSnapshot::new(
                    scope,
                    id,
                    AccountId::new("local-imports")?,
                    role.revision.clone(),
                    vec![],
                    role.policy.clone(),
                )?
                .with_preference_profile(
                    preferences::load(&memory, policy.request_bytes).await?,
                    policy.request_bytes,
                )?
                .with_catalog(&record, policy.request_bytes)?;
                SessionBinding::new(session, context)
            } else {
                BindingFactory { scope, role }.bind(id, session)?
            };
            serde_json::to_value(if delegate {
                tasks.delegate(binding, &intent, now).await?
            } else {
                tasks.create(binding, details).await?
            })?
        }
        Command::List {} => serde_json::to_value(tasks.list().await?)?,
        Command::Read { id } => serde_json::to_value(tasks.read(&id).await?)?,
        Command::Change {
            id,
            revision,
            change,
        } => {
            let current = tasks.read(&id).await?;
            serde_json::to_value(
                tasks
                    .change(current.binding(), revision, change, now)
                    .await?,
            )?
        }
        Command::Admit { id } => {
            let current = tasks.read(&id).await?;
            let log = prepare(sql, &tasks, current.binding(), policy.request_bytes).await?;
            reports(&log).await?
        }
        Command::Tick {} => {
            let mut report = vec![];
            for mut task in tasks.list().await? {
                if matches!(task.state(), TaskState::WaitingForFollowup { run_at_ms, .. } if *run_at_ms <= now)
                {
                    task = tasks
                        .change(task.binding(), task.revision(), TaskChange::Due {}, now)
                        .await?;
                }
                let log =
                    prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes).await?;
                report.push(json!({"task":task,"inbox":reports(&log).await?}));
            }
            serde_json::to_value(report)?
        }
    };
    budget(&value, policy.workspace_bytes)?;
    Ok(value)
}

pub(crate) async fn advance_due(tasks: &ScopedTasks, now: i64) -> Result<()> {
    Ok(advance_due_tasks(tasks, now).await?)
}

pub(crate) async fn prepare(
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    tasks: &ScopedTasks,
    binding: &SessionBinding,
    max_bytes: NonZeroUsize,
) -> Result<Arc<SessionLog<dyn nanocode_durability_core::Sql + Send + Sync>>> {
    Ok(prepare_task_inbox(sql, tasks, binding, max_bytes).await?)
}
async fn reports<H: nanocode_durability_core::Sql + Send + Sync + ?Sized + 'static>(
    log: &SessionLog<H>,
) -> Result<Value> {
    let rows = log
        .pending()
        .await?
        .into_iter()
        .map(|record| record.report())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(serde_json::to_value(rows)?)
}
fn budget(value: &impl Serialize, max_bytes: NonZeroUsize) -> Result<()> {
    let required = serde_json::to_vec(value)?.len();
    if required > max_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: max_bytes.get(),
        }
        .into());
    }
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
pub(crate) async fn drive(
    attach: Attach,
    log: Arc<SessionLog<dyn nanocode_durability_core::Sql + Send + Sync>>,
) -> Result<()> {
    let pending = log.pending().await?;
    let [next] = pending.as_slice() else {
        return Err("task requires exactly one current queued event".into());
    };
    if next.state != TurnState::Queued {
        return Err("refusing to replay a dispatched task continuation".into());
    }
    let (inbox, pump) = TurnInbox::attach(attach, log, Arc::new(Quiet), Duration::ZERO);
    let pump = crate::run::AbortOnDrop(nanocode_executor::spawn(pump));
    let result = inbox.drive(Some(&next.request_id)).await;
    let shutdown = inbox.shutdown().await;
    drop(pump);
    shutdown?;
    match result? {
        Driven::Finished(record) if record.state == TurnState::Completed => {
            writeln!(
                std::io::stdout(),
                "{}",
                serde_json::to_string_pretty(&record.report()?)?
            )?;
            Ok(())
        }
        other => Err(format!(
            "task turn did not complete: {other:?}; inspect its canonical state before retrying"
        )
        .into()),
    }
}
#[cfg(not(target_family = "wasm"))]
struct Quiet;
#[cfg(not(target_family = "wasm"))]
impl InboxHost for Quiet {
    fn publish(
        &self,
        _events: Vec<LoggedEvent>,
    ) -> HostFuture<'_, std::result::Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn run_live(root: &Path, member: &str, task: &str) -> Result<()> {
    let config = operator::Config::from_env()?;
    let client = config.client()?;
    let policy: Policy = serde_json::from_slice(&std::fs::read(root.join("desk-config.json"))?)?;
    let member = PrincipalId::new(member)?;
    let task = TaskId::new(task)?;
    let _lock = lock(root)?;
    let timeout = Duration::from_millis(config.timeout_ms.get());
    std::time::Instant::now()
        .checked_add(timeout)
        .ok_or("task timeout exceeds host clock range")?;
    writeln!(
        std::io::stderr(),
        "Task model requests enabled with explicit operator limits. Task questions, answers and selected organizational data can reach the explicitly configured provider. No provider send tools. A failed turn may already have durable effects; inspect task state before recovery."
    )?;
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let sql = Arc::new(Sqlite::exclusive(
                &root.join("desk.sqlite"),
                Synchronous::Full,
            )?);
            let result: Result<()> = async {
                let directory = OrganizationStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    policy.workspace_bytes,
                )
                .await?;
                let access = directory.load().await?.access(&member)?;
                let tasks =
                    ScopedTasks::open(sql.clone(), access.scope().clone(), policy.workspace_bytes)
                        .await?;
                let task = tasks.read(&task).await?;
                nanocode_platform::timeout(
                    timeout,
                    operator::execute_open(
                        root,
                        policy,
                        member,
                        operator::Execution::Task {
                            binding: Box::new(task.binding().clone()),
                        },
                        client,
                        config.model,
                        config.output_tokens,
                        crate::run::policy(config.timeout_ms.get(), config.request_bytes.get())?,
                        sql.clone(),
                    ),
                )
                .await?
            }
            .await;
            let close = sql.close().await;
            result?;
            close?;
            Ok(())
        })
}
