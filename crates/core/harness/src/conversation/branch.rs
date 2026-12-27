use super::*;
use crate::SessionId;
use nanocode_agent_core::input::{Prompt, PromptMessage};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchCommand {
    pub destination: SessionId,
    pub request: RequestId,
    pub revision: u64,
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Branch {
    source: SessionId,
    source_digest: String,
    revision: u64,
    request: RequestId,
    digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchCut {
    pub point: Branch,
    pub transcript: Vec<PromptMessage>,
}

impl ConversationLog {
    pub async fn branch(
        &self,
        command: &BranchCommand,
        images: &[RequestId],
    ) -> Result<BranchCut, Error> {
        let log = self.load().await?;
        recovery::check_private(&log.binding)?;
        if log.binding.recovery().is_some()
            || log.binding.session() == &command.destination
            || log.revision != command.revision
            || log
                .turns
                .last()
                .is_some_and(|t| matches!(t.state, TurnState::Running { .. }))
        {
            return Err(Error::RevisionConflict);
        }
        let at = log
            .turns
            .iter()
            .position(|t| t.request == command.request)
            .ok_or(Error::NotFound)?;
        let mut transcript = match log.binding.branch() {
            Some(branch) => branch.read(&*self.sql, &log.binding).await?,
            None => vec![],
        };
        for turn in &log.turns[..=at] {
            let TurnState::Completed { answer, .. } = &turn.state else {
                return Err(Error::InvalidInput(
                    "Choose a completed answer with a settled text history".into(),
                ));
            };
            if images.contains(&turn.request)
                || turn.programmatic()
                || turn.prompt.trim().is_empty()
                || answer.trim().is_empty()
            {
                return Err(Error::AccessDenied);
            }
            transcript.push(PromptMessage::user(&turn.prompt));
            for correction in &turn.corrections {
                match correction.status {
                    CorrectionStatus::Retained => (),
                    CorrectionStatus::ModelInput => {
                        transcript.push(PromptMessage::user(&correction.prompt))
                    }
                    _ => return Err(Error::RevisionConflict),
                }
            }
            transcript.push(PromptMessage::assistant(answer));
        }
        let point = Branch {
            source: log.binding.session().clone(),
            source_digest: log.binding.context_digest()?,
            request: command.request.clone(),
            revision: log.revision,
            digest: digest(&transcript)?,
        };
        Ok(BranchCut { point, transcript })
    }
}

fn digest(transcript: &[PromptMessage]) -> Result<String, Error> {
    if transcript.is_empty() {
        return Err(Error::InvalidRecord);
    }
    Prompt::new("Continue")
        .with_transcript(transcript.iter().cloned())
        .validate()
        .map_err(|_| Error::InvalidRecord)?;
    Ok(nanocode_digest::blake3(&serde_json::to_vec(transcript)?)
        .to_hex()
        .to_string())
}

async fn schema(sql: &dyn Sql) -> Result<(), Error> {
    sql.run(SqlAccess::Schema,"conversation.branch",&[SqlStatement{
        sql:"CREATE TABLE IF NOT EXISTS org_private_branch (session TEXT PRIMARY KEY, transcript TEXT NOT NULL)",params:vec![],
    }]).await?;
    Ok(())
}

impl BranchCut {
    pub async fn install(&self, sql: &dyn Sql, binding: &SessionBinding) -> Result<(), Error> {
        if binding.branch() != Some(&self.point) || digest(&self.transcript)? != self.point.digest {
            return Err(Error::BindingConflict);
        }
        self.point.validate(binding)?;
        schema(sql).await?;
        let body = serde_json::to_string(&self.transcript)?;
        sql.transaction("conversation.branch.install",&[SqlStatement{
            sql:"INSERT INTO org_private_branch(session,transcript) VALUES ($1,$2) ON CONFLICT(session) DO UPDATE SET transcript=CASE WHEN org_private_branch.transcript=excluded.transcript THEN excluded.transcript END",
            params:vec![binding.session().as_str(),&body]
        }]).await?;
        Ok(())
    }
}

impl Branch {
    pub async fn read(
        &self,
        sql: &dyn Sql,
        binding: &SessionBinding,
    ) -> Result<Vec<PromptMessage>, Error> {
        if binding.branch() != Some(self) {
            return Err(Error::BindingConflict);
        }
        self.validate(binding)?;
        schema(sql).await?;
        let rows = sql
            .run(
                SqlAccess::Read,
                "conversation.branch.read",
                &[SqlStatement {
                    sql: "SELECT transcript FROM org_private_branch WHERE session=$1",
                    params: vec![binding.session().as_str()],
                }],
            )
            .await?;
        let transcript: Vec<PromptMessage> = serde_json::from_str(
            rows.first()
                .and_then(|r| r.first())
                .and_then(|r| r.first())
                .and_then(Option::as_deref)
                .ok_or(Error::NotFound)?,
        )?;
        if digest(&transcript)? != self.digest {
            return Err(Error::BindingConflict);
        }
        Ok(transcript)
    }

    pub(crate) fn validate(&self, binding: &SessionBinding) -> Result<(), Error> {
        recovery::check_private(binding)?;
        if binding.recovery().is_some()
            || self.source == *binding.session()
            || self.digest.is_empty()
        {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }
}

impl SessionBinding {
    pub fn with_branch(
        mut self,
        source: &Self,
        command: &BranchCommand,
        branch: Branch,
    ) -> Result<Self, Error> {
        recovery::check_private(source)?;
        if self.branch().is_some()
            || source.recovery().is_some()
            || self.context().scope() != source.context().scope()
            || !self.context().attachments().is_empty()
            || self.session() != &command.destination
            || source.session() != &branch.source
            || source.context_digest()? != branch.source_digest
            || command.revision != branch.revision
            || command.request != branch.request
        {
            return Err(Error::BindingConflict);
        }
        branch.validate(&self)?;
        self.branch = Some(Box::new(branch));
        Ok(self)
    }
}
