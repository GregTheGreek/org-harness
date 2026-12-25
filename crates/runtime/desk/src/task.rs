use crate::{
    Result,
    desk::Policy,
    roles::{self, BoundRole},
};
use nanocode::session_host::SessionLog;
use org_harness::{organization::OrganizationStore, tasks::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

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

type Database = dyn nanocode_durability_core::Sql + Send + Sync;

#[derive(Serialize)]
struct Handoff {
    binding: SessionBinding,
    event: TaskEvent,
    attempt: TaskAttempt,
    request: RequestId,
    prompt: String,
}

impl Handoff {
    fn new(task: &Task, event: TaskEvent, attempt: TaskAttempt) -> Result<Self> {
        let (request, prompt) = task_event_turn(task.binding().context().scope(), &event)?;
        Ok(Self {
            binding: task.binding().clone(),
            event,
            attempt,
            request,
            prompt,
        })
    }
}

async fn reserve(
    tasks: &ScopedTasks,
    attempts: &TaskAttempts,
    task: &Task,
    now: i64,
) -> Result<Option<Handoff>> {
    let event = tasks.event_at(task.binding(), task.revision()).await?;
    let attempt = match attempts.reserve(tasks, task, now).await {
        Ok(Some(attempt)) => attempt,
        Ok(None) | Err(Error::RevisionConflict) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    for pending in tasks.pending_events(task.binding()).await? {
        tasks.acknowledge_event(task.binding(), &pending).await?;
    }
    Ok(Some(Handoff::new(task, event, attempt)?))
}

fn followups(tasks: &[Task]) -> impl Iterator<Item = (&str, i64)> {
    tasks.iter().filter_map(|task| match task.state() {
        TaskState::WaitingForFollowup { run_at_ms, .. } => {
            Some((task.binding().session().as_str(), *run_at_ms))
        }
        _ => None,
    })
}

pub(crate) async fn admit(
    sql: Arc<Database>,
    scope: Scope,
    bytes: NonZeroUsize,
    now: i64,
) -> Result<Value> {
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let attempts = TaskAttempts::open(sql, scope, bytes).await?;
    advance_due(&tasks, now).await?;
    let listed = tasks.list().await?;
    let next = followups(&listed).map(|(_, at)| at).min();
    let task = match next_runnable(&listed, &attempts.list().await?) {
        Some(task) => reserve(&tasks, &attempts, task, now).await?,
        None => None,
    };
    Ok(json!({"task":task,"next_due_ms":next}))
}

pub(crate) fn reservation(attempts: &[TaskAttempt]) -> Option<(&TaskAttempt, i64)> {
    attempts.iter().find_map(|attempt| match attempt.state {
        AttemptState::Reserved { started_at_ms } => Some((attempt, started_at_ms)),
        _ => None,
    })
}

pub(crate) async fn schedule(
    sql: Arc<Database>,
    scope: Scope,
    bytes: NonZeroUsize,
    now: i64,
    stale_ms: std::num::NonZeroU32,
) -> Result<Value> {
    use nanocode::turnlog::{WakeIndex, WakeRider, WakeSummary};
    use std::collections::BTreeMap;
    let tasks = ScopedTasks::open(sql.clone(), scope.clone(), bytes).await?;
    let attempts = TaskAttempts::open(sql.clone(), scope, bytes).await?;
    let previous = attempts.list().await?;
    let migrated = WakeIndex::migrate(&*sql).await?;
    let wakes = WakeIndex::new(sql, &migrated);
    let wake_key = |id: &str| format!("org-task/{id}");
    let deadline = |start: i64| -> Result<u64> {
        Ok(start
            .checked_add(i64::from(stale_ms.get()))
            .ok_or(Error::InvalidRecord)?
            .try_into()?)
    };
    if let Some((attempt, start)) = reservation(&previous) {
        let task = tasks.read(&attempt.task).await?;
        if task.binding().session() != &attempt.session {
            return Err(Error::WrongSession.into());
        }
        let event = tasks.event_at(task.binding(), attempt.revision).await?;
        let handoff = Handoff::new(&task, event, attempt.clone())?;
        let due = match wakes.due(i64::MAX as u64, 1).await?.first() {
            Some((key, saved)) if *key == wake_key(handoff.request.as_str()) => *saved,
            _ => deadline(start)?,
        };
        if u64::try_from(now)? < due {
            return Ok(json!({"state":"waiting","next_due_ms":due}));
        }
        return Ok(json!({"state":"settle","task":handoff}));
    }
    advance_due(&tasks, now).await?;
    let listed = tasks.list().await?;
    let mut scheduled = BTreeMap::new();
    let admitted = if let Some(task) = next_runnable(&listed, &previous) {
        let handoff = reserve(&tasks, &attempts, task, now)
            .await?
            .ok_or(Error::RevisionConflict)?;
        scheduled.insert(wake_key(handoff.request.as_str()), deadline(now)?);
        Some(handoff)
    } else {
        for (session, at) in followups(&listed) {
            scheduled.insert(wake_key(session), u64::try_from(at)?);
        }
        None
    };
    for (key, due) in wakes.due(i64::MAX as u64, listed.len()).await? {
        if !key.starts_with("org-task/") {
            return Err(Error::InvalidInput(
                "Hosted task scheduling requires a dedicated wake index".into(),
            )
            .into());
        }
        match scheduled.get(&key) {
            Some(next) if *next == due => {
                scheduled.remove(&key);
            }
            Some(_) => {}
            None => wakes.write(&key, &WakeSummary::default()).await?,
        }
    }
    for (key, due) in scheduled {
        wakes
            .write(
                &key,
                &WakeSummary {
                    next_due: Some(due),
                    ..Default::default()
                },
            )
            .await?;
    }
    let next = wakes.next_due().await?;
    Ok(match admitted {
        Some(task) => {
            json!({"state":"start","task":task,"next_due_ms":next.ok_or(Error::InvalidRecord)?})
        }
        None => json!({"state":"idle","next_due_ms":next}),
    })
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
