use crate::{
    AccountId, ActionId, Error, PrincipalId, RequestId, Revision, Scope, SessionId, TaskId,
};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod envelope;
pub use envelope::{
    QuoteBoundary, ReplyAttachment, ReplyEnvelope, ReplyParticipants, authored_text,
};
mod search;
pub(crate) use search::Status;
pub use search::{ActionSearch, SearchPage};
mod reply_watch;
pub use reply_watch::{WatchControl, WatchStep};
mod resolutions;
pub use resolutions::Resolutions;
mod page;
pub use page::AccountActions;
mod writer;
pub use writer::{WriterPreview, WriterRoute, WriterSchema};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    NewMessage {
        recipient: String,
    },
    Reply {
        conversation: String,
        parent_message: String,
    },
    AddressedReply {
        conversation: String,
        parent_message: String,
        envelope: Box<ReplyEnvelope>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageDraft {
    pub account: AccountId,
    pub destination: Destination,
    pub body: String,
}

impl MessageDraft {
    pub fn validate(&self) -> Result<(), Error> {
        let valid = match &self.destination {
            Destination::AddressedReply {
                conversation,
                parent_message,
                envelope,
            } => {
                envelope.validate(&self.account)?;
                !conversation.trim().is_empty() && !parent_message.trim().is_empty()
            }
            Destination::NewMessage { recipient } => !recipient.trim().is_empty(),
            Destination::Reply {
                conversation,
                parent_message,
            } => !conversation.trim().is_empty() && !parent_message.trim().is_empty(),
        };
        if !valid || self.body.trim().is_empty() {
            return Err(Error::InvalidInput("message needs a body and a structured destination; replies require a parent message".into()));
        }
        Ok(())
    }
    pub fn digest(&self) -> Result<String, Error> {
        Ok(nanocode_digest::blake3(&serde_json::to_vec(self)?)
            .to_hex()
            .to_string())
    }
}

#[derive(Clone, Debug)]
pub struct AccountAuthority {
    pub scope: Scope,
    pub account: AccountId,
    pub connection_revision: Revision,
    pub expires_at_ms: i64,
    pub send_enabled: bool,
}

impl AccountAuthority {
    fn check(&self, scope: &Scope, account: &AccountId, now: i64) -> Result<(), Error> {
        if &self.scope != scope
            || &self.account != account
            || !self.send_enabled
            || now >= self.expires_at_ms
        {
            return Err(Error::AccessDenied);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub actor: PrincipalId,
    pub reviewed_revision: u64,
    pub payload_digest: String,
    pub connection_revision: Revision,
    pub expires_at_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Dispatch {
    pub attempt: RequestId,
    pub started_at_ms: i64,
    pub review: Review,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProviderReceipt {
    pub attempt: RequestId,
    pub provider_id: String,
    pub account: AccountId,
    pub payload_digest: String,
    pub accepted_at_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Readback {
    pub provider_id: String,
    pub message: MessageDraft,
    pub observed_at_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionState {
    PendingReview,
    Approved {
        review: Review,
    },
    Executing {
        dispatch: Dispatch,
    },
    OutcomeUnknown {
        dispatch: Dispatch,
        reason: String,
    },
    Rejected {
        dispatch: Dispatch,
        reason: String,
    },
    Accepted {
        dispatch: Dispatch,
        receipt: ProviderReceipt,
    },
    Verified {
        dispatch: Dispatch,
        receipt: ProviderReceipt,
        readback: Readback,
    },
    Dismissed {
        reason: String,
    },
    Expired,
}

impl ActionState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PendingReview => "pending_review",
            Self::Approved { .. } => "approved",
            Self::Executing { .. } => "executing",
            Self::OutcomeUnknown { .. } => "outcome_unknown",
            Self::Rejected { .. } => "rejected",
            Self::Accepted { .. } => "accepted",
            Self::Verified { .. } => "verified",
            Self::Dismissed { .. } => "dismissed",
            Self::Expired => "expired",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub format: u32,
    pub id: ActionId,
    pub scope: Scope,
    pub origin: SessionId,
    pub task: TaskId,
    pub revision: u64,
    pub message: MessageDraft,
    pub state: ActionState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActionEvent {
    pub action: ActionId,
    pub revision: u64,
    pub session: SessionId,
    pub task: TaskId,
    pub status: String,
}

pub struct DispatchTicket {
    action: Action,
}
impl DispatchTicket {
    pub fn message(&self) -> &MessageDraft {
        &self.action.message
    }
    pub fn attempt(&self) -> &RequestId {
        match &self.action.state {
            ActionState::Executing { dispatch } => &dispatch.attempt,
            _ => unreachable!(),
        }
    }
}

pub enum ProviderOutcome {
    Accepted(ProviderReceipt),
    Rejected(String),
    Unknown(String),
}

#[derive(Clone)]
pub struct ActionStore {
    sql: Arc<dyn Sql + Send + Sync>,
}

#[derive(Clone)]
pub struct ScopedActions {
    store: ActionStore,
    scope: Scope,
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_actions (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(scope,id))";
const OUTBOX: &str = "CREATE TABLE IF NOT EXISTS org_action_outbox (scope TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,event TEXT NOT NULL,delivered TEXT NOT NULL,PRIMARY KEY(scope,id,revision))";
const SAVE: &str = "INSERT INTO org_actions (scope,id,revision,record) SELECT $1,$2,$3,$4 WHERE $5 = '0' OR EXISTS (SELECT 1 FROM org_actions WHERE scope = $1 AND id = $2 AND revision = $5) ON CONFLICT(scope,id) DO UPDATE SET revision = excluded.revision,record = excluded.record WHERE org_actions.revision = $5 RETURNING record";
const EVENT: &str = "INSERT INTO org_action_outbox (scope,id,revision,event,delivered) SELECT $1,$2,$3,$4,'no' WHERE EXISTS (SELECT 1 FROM org_actions WHERE scope = $1 AND id = $2 AND revision = $3 AND record = $5) ON CONFLICT(scope,id,revision) DO NOTHING";
const READ: &str = "SELECT record FROM org_actions WHERE scope = $1 AND id = $2";
const LIST: [&str; 2] = [
    "SELECT record FROM org_actions WHERE scope=$1 AND ($2='' OR json_extract(record,'$.message.account')=$2) ORDER BY id",
    r#"SELECT record FROM org_actions WHERE scope=$1 AND ($2='' OR record::jsonb->'message'->>'account'=$2) ORDER BY id COLLATE "C""#,
];
const PENDING: &str = "SELECT event FROM org_action_outbox WHERE scope = $1 AND delivered = 'no' ORDER BY id,LENGTH(revision),revision";
const EVENT_READ: &str =
    "SELECT event FROM org_action_outbox WHERE scope = $1 AND id = $2 AND revision = $3";
const ACK: &str = "UPDATE org_action_outbox SET delivered = 'yes' WHERE scope = $1 AND id = $2 AND revision = $3 AND event = $4 RETURNING event";

impl ActionStore {
    pub async fn open(sql: Arc<dyn Sql + Send + Sync>) -> Result<Self, Error> {
        sql.run(
            SqlAccess::Schema,
            "actions.schema",
            &[
                SqlStatement {
                    sql: SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: sql.dialect().pick(&page::BY_ACCOUNT),
                    params: vec![],
                },
                SqlStatement {
                    sql: search::CREATED,
                    params: vec![],
                },
                SqlStatement {
                    sql: reply_watch::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: resolutions::SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: OUTBOX,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self { sql })
    }
    pub fn scoped(&self, scope: Scope) -> ScopedActions {
        ScopedActions {
            store: self.clone(),
            scope,
        }
    }
}

pub struct PendingInsert {
    scope: String,
    id: ActionId,
    record: String,
    event: String,
    created: String,
}

impl PendingInsert {
    pub fn indexed_statements(&self) -> [SqlStatement<'_>; 3] {
        let [insert, event] = self.statements();
        [
            search::stamp(&self.scope, &self.id, &self.created),
            insert,
            event,
        ]
    }

    pub fn statements(&self) -> [SqlStatement<'_>; 2] {
        [
            SqlStatement {
                sql: "INSERT INTO org_actions (scope,id,revision,record) VALUES ($1,$2,'1',$3)",
                params: vec![&self.scope, self.id.as_str(), &self.record],
            },
            SqlStatement {
                sql: "INSERT INTO org_action_outbox (scope,id,revision,event,delivered) VALUES ($1,$2,'1',$3,'no')",
                params: vec![&self.scope, self.id.as_str(), &self.event],
            },
        ]
    }
}

impl Action {
    fn encode(&self) -> Result<(String, String), Error> {
        self.check_writer()?;
        let event = ActionEvent {
            action: self.id.clone(),
            revision: self.revision,
            session: self.origin.clone(),
            task: self.task.clone(),
            status: self.state.label().into(),
        };
        Ok((serde_json::to_string(self)?, serde_json::to_string(&event)?))
    }
}

impl ScopedActions {
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub async fn check_event(&self, event: &ActionEvent) -> Result<(), Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let revision = event.revision.to_string();
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "actions.check_event",
                &[SqlStatement {
                    sql: EVENT_READ,
                    params: vec![&scope, event.action.as_str(), &revision],
                }],
            )
            .await?;
        let encoded = rows
            .first()
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        if serde_json::from_str::<ActionEvent>(encoded)? != *event {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
    pub async fn prepare(
        &self,
        id: ActionId,
        origin: SessionId,
        task: TaskId,
        message: MessageDraft,
    ) -> Result<Action, Error> {
        self.save(0, self.proposal(id, origin, task, message)?)
            .await
    }

    pub fn stage(
        &self,
        id: ActionId,
        origin: SessionId,
        task: TaskId,
        message: MessageDraft,
    ) -> Result<PendingInsert, Error> {
        let action = self.proposal(id, origin, task, message)?;
        let (record, event) = action.encode()?;
        Ok(PendingInsert {
            scope: serde_json::to_string(&self.scope)?,
            id: action.id,
            created: nanocode_platform::unix_millis().to_string(),
            record,
            event,
        })
    }

    fn proposal(
        &self,
        id: ActionId,
        origin: SessionId,
        task: TaskId,
        message: MessageDraft,
    ) -> Result<Action, Error> {
        message.validate()?;
        let action = Action {
            format: message.schema().format(),
            id,
            scope: self.scope.clone(),
            origin,
            task,
            revision: 1,
            message,
            state: ActionState::PendingReview,
        };
        Ok(action)
    }
    pub async fn read(&self, id: &ActionId) -> Result<Action, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "actions.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&scope, id.as_str()],
                }],
            )
            .await?;
        let encoded = rows
            .first()
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or(Error::NotFound)?;
        let action = self.decode(encoded)?;
        if &action.id != id {
            return Err(Error::InvalidRecord);
        }
        Ok(action)
    }
    pub async fn list(&self, max_bytes: std::num::NonZeroUsize) -> Result<Vec<Action>, Error> {
        self.list_matching(None, max_bytes).await
    }
    pub async fn list_bound(
        &self,
        binding: &crate::SessionBinding,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<Action>, Error> {
        binding.authorize(&self.scope)?;
        self.list_matching(Some(binding.context().read_account()), max_bytes)
            .await
    }
    async fn list_matching(
        &self,
        account: Option<&AccountId>,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<Action>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "actions.list",
                &[SqlStatement {
                    sql: self.store.sql.dialect().pick(&LIST),
                    params: vec![&scope, account.map_or("", AccountId::as_str)],
                }],
            )
            .await?;
        let actions = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                self.decode(
                    row.first()
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)?,
                )
            })
            .collect::<Result<Vec<_>, Error>>()?;
        if account.is_some_and(|a| actions.iter().any(|row| &row.message.account != a)) {
            return Err(Error::InvalidRecord);
        }
        budget(&actions, max_bytes)?;
        Ok(actions)
    }
    pub async fn expire_suggestion(
        &self,
        id: &ActionId,
        origin: &SessionId,
    ) -> Result<Action, Error> {
        let mut action = self.current(id, 1).await?;
        if &action.origin != origin || !matches!(action.state, ActionState::PendingReview) {
            return Err(transition(
                "only untouched proposals from the original attempt can expire",
            ));
        }
        action.state = ActionState::Expired;
        self.advance(action).await
    }
    pub async fn revise(
        &self,
        id: &ActionId,
        expected: u64,
        message: MessageDraft,
    ) -> Result<Action, Error> {
        message.validate()?;
        let mut action = self.current(id, expected).await?;
        if !matches!(
            action.state,
            ActionState::PendingReview | ActionState::Approved { .. } | ActionState::Expired
        ) {
            return Err(transition("only unexecuted proposals can be edited"));
        }
        match (&action.message.destination, &message.destination) {
            (
                Destination::AddressedReply { envelope: old, .. },
                Destination::AddressedReply { envelope: new, .. },
            ) if old.same_source(new)
                && action.message.destination.thread() == message.destination.thread() => {}
            (Destination::AddressedReply { .. }, _) | (_, Destination::AddressedReply { .. }) => {
                return Err(Error::AccessDenied);
            }
            _ => {}
        }
        action.message = message;
        action.state = ActionState::PendingReview;
        self.advance(action).await
    }
    pub async fn approve(
        &self,
        id: &ActionId,
        expected: u64,
        authority: &AccountAuthority,
        now: i64,
        expires: i64,
    ) -> Result<Action, Error> {
        let actor = self.scope.principal().clone();
        self.approve_as(actor, id, expected, authority, now, expires)
            .await
    }
    /// Approves as `actor`. A space's drafts record the member who approved, while
    /// the authority must still be granted to the space's own scope and account.
    pub async fn approve_as(
        &self,
        actor: PrincipalId,
        id: &ActionId,
        expected: u64,
        authority: &AccountAuthority,
        now: i64,
        expires: i64,
    ) -> Result<Action, Error> {
        let action = self.current(id, expected).await?;
        if matches!(
            action.message.destination,
            Destination::AddressedReply { .. }
        ) {
            return Err(transition(
                "addressed replies require the exact reviewed writer preview",
            ));
        }
        let preview = action.connected(authority, now)?;
        self.approve_current(actor, action, preview, authority, now, expires)
            .await
    }
    pub async fn dismiss(
        &self,
        id: &ActionId,
        expected: u64,
        reason: String,
    ) -> Result<Action, Error> {
        if reason.trim().is_empty() {
            return Err(transition("dismissal needs a reason"));
        }
        let mut action = self.current(id, expected).await?;
        if !matches!(
            action.state,
            ActionState::PendingReview | ActionState::Approved { .. } | ActionState::Expired
        ) {
            return Err(transition("cannot dismiss dispatched work"));
        }
        action.state = ActionState::Dismissed { reason };
        self.advance(action).await
    }
    pub async fn claim(
        &self,
        id: &ActionId,
        expected: u64,
        authority: &AccountAuthority,
        now: i64,
        attempt: RequestId,
    ) -> Result<DispatchTicket, Error> {
        let mut action = self.current(id, expected).await?;
        let ActionState::Approved { review } = &action.state else {
            return Err(transition(
                "dispatch requires an approved action; executing or unknown work must be reconciled, never replayed",
            ));
        };
        if now >= review.expires_at_ms {
            action.state = ActionState::Expired;
            self.advance(action).await?;
            return Err(transition("approval expired"));
        }
        authority.check(&self.scope, &action.message.account, now)?;
        if authority.connection_revision != review.connection_revision
            || action.message.digest()? != review.payload_digest
        {
            return Err(Error::AccessDenied);
        }
        action.state = ActionState::Executing {
            dispatch: Dispatch {
                attempt,
                started_at_ms: now,
                review: review.clone(),
            },
        };
        Ok(DispatchTicket {
            action: self.advance(action).await?,
        })
    }
    pub async fn finish(
        &self,
        ticket: DispatchTicket,
        outcome: ProviderOutcome,
    ) -> Result<Action, Error> {
        if ticket.action.scope != self.scope {
            return Err(Error::AccessDenied);
        }
        self.settle(ticket.action, outcome).await
    }
    pub async fn reconcile(
        &self,
        id: &ActionId,
        expected: u64,
        outcome: ProviderOutcome,
    ) -> Result<Action, Error> {
        let action = self.current(id, expected).await?;
        if !matches!(
            action.state,
            ActionState::Executing { .. } | ActionState::OutcomeUnknown { .. }
        ) {
            return Err(transition("only unresolved dispatch can be reconciled"));
        }
        self.settle(action, outcome).await
    }
    async fn settle(&self, mut action: Action, outcome: ProviderOutcome) -> Result<Action, Error> {
        let dispatch = match &action.state {
            ActionState::Executing { dispatch } | ActionState::OutcomeUnknown { dispatch, .. } => {
                dispatch.clone()
            }
            _ => return Err(transition("action has no unresolved dispatch")),
        };
        action.state = match outcome {
            ProviderOutcome::Accepted(receipt) => ActionState::Accepted { dispatch, receipt },
            ProviderOutcome::Rejected(reason) => {
                if reason.trim().is_empty() {
                    return Err(transition("rejection evidence is required"));
                }
                ActionState::Rejected { dispatch, reason }
            }
            ProviderOutcome::Unknown(reason) => {
                if reason.trim().is_empty() {
                    return Err(transition("unknown outcome needs an explanation"));
                }
                ActionState::OutcomeUnknown { dispatch, reason }
            }
        };
        self.advance(action).await
    }
    pub async fn verify(
        &self,
        id: &ActionId,
        expected: u64,
        readback: Readback,
    ) -> Result<Action, Error> {
        let mut action = self.current(id, expected).await?;
        let ActionState::Accepted { dispatch, receipt } = &action.state else {
            return Err(transition(
                "readback requires a provider acceptance receipt",
            ));
        };
        action.state = ActionState::Verified {
            dispatch: dispatch.clone(),
            receipt: receipt.clone(),
            readback,
        };
        self.advance(action).await
    }
    pub async fn pending_events(
        &self,
        max_bytes: std::num::NonZeroUsize,
    ) -> Result<Vec<ActionEvent>, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .store
            .sql
            .run(
                SqlAccess::Read,
                "actions.outbox",
                &[SqlStatement {
                    sql: PENDING,
                    params: vec![&scope],
                }],
            )
            .await?;
        let events = rows
            .first()
            .ok_or(Error::InvalidRecord)?
            .iter()
            .map(|row| {
                Ok(serde_json::from_str(
                    row.first()
                        .and_then(Option::as_deref)
                        .ok_or(Error::InvalidRecord)?,
                )?)
            })
            .collect::<Result<Vec<ActionEvent>, Error>>()?;
        budget(&events, max_bytes)?;
        Ok(events)
    }
    pub async fn acknowledge_event(&self, event: &ActionEvent) -> Result<(), Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let revision = event.revision.to_string();
        let encoded = serde_json::to_string(event)?;
        let rows = self
            .store
            .sql
            .transaction(
                "actions.ack",
                &[SqlStatement {
                    sql: ACK,
                    params: vec![&scope, event.action.as_str(), &revision, &encoded],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    async fn current(&self, id: &ActionId, expected: u64) -> Result<Action, Error> {
        let action = self.read(id).await?;
        if action.revision != expected {
            return Err(Error::RevisionConflict);
        }
        Ok(action)
    }
    async fn advance(&self, mut action: Action) -> Result<Action, Error> {
        let old = action.revision;
        action.revision = old
            .checked_add(1)
            .ok_or_else(|| transition("revision overflow"))?;
        self.save(old, action).await
    }
    async fn save(&self, expected: u64, action: Action) -> Result<Action, Error> {
        if action.scope != self.scope {
            return Err(Error::AccessDenied);
        }
        let scope = serde_json::to_string(&self.scope)?;
        let next = action.revision.to_string();
        let base = expected.to_string();
        let (encoded, event) = action.encode()?;
        let created;
        let mut statements = Vec::new();
        if expected == 0 {
            created = nanocode_platform::unix_millis().to_string();
            statements.push(search::stamp(&scope, &action.id, &created));
        }
        let result = statements.len();
        statements.extend([
            SqlStatement {
                sql: SAVE,
                params: vec![&scope, action.id.as_str(), &next, &encoded, &base],
            },
            SqlStatement {
                sql: EVENT,
                params: vec![&scope, action.id.as_str(), &next, &event, &encoded],
            },
        ]);
        let rows = self
            .store
            .sql
            .transaction("actions.transition", &statements)
            .await?;
        let committed = rows
            .get(result)
            .and_then(|rows| rows.first())
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or(Error::RevisionConflict)?;
        if committed != encoded {
            return Err(Error::InvalidRecord);
        }
        Ok(action)
    }
    fn decode(&self, encoded: &str) -> Result<Action, Error> {
        let action: Action = serde_json::from_str(encoded)?;
        if action.revision == 0 || action.scope != self.scope {
            return Err(Error::InvalidRecord);
        }
        action.check_writer().map_err(|_| Error::InvalidRecord)?;
        Ok(action)
    }
}

fn transition(detail: &str) -> Error {
    Error::InvalidInput(detail.into())
}
fn budget(value: &impl Serialize, limit: std::num::NonZeroUsize) -> Result<(), Error> {
    let required = serde_json::to_vec(value)?.len();
    if required > limit.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: limit.get(),
        });
    }
    Ok(())
}
