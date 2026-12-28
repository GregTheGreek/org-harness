use crate::Result;
use nanocode_durability_core::Sql;
pub use remorse_runtime::memory::SharedReview;
use remorse_runtime::{
    actions::*,
    artifacts::*,
    memory::*,
    organization::{Membership, SpaceRole},
    records::*,
    *,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

type CrmCommand = Value;
type HandGrant = remorse_workbench::control::Grant;

pub struct Backend {
    pub records: RecordStore,
    pub memory: ScopedMemory,
    pub actions: ScopedActions,
    pub artifacts: ScopedArtifacts,
    pub max_bytes: NonZeroUsize,
    pub page_items: NonZeroU32,
    pub background_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotFormat {
    Records,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpaceLearning {
    Read {},
    Propose {
        revision: u64,
        seq: std::num::NonZeroU64,
        request: RequestId,
    },
    Review {
        revision: u64,
        decision: Box<Command>,
    },
    Reconcile {
        revision: u64,
        id: String,
    },
    Saved {
        id: String,
    },
    /// One page of the space's own notes, by ID.
    Notes {
        after: Option<MemoryId>,
    },
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    #[serde(skip)]
    Implicit,
    Personal,
    Project,
    Organization,
}
impl Audience {
    fn space(self, scope: &Scope) -> MemorySpace {
        match self {
            Self::Personal => MemorySpace::personal(scope),
            Self::Project => MemorySpace::project(scope),
            Self::Implicit | Self::Organization => MemorySpace::organization(scope),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpaceWriter {
    List {},
    Draft {
        id: ActionId,
        destination: Destination,
        body: String,
    },
    Revise {
        id: ActionId,
        revision: u64,
        destination: Destination,
        body: String,
    },
    Preview {
        id: ActionId,
        revision: u64,
    },
    Approve {
        preview: Box<WriterPreview>,
        expires_at_ms: i64,
    },
    Dismiss {
        id: ActionId,
        revision: u64,
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpaceArtifact {
    List {
        after: Option<ArtifactId>,
    },
    Read {
        id: ArtifactId,
        revision: Option<u64>,
    },
    Write {
        write: Box<ArtifactWrite>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    HostHealth {},
    AccountRecovery {
        account: AccountId,
        configuration: Revision,
        pin: catalog::CatalogPin,
        session: Option<SessionId>,
    },
    CatalogRead {},
    ProcedureTransfer {
        pin: catalog::CatalogPin,
        command: Box<super::team::Transfer>,
    },
    CatalogRefresh {
        pin: catalog::CatalogPin,
        from: Option<catalog::CatalogPin>,
        exclude: Option<SessionId>,
    },
    CatalogReplace {
        expected: Option<u64>,
        #[serde(deserialize_with = "catalog::admit_catalog")]
        catalog: Box<catalog::Catalog>,
    },
    Crm {
        command: CrmCommand,
    },
    Conversation {
        session: SessionId,
    },
    ConversationReceipt {
        session: SessionId,
        request: RequestId,
    },
    ConversationBranch {
        session: SessionId,
        command: Box<conversation::BranchCommand>,
    },
    ConversationRecovery {
        session: SessionId,
        command: Box<conversation::RecoveryCommand>,
    },
    ConversationPage {
        session: SessionId,
        window: conversation::ReceiptWindow,
    },
    ConversationQueue {
        session: SessionId,
        command: conversation::QueueCommand,
    },
    ConversationSend {
        session: SessionId,
        request: RequestId,
        prompt: String,
        after: Option<RequestId>,
        acknowledge: Option<RequestId>,
    },
    ConversationStop {
        session: SessionId,
        request: RequestId,
    },
    Roles {},
    RoleRead {
        id: RoleId,
        revision: Option<u64>,
    },
    RoleSave {
        role: remorse_runtime::roles::RoleDraft,
    },
    SessionNew {
        role: RoleId,
        previous: Option<SessionId>,
    },
    Sessions {},
    SessionFiles {
        session: SessionId,
        role: RoleId,
        previous: Option<SessionId>,
        attachments: Vec<String>,
        digest: Option<String>,
    },
    SessionReview {
        session: SessionId,
        role: RoleId,
        previous: Option<SessionId>,
    },
    SessionCreate {
        session: SessionId,
        role: RoleId,
        previous: Option<SessionId>,
        digest: String,
    },
    /// Moves one of the caller's own private chats out of the main list, or back.
    ArchiveSession {
        session: SessionId,
        archived: bool,
    },
    /// Deletes one of the caller's own private chats for good. See `sessions::delete`.
    DeleteSession {
        session: SessionId,
    },
    HandHostConnect {
        endpoint: String,
        credential: String,
    },
    HandHostCommand {
        id: String,
        command: remorse_workbench::control::Command,
    },
    HandHostForget {
        id: String,
    },
    HandAttach {
        endpoint: String,
        grant: Box<HandGrant>,
    },
    HandDisconnect {
        id: String,
    },
    Captures {
        command: captures::Command,
    },
    MemberClock {
        command: clock::Command,
    },
    ArtifactList {
        after: Option<ArtifactId>,
    },
    ArtifactInspect {
        id: ArtifactId,
        revision: std::num::NonZeroU64,
    },
    ArtifactDownload {
        id: ArtifactId,
        revision: std::num::NonZeroU64,
    },
    ArtifactRead {
        id: ArtifactId,
        revision: Option<u64>,
    },
    ArtifactWrite {
        write: Box<ArtifactWrite>,
    },
    Tasks {
        command: crate::task::Command,
    },
    Morning {
        command: super::morning::Command,
    },
    Team {},
    OrganizationWork {
        after: Option<remorse_runtime::organization::WorkCursor>,
        before: Option<u64>,
    },
    Workflows {},
    WorkflowSet {
        id: String,
        enabled: bool,
        revision: u64,
    },
    TeamSet {
        revision: u64,
        principal: PrincipalId,
        membership: Membership,
    },
    TeamInvite {
        revision: u64,
        principal: PrincipalId,
    },
    Snapshot {
        format: Option<SnapshotFormat>,
    },
    /// Sets the caller's own display name. An empty name clears it.
    ProfileSet {
        name: String,
    },
    SpaceCreate {
        name: String,
        goal: String,
    },
    SpaceMember {
        space: SpaceId,
        principal: PrincipalId,
        role: Option<SpaceRole>,
    },
    ArchiveSpace {
        id: SpaceId,
        revision: u64,
        archived: bool,
    },
    /// Deletes a space for everyone and purges its stored work. Only its owner or
    /// the organization owner can. Repeating it finishes a purge a lost reply hid.
    DeleteSpace {
        id: SpaceId,
        revision: u64,
    },
    SpaceWriter {
        space: SpaceId,
        command: Box<SpaceWriter>,
    },
    SpaceHistory {
        space: SpaceId,
        after: Option<super::spaces::HistoryCursor>,
        limit: Option<std::num::NonZeroU32>,
    },
    SpaceLearning {
        space: SpaceId,
        command: Box<SpaceLearning>,
    },
    SpaceTaskChange {
        space: SpaceId,
        id: TaskId,
        revision: u64,
        change: tasks::TaskChange,
    },
    SpaceArtifact {
        space: SpaceId,
        command: SpaceArtifact,
    },
    SpaceMessages {
        space: SpaceId,
        after: Option<u64>,
    },
    SpaceSend {
        space: SpaceId,
        request: RequestId,
        text: String,
        /// How many images the host stored with the message, which may then have no text.
        #[serde(default)]
        attached: u32,
        /// For a picked suggestion: the `seq` of the message the agent answered.
        after: Option<u64>,
    },
    SpaceStop {
        space: SpaceId,
        request: RequestId,
    },
    /// Agent-started work the caller may see; see `activity.rs`.
    Activity {},
    /// Moves a task out of the caller's activity lists, or back: one of their own
    /// private tasks, or, with `space`, a task of an open space they contribute to.
    ArchiveTask {
        #[serde(default)]
        space: Option<SpaceId>,
        id: TaskId,
        archived: bool,
    },
    Settings {},
    SettingsSignIn {},
    SettingsSignOut {},
    Sweep {},
    Change {
        revision: u64,
        command: Command,
    },
    GuidancePreview {
        id: MemoryId,
        restore: Option<NoteRevision>,
    },
    GuidanceApprove {
        approval: GuidanceApproval,
        review: SharedReview,
        request: RequestId,
        at_ms: i64,
    },
    MemorySearch {
        #[serde(default)]
        audience: Audience,
        query: String,
        after: Option<MemoryId>,
    },
    MemoryRead {
        #[serde(default)]
        audience: Audience,
        id: MemoryId,
    },
    MemoryWrite {
        review: Option<SharedReview>,
        #[serde(default)]
        audience: Audience,
        id: MemoryId,
        expected: Option<NoteRevision>,
        request: RequestId,
        at_ms: i64,
        title: String,
        summary: String,
        document: String,
        kind: MemoryKind,
    },
    MemoryForget {
        audience: Audience,
        id: MemoryId,
        expected: NoteRevision,
        request: RequestId,
        at_ms: i64,
    },
    Draft {
        id: ActionId,
        recipient: String,
        body: String,
        attention: Option<String>,
    },
    Revise {
        id: ActionId,
        revision: u64,
        recipient: String,
        body: String,
    },
    ReviseReply {
        id: ActionId,
        revision: u64,
        body: String,
    },
    ReviseEnvelope {
        id: ActionId,
        revision: u64,
        reply_all: bool,
        cc: Vec<String>,
        attachments: Vec<ReplyAttachment>,
    },
    CopyPreview {
        id: ActionId,
        revision: u64,
    },
    Endorse {
        id: ActionId,
        revision: u64,
    },
    DismissAction {
        id: ActionId,
        revision: u64,
        reason: String,
    },
}

impl Backend {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        max_bytes: NonZeroUsize,
        page_items: NonZeroU32,
    ) -> Result<Self> {
        Ok(Self {
            records: RecordStore::open(
                sql.clone(),
                scope.clone(),
                AccountId::new("local-imports")?,
                max_bytes,
            )
            .await?,
            memory: MemoryStore::open(sql.clone())
                .await?
                .scoped(MemoryAccess::personal(scope.clone())),
            actions: ActionStore::open(sql.clone()).await?.scoped(scope.clone()),
            artifacts: ScopedArtifacts::open(
                sql,
                scope,
                AccountId::new("local-imports")?,
                max_bytes,
            )
            .await?,
            max_bytes,
            page_items,
            background_error: None,
        })
    }

    pub async fn recover(&self) -> Result<()> {
        let mut state = self.records.load().await?;
        let ids: Vec<_> = state
            .candidates
            .iter()
            .filter_map(|(id, c)| {
                matches!(c.state, LearningState::Writing { .. }).then_some(id.clone())
            })
            .collect();
        for id in ids {
            let LearningState::Writing { mutation } = &state.candidates[&id].state else {
                continue;
            };
            let outcome = match self.memory.commit(mutation).await {
                Ok(receipt) => LearningState::Saved { receipt },
                Err(Error::RevisionConflict | Error::RequestConflict) => LearningState::Blocked { reason: "A conflicting memory already exists. Inspect memory and review it; nothing was overwritten.".into() },
                Err(Error::AccessDenied) => LearningState::Blocked { reason: "Access changed; the write outcome could not be checked. Ask an authorized member to inspect shared memory before retrying.".into() },
                Err(error) => return Err(error.into()),
            };
            state.candidates.get_mut(&id).ok_or(Error::NotFound)?.state = outcome;
            state = self.records.save(&state).await?;
        }
        Ok(())
    }

    pub async fn sweep(&mut self) -> Result<()> {
        self.refresh_imports().await?;
        self.records.sweep_captures(super::now()?).await?;
        Ok(())
    }

    pub(super) async fn refresh_imports(&mut self) -> Result<()> {
        self.recover().await?;
        let mut state = self.records.load().await?;
        if state.needs_sweep() {
            state.sweep(super::now()?)?;
            self.records.save(&state).await?;
        }
        Ok(())
    }

    pub async fn handle(&mut self, op: Operation) -> Result<Value> {
        match op {
            Operation::Captures { command } => {
                let value = Box::pin(self.records.captures(command, super::now()?)).await?;
                self.budget(&value)?;
                Ok(value)
            }
            Operation::MemberClock { command } => Ok(self.records.member_clock(command).await?),
            Operation::ArtifactList { after } => Ok(serde_json::to_value(
                self.artifacts
                    .list(after.as_ref(), self.page_items, self.max_bytes)
                    .await?,
            )?),
            Operation::ArtifactInspect { id, revision } => {
                let value = self
                    .artifacts
                    .read(&id, Some(revision.get()))
                    .await?
                    .inspection();
                self.budget(&value)?;
                Ok(value)
            }
            Operation::ArtifactDownload { id, revision } => {
                let value = self
                    .artifacts
                    .read(&id, Some(revision.get()))
                    .await?
                    .download()?;
                self.budget(&value)?;
                Ok(value)
            }
            Operation::ArtifactRead { id, revision } => {
                let artifact = self.artifacts.read(&id, revision).await?;
                let value = serde_json::to_value(artifact)?;
                self.budget(&value)?;
                Ok(value)
            }
            Operation::ArtifactWrite { write } => {
                let task = if write.expected.is_some() {
                    self.artifacts.read(&write.id, None).await?.info.task
                } else {
                    TaskId::new(write.id.as_str())?
                };
                let binding = SessionBinding::new(
                    SessionId::new("local-review")?,
                    ContextSnapshot::new(
                        self.actions.scope().clone(),
                        task,
                        AccountId::new("local-imports")?,
                        Revision::new("artifact-review-v1")?,
                        vec![],
                        "Local member deliverable edit; no model or external action".into(),
                    )?,
                );
                Ok(serde_json::to_value(
                    self.artifacts
                        .write(&binding, *write, super::now()?)
                        .await?,
                )?)
            }
            Operation::Crm { .. }
            | Operation::Settings {}
            | Operation::SettingsSignIn {}
            | Operation::SettingsSignOut {}
            | Operation::Conversation { .. }
            | Operation::ConversationReceipt { .. }
            | Operation::ConversationBranch { .. }
            | Operation::ConversationRecovery { .. }
            | Operation::ConversationPage { .. }
            | Operation::ConversationQueue { .. }
            | Operation::ConversationSend { .. }
            | Operation::ConversationStop { .. }
            | Operation::HostHealth {}
            | Operation::AccountRecovery { .. }
            | Operation::CatalogRead {}
            | Operation::ProcedureTransfer { .. }
            | Operation::CatalogRefresh { .. }
            | Operation::CatalogReplace { .. }
            | Operation::Roles {}
            | Operation::RoleRead { .. }
            | Operation::RoleSave { .. }
            | Operation::GuidancePreview { .. }
            | Operation::GuidanceApprove { .. }
            | Operation::Sessions {}
            | Operation::SessionNew { .. }
            | Operation::SessionFiles { .. }
            | Operation::SessionReview { .. }
            | Operation::SessionCreate { .. }
            | Operation::ArchiveSession { .. }
            | Operation::DeleteSession { .. }
            | Operation::HandHostConnect { .. }
            | Operation::HandHostCommand { .. }
            | Operation::HandHostForget { .. }
            | Operation::HandAttach { .. }
            | Operation::HandDisconnect { .. }
            | Operation::Tasks { .. }
            | Operation::Activity {}
            | Operation::ArchiveTask { .. }
            | Operation::Morning { .. }
            | Operation::Team {}
            | Operation::OrganizationWork { .. }
            | Operation::Workflows {}
            | Operation::WorkflowSet { .. }
            | Operation::TeamSet { .. }
            | Operation::TeamInvite { .. }
            | Operation::ProfileSet { .. }
            | Operation::SpaceCreate { .. }
            | Operation::SpaceMember { .. }
            | Operation::ArchiveSpace { .. }
            | Operation::DeleteSpace { .. }
            | Operation::SpaceWriter { .. }
            | Operation::SpaceHistory { .. }
            | Operation::SpaceLearning { .. }
            | Operation::SpaceTaskChange { .. }
            | Operation::SpaceArtifact { .. }
            | Operation::SpaceMessages { .. }
            | Operation::SpaceSend { .. }
            | Operation::SpaceStop { .. } => Err(Error::AccessDenied.into()),
            Operation::Snapshot { format } => {
                let state =
                    automatic::settle_pending(&self.records, &self.memory, None, self.max_bytes)
                        .await?;
                let actions = self.actions.list(self.max_bytes).await?;
                let now = super::now()?;
                let mut visible: Vec<_> = if state.attention_enabled {
                    state
                        .attention
                        .values()
                        .filter(|a| a.visible(now))
                        .map(|a| a.id.clone())
                        .collect()
                } else {
                    vec![]
                };
                visible.sort_by_key(|id| {
                    let item = &state.attention[id];
                    (
                        item.due_at_ms.unwrap_or(i64::MAX),
                        item.created_at_ms,
                        id.clone(),
                    )
                });
                let mut reviewed_copies = Vec::new();
                for action in &actions {
                    if let Some(review) = state.endorsements.get(action.id.as_str())
                        && review.revision == action.revision
                        && review.digest == action.message.digest()?
                        && matches!(action.state, ActionState::PendingReview)
                    {
                        reviewed_copies.push(action.id.clone());
                    }
                }
                let key = match format {
                    Some(SnapshotFormat::Records) => "records",
                    None => "desk",
                };
                let result = json!({(key):state,"actions":actions,"reviewed_copies":reviewed_copies,"visible_attention":visible,"now_ms":super::now()?,"background_error":self.background_error,"delivery":"disconnected","mode":"local_rules","max_bytes":self.max_bytes.get()});
                self.budget(&result)?;
                Ok(result)
            }
            Operation::Sweep {} => {
                self.sweep().await?;
                self.background_error = None;
                Ok(json!({"ok":true}))
            }
            Operation::Change { revision, command } => {
                if matches!(
                    command,
                    Command::Endorse { .. }
                        | Command::CaptureUserTurn { .. }
                        | Command::CaptureHistory { .. }
                        | Command::BeginMemoryReview { .. }
                        | Command::FinishMemoryReview { .. }
                        | Command::InterruptMemoryReview { .. }
                ) {
                    return Err(Error::AccessDenied.into());
                }
                if let Command::AcceptSharedLearning { audience, .. } = &command {
                    self.memory
                        .access()
                        .check(&audience.space(self.actions.scope()), true)?;
                }
                let mut state = self.records.load().await?;
                if state.revision != revision {
                    return Err(Error::RevisionConflict.into());
                }
                let target = match &command {
                    Command::ProposeCorrection { target, .. } => Some((target, false)),
                    Command::AcceptCorrection { id, .. } => Some((
                        state
                            .candidates
                            .get(id)
                            .and_then(|c| c.target.as_ref())
                            .ok_or(Error::NotFound)?,
                        true,
                    )),
                    _ => None,
                };
                if let Some((target, write)) = target {
                    self.memory.access().check(&target.space, write)?;
                    let current = self.memory.read(&target.space, &target.id).await?;
                    if current.revision != target.revision || current.note()?.kind != target.kind {
                        return Err(Error::RevisionConflict.into());
                    }
                }
                state.apply(command, super::now()?)?;
                self.records.save(&state).await?;
                self.background_error = self
                    .refresh_imports()
                    .await
                    .err()
                    .map(|error| error.to_string());
                Ok(json!({"ok":true,"background_error":self.background_error}))
            }
            Operation::MemorySearch {
                audience,
                query,
                after,
            } => {
                let page = self
                    .memory
                    .search(
                        &audience.space(self.actions.scope()),
                        &query,
                        after.as_ref(),
                        MemoryLimits {
                            page_items: self.page_items,
                            result_bytes: self.max_bytes,
                        },
                    )
                    .await?;
                Ok(serde_json::to_value(page)?)
            }
            Operation::MemoryRead { audience, id } => Ok(serde_json::to_value(
                self.memory
                    .inspect(&audience.space(self.actions.scope()), &id)
                    .await?,
            )?),
            Operation::MemoryWrite {
                audience,
                review,
                id,
                expected,
                request,
                at_ms,
                title,
                summary,
                document,
                kind,
            } => {
                let audience = match audience {
                    Audience::Implicit if kind == MemoryKind::Preference => Audience::Personal,
                    Audience::Implicit if expected.is_some() => {
                        return Err(Error::InvalidInput(
                            "Name the audience of the note to edit".into(),
                        )
                        .into());
                    }
                    other => other,
                };
                let provenance = match audience {
                    Audience::Personal => Provenance::UserStatement {
                        session: SessionId::new("local-review")?,
                        request: request.clone(),
                    },
                    _ => {
                        if kind == MemoryKind::Preference {
                            return Err(Error::InvalidInput("preferences stay personal; share a separately reviewed procedure or reference instead".into()).into());
                        }
                        let review = review.ok_or(
                            "shared memory requires an explicit evidence and uncertainty review",
                        )?;
                        review.provenance(self.actions.scope(), &request)
                    }
                };
                let note = Note {
                    title,
                    summary,
                    document,
                    kind,
                    provenance,
                };
                note.validate()?;
                let mutation = MemoryMutation {
                    space: audience.space(self.actions.scope()),
                    id,
                    expected,
                    request,
                    at_ms,
                    replacement: NoteState::Active { note },
                };
                Ok(serde_json::to_value(self.memory.commit(&mutation).await?)?)
            }
            Operation::MemoryForget {
                audience,
                id,
                expected,
                request,
                at_ms,
            } => {
                let mutation = MemoryMutation {
                    space: audience.space(self.actions.scope()),
                    id,
                    expected: Some(expected),
                    request,
                    at_ms,
                    replacement: NoteState::Forgotten,
                };
                Ok(serde_json::to_value(self.memory.commit(&mutation).await?)?)
            }
            Operation::Draft {
                id,
                recipient,
                body,
                attention,
            } => {
                let task = if let Some(attention) = attention {
                    let state = self.records.load().await?;
                    let item = state.attention.get(&attention).ok_or(Error::NotFound)?;
                    if !matches!(
                        item.state,
                        AttentionState::Open | AttentionState::Snoozed { .. }
                    ) || id.as_str() != format!("task-{attention}")
                    {
                        return Err(Error::InvalidInput("prepare a linked draft only for an active attention item with its stable action ID".into()).into());
                    }
                    TaskId::new(attention)?
                } else {
                    if id.as_str().starts_with("task-") {
                        return Err(Error::InvalidInput(
                            "task-prefixed action IDs are reserved for linked attention".into(),
                        )
                        .into());
                    }
                    TaskId::new(id.as_str())?
                };
                let draft = MessageDraft {
                    account: AccountId::new("local-drafts")?,
                    destination: Destination::NewMessage { recipient },
                    body,
                };
                let result = match self.actions.read(&id).await {
                    Ok(existing)
                        if existing.message == draft
                            && existing.task == task
                            && matches!(existing.state, ActionState::PendingReview) =>
                    {
                        existing
                    }
                    Ok(_) => return Err(Error::RequestConflict.into()),
                    Err(Error::NotFound) => {
                        self.actions
                            .prepare(id.clone(), SessionId::new("local-review")?, task, draft)
                            .await?
                    }
                    Err(error) => return Err(error.into()),
                };
                Ok(serde_json::to_value(result)?)
            }
            Operation::Revise {
                id,
                revision,
                recipient,
                body,
            } => {
                let current = self.actions.read(&id).await?;
                if !matches!(current.message.destination, Destination::NewMessage { .. }) {
                    return Err(Error::InvalidInput(
                        "a reply cannot be revised into a new message".into(),
                    )
                    .into());
                }
                let message = MessageDraft {
                    account: current.message.account,
                    destination: Destination::NewMessage { recipient },
                    body,
                };
                Ok(serde_json::to_value(
                    self.actions.revise(&id, revision, message).await?,
                )?)
            }
            Operation::ReviseReply { id, revision, body } => {
                let action = self.actions.read(&id).await?;
                if action.message.destination.thread().is_none()
                    || !matches!(action.state, ActionState::PendingReview)
                {
                    return Err(Error::AccessDenied.into());
                }
                let message = MessageDraft {
                    body,
                    ..action.message
                };
                Ok(serde_json::to_value(
                    self.actions.revise(&id, revision, message).await?,
                )?)
            }
            Operation::ReviseEnvelope {
                id,
                revision,
                reply_all,
                cc,
                attachments,
            } => {
                let mut action = self.actions.read(&id).await?;
                if action.revision != revision {
                    return Err(Error::RevisionConflict.into());
                }
                let Destination::AddressedReply { envelope, .. } = &mut action.message.destination
                else {
                    return Err(Error::AccessDenied.into());
                };
                if !matches!(action.state, ActionState::PendingReview) {
                    return Err(Error::AccessDenied.into());
                }
                envelope.configure(reply_all, &cc, attachments)?;
                for pin in &envelope.attachments {
                    let item = self.artifacts.read(&pin.id, Some(pin.revision)).await?;
                    if pin != &ReplyAttachment::from(&item.info) {
                        return Err(Error::RevisionConflict.into());
                    }
                }
                let mut view = action.copy_preview()?;
                view.revision = revision.checked_add(1).ok_or(Error::InvalidRecord)?;
                self.budget(&json!({"preview":view,"origin":action.origin,"task":action.task,"delivery":"blocked_no_provider","send_authorized":false}))?;
                Ok(serde_json::to_value(
                    self.actions.revise(&id, revision, action.message).await?,
                )?)
            }
            Operation::CopyPreview { id, revision } => {
                let action = self.actions.read(&id).await?;
                if revision != action.revision {
                    return Err(Error::RevisionConflict.into());
                }
                let result = json!({
                    "preview": action.copy_preview()?,
                    "origin": action.origin,
                    "task": action.task,
                    "delivery": "blocked_no_provider",
                    "send_authorized": false,
                });
                self.budget(&result)?;
                Ok(result)
            }
            Operation::Endorse { id, revision } => {
                let action = self.actions.read(&id).await?;
                if revision != action.revision {
                    return Err(Error::RevisionConflict.into());
                }
                let preview = action.copy_preview()?;
                let mut state = self.records.load().await?;
                state.apply(
                    Command::Endorse {
                        action: id.as_str().to_owned(),
                        revision,
                        digest: preview.payload_digest,
                    },
                    super::now()?,
                )?;
                self.records.save(&state).await?;
                Ok(json!({"ok":true,"delivery":"blocked_no_provider","send_authorized":false}))
            }
            Operation::DismissAction {
                id,
                revision,
                reason,
            } => Ok(serde_json::to_value(
                self.actions.dismiss(&id, revision, reason).await?,
            )?),
        }
    }

    fn budget(&self, value: &Value) -> Result<()> {
        let required = serde_json::to_vec(value)?.len();
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            }
            .into());
        }
        Ok(())
    }
}
