pub mod recurrence;
use super::*;
use jiff::{
    Timestamp,
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone, TimeZoneDatabase},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_member_clock (
    scope TEXT PRIMARY KEY, revision TEXT NOT NULL, zone TEXT)";
const READ: &str = "SELECT revision,zone FROM org_member_clock WHERE scope=$1";
const SAVE: &str = "INSERT INTO org_member_clock (scope,revision,zone)
    SELECT $1,$2,NULLIF($3,'') WHERE $4='0' OR EXISTS
    (SELECT 1 FROM org_member_clock WHERE scope=$1 AND revision=$4)
    ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision,zone=excluded.zone
    WHERE org_member_clock.revision=$4 RETURNING revision";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Read {},
    Confirm { revision: u64, zone: String },
    Clear { revision: u64 },
    Resolve { revision: u64, local: String },
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    revision: u64,
    zone: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Observation {
    Confirmed {
        revision: u64,
        zone: String,
        weekday: String,
        local: String,
        utc_offset_seconds: i32,
    },
    Cleared {
        revision: u64,
    },
}

fn zone(name: &str) -> Result<TimeZone, Error> {
    let invalid = || Error::InvalidInput("confirm UTC or a named IANA time zone".into());
    if !name.contains('/') && name != "UTC" {
        return Err(invalid());
    }
    let zone = TimeZoneDatabase::bundled()
        .get(name)
        .map_err(|_| invalid())?;
    if zone.iana_name() != Some(name) {
        return Err(invalid());
    }
    Ok(zone)
}

impl Profile {
    fn observe(self, observed_at_ms: i64) -> Result<Option<Observation>, Error> {
        let Some(name) = self.zone else {
            return Ok((self.revision > 0).then_some(Observation::Cleared {
                revision: self.revision,
            }));
        };
        let zone = zone(&name)?;
        let at = Timestamp::from_millisecond(observed_at_ms)
            .map_err(|_| Error::InvalidInput("observation outside calendar range".into()))?;
        let local = zone.to_datetime(at);
        Ok(Some(Observation::Confirmed {
            revision: self.revision,
            zone: name,
            weekday: local.strftime("%A").to_string(),
            local: local.to_string(),
            utc_offset_seconds: zone.to_offset(at).seconds(),
        }))
    }

    fn resolve(&self, local: &str) -> Result<Value, Error> {
        let name = self.zone.as_ref().ok_or(Error::NotFound)?;
        let invalid = || Error::InvalidInput("expected local YYYY-MM-DDTHH:MM:SS".into());
        let date = DateTime::strptime("%FT%T", local).map_err(|_| invalid())?;
        if date.to_string() != local {
            return Err(invalid());
        }
        let time = zone(name)?.to_ambiguous_timestamp(date);
        let result = match time.offset() {
            AmbiguousOffset::Unambiguous { .. } => {
                let at = time.unambiguous().map_err(|_| invalid())?;
                json!({"status":"resolved","at_ms":at.as_millisecond()})
            }
            AmbiguousOffset::Gap { .. } => json!({"status":"nonexistent"}),
            AmbiguousOffset::Fold { .. } => {
                let early = time.earlier().map_err(|_| invalid())?;
                let late = time.later().map_err(|_| invalid())?;
                json!({"status":"ambiguous","earlier_ms":early.as_millisecond(),"later_ms":late.as_millisecond()})
            }
        };
        Ok(json!({"revision":self.revision,"zone":name,"local":local,"result":result}))
    }
}

async fn read(sql: &dyn Sql, scope: &Scope) -> Result<Profile, Error> {
    if scope.principal().as_str().starts_with("space:") {
        return Ok(Profile::default());
    }
    let key = serde_json::to_string(scope)?;
    let rows = sql
        .run(
            SqlAccess::Read,
            "clock.read",
            &[SqlStatement {
                sql: READ,
                params: vec![&key],
            }],
        )
        .await?;
    let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
        return Ok(Profile::default());
    };
    let [Some(revision), name] = row.as_slice() else {
        return Err(Error::InvalidRecord);
    };
    let revision = revision.parse::<u64>().map_err(|_| Error::InvalidRecord)?;
    if revision == 0 || name.as_deref().is_some_and(|s| zone(s).is_err()) {
        return Err(Error::InvalidRecord);
    }
    Ok(Profile {
        revision,
        zone: name.clone(),
    })
}

impl RecordStore {
    pub async fn member_clock(&self, command: Command) -> Result<Value, Error> {
        if self.scope.principal().as_str().starts_with("space:") {
            return Err(Error::AccessDenied);
        }
        let (expected, name) = match command {
            Command::Read {} => {
                return Ok(serde_json::to_value(read(&*self.sql, &self.scope).await?)?);
            }
            Command::Resolve { revision, local } => {
                let profile = read(&*self.sql, &self.scope).await?;
                if profile.revision != revision {
                    return Err(Error::RevisionConflict);
                }
                return profile.resolve(&local);
            }
            Command::Confirm {
                revision,
                zone: name,
            } => {
                zone(&name)?;
                (revision, Some(name))
            }
            Command::Clear { revision } => (revision, None),
        };
        let revision = increment(expected)?;
        let key = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Write,
                "clock.save",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![
                        &key,
                        &revision.to_string(),
                        name.as_deref().unwrap_or(""),
                        &expected.to_string(),
                    ],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::RevisionConflict);
        }
        Ok(serde_json::to_value(Profile {
            revision,
            zone: name,
        })?)
    }

    pub(crate) async fn observe_clock(
        &self,
        scope: &Scope,
        at_ms: i64,
    ) -> Result<Option<Observation>, Error> {
        if *scope != self.scope {
            return Err(Error::AccessDenied);
        }
        read(&*self.sql, scope).await?.observe(at_ms)
    }
}

pub async fn review_context(
    sql: &dyn Sql,
    scope: &Scope,
    context: &mut Value,
) -> Result<(), Error> {
    let profile = read(sql, scope).await?;
    if profile.revision != 0 {
        context["member_clock"] = serde_json::to_value(profile)?;
    }
    Ok(())
}

pub fn observe_review(prompt: &mut Value, at_ms: i64) -> Result<(), Error> {
    let work = prompt["current_work"]
        .as_object_mut()
        .ok_or(Error::InvalidRecord)?;
    if let Some(value) = work.remove("member_clock") {
        let profile: Profile = serde_json::from_value(value)?;
        prompt["observed_at_local"] = serde_json::to_value(profile.observe(at_ms)?)?;
    }
    Ok(())
}
