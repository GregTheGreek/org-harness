use super::*;
use crate::{
    SessionBinding,
    tasks::{ReadbackRoute, ReplyObservation, ReplyWait},
};
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_private_reply (
    scope TEXT NOT NULL,id TEXT NOT NULL,session TEXT NOT NULL,account TEXT NOT NULL,
    record TEXT NOT NULL,due TEXT NOT NULL,event TEXT NOT NULL,request TEXT,
    PRIMARY KEY(scope,id))";

const SAVE: &str = "INSERT INTO org_private_reply(scope,id,session,account,record,due,event)
    SELECT $1,$2,$3,$4,$5,$6,$7 WHERE EXISTS (SELECT 1 FROM org_actions
        WHERE scope=$1 AND id=$2 AND revision=$8)
    AND ($9='' OR EXISTS (SELECT 1 FROM org_private_reply
        WHERE scope=$1 AND id=$2 AND record=$9))
    ON CONFLICT(scope,id) DO UPDATE SET record=excluded.record,due=excluded.due,event=excluded.event
    WHERE org_private_reply.record=$9 AND org_private_reply.request IS NULL RETURNING id";

const NEXT: &str = "SELECT id,due FROM org_private_reply WHERE scope=$1 AND session=$2
    AND account=$3 AND due<>'' ORDER BY length(due),due,id LIMIT 1";
const PENDING: &str = "SELECT id FROM org_private_reply WHERE scope=$1 AND session=$2
    AND account=$3 AND request IS NULL AND event<>'' LIMIT 1";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WatchControl {
    Read {
        action: ActionId,
    },
    Arm {
        action: ActionId,
        revision: u64,
        verified_revision: u64,
        expires_at_ms: i64,
    },
    Cancel {
        action: ActionId,
        revision: u64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WatchStep {
    Member { command: WatchControl },
    Observe { observation: Box<ReplyObservation> },
    Poll {},
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Phase {
    Waiting,
    Cancelled,
    Withdrawn,
    ReplyReceived { digest: String, received_at_ms: i64 },
    ReplyExpired,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Watch {
    revision: u64,
    wait: ReplyWait,
    phase: Phase,
}

impl Watch {
    fn status(&self) -> &'static str {
        match self.phase {
            Phase::Waiting => "waiting",
            Phase::Cancelled => "cancelled",
            Phase::Withdrawn => "withdrawn",
            Phase::ReplyExpired => "reply_expired",
            Phase::ReplyReceived { .. } => "reply_received",
        }
    }

    fn advance(&mut self, phase: Phase) -> Result<(), Error> {
        if !matches!(self.phase, Phase::Waiting) {
            return Err(Error::RevisionConflict);
        }
        self.phase = phase;
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::RevisionConflict)?;
        Ok(())
    }

    fn view(&self, duplicate: bool) -> Value {
        json!({"status":self.status(),"revision":self.revision,"action":self.wait.action,
               "verified_revision":self.wait.verified_revision,"armed_at_ms":self.wait.armed_at_ms,
               "expires_at_ms":self.wait.expires_at_ms,"duplicate":duplicate})
    }

    fn observe(&mut self, observation: &ReplyObservation, now: i64) -> Result<bool, Error> {
        let digest = self.wait.matching_reply(observation)?;
        if let Phase::ReplyReceived {
            digest: old,
            received_at_ms,
        } = &self.phase
            && old == &digest
            && *received_at_ms == observation.received_at_ms
            && observation.revision.checked_add(1) == Some(self.revision)
        {
            return Ok(true);
        }
        if self.revision != observation.revision || now >= self.wait.expires_at_ms {
            return Err(Error::RevisionConflict);
        }
        self.advance(Phase::ReplyReceived {
            digest,
            received_at_ms: observation.received_at_ms,
        })?;
        Ok(false)
    }
}

impl ScopedActions {
    async fn load_watch(&self, id: &ActionId) -> Result<Option<Watch>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "reply.watch",
                &[SqlStatement {
                    sql: "SELECT record FROM org_private_reply WHERE scope=$1 AND id=$2",
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(None);
        };
        let watch: Watch = serde_json::from_str(
            row.first()
                .and_then(Option::as_deref)
                .ok_or(Error::InvalidRecord)?,
        )?;
        watch.wait.validate()?;
        if watch.revision == 0 || &watch.wait.action != id {
            return Err(Error::InvalidRecord);
        }
        Ok(Some(watch))
    }

    pub(super) async fn check_watch_event(&self, event: &ActionEvent) -> Result<(), Error> {
        let watch = self
            .load_watch(&event.action)
            .await?
            .ok_or(Error::BindingConflict)?;
        if watch.status() != event.status || watch.wait.verified_revision != event.revision {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }

    async fn save_watch(
        &self,
        binding: &SessionBinding,
        before: &str,
        watch: &Watch,
    ) -> Result<(), Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let after = serde_json::to_string(watch)?;
        let due = if matches!(watch.phase, Phase::Waiting) {
            watch.wait.expires_at_ms.to_string()
        } else {
            String::new()
        };
        let event = if matches!(
            watch.phase,
            Phase::ReplyReceived { .. } | Phase::ReplyExpired
        ) {
            serde_json::to_string(&ActionEvent {
                action: watch.wait.action.clone(),
                revision: watch.wait.verified_revision,
                session: binding.session().clone(),
                task: binding.context().task().clone(),
                status: watch.status().into(),
            })?
        } else {
            String::new()
        };
        let revision = watch.wait.verified_revision.to_string();
        let rows = self
            .store
            .sql
            .transaction(
                "reply.commit",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![
                        &scope,
                        watch.wait.action.as_str(),
                        binding.session().as_str(),
                        binding.context().read_account().as_str(),
                        &after,
                        &due,
                        &event,
                        &revision,
                        before,
                    ],
                }],
            )
            .await?;
        if rows.first().ok_or(Error::InvalidRecord)?.len() != 1 {
            return Err(Error::RevisionConflict);
        }
        Ok(())
    }

    async fn poll_watch(
        &self,
        binding: &SessionBinding,
        route: Option<&ReadbackRoute>,
        now: i64,
    ) -> Result<Value, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let params = vec![
            scope.as_str(),
            binding.session().as_str(),
            binding.context().read_account().as_str(),
        ];
        let statements = [
            SqlStatement {
                sql: NEXT,
                params: params.clone(),
            },
            SqlStatement {
                sql: PENDING,
                params,
            },
        ];
        let read = async || {
            let rows = self
                .store
                .sql
                .run(SqlAccess::Read, "reply.due", &statements)
                .await?;
            let [due, pending] = rows.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            let next = due
                .first()
                .map(|row| {
                    let [Some(id), Some(at)] = row.as_slice() else {
                        return Err(Error::InvalidRecord);
                    };
                    Ok((
                        ActionId::new(id)?,
                        at.parse::<i64>().map_err(|_| Error::InvalidRecord)?,
                    ))
                })
                .transpose()?;
            Ok((next, !pending.is_empty()))
        };
        let (mut next, mut pending) = read().await?;
        if let Some((id, at)) = &next
            && *at <= now
        {
            let mut watch = self.load_watch(id).await?.ok_or(Error::InvalidRecord)?;
            if watch.wait.expires_at_ms != *at {
                return Err(Error::RevisionConflict);
            }
            let before = serde_json::to_string(&watch)?;
            watch.advance(
                if route.is_some_and(|r| {
                    r.matches(binding) && r.connection_revision == watch.wait.connection_revision
                }) {
                    Phase::ReplyExpired
                } else {
                    Phase::Withdrawn
                },
            )?;
            self.save_watch(binding, &before, &watch).await?;
            (next, pending) = read().await?;
        }
        Ok(json!({"due_ms":next.map(|(_,at)|at),"pending":pending}))
    }

    pub async fn conversation_watch(
        &self,
        binding: &SessionBinding,
        route: Option<&ReadbackRoute>,
        step: WatchStep,
        now: i64,
    ) -> Result<Value, Error> {
        binding.authorize(&self.scope)?;
        if binding.context().task().as_str() != binding.session().as_str()
            || self.scope.principal().as_str().starts_with("space:")
            || now < 0
        {
            return Err(Error::AccessDenied);
        }
        let id = match &step {
            WatchStep::Member { command } => match command {
                WatchControl::Read { action }
                | WatchControl::Cancel { action, .. }
                | WatchControl::Arm { action, .. } => action,
            },
            WatchStep::Observe { observation } => &observation.action,
            WatchStep::Poll {} => return self.poll_watch(binding, route, now).await,
        };
        let sent = self.read(id).await?;
        let ActionState::Verified { dispatch, .. } = &sent.state else {
            return Err(Error::RevisionConflict);
        };
        if &sent.origin != binding.session()
            || &sent.task != binding.context().task()
            || &sent.message.account != binding.context().read_account()
            || &dispatch.review.actor != self.scope.principal()
        {
            return Err(Error::AccessDenied);
        }
        let prev = self.load_watch(id).await?;
        let before = prev
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?
            .unwrap_or_default();
        let current = prev.as_ref().map_or(0, |w| w.revision);
        let active = || {
            route
                .filter(|r| {
                    r.matches(binding)
                        && r.connection_revision == dispatch.review.connection_revision
                })
                .ok_or(Error::AccessDenied)
        };
        let updated = match step {
            WatchStep::Member {
                command: WatchControl::Read { .. },
            } => {
                return Ok(prev.map_or_else(
                    || json!({"status":"absent","revision":0,"action":id}),
                    |w| w.view(false),
                ));
            }
            WatchStep::Member {
                command:
                    WatchControl::Arm {
                        action: _,
                        revision,
                        verified_revision,
                        expires_at_ms,
                    },
            } => {
                active()?;
                if current != revision
                    || prev.is_some_and(|w| !matches!(w.phase, Phase::Cancelled | Phase::Withdrawn))
                {
                    return Err(Error::RevisionConflict);
                }
                let wait = ReplyWait::arm(&sent, verified_revision, now, expires_at_ms)?;
                Watch {
                    revision: revision.checked_add(1).ok_or(Error::RevisionConflict)?,
                    wait,
                    phase: Phase::Waiting,
                }
            }
            WatchStep::Member {
                command: WatchControl::Cancel { revision, .. },
            } => {
                let mut watch = prev.ok_or(Error::NotFound)?;
                if current != revision || now >= watch.wait.expires_at_ms {
                    return Err(Error::RevisionConflict);
                }
                watch.advance(Phase::Cancelled)?;
                watch
            }
            WatchStep::Observe { observation } => {
                observation.check_route(binding, active()?, now)?;
                let mut watch = prev.ok_or(Error::NotFound)?;
                if watch.observe(&observation, now)? {
                    return Ok(watch.view(true));
                }
                watch
            }
            WatchStep::Poll {} => return Err(Error::InvalidRecord),
        };
        self.save_watch(binding, &before, &updated).await?;
        Ok(updated.view(false))
    }
}
