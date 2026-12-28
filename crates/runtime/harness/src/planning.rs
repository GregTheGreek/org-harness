//! The morning flow: what happened, the day's One Thing, and today's other priorities.
//!
//! Suggestions are ranked by fixed rules over the person's real tasks, drafts and
//! open items. A model ranking and a model answer check are planned; until then the
//! text check validates structure, not meaning, language or feasibility.

type Result<T> = std::result::Result<T, crate::Error>;
use crate::{
    actions::{Action, ActionState, Destination},
    records::{AttentionState, ScopeRecords},
    tasks::{Task, TaskState},
};
pub use remorse_core::planning::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Today's plan if committed, otherwise everything the morning card needs.
    Today {
        date: String,
    },
    Suppress {
        revision: u64,
        id: String,
        decision: Suppression,
    },
    Restore {
        revision: u64,
        id: String,
    },
    /// Checks a typed One Thing or goal without saving it.
    Check {
        kind: Kind,
        text: String,
    },
    /// Saves the day's plan. Typed text is checked again here.
    Commit {
        date: String,
        revision: u64,
        focus: CommitFocus,
        priorities: Vec<String>,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    OneThing,
    Goal,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommitFocus {
    /// A suggestion from `today`, by ID.
    Suggestion {
        id: String,
    },
    /// A typed One Thing; with `goal`, it also becomes a goal.
    Typed {
        text: String,
        #[serde(default)]
        goal: bool,
    },
    Light {},
}

#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub id: String,
    pub text: String,
    pub why: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Verdict {
    pub ok: bool,
    pub reason: String,
    pub checker: &'static str,
}

/// What the team API knows about one person when the morning card opens.
pub struct Inputs<'a> {
    pub tasks: &'a [Task],
    pub records: &'a ScopeRecords,
    pub actions: &'a [Action],
    pub now_ms: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    Normal,
    Goals,
    Fresh,
}

pub async fn apply(store: &PlanningStore, inputs: &Inputs<'_>, command: Command) -> Result<Value> {
    if &inputs.records.scope != store.scope()
        || inputs
            .tasks
            .iter()
            .any(|task| task.binding().context().scope() != store.scope())
        || inputs
            .actions
            .iter()
            .any(|action| &action.scope != store.scope())
    {
        return Err(crate::Error::AccessDenied);
    }
    match command {
        Command::Today { date } => {
            valid_date(&date)?;
            let planning = store.load().await?;
            Ok(today(&planning, &date, inputs))
        }
        Command::Suppress {
            revision,
            id,
            decision,
        } => {
            if !decision.active(inputs.now_ms) {
                return Err(crate::Error::InvalidInput(
                    "Snooze must end in the future".into(),
                ));
            }
            suppression(store, inputs, revision, id, Some(decision)).await
        }
        Command::Restore { revision, id } => suppression(store, inputs, revision, id, None).await,
        Command::Check { kind, text } => Ok(serde_json::to_value(check(kind, &text))?),
        Command::Commit {
            date,
            revision,
            focus,
            priorities,
        } => {
            valid_date(&date)?;
            let mut planning = store.load().await?;
            if planning.revision != revision {
                return Err(crate::Error::RevisionConflict);
            }
            let (case, ranked) = suggestions(&planning, inputs);
            let find = |id: &str| {
                ranked
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.text.clone())
                    .ok_or_else(|| {
                        crate::Error::InvalidInput(format!(
                            "suggestion {id} is no longer available; reopen the morning card"
                        ))
                    })
            };
            let focus = match focus {
                CommitFocus::Suggestion { id } => Focus::OneThing {
                    text: find(&id)?,
                    source: id,
                },
                CommitFocus::Typed { text, goal } => {
                    let text = text.trim().to_owned();
                    let verdict = check(if goal { Kind::Goal } else { Kind::OneThing }, &text);
                    if !verdict.ok {
                        return Err(crate::Error::InvalidInput(verdict.reason));
                    }
                    if goal {
                        planning.goals.push(Goal {
                            title: text.clone(),
                            created_at_ms: inputs.now_ms,
                        });
                        Focus::OneThing {
                            text,
                            source: "goal".into(),
                        }
                    } else {
                        Focus::OneThing {
                            text,
                            source: "typed".into(),
                        }
                    }
                }
                CommitFocus::Light {} => Focus::Light {},
            };
            let starts_goal = match &focus {
                Focus::Light {} => true,
                Focus::OneThing { source, .. } => source == "goal",
            };
            if case == Case::Fresh && !starts_goal {
                return Err(crate::Error::InvalidInput(
                    "start with a goal: what are you working toward this month?".into(),
                ));
            }
            let chosen = match &focus {
                Focus::OneThing { source, .. } => source.as_str(),
                Focus::Light {} => "",
            };
            let mut texts = Vec::new();
            for id in &priorities {
                if id == chosen || priorities.iter().filter(|p| *p == id).count() > 1 {
                    return Err(crate::Error::InvalidInput(
                        "each priority must be a different suggestion".into(),
                    ));
                }
                texts.push(find(id)?);
            }
            planning.days.insert(
                date.clone(),
                DayPlan {
                    focus,
                    priorities: texts,
                    committed_at_ms: inputs.now_ms,
                },
            );
            let saved = store.save(&planning).await?;
            Ok(today(&saved, &date, inputs))
        }
    }
}

async fn suppression(
    store: &PlanningStore,
    inputs: &Inputs<'_>,
    revision: u64,
    id: String,
    decision: Option<Suppression>,
) -> Result<Value> {
    let mut planning = store.load().await?;
    let items = backlog(inputs);
    if planning.revision != revision || !items.iter().any(|s| s.id == id) {
        return Err(crate::Error::RevisionConflict);
    }
    if id.starts_with("note:") {
        return Err(crate::Error::InvalidInput(
            "Use the source attention decision for notes and reminders".into(),
        ));
    }
    let project = store.scope().project();
    let entries = planning.suppressed.entry(project.clone()).or_default();
    entries.retain(|key, value| value.active(inputs.now_ms) && items.iter().any(|s| &s.id == key));
    match decision {
        Some(value) => {
            entries.insert(id, value);
        }
        None => {
            entries.remove(&id).ok_or(crate::Error::RevisionConflict)?;
            if entries.is_empty() {
                planning.suppressed.remove(project);
            }
        }
    }
    let saved = store.save(&planning).await?;
    Ok(json!({"revision":saved.revision}))
}

fn today(planning: &Planning, date: &str, inputs: &Inputs<'_>) -> Value {
    let (case, ranked, suppressed) = rank(planning, inputs);
    json!({
        "date": date,
        "revision": planning.revision,
        "plan": planning.days.get(date),
        "goals": planning.goals,
        "case": case,
        "overnight": overnight(&case, inputs, &ranked, suppressed.len()),
        "suggestions": ranked,
        "suppressed": suppressed,
        "ranking": "rules",
    })
}

/// Ranks what could be today's focus, best first.
pub fn suggestions(planning: &Planning, inputs: &Inputs<'_>) -> (Case, Vec<Suggestion>) {
    let (case, ranked, _) = rank(planning, inputs);
    (case, ranked)
}

fn backlog(inputs: &Inputs<'_>) -> Vec<Suggestion> {
    let mut scored: Vec<(u8, i64, Suggestion)> = Vec::new();
    for task in inputs.tasks {
        let id = task.binding().context().task().as_str();
        let title = &task.details().title;
        match task.state() {
            TaskState::Recorded {} => scored.push((
                1,
                0,
                Suggestion {
                    id: format!("recorded:{id}:{}", task.revision()),
                    text: format!("Review proposed work: {title}"),
                    why: "Recorded for your decision. Work has not started.".into(),
                },
            )),
            TaskState::WaitingForInput { question, .. } => scored.push((
                5,
                0,
                Suggestion {
                    id: format!("task:{id}:{}", task.revision()),
                    text: format!("Answer: {title}"),
                    why: format!("An agent is waiting on you: {}", first_line(question)),
                },
            )),
            TaskState::Reviewable { .. } => scored.push((
                3,
                0,
                Suggestion {
                    id: format!("review:{id}:{}", task.revision()),
                    text: format!("Review and accept: {title}"),
                    why: "An agent finished and needs your sign-off".into(),
                },
            )),
            _ => {}
        }
    }
    for action in inputs.actions {
        if matches!(action.state, ActionState::PendingReview) {
            let to = match &action.message.destination {
                Destination::NewMessage { recipient } => recipient.clone(),
                Destination::Reply { conversation, .. }
                | Destination::AddressedReply { conversation, .. } => conversation.clone(),
            };
            scored.push((
                2,
                0,
                Suggestion {
                    id: format!("draft:{}:{}", action.id.as_str(), action.revision),
                    text: format!("Approve the draft to {to}"),
                    why: "A draft is ready and waiting for your approval".into(),
                },
            ));
        }
    }
    if inputs.records.attention_enabled {
        for item in inputs.records.attention.values() {
            if !item.visible(inputs.now_ms)
                || !matches!(
                    item.state,
                    AttentionState::Open | AttentionState::Snoozed { .. }
                )
            {
                continue;
            }
            let overdue = item
                .due_at_ms
                .is_some_and(|due| due < inputs.now_ms - 86_400_000);
            let why = match item.due_at_ms {
                Some(_) if overdue => "Overdue reminder".to_owned(),
                Some(_) => "Reminder due now".to_owned(),
                None => "Open item from your notes".to_owned(),
            };
            scored.push((
                if overdue {
                    4
                } else if item.due_at_ms.is_some() {
                    3
                } else {
                    1
                },
                item.due_at_ms.unwrap_or(item.created_at_ms),
                Suggestion {
                    id: format!("note:{}:{}", item.id, inputs.records.revision),
                    text: item.title.clone(),
                    why,
                },
            ));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.id.cmp(&b.2.id)));
    scored.into_iter().map(|(_, _, s)| s).collect()
}

fn rank<'a>(
    planning: &'a Planning,
    inputs: &Inputs<'_>,
) -> (
    Case,
    Vec<Suggestion>,
    std::collections::BTreeMap<String, &'a Suppression>,
) {
    let items = backlog(inputs);
    let mut suppressed = std::collections::BTreeMap::new();
    if !items.is_empty() {
        let decisions = planning.suppressed.get(inputs.records.scope.project());
        let mut ranked = Vec::new();
        for item in items {
            if let Some(decision) = decisions
                .and_then(|entries| entries.get(&item.id))
                .filter(|value| value.active(inputs.now_ms))
            {
                suppressed.insert(item.id, decision);
            } else {
                ranked.push(item);
            }
        }
        return (Case::Normal, ranked, suppressed);
    }
    if !planning.goals.is_empty() {
        let mut out = Vec::new();
        for (i, goal) in planning.goals.iter().enumerate().rev() {
            out.push(Suggestion {
                id: format!("goal:{i}"),
                text: format!("Take the next concrete step on: {}", goal.title),
                why: "Nothing is open, so this comes from your goals".into(),
            });
        }
        let latest = &planning.goals[planning.goals.len() - 1].title;
        for (key, text) in [
            ("delegate", "Delegate a question about"),
            ("notes", "Import notes about"),
            ("blocker", "Write down what is blocking"),
        ] {
            out.push(Suggestion {
                id: format!("goal-{key}"),
                text: format!("{text}: {latest}"),
                why: "A way to move your goal forward".into(),
            });
        }
        return (Case::Goals, out, suppressed);
    }
    let starters = [
        (
            "start:notes",
            "Import notes about this goal",
            "Agents work from what you give them",
        ),
        (
            "start:delegate",
            "Delegate a first question about it",
            "Press + any time to hand something off",
        ),
        (
            "start:people",
            "Add the people working on it",
            "Owner only: invite teammates from the classic records",
        ),
    ];
    (
        Case::Fresh,
        starters
            .iter()
            .map(|(id, text, why)| Suggestion {
                id: (*id).into(),
                text: (*text).into(),
                why: (*why).into(),
            })
            .collect(),
        suppressed,
    )
}

fn overnight(case: &Case, inputs: &Inputs<'_>, ranked: &[Suggestion], hidden: usize) -> Value {
    let count = |prefix: &str| ranked.iter().filter(|s| s.id.starts_with(prefix)).count();
    let review = count("review:");
    let waiting = count("task:");
    let recorded = count("recorded:");
    let drafts = count("draft:");
    let notes = count("note:");
    let finished = review
        + inputs
            .tasks
            .iter()
            .filter(|task| matches!(task.state(), TaskState::Completed { .. }))
            .count();
    let working = inputs
        .tasks
        .iter()
        .filter(|task| {
            matches!(
                task.state(),
                TaskState::Running { .. }
                    | TaskState::WaitingForAction { .. }
                    | TaskState::WaitingForReply { .. }
                    | TaskState::WaitingForEvent { .. }
                    | TaskState::WaitingForFollowup { .. }
            )
        })
        .count();

    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let needs = waiting + review + drafts + recorded + notes;
    let head = match case {
        Case::Fresh => "Choose a goal for your next session.".to_owned(),
        Case::Goals if working == 0 => "Quiet. Nothing is open and nothing needs you.".to_owned(),
        Case::Goals => format!(
            "{} still open; nothing needs you.",
            plural(working, "chat is", "chats are")
        ),
        Case::Normal if hidden > 0 && needs == 0 => {
            "No new suggestions. Some work is snoozed or dismissed.".to_owned()
        }
        Case::Normal => match (finished, needs) {
            (0, 0) => "Nothing finished and nothing needs you.".to_owned(),
            (0, n) => format!("{}.", plural(n, "thing needs you", "things need you")),
            (f, 0) => format!(
                "{}; nothing needs you.",
                plural(f, "chat has results", "chats have results")
            ),
            (f, n) => format!(
                "{} and {} you.",
                plural(f, "chat has results", "chats have results"),
                plural(n, "thing needs", "things need")
            ),
        },
    };
    let mut lines = Vec::new();
    if *case == Case::Fresh {
        lines.push("No saved goals yet.".to_owned());
        lines.push(
            "Choosing a goal records a plan; it does not start agents or approve effects."
                .to_owned(),
        );
    }
    if recorded > 0 {
        lines.push(format!(
            "{} awaiting a decision to start.",
            plural(recorded, "task is", "tasks are")
        ));
    }
    if waiting > 0 {
        lines.push(format!(
            "{} waiting on your answer.",
            plural(waiting, "agent is", "agents are")
        ));
    }
    if working > 0 && *case == Case::Normal {
        lines.push(format!(
            "{} still open.",
            plural(working, "chat is", "chats are")
        ));
    }
    if drafts > 0 {
        lines.push(format!(
            "{} waiting for approval.",
            plural(drafts, "draft is", "drafts are")
        ));
    }
    if notes > 0 {
        lines.push(format!(
            "{} open in your notes.",
            plural(notes, "item is", "items are")
        ));
    }
    json!({"head": head, "lines": lines, "finished": finished, "needs_you": needs, "working": working})
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.chars().count() > 90 {
        format!("{}…", line.chars().take(89).collect::<String>().trim_end())
    } else {
        line.to_owned()
    }
}

/// Checks structure only; advice is not a language or semantic quality gate.
pub fn check(kind: Kind, value: &str) -> Verdict {
    let valid = remorse_core::planning::text(value.trim());
    Verdict {
        ok: valid.is_ok(),
        reason: match valid {
            Err(error) => error.to_string(),
            Ok(()) => match kind {
                Kind::OneThing => "Text accepted as written. Consider naming one outcome for today; no model or feasibility assessment was performed.".into(),
                Kind::Goal => "Text accepted as written. Consider naming a result and timeframe; no model assessment was performed.".into(),
            },
        },
        checker: "structure_only",
    }
}
