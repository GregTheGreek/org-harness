use super::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_PLANS: usize = 3;
const MAX_OPS: usize = 8;
const TITLE: usize = 120;
const DETAIL: usize = 280;
const TASK_TITLE: usize = 160;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Create,
    Revise,
    Reschedule,
    ClearSchedule,
    AssignGroup,
    Dismiss,
}

impl Kind {
    fn phase(self) -> u8 {
        match self {
            Self::Create => 0,
            Self::Revise | Self::Reschedule | Self::ClearSchedule | Self::AssignGroup => 1,
            Self::Dismiss => 2,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    id: TaskId,
    revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    assignment_revision: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    kind: Kind,
    tasks: Vec<Reference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<GroupRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(
        default,
        deserialize_with = "milliseconds::optional",
        skip_serializing_if = "Option::is_none"
    )]
    at_ms: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan<T> {
    title: String,
    detail: String,
    ops: Vec<T>,
}

#[derive(Debug, Serialize)]
struct Rejected {
    plan: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation: Option<usize>,
    reason: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct Review {
    review_only: bool,
    plans: Vec<Plan<Operation>>,
    rejected: Vec<Rejected>,
}

impl TaskSearch {
    pub fn plans_schema() -> Value {
        use Kind::*;
        let line = |max| json!({"type":"string","minLength":1,"maxLength":max});
        let reference = json!({"type":"object","additionalProperties":false,"required":["id","revision"],
            "properties":{"id":{"type":"string"},"revision":{"type":"integer","minimum":1}}});
        let mut task = reference.clone();
        task["properties"]["assignment_revision"] = json!({"type":"integer","minimum":0});
        let op = json!({"type":"object","additionalProperties":false,"required":["kind","tasks"],
            "properties":{"kind":{"type":"string","enum":[Create,Revise,Reschedule,ClearSchedule,AssignGroup,Dismiss]},
                "tasks":{"type":"array","minItems":1,"items":task},"group":reference,"title":line(TASK_TITLE),
                "at_ms":{"type":"integer","minimum":0}}});
        json!({"type":"array","maxItems":MAX_PLANS,
            "description":"Only for a user asking for task suggestions. Inspect a page, then repeat its filters and cursor with distinct plans or [] to abstain. Keep a mixed request in one plan. Cite exact page IDs and revisions. Create first (new title based on cited work), then revise one recorded title or reschedule a pending follow-up to a future at_ms or clear_schedule, then dismiss recorded work last. For private tasks, create may include group {id,revision} from task_groups. To propose assign_group, use an active group and include assignment_revision on each task (zero if absent). Short title, one-line detail. No private material. Show only validated plans and explain rejects. Nothing is applied.",
            "items":{"type":"object","additionalProperties":false,"required":["title","detail","ops"],
                "properties":{"title":line(TITLE),"detail":line(DETAIL),
                    "ops":{"type":"array","minItems":1,"maxItems":MAX_OPS,"items":op}}}})
    }
}

fn line(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && !value.contains(['\r', '\n']) && value.encode_utf16().count() <= max
}

fn key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Operation {
    fn validate(
        &self,
        entries: &[Heading],
        groups: &[TaskGroup],
        changed: &mut BTreeSet<TaskId>,
        titles: &mut BTreeSet<String>,
        now: i64,
    ) -> Result<(), &'static str> {
        use Kind::*;
        if self.tasks.is_empty() || self.tasks.len() > entries.len() {
            return Err("cite tasks from this page");
        }
        if let Some(group) = &self.group
            && (!matches!(self.kind, Create | AssignGroup)
                || !groups
                    .iter()
                    .any(|g| g.id == group.id && g.revision == group.revision && !g.archived))
        {
            return Err("cite an active group revision for creation or assignment");
        }
        match self.kind {
            AssignGroup if self.group.is_some() && self.title.is_none() && self.at_ms.is_none() => {
            }
            Create | Revise if self.at_ms.is_none() => {
                let title = self
                    .title
                    .as_deref()
                    .filter(|t| line(t, TASK_TITLE))
                    .ok_or("provide a short task title")?;
                if self.kind == Revise && self.tasks.len() != 1 {
                    return Err("revise one title per operation");
                }
                if !titles.insert(key(title)) {
                    return Err("duplicate task title");
                }
            }
            Reschedule if self.title.is_none() && self.at_ms.is_some_and(|at| at > now) => {}
            ClearSchedule | Dismiss if self.title.is_none() && self.at_ms.is_none() => {}
            _ => return Err("check the operation fields or future time"),
        }
        let mut seen = BTreeSet::new();
        for target in &self.tasks {
            let entry = entries
                .iter()
                .find(|t| t.id == target.id)
                .ok_or("task outside current page")?;
            if entry.revision != target.revision {
                return Err("stale task revision");
            }
            if self.kind == AssignGroup {
                if target.assignment_revision != Some(entry.assignment_revision.unwrap_or(0))
                    || entry.group_id.as_ref() == self.group.as_ref().map(|g| &g.id)
                {
                    return Err("check the current group and assignment revision");
                }
            } else if target.assignment_revision.is_some() {
                return Err("assignment revisions are only for group changes");
            }
            if !seen.insert(&target.id)
                || (self.kind != Create && !changed.insert(target.id.clone()))
            {
                return Err("duplicate task target");
            }
            match self.kind {
                Create | AssignGroup => {}
                Revise | Dismiss if entry.status == "recorded" => {}
                ClearSchedule | Reschedule
                    if entry.status == "waiting_for_followup"
                        && entry.scheduled_at_ms != self.at_ms => {}
                _ => return Err("operation incompatible with current task state or time"),
            }
        }
        Ok(())
    }
}

fn validate(
    input: Value,
    entries: &[Heading],
    groups: &[TaskGroup],
    now: i64,
    number: usize,
) -> Result<Plan<Operation>, Rejected> {
    let reject = |reason| Rejected {
        plan: number,
        operation: None,
        reason,
    };
    let plan: Plan<Value> =
        serde_json::from_value(input).map_err(|_| reject("invalid plan shape"))?;
    if !line(&plan.title, TITLE)
        || !line(&plan.detail, DETAIL)
        || !(1..=MAX_OPS).contains(&plan.ops.len())
    {
        return Err(reject("check plan title, detail and operation count"));
    }
    let mut ops = Vec::new();
    let mut changed = BTreeSet::new();
    let mut titles = entries.iter().map(|h| key(&h.title)).collect();
    let mut phase = 0;
    for (index, raw) in plan.ops.into_iter().enumerate() {
        let failure = |reason| Rejected {
            operation: Some(index + 1),
            ..reject(reason)
        };
        let op: Operation = serde_json::from_value(raw)
            .map_err(|_| failure("invalid operation or unsupported fields"))?;
        if op.kind.phase() < phase {
            return Err(failure("order creates, changes, then dismissals"));
        }
        phase = op.kind.phase();
        op.validate(entries, groups, &mut changed, &mut titles, now)
            .map_err(failure)?;
        ops.push(op);
    }
    Ok(Plan {
        title: plan.title,
        detail: plan.detail,
        ops,
    })
}

pub(super) fn review(
    plans: Vec<Value>,
    entries: &[Heading],
    groups: &[TaskGroup],
) -> Result<Review, Error> {
    if plans.len() > MAX_PLANS {
        return Err(Error::InvalidInput(format!(
            "provide at most {MAX_PLANS} plans"
        )));
    }
    let now = i64::try_from(nanocode_platform::unix_millis()).map_err(|_| Error::InvalidRecord)?;
    let mut result = Review {
        review_only: true,
        plans: vec![],
        rejected: vec![],
    };
    let mut seen = BTreeSet::new();
    for (i, input) in plans.into_iter().enumerate() {
        match validate(input, entries, groups, now, i + 1) {
            Ok(plan) => {
                let mut intent = plan.ops.clone();
                for op in &mut intent {
                    op.tasks.sort();
                    op.title = op.title.as_deref().map(key);
                }
                intent.sort();
                if seen.insert(intent) {
                    result.plans.push(plan)
                } else {
                    result.rejected.push(Rejected {
                        plan: i + 1,
                        operation: None,
                        reason: "duplicate plan",
                    })
                }
            }
            Err(rejection) => result.rejected.push(rejection),
        }
    }
    Ok(result)
}
