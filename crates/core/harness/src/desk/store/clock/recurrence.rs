use super::*;
use jiff::civil::Date;
use std::collections::BTreeSet;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    revision: u64,
    zone: String,
    cron: String,
    fold: Fold,
    gap: Gap,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Fold {
    Earlier,
    Later,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Gap {
    Skip,
}

pub struct Calendar {
    zone: TimeZone,
    fold: Fold,
    minutes: BTreeSet<i8>,
    hours: BTreeSet<i8>,
    days: BTreeSet<i8>,
    months: BTreeSet<i8>,
    weekdays: BTreeSet<i8>,
}

fn invalid() -> Error {
    Error::InvalidInput(
        "use a numeric five-field schedule with a possible date and either day of month or weekday"
            .into(),
    )
}

fn field(input: &str, low: i8, high: i8) -> Result<BTreeSet<i8>, Error> {
    let number = |s: &str| {
        s.parse::<i8>()
            .ok()
            .filter(|n| (low..=high).contains(n) && s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(invalid)
    };
    let mut values = BTreeSet::new();
    for item in input.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) if range == "*" || range.contains('-') => {
                if !step.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(invalid());
                }
                let n = step
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= (high - low + 1) as usize)
                    .ok_or_else(invalid)?;
                (range, n)
            }
            Some(_) => return Err(invalid()),
            None => (item, 1),
        };
        let (start, end) = match range.split_once('-') {
            Some((start, end)) => (number(start)?, number(end)?),
            None if range == "*" => (low, high),
            None => (number(range)?, number(range)?),
        };
        if start > end {
            return Err(invalid());
        }
        values.extend((start..=end).step_by(step));
    }
    Ok(values)
}

impl Schedule {
    pub async fn proposed(sql: &dyn Sql, scope: &Scope, cron: String) -> Result<Self, Error> {
        let profile = read(sql, scope).await?;
        Ok(Self {
            revision: profile.revision,
            zone: profile.zone.ok_or_else(invalid)?,
            cron,
            fold: Fold::Earlier,
            gap: Gap::Skip,
        })
    }

    pub async fn confirmed(&self, sql: &dyn Sql, scope: &Scope) -> Result<Calendar, Error> {
        let profile = read(sql, scope).await?;
        if profile.revision != self.revision || profile.zone.as_ref() != Some(&self.zone) {
            return Err(Error::RevisionConflict);
        }
        let fields = self.cron.split_ascii_whitespace().collect::<Vec<_>>();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(invalid());
        };
        if *day != "*" && *weekday != "*" {
            return Err(invalid());
        }
        let months = field(month, 1, 12)?;
        let days = field(day, 1, 31)?;
        let possible = months.iter().any(|month| {
            Date::new(2000, *month, 1).is_ok_and(|d| days.iter().any(|v| *v <= d.days_in_month()))
        });
        if !possible {
            return Err(invalid());
        }
        Ok(Calendar {
            zone: zone(&self.zone)?,
            fold: self.fold,
            months,
            days,
            minutes: field(minute, 0, 59)?,
            hours: field(hour, 0, 23)?,
            weekdays: field(weekday, 0, 7)?.into_iter().map(|d| d % 7).collect(),
        })
    }
}

impl Calendar {
    fn occurrence(&self, at: i64, next: bool) -> Result<i64, Error> {
        let bound = Timestamp::from_millisecond(at).map_err(|_| invalid())?;
        let mut date = self.zone.to_datetime(bound).date();
        loop {
            if self.months.contains(&date.month())
                && self.days.contains(&date.day())
                && self
                    .weekdays
                    .contains(&date.weekday().to_sunday_zero_offset())
            {
                let mut selected = None;
                for hour in &self.hours {
                    for minute in &self.minutes {
                        let time = self
                            .zone
                            .to_ambiguous_timestamp(date.at(*hour, *minute, 0, 0));
                        let instant = match time.offset() {
                            AmbiguousOffset::Unambiguous { .. } => time.unambiguous(),
                            AmbiguousOffset::Gap { .. } => continue,
                            AmbiguousOffset::Fold { .. } => match self.fold {
                                Fold::Earlier => time.earlier(),
                                Fold::Later => time.later(),
                            },
                        }
                        .map_err(|_| invalid())?;
                        if next && instant > bound {
                            return Ok(instant.as_millisecond());
                        }
                        if !next && instant <= bound {
                            selected = Some(instant.as_millisecond());
                        }
                    }
                }
                if let Some(at) = selected {
                    return Ok(at);
                }
            }
            date = if next {
                date.tomorrow()
            } else {
                date.yesterday()
            }
            .map_err(|_| invalid())?;
        }
    }

    pub fn local(&self, at_ms: i64) -> Result<String, Error> {
        let at = Timestamp::from_millisecond(at_ms).map_err(|_| invalid())?;
        Ok(at.to_zoned(self.zone.clone()).to_string())
    }

    pub fn latest(&self, now: i64) -> Result<i64, Error> {
        self.occurrence(now, false)
    }
    pub fn after(&self, at: i64) -> Result<i64, Error> {
        self.occurrence(at, true)
    }
    pub fn preview(&self, now: i64) -> Result<[i64; 3], Error> {
        let start = now
            .div_euclid(60_000)
            .checked_mul(60_000)
            .and_then(|ms| ms.checked_sub(1))
            .ok_or(Error::InvalidRecord)?;
        let first = self.after(start)?;
        let second = self.after(first)?;
        Ok([first, second, self.after(second)?])
    }
}
