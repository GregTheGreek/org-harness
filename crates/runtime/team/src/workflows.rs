//! Workflows: each trigger this server runs for a member, where it listens, what it does,
//! whether it is running, its recent runs and the controls it really supports.
//!
//! The list is read from the stores that own each trigger; nothing here schedules or runs
//! work. Templates describe automations that have no integration yet and can never be
//! switched on from here.

use crate::Result;
use remorse_runtime::{TaskId, records::*, tasks::*};
use serde::Serialize;
use serde_json::{Value, json};

/// How many runs each workflow reports, newest first.
const RUNS: usize = 5;

#[derive(Debug, Serialize)]
pub struct Workflow {
    pub id: &'static str,
    pub name: &'static str,
    /// What starts it.
    pub source: &'static str,
    /// What it does when it starts.
    pub action: &'static str,
    pub status: Status,
    /// One line on the current state, such as the last error or the next scheduled run.
    pub detail: String,
    pub control: Control,
    /// Newest first. Empty when nothing has run or the owner keeps no run history.
    pub runs: Vec<Run>,
    /// Whether `runs` is the trigger's whole retained history or only its latest pass.
    pub history: History,
    /// When it is next scheduled to start, if it keeps a schedule.
    pub next_at_ms: Option<i64>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Enabled and running on this server.
    On,
    /// Persistently switched off by a member.
    Paused,
    /// Off because the server was started without it; the host decides at launch.
    Off,
    /// Enabled, but its last pass reported an error.
    Failing,
    /// No integration exists; describes a possible workflow only.
    Template,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Control {
    /// A persisted switch. Send `workflow_set` with this revision to change it.
    Toggle { enabled: bool, revision: u64 },
    /// Chosen when the server starts; this view cannot change it.
    Launch { hint: &'static str },
    /// Nothing can be changed here.
    None { reason: &'static str },
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum History {
    Retained,
    LatestOnly,
    NotRecorded,
}

#[derive(Debug, Serialize)]
pub struct Run {
    pub at_ms: i64,
    pub outcome: Outcome,
    pub summary: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Succeeded,
    Failed,
    Running,
    /// The trigger's pass ran while it was paused, so it did nothing.
    Skipped,
}

/// What the team API knows about one member's triggers.
pub struct Inputs<'a> {
    pub records: &'a ScopeRecords,
    pub background_error: Option<&'a str>,
    pub tasks: &'a [Task],
    pub attempts: &'a [TaskAttempt],
    /// Whether an automatic task worker runs for this member.
    pub task_worker: bool,
}

pub const SOURCE_LEARNING: &str = "source-learning";
pub const SOURCE_ATTENTION: &str = "source-attention";

pub fn list(inputs: &Inputs) -> Vec<Workflow> {
    let mut all = vec![
        source_learning(inputs),
        source_attention(inputs),
        task_runs(inputs),
    ];
    all.extend(templates());
    all
}

/// The switch command for a persisted toggle, preserving the other source setting.
pub fn toggle(records: &ScopeRecords, id: &str, enabled: bool) -> Result<Command> {
    let (learning_enabled, attention_enabled) = match id {
        SOURCE_LEARNING => (enabled, records.attention_enabled),
        SOURCE_ATTENTION => (records.learning_enabled, enabled),
        _ => return Err(format!("workflow {id} has no switch on this server").into()),
    };
    Ok(Command::Settings {
        learning_enabled,
        attention_enabled,
    })
}

/// A host's periodic model review, which only the host can see.
pub fn model_review(enabled: bool, reviews_remaining: u64, start_failed: bool) -> Workflow {
    let (status, detail) = match (enabled, start_failed, reviews_remaining) {
        (false, _, _) => (
            Status::Off,
            "Off. This server was started without it.".to_owned(),
        ),
        (true, true, _) => (
            Status::Failing,
            "The reviewer did not start. Check the server's log.".to_owned(),
        ),
        (true, false, 0) => (
            Status::Off,
            "The review budget for this run of the server is used up.".to_owned(),
        ),
        (true, false, left) => (
            Status::On,
            format!("{left} reviews left before the server restarts."),
        ),
    };
    Workflow {
        id: "model-review",
        name: "Periodic memory review",
        source: "A timer on the server while it runs",
        action: "A model reviews your recent private history and proposes memory for you to accept",
        status,
        detail,
        control: Control::Launch {
            hint: "Chosen when the server starts (scripts/serve-review, which needs AUTOREVIEW_AUTHORIZE).",
        },
        runs: vec![],
        history: History::NotRecorded,
        next_at_ms: None,
    }
}

/// A host's task worker can stop while the server still runs: its process budget is spent or
/// scheduling failed. Only the host sees that, so it corrects the listed task workflow.
pub fn task_worker_stopped(workflows: &mut [Value], spent: bool, scheduling_failed: bool) {
    let Some(workflow) = workflows
        .iter_mut()
        .find(|workflow| workflow["id"] == "task-runs" && workflow["status"] == "on")
    else {
        return;
    };
    if scheduling_failed {
        workflow["status"] = json!(Status::Failing);
        workflow["detail"] =
            json!("The task worker could not schedule work. Check the server's log.");
    } else if spent {
        workflow["status"] = json!(Status::Off);
        workflow["detail"] = json!(
            "The task worker's budget for this run of the server is used up. Restart the server to run more tasks."
        );
    }
}

fn sweep_status(enabled: bool, error: Option<&str>) -> (Status, Option<String>) {
    match (enabled, error) {
        (false, _) => (Status::Paused, None),
        (true, Some(error)) => (Status::Failing, Some(format!("Last pass failed: {error}"))),
        (true, None) => (Status::On, None),
    }
}

fn source_learning(inputs: &Inputs) -> Workflow {
    let records = inputs.records;
    let (status, error) = sweep_status(records.learning_enabled, inputs.background_error);
    let waiting = records
        .candidates
        .values()
        .filter(|c| c.current && matches!(c.state, LearningState::Proposed))
        .count();
    let runs = records
        .last_sweep
        .iter()
        .map(|receipt| Run {
            at_ms: receipt.completed_at_ms,
            outcome: if receipt.learning_ran {
                Outcome::Succeeded
            } else {
                Outcome::Skipped
            },
            summary: if receipt.learning_ran {
                format!(
                    "Read {} {}; {} new {}",
                    receipt.imported_sources,
                    plural(receipt.imported_sources, "source", "sources"),
                    receipt.new_candidates,
                    plural(receipt.new_candidates, "suggestion", "suggestions"),
                )
            } else {
                "Off, so no source was read".to_owned()
            },
        })
        .collect();
    Workflow {
        id: SOURCE_LEARNING,
        name: "Learn from imported sources",
        source: "A source you import or update",
        action: "Proposes memory from each section; nothing is saved until you accept it",
        detail: error.unwrap_or_else(|| match status {
            Status::Paused => "Off. Imported sources are kept but not read.".to_owned(),
            _ => format!(
                "{waiting} {} waiting for review.",
                plural(waiting, "suggestion", "suggestions")
            ),
        }),
        status,
        control: Control::Toggle {
            enabled: records.learning_enabled,
            revision: records.revision,
        },
        runs,
        history: History::LatestOnly,
        next_at_ms: None,
    }
}

fn source_attention(inputs: &Inputs) -> Workflow {
    let records = inputs.records;
    let (status, error) = sweep_status(records.attention_enabled, inputs.background_error);
    let open = records
        .attention
        .values()
        .filter(|a| matches!(a.state, AttentionState::Open))
        .count();
    let runs = records
        .last_sweep
        .iter()
        .map(|receipt| Run {
            at_ms: receipt.completed_at_ms,
            outcome: if receipt.attention_ran {
                Outcome::Succeeded
            } else {
                Outcome::Skipped
            },
            summary: if receipt.attention_ran {
                format!(
                    "Read {} {}; {} new {}",
                    receipt.imported_sources,
                    plural(receipt.imported_sources, "source", "sources"),
                    receipt.new_attention,
                    plural(receipt.new_attention, "follow-up", "follow-ups"),
                )
            } else {
                "Off, so no source was read".to_owned()
            },
        })
        .collect();
    Workflow {
        id: SOURCE_ATTENTION,
        name: "Follow-ups from sources",
        source: "Open to-do lines in a source you import or update",
        action: "Adds each one to your attention list and withdraws it when the line is done or removed",
        detail: error.unwrap_or_else(|| match status {
            Status::Paused => "Off. New to-do lines are not added.".to_owned(),
            _ => format!("{open} open {}.", plural(open, "follow-up", "follow-ups")),
        }),
        status,
        control: Control::Toggle {
            enabled: records.attention_enabled,
            revision: records.revision,
        },
        runs,
        history: History::LatestOnly,
        next_at_ms: None,
    }
}

fn task_runs(inputs: &Inputs) -> Workflow {
    let title = |id: &TaskId| {
        inputs
            .tasks
            .iter()
            .find(|task| task.binding().context().task() == id)
            .map_or_else(
                || id.as_str().to_owned(),
                |task| task.details().title.clone(),
            )
    };
    let mut runs: Vec<_> = inputs
        .attempts
        .iter()
        .map(|attempt| match &attempt.state {
            AttemptState::Reserved { started_at_ms } => Run {
                at_ms: *started_at_ms,
                outcome: Outcome::Running,
                summary: title(&attempt.task),
            },
            AttemptState::Finished { finished_at_ms } => Run {
                at_ms: *finished_at_ms,
                outcome: Outcome::Succeeded,
                summary: title(&attempt.task),
            },
            AttemptState::Failed {
                finished_at_ms,
                reason,
            } => Run {
                at_ms: *finished_at_ms,
                outcome: Outcome::Failed,
                summary: format!("{}: {reason}", title(&attempt.task)),
            },
        })
        .collect();
    runs.sort_by_key(|run| std::cmp::Reverse(run.at_ms));
    runs.truncate(RUNS);
    let next = inputs
        .tasks
        .iter()
        .filter_map(|task| task.state().next_due_ms())
        .min();
    let waiting = inputs
        .tasks
        .iter()
        .filter(|task| task.state().next_due_ms().is_some())
        .count();
    let schedule = next.map_or_else(
        || "No follow-ups scheduled.".to_owned(),
        |_| {
            format!(
                "{waiting} {} scheduled.",
                plural(waiting, "follow-up", "follow-ups")
            )
        },
    );
    let (status, detail) = match (inputs.task_worker, inputs.background_error) {
        (false, _) => (
            Status::Off,
            format!("{schedule} Due tasks wait until a task worker runs."),
        ),
        (true, Some(error)) => (Status::Failing, format!("Last pass failed: {error}")),
        (true, None) => (Status::On, schedule),
    };
    Workflow {
        id: "task-runs",
        name: "Run due tasks",
        source: "A task that becomes due, including a scheduled follow-up",
        action: "The task's role agent works on it and stops for your answer or review",
        status,
        detail,
        control: Control::Launch {
            hint: "Chosen when the server starts (scripts/serve-tasks, which needs TASK_WORKER_AUTHORIZE).",
        },
        runs,
        history: History::Retained,
        next_at_ms: next,
    }
}

fn templates() -> [Workflow; 3] {
    let template = |id, name, source, action, reason| Workflow {
        id,
        name,
        source,
        action,
        status: Status::Template,
        detail: "Template only. It has never run.".to_owned(),
        control: Control::None { reason },
        runs: vec![],
        history: History::NotRecorded,
        next_at_ms: None,
    };
    [
        template(
            "template-ticket-fixes",
            "Ticket fixes",
            "A new ticket in the issue tracker",
            "Drafts a fix and opens a pull request for review",
            "No ticket tracker or repository is connected to this server.",
        ),
        template(
            "template-dependency-advisories",
            "Dependency advisories",
            "A published advisory (such as RustSec or GitHub Advisories) for a dependency in our repositories",
            "Opens a routine dependency update pull request for review",
            "No repository or advisory feed is connected to this server.",
        ),
        template(
            "template-crm-ingestion",
            "CRM and BD intake",
            "New or changed records in a CRM or BD tool",
            "To be decided",
            "No CRM or BD intake is connected. The existing CRM notes route is operator-driven and needs approval for every write.",
        ),
    ]
}

fn plural(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}
