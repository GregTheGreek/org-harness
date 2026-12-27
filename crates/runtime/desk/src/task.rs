pub(crate) mod quota;
mod schedule;
pub(crate) use schedule::{Limits, Pass, admit, reservation, schedule};

use crate::{
    Result,
    desk::Policy,
    roles::{self, BoundRole},
};
use nanocode_agent::SessionLog;
use org_harness_runtime::{organization::OrganizationStore, tasks::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    WatchReply {
        id: TaskId,
        revision: u64,
        action: ActionId,
        verified_revision: u64,
        expires_at_ms: i64,
    },
    EventReceipt {
        id: TaskId,
        revision: u64,
    },
    Notify {
        id: TaskId,
        revision: u64,
        source: RequestId,
        event: RequestId,
    },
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
    Groups {
        request: GroupCommand,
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

pub struct BindingFactory {
    pub scope: Scope,
    pub role: BoundRole,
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

async fn bind_task(
    policy: &Policy,
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    access: &memory::MemoryAccess,
    id: TaskId,
    role: &RoleId,
) -> Result<SessionBinding> {
    let role = roles::latest(&roles::open(sql.clone(), policy).await?, role).await?;
    let scope = access.scope().clone();
    let catalog = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let session = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
    if let Some(record) = catalog.read().await? {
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
        Ok(SessionBinding::new(session, context))
    } else {
        Ok(BindingFactory { scope, role }.bind(id, session)?)
    }
}

mod proposals;
pub(crate) use proposals::{stage_adoption, stage_proposal, stage_revision};

pub async fn apply(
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
    let receipt = matches!(
        &command,
        Command::Notify { .. } | Command::EventReceipt { .. }
    );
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
            let binding = bind_task(policy, sql, &access, id, &role).await?;
            serde_json::to_value(if delegate {
                tasks.delegate(binding, &intent, now).await?
            } else {
                tasks.create(binding, details).await?
            })?
        }
        Command::WatchReply {
            id,
            revision,
            action,
            verified_revision,
            expires_at_ms,
        } => serde_json::to_value(
            tasks
                .watch_reply(&id, revision, action, verified_revision, expires_at_ms, now)
                .await?,
        )?,
        Command::Notify {
            id,
            revision,
            source,
            event,
        } => {
            let task = tasks.read(&id).await?;
            let binding = task.binding();
            let next = revision.checked_add(1).ok_or(Error::RevisionConflict)?;
            let repeated = if task.revision() == revision {
                match tasks
                    .change(
                        binding,
                        revision,
                        TaskChange::Notify {
                            source: source.clone(),
                            event: event.clone(),
                        },
                        now,
                    )
                    .await
                {
                    Ok(_) => false,
                    Err(Error::RevisionConflict) => true,
                    Err(error) => return Err(error.into()),
                }
            } else {
                true
            };
            let delivery = tasks.event_delivery(binding, next).await?;
            if delivery.0.cause != (ResumeCause::ExternalEvent { source, event }) {
                return Err(Error::RequestConflict.into());
            }
            let mut receipt =
                event_receipt(&tasks, binding, delivery, sql, policy.workspace_bytes).await?;
            receipt["duplicate"] = repeated.into();
            receipt
        }
        Command::EventReceipt { id, revision } => {
            let current = tasks.read(&id).await?;
            event_receipt(
                &tasks,
                current.binding(),
                tasks.event_delivery(current.binding(), revision).await?,
                sql,
                policy.workspace_bytes,
            )
            .await?
        }
        Command::Groups { request } => {
            Box::pin(tasks.group_command(
                &AccountId::new("local-imports")?,
                request,
                policy.workspace_bytes,
            ))
            .await?
        }
        Command::List {} => serde_json::to_value(tasks.list().await?)?,
        Command::Read { id } => serde_json::to_value(tasks.read(&id).await?)?,
        Command::Change {
            id,
            revision,
            change,
        } => {
            let current = tasks.read(&id).await?;
            // A start or follow-up records the member who sent it; its turns run as them.
            let by = matches!(change, TaskChange::Start {} | TaskChange::Followup { .. })
                .then(|| member.clone());
            serde_json::to_value(
                tasks
                    .change_by(current.binding(), revision, change, by, now)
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
            advance_due(&tasks, now).await?;
            for task in tasks.list().await? {
                let log =
                    prepare(sql.clone(), &tasks, task.binding(), policy.request_bytes).await?;
                report.push(json!({"task":task,"inbox":reports(&log).await?}));
            }
            serde_json::to_value(report)?
        }
    };
    if receipt && directory.load().await?.access(member)?.scope() != access.scope() {
        return Err(Error::AccessDenied.into());
    }
    budget(&value, policy.workspace_bytes)?;
    Ok(value)
}

async fn event_receipt(
    tasks: &ScopedTasks,
    binding: &SessionBinding,
    (event, acknowledged): (TaskEvent, bool),
    sql: Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
    bytes: NonZeroUsize,
) -> Result<Value> {
    let revision = event.revision;
    let (request, _) = task_event_turn(tasks.scope(), &event)?;
    let attempts = TaskAttempts::open(sql, tasks.scope().clone(), bytes).await?;
    let latest = attempts.at(binding, revision).await?;
    let current = tasks.read(&event.task).await?;
    current.authorize(binding)?;
    let worker = match latest {
        Some(attempt) => match attempt.state {
            AttemptState::Reserved { .. } => "reserved",
            AttemptState::Finished { .. } => "finished",
            AttemptState::Failed { .. } => "failed",
        },
        None if current.revision() != revision => "superseded",
        None => "persisted",
    };
    let model_input = tasks.model_input(binding, revision, &request).await?;
    Ok(
        json!({"request":request,"revision":revision,"outbox_acknowledged":acknowledged,"worker":worker,"model_input":model_input}),
    )
}

pub fn next_runnable<'a>(tasks: &'a [Task], previous: &[TaskAttempt]) -> Option<&'a Task> {
    tasks.iter().find(|task| {
        matches!(task.state(), TaskState::Running { .. })
            && !previous.iter().any(|attempt| {
                &attempt.task == task.binding().context().task()
                    && attempt.revision >= task.revision()
            })
    })
}

pub async fn advance_due(tasks: &ScopedTasks, now: i64) -> Result<()> {
    Ok(advance_due_tasks(tasks, now).await?)
}

pub async fn prepare(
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
