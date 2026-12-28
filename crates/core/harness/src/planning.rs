//! Per-person planning: goals and the plan each day starts with.

use crate::{Error, Scope};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, num::NonZeroUsize, sync::Arc};

pub const MAX_TEXT: usize = 500;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub title: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Focus {
    /// The day's One Thing, with where it came from (a suggestion ID or "typed").
    OneThing { text: String, source: String },
    /// The person chose to take a light day.
    Light {},
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayPlan {
    pub focus: Focus,
    /// Today's other priorities, besides the One Thing.
    pub priorities: Vec<String>,
    pub committed_at_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Suppression {
    Snoozed { reason: String, until_ms: i64 },
    Dismissed { reason: String },
}

impl Suppression {
    pub fn active(&self, now_ms: i64) -> bool {
        match self {
            Self::Snoozed { until_ms, .. } => now_ms < *until_ms,
            Self::Dismissed { .. } => true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planning {
    pub format: u32,
    pub revision: u64,
    pub goals: Vec<Goal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub suppressed: BTreeMap<crate::ProjectId, BTreeMap<String, Suppression>>,
    /// Keyed by the person's local date, `YYYY-MM-DD`.
    pub days: BTreeMap<String, DayPlan>,
}

impl Default for Planning {
    fn default() -> Self {
        Self {
            format: 1,
            revision: 0,
            goals: vec![],
            suppressed: BTreeMap::new(),
            days: BTreeMap::new(),
        }
    }
}

impl Planning {
    pub fn validate(&self) -> Result<(), Error> {
        if self.format != 1 {
            return Err(Error::InvalidRecord);
        }
        for entries in self.suppressed.values() {
            for (id, decision) in entries {
                text(id)?;
                match decision {
                    Suppression::Snoozed { until_ms, .. } if *until_ms <= 0 => {
                        return Err(Error::InvalidRecord);
                    }
                    Suppression::Snoozed { reason, .. } | Suppression::Dismissed { reason } => {
                        text(reason)?
                    }
                }
            }
        }
        for goal in &self.goals {
            text(&goal.title)?;
            if goal.created_at_ms < 0 {
                return Err(Error::InvalidRecord);
            }
        }
        for (date, day) in &self.days {
            valid_date(date)?;
            if day.committed_at_ms < 0 {
                return Err(Error::InvalidRecord);
            }
            if let Focus::OneThing {
                text: value,
                source,
            } = &day.focus
            {
                text(source)?;
                text(value)?;
            }
            if day.priorities.len() > 3 {
                return Err(Error::InvalidInput(
                    "a day has at most 3 other priorities".into(),
                ));
            }
            for priority in &day.priorities {
                text(priority)?;
            }
        }
        Ok(())
    }
}

pub fn text(value: &str) -> Result<(), Error> {
    if value.trim().is_empty() || value.len() > MAX_TEXT {
        return Err(Error::InvalidInput(format!(
            "planning text must be 1 to {MAX_TEXT} bytes"
        )));
    }
    Ok(())
}

pub fn valid_date(date: &str) -> Result<(), Error> {
    let bytes = date.as_bytes();
    let shaped = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
    let month = date.get(5..7).and_then(|m| m.parse::<u8>().ok());
    let day = date.get(8..10).and_then(|d| d.parse::<u8>().ok());
    let year = date
        .get(..4)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        Some(2) if leap => 29,
        Some(2) => 28,
        Some(4 | 6 | 9 | 11) => 30,
        Some(1 | 3 | 5 | 7 | 8 | 10 | 12) => 31,
        _ => 0,
    };
    if !shaped || year == 0 || !day.is_some_and(|day| day > 0 && day <= days) {
        return Err(Error::InvalidInput("date must be YYYY-MM-DD".into()));
    }
    Ok(())
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS planning (person TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL)";
const READ: &str = "SELECT record FROM planning WHERE person = $1";
const SAVE: &str = "WITH args(person,base,revision,record) AS (VALUES ($1,$2,$3,$4)) INSERT INTO planning (person,revision,record) SELECT person,revision,record FROM args WHERE (base = '0' AND NOT EXISTS (SELECT 1 FROM planning p WHERE p.person = args.person)) OR EXISTS (SELECT 1 FROM planning p WHERE p.person = args.person AND p.revision = args.base) ON CONFLICT(person) DO UPDATE SET revision = excluded.revision, record = excluded.record WHERE planning.revision = (SELECT base FROM args) RETURNING revision";

/// One person's planning record, across all their projects.
#[derive(Clone)]
pub struct PlanningStore {
    sql: Arc<dyn Sql + Send + Sync>,
    person: String,
    scope: Scope,
    max_bytes: NonZeroUsize,
}

impl PlanningStore {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: &Scope,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        if !scope.is_member() {
            return Err(Error::InvalidInput(
                "planning requires a person, not a shared space".into(),
            ));
        }
        sql.run(
            SqlAccess::Schema,
            "planning.schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self {
            sql,
            scope: scope.clone(),
            person: format!(
                "{}/{}",
                scope.organization().as_str(),
                scope.principal().as_str()
            ),
            max_bytes,
        })
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub async fn load(&self) -> Result<Planning, Error> {
        let person = self.person.as_str();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "planning.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&person],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(Planning::default());
        };
        let encoded = row
            .first()
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let state: Planning = serde_json::from_str(encoded)?;
        state.validate()?;
        Ok(state)
    }

    /// Saves `state` if it is still based on the stored revision, and returns it with the next revision.
    pub async fn save(&self, state: &Planning) -> Result<Planning, Error> {
        let mut updated = state.clone();
        updated.validate()?;
        updated.revision = state.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        let encoded = serde_json::to_string(&updated)?;
        if encoded.len() > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: encoded.len(),
                allowed: self.max_bytes.get(),
            });
        }
        let person = self.person.as_str();
        let base = state.revision.to_string();
        let revision = updated.revision.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Write,
                "planning.save",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![&person, &base, &revision, &encoded],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::RevisionConflict);
        }
        Ok(updated)
    }
}
