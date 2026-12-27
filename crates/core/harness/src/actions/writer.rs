use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WriterSchema {
    #[serde(rename = "message.v1")]
    MessageV1,
    #[serde(rename = "reply.v2")]
    ReplyV2,
}

impl WriterSchema {
    pub(super) const fn format(self) -> u32 {
        match self {
            Self::MessageV1 => 1,
            Self::ReplyV2 => 2,
        }
    }
}
impl MessageDraft {
    pub(super) fn schema(&self) -> WriterSchema {
        match self.destination {
            Destination::AddressedReply { .. } => WriterSchema::ReplyV2,
            _ => WriterSchema::MessageV1,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum WriterRoute {
    Disconnected,
    Connected { connection_revision: Revision },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriterPreview {
    pub schema: WriterSchema,
    pub scope: Scope,
    pub id: ActionId,
    pub revision: u64,
    pub route: WriterRoute,
    pub message: MessageDraft,
    pub payload_digest: String,
}

impl Action {
    fn preview(&self, revision: u64, route: WriterRoute) -> Result<WriterPreview, Error> {
        self.message.validate()?;
        if let (
            Destination::AddressedReply { envelope, .. },
            WriterRoute::Connected {
                connection_revision,
            },
        ) = (&self.message.destination, &route)
            && !envelope.bound(connection_revision)
        {
            return Err(Error::AccessDenied);
        }
        if self.format != self.message.schema().format() {
            return Err(Error::InvalidRecord);
        }
        Ok(WriterPreview {
            schema: self.message.schema(),
            scope: self.scope.clone(),
            id: self.id.clone(),
            revision,
            message: self.message.clone(),
            payload_digest: self.message.digest()?,
            route,
        })
    }

    pub fn copy_preview(&self) -> Result<WriterPreview, Error> {
        if !matches!(self.state, ActionState::PendingReview) {
            return Err(transition("only pending drafts can be previewed"));
        }
        self.preview(self.revision, WriterRoute::Disconnected)
    }

    pub(super) fn connected(
        &self,
        authority: &AccountAuthority,
        now: i64,
    ) -> Result<WriterPreview, Error> {
        authority.check(&self.scope, &self.message.account, now)?;
        if !matches!(self.state, ActionState::PendingReview) {
            return Err(transition("only pending drafts can be previewed"));
        }
        self.preview(
            self.revision,
            WriterRoute::Connected {
                connection_revision: authority.connection_revision.clone(),
            },
        )
    }

    pub fn reviewed_preview(&self) -> Result<WriterPreview, Error> {
        let review = match &self.state {
            ActionState::Approved { review } => review,
            ActionState::Executing { dispatch }
            | ActionState::OutcomeUnknown { dispatch, .. }
            | ActionState::Rejected { dispatch, .. }
            | ActionState::Accepted { dispatch, .. }
            | ActionState::Verified { dispatch, .. } => &dispatch.review,
            _ => return Err(transition("no effect review for this action")),
        };
        let preview = self.preview(
            review.reviewed_revision,
            WriterRoute::Connected {
                connection_revision: review.connection_revision.clone(),
            },
        )?;
        if review.reviewed_revision == 0
            || review.reviewed_revision >= self.revision
            || preview.payload_digest != review.payload_digest
        {
            return Err(Error::InvalidRecord);
        }
        Ok(preview)
    }

    pub(super) fn check_writer(&self) -> Result<(), Error> {
        if self.format != self.message.schema().format() {
            return Err(Error::InvalidRecord);
        }
        match &self.state {
            ActionState::PendingReview | ActionState::Expired | ActionState::Dismissed { .. } => {
                return self.message.validate();
            }
            ActionState::Approved { review }
                if review.reviewed_revision.checked_add(1) != Some(self.revision) =>
            {
                return Err(Error::InvalidRecord);
            }
            _ => {}
        }
        let preview = self.reviewed_preview()?;
        if let ActionState::Accepted { receipt, dispatch }
        | ActionState::Verified {
            receipt, dispatch, ..
        } = &self.state
            && (receipt.attempt != dispatch.attempt
                || receipt.provider_id.trim().is_empty()
                || receipt.account != preview.message.account
                || receipt.payload_digest != preview.payload_digest)
        {
            return Err(transition(
                "provider receipt does not identify the reviewed payload",
            ));
        }
        if let ActionState::Verified {
            receipt, readback, ..
        } = &self.state
            && (readback.provider_id != receipt.provider_id
                || readback.message != preview.message
                || readback.observed_at_ms < receipt.accepted_at_ms)
        {
            return Err(transition("readback does not match the accepted operation"));
        }
        Ok(())
    }
}

impl DispatchTicket {
    pub fn preview(&self) -> Result<WriterPreview, Error> {
        self.action.reviewed_preview()
    }
}

impl ScopedActions {
    pub async fn writer_preview(
        &self,
        id: &ActionId,
        expected: u64,
        authority: &AccountAuthority,
        now: i64,
    ) -> Result<WriterPreview, Error> {
        self.current(id, expected).await?.connected(authority, now)
    }

    pub async fn approve_preview(
        &self,
        preview: &WriterPreview,
        authority: &AccountAuthority,
        now: i64,
        expires: i64,
    ) -> Result<Action, Error> {
        let action = self.current(&preview.id, preview.revision).await?;
        let current = action.connected(authority, now)?;
        if current != *preview {
            return Err(Error::RevisionConflict);
        }
        self.approve_current(
            self.scope.principal().clone(),
            action,
            current,
            authority,
            now,
            expires,
        )
        .await
    }

    pub(super) async fn approve_current(
        &self,
        actor: PrincipalId,
        mut action: Action,
        preview: WriterPreview,
        authority: &AccountAuthority,
        now: i64,
        expires: i64,
    ) -> Result<Action, Error> {
        if expires <= now || expires > authority.expires_at_ms {
            return Err(transition(
                "approval expiry exceeds authority or is already past",
            ));
        }
        action.state = ActionState::Approved {
            review: Review {
                actor,
                reviewed_revision: preview.revision,
                payload_digest: preview.payload_digest,
                connection_revision: authority.connection_revision.clone(),
                expires_at_ms: expires,
            },
        };
        self.advance(action).await
    }
}
