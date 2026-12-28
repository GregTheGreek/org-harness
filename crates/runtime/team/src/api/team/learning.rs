mod feed;
pub mod observation;
mod review;
use super::{
    source::{self, Host, digest},
    *,
};
use remorse_runtime::{
    catalog::{Account, Catalog, CatalogPin, CatalogRecord, Guide, Health},
    evidence::feeds,
    evidence::github::{Sample, Source, Sweep},
    memory::{
        Audience,
        hosted::publication::{self, ReviewedCopy},
    },
    procedures::Procedure,
};
use review::Review;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Read,
    Start {
        revision: u64,
        pin: CatalogPin,
        account: AccountId,
        configuration: Revision,
        policy: Policy,
    },
    Discard {
        revision: u64,
    },
    EditMemory {
        revision: u64,
        copy: Box<ReviewedCopy>,
    },
    ApproveMemory {
        revision: u64,
    },
    EditObservation {
        revision: u64,
        index: u32,
        copy: Box<ReviewedCopy>,
    },
    ApproveObservation {
        revision: u64,
        index: u32,
    },
    EditGuide {
        revision: u64,
        copy: Guide,
        select: bool,
    },
    ApproveGuide {
        revision: u64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Sample {
        account: AccountId,
        configuration: Revision,
        command: Box<Command>,
    },
    Control {
        control: Control,
    },
    Check {
        attempt: SessionId,
    },
    Page {
        attempt: SessionId,
        status: u16,
        body: String,
    },
    FeedPage {
        attempt: SessionId,
        status: u16,
        body: String,
    },
    Dispatch {
        attempt: SessionId,
        bytes: NonZeroU32,
    },
    Finish {
        attempt: SessionId,
        report: Value,
        titles: Vec<String>,
    },
    Fail {
        attempt: SessionId,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<Provider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retain_private_session: Option<bool>,
    items: NonZeroU32,
    request_bytes: NonZeroU32,
    timeout_ms: NonZeroU32,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    revision: u64,
    #[serde(flatten)]
    phase: Phase,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Phase {
    #[default]
    Idle,
    Running {
        run: Box<Run>,
        stage: Stage,
    },
    Review {
        review: Box<Review>,
    },
    Quiet {
        at_ms: i64,
        sampled: usize,
        total: usize,
    },
    Incomplete {
        attempt: SessionId,
        reason: String,
        reserved: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Run {
    attempt: SessionId,
    grant: Grant,
    deadline_ms: i64,
    policy: Policy,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Provider {
    Feed,
}

#[derive(Serialize, Deserialize)]
struct Grant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<Provider>,
    account: AccountId,
    configuration: Revision,
    pin: CatalogPin,
    route: String,
    epoch: u64,
    membership: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
enum Stage {
    Reading,
    Ready { sample: Coverage },
    Reserved { sample: Coverage },
}

#[derive(Serialize, Deserialize)]
struct Coverage {
    account: AccountId,
    configuration: Revision,
    at_ms: i64,
    total: usize,
    #[serde(flatten)]
    references: References,
    title_digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum References {
    Assignments {
        issues: BTreeMap<String, Vec<String>>,
    },
    Feed {
        records: BTreeMap<String, Vec<String>>,
    },
}

impl References {
    fn entries(&self) -> &BTreeMap<String, Vec<String>> {
        match self {
            Self::Assignments { issues } => issues,
            Self::Feed { records } => records,
        }
    }
}

impl Coverage {
    fn quiet(self) -> Phase {
        Phase::Quiet {
            at_ms: self.at_ms,
            sampled: self.references.entries().len(),
            total: self.total,
        }
    }
}

type Access<'a> = Connection<&'a Source>;
type Reader<'a> = Connection<Route<'a>>;

enum Route<'a> {
    Issues(&'a Source),
    Feed(&'a str),
}

struct Connection<S> {
    source: S,
    record: CatalogRecord,
    epoch: u64,
    membership: u64,
}

impl Reader<'_> {
    fn account(&self, id: &AccountId, configuration: &Revision) -> Result<&Account> {
        self.record
            .catalog
            .accounts
            .iter()
            .find(|account| {
                &account.id == id
                    && &account.configuration == configuration
                    && account.health == Health::Available
            })
            .ok_or_else(|| Error::AccessDenied.into())
    }

    fn route(&self, id: &AccountId, configuration: &Revision) -> Result<String> {
        match self.source {
            Route::Issues(source)
                if id == source.account() && configuration == source.configuration() =>
            {
                digest(source)
            }
            Route::Feed(reader) => {
                digest(&(reader, &self.record.scope, self.account(id, configuration)?))
            }
            _ => Err(Error::AccessDenied.into()),
        }
    }
}

impl Grant {
    fn check(&self, access: &Reader<'_>) -> Result<()> {
        if self.membership != access.membership
            || self.epoch != access.epoch
            || self.pin != access.record.pin()?
            || self.route != access.route(&self.account, &self.configuration)?
        {
            return Err(Error::AccessDenied.into());
        }
        Ok(())
    }
}

impl State {
    fn check(&self, revision: u64) -> Result<()> {
        if revision != self.revision {
            return Err(Error::RevisionConflict.into());
        }
        Ok(())
    }

    fn stop(&mut self, reason: &str) -> Result<()> {
        let Phase::Running { run, stage } = &self.phase else {
            return Err(Error::RevisionConflict.into());
        };
        self.phase = Phase::Incomplete {
            attempt: run.attempt.clone(),
            reason: reason.into(),
            reserved: matches!(stage, Stage::Reserved { .. }),
        };
        Ok(())
    }

    fn reply(&self, work: Option<Value>) -> Result<Value> {
        let mut value = serde_json::to_value(self)?;
        value["work"] = json!(work);
        Ok(value)
    }

    fn begin(
        &mut self,
        now: i64,
        grant: Grant,
        policy: Policy,
        access: &Reader<'_>,
    ) -> Result<Value> {
        grant.check(access)?;
        let attempt = SessionId::new(nanocode_platform::uuid_v7().to_string())?;
        let deadline_ms = now
            .checked_add(i64::from(policy.timeout_ms.get()))
            .ok_or(Error::InvalidRecord)?;
        let mut work = json!({"kind":"read","attempt":attempt,"deadline_ms":deadline_ms});
        work["query"] = match access.source {
            Route::Issues(source) => source.sample_query(policy.items)?,
            Route::Feed(_) => {
                work["provider"] = json!("feed");
                feeds::Sweep::default().query(
                    &access.record.scope,
                    access.account(&grant.account, &grant.configuration)?,
                    policy.items,
                )?
            }
        };
        let run = Box::new(Run {
            grant,
            attempt,
            deadline_ms,
            policy,
        });
        self.phase = Phase::Running {
            run,
            stage: Stage::Reading,
        };
        Ok(work)
    }

    fn advance(
        &mut self,
        now: i64,
        access: &Reader<'_>,
        command: Command,
    ) -> Result<Option<Value>> {
        let Phase::Running { run, stage } = std::mem::take(&mut self.phase) else {
            return Err(Error::RevisionConflict.into());
        };
        match (command, stage) {
            (Command::Page { status, body, .. }, Stage::Reading) => {
                let Route::Issues(source) = access.source else {
                    return Err(Error::AccessDenied.into());
                };
                let read = Sweep::default().read(
                    source,
                    &access.record,
                    run.attempt.clone(),
                    run.policy.items,
                )?;
                let Sample {
                    records,
                    titles,
                    total,
                } = match read.sample(status, &body, now) {
                    Ok(page) => page,
                    Err(_) => {
                        self.phase = Phase::Incomplete {
                            attempt: run.attempt,
                            reason: "unavailable_or_inconsistent_source".into(),
                            reserved: false,
                        };
                        return Ok(None);
                    }
                };
                let sample = Coverage {
                    account: run.grant.account.clone(),
                    configuration: run.grant.configuration.clone(),
                    at_ms: now,
                    total,
                    references: References::Assignments {
                        issues: records
                            .iter()
                            .map(|r| (r.id.clone(), r.provenance.clone()))
                            .collect(),
                    },
                    title_digest: digest(&titles)?,
                };
                if records.len() < 2 {
                    self.phase = sample.quiet();
                    return Ok(None);
                }
                let work =
                    review::inference(&run, &records, titles, total, &access.record.catalog)?;
                self.phase = Phase::Running {
                    run,
                    stage: Stage::Ready { sample },
                };
                return Ok(Some(work));
            }
            (Command::FeedPage { status, body, .. }, Stage::Reading) => {
                let Route::Feed(_) = access.source else {
                    return Err(Error::AccessDenied.into());
                };
                match feed::prepare(&run, access, status, &body, now) {
                    Ok((sample, Some(work))) => {
                        self.phase = Phase::Running {
                            run,
                            stage: Stage::Ready { sample },
                        };
                        return Ok(Some(work));
                    }
                    Ok((sample, None)) => self.phase = sample.quiet(),
                    Err(_) => {
                        self.phase = Phase::Incomplete {
                            attempt: run.attempt,
                            reason: "unavailable_or_inconsistent_source".into(),
                            reserved: false,
                        }
                    }
                }
            }
            (Command::Dispatch { bytes, .. }, Stage::Ready { sample })
                if bytes <= run.policy.request_bytes =>
            {
                self.phase = Phase::Running {
                    run,
                    stage: Stage::Reserved { sample },
                };
            }

            (Command::Finish { report, titles, .. }, Stage::Reserved { sample }) => {
                if report["request_id"] != json!(run.attempt)
                    || report["status"] != "completed"
                    || digest(&titles)? != sample.title_digest
                {
                    return Err(Error::RevisionConflict.into());
                }
                let text = report["ok"]["message"]
                    .as_str()
                    .ok_or(Error::InvalidRecord)?;
                self.phase = match review::decide(text, &titles, &sample)? {
                    None => sample.quiet(),
                    Some(proposal) => Phase::Review {
                        review: Box::new(Review::new(run.grant, sample, proposal, access)?),
                    },
                };
            }
            _ => return Err(Error::RevisionConflict.into()),
        }
        Ok(None)
    }
}

impl Team {
    async fn learning_access<'a>(
        &self,
        scope: &Scope,
        host: &'a Host,
        membership: u64,
    ) -> Result<Access<'a>> {
        let (source, record, records) = self.reviewed_source(scope, host).await?;
        if !records.learning_enabled {
            return Err(Error::AccessDenied.into());
        }
        Ok(Access {
            source,
            record,
            epoch: records.learning_epoch,
            membership,
        })
    }

    async fn learning_reader<'a>(
        &self,
        scope: &Scope,
        host: &'a Host,
        membership: u64,
        provider: Option<Provider>,
    ) -> Result<Reader<'a>> {
        if provider.is_none() {
            let access = self.learning_access(scope, host, membership).await?;
            return Ok(Reader {
                source: Route::Issues(access.source),
                record: access.record,
                epoch: access.epoch,
                membership: access.membership,
            });
        }
        let (record, records) = self.reviewed_catalog(scope, host).await?;
        let reader = host
            .reader
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or(Error::AccessDenied)?;
        if !records.learning_enabled {
            return Err(Error::AccessDenied.into());
        }
        Ok(Reader {
            source: Route::Feed(reader),
            record,
            epoch: records.learning_epoch,
            membership,
        })
    }

    pub async fn connection_learning(
        &self,
        principal: &PrincipalId,
        now: i64,
        host: Host,
        command: Command,
    ) -> Result<Value> {
        if !matches!(self.admission, Admission::Hosted) {
            return Err(Error::AccessDenied.into());
        }
        let org = self.directory.load().await?;
        let scope = org.access(principal)?.scope().clone();
        #[derive(Serialize)]
        #[serde(untagged)]
        enum Key<'a> {
            Manual(&'static str, &'a Scope),
            Sample(&'static str, &'a Scope, AccountId, Revision),
        }
        let (key, command) = match command {
            Command::Sample {
                account,
                configuration,
                command,
            } => {
                if let Command::Control {
                    control:
                        Control::Start {
                            account: id,
                            configuration: version,
                            ..
                        },
                } = command.as_ref()
                    && (id != &account || version != &configuration)
                {
                    return Err(Error::AccessDenied.into());
                }
                (
                    Key::Sample("connection_sample", &scope, account, configuration),
                    *command,
                )
            }
            command => (Key::Manual("connection_learning", &scope), command),
        };
        let mut state: State = source::load(self, &key).await?;
        let mut work = None;
        if let Phase::Running { run, .. } = &state.phase
            && now >= run.deadline_ms
        {
            state.stop("expired_without_confirmation")?;
        } else {
            match command {
                Command::Control {
                    control: Control::Read,
                } => {
                    let grant = match &state.phase {
                        Phase::Running { run, .. } => Some(&run.grant),
                        Phase::Review { review } => Some(&review.grant),
                        _ => None,
                    };
                    if let Some(grant) = grant {
                        let active = self
                            .learning_reader(&scope, &host, org.revision, grant.provider)
                            .await;
                        if !active.is_ok_and(|access| grant.check(&access).is_ok()) {
                            return Ok(json!({"revision":state.revision,"status":"blocked"}));
                        }
                    }
                    return state.reply(None);
                }
                Command::Control {
                    control: Control::Discard { revision },
                } => {
                    state.check(revision)?;
                    state.phase = Phase::Idle;
                }
                Command::Control {
                    control:
                        Control::Start {
                            revision,
                            pin,
                            account,
                            configuration,
                            policy,
                        },
                } => {
                    state.check(revision)?;
                    if matches!(state.phase, Phase::Running { .. } | Phase::Review { .. }) {
                        return Err(Error::RevisionConflict.into());
                    }
                    if !matches!(
                        (policy.provider, policy.retain_private_session),
                        (None, None) | (Some(Provider::Feed), Some(true))
                    ) {
                        return Err(Error::InvalidInput(
                            "Feed learning requires consent to private session retention".into(),
                        )
                        .into());
                    }
                    if policy.timeout_ms > host.timeout_ms
                        || policy.timeout_ms.get() > i32::MAX as u32
                        || policy.request_bytes.get() as usize > self.policy.request_bytes.get()
                    {
                        return Err(Error::InvalidInput("Check learning limits".into()).into());
                    }
                    let access = self
                        .learning_reader(&scope, &host, org.revision, policy.provider)
                        .await?;
                    let grant = Grant {
                        provider: policy.provider,
                        route: access.route(&account, &configuration)?,
                        pin,
                        account,
                        configuration,
                        epoch: access.epoch,
                        membership: org.revision,
                    };
                    work = Some(state.begin(now, grant, policy, &access)?);
                }
                Command::Control { control } => {
                    let Phase::Review { review } = &mut state.phase else {
                        return Err(Error::RevisionConflict.into());
                    };
                    let access = self
                        .learning_reader(&scope, &host, org.revision, review.grant.provider)
                        .await?;
                    review.grant.check(&access)?;
                    review
                        .control(self, &scope, state.revision, access, control)
                        .await?;
                }
                other => {
                    let Phase::Running { run, .. } = &state.phase else {
                        return Err(Error::RevisionConflict.into());
                    };
                    let id = match &other {
                        Command::Check { attempt }
                        | Command::Page { attempt, .. }
                        | Command::FeedPage { attempt, .. }
                        | Command::Dispatch { attempt, .. }
                        | Command::Finish { attempt, .. }
                        | Command::Fail { attempt } => attempt,
                        _ => return Err(Error::AccessDenied.into()),
                    };
                    if id != &run.attempt {
                        return Err(Error::RevisionConflict.into());
                    }
                    if matches!(other, Command::Fail { .. }) {
                        state.stop("unconfirmed_attempt")?;
                    } else {
                        let access = self
                            .learning_reader(&scope, &host, org.revision, run.grant.provider)
                            .await?;
                        run.grant.check(&access)?;
                        if run.policy.timeout_ms > host.timeout_ms {
                            return Err(Error::AccessDenied.into());
                        }
                        if matches!(other, Command::Check { .. }) {
                            return Ok(json!({"authorized":true}));
                        }
                        if let Command::Page { body, .. } | Command::FeedPage { body, .. } = &other
                            && body.len() > self.policy.request_bytes.get()
                        {
                            return Err(Error::InvalidRecord.into());
                        }
                        work = state.advance(now, &access, other)?;
                    }
                }
            }
        }
        state.revision = state.revision.checked_add(1).ok_or(Error::InvalidRecord)?;
        if matches!(key, Key::Sample(..))
            && let Phase::Review { review } = &mut state.phase
        {
            Box::pin(review.maintain(self, &scope)).await?;
        }
        source::save(self, &key, state.revision, &state).await?;
        state.reply(work)
    }
}
