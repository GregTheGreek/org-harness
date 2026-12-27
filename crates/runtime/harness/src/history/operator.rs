use super::export::{MessageContent, Page};
use crate::{
    Error, RequestId, SessionBinding,
    conversation::{Conversation, ConversationLog},
};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{num::NonZeroUsize, sync::Arc};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_operator_inputs (session TEXT NOT NULL, request TEXT NOT NULL, digest TEXT NOT NULL, PRIMARY KEY(session,request))";

pub struct OperatorInputs {
    sql: Arc<dyn Sql + Send + Sync>,
    binding: SessionBinding,
    chat: ConversationLog,
}

impl OperatorInputs {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        binding: SessionBinding,
        bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        let chat = ConversationLog::open(sql.clone(), binding.clone(), bytes).await?;
        sql.run(
            SqlAccess::Schema,
            "operator.input.schema",
            &[SqlStatement {
                sql: SCHEMA,
                params: vec![],
            }],
        )
        .await?;
        Ok(Self { sql, binding, chat })
    }

    fn digest(&self, request: &RequestId, text: &str) -> Result<String, Error> {
        let bytes = serde_json::to_vec(&(&self.binding, request, text))?;
        Ok(nanocode_digest::blake3(&bytes).to_hex().to_string())
    }

    pub async fn record(&self, request: &RequestId, text: &str) -> Result<(), Error> {
        let digest = self.digest(request, text)?;
        let insert = SqlStatement {
            sql: "INSERT INTO org_operator_inputs(session,request,digest) VALUES ($1,$2,$3)",
            params: vec![self.binding.session().as_str(), request.as_str(), &digest],
        };
        self.sql
            .transaction("operator.input.record", &[insert])
            .await?;
        Ok(())
    }

    async fn matches(&self, request: &str, text: &str) -> Result<bool, Error> {
        let digest = self.digest(&RequestId::new(request)?, text)?;
        let select = SqlStatement {
            sql: "SELECT 1 FROM org_operator_inputs WHERE session=$1 AND request=$2 AND digest=$3",
            params: vec![self.binding.session().as_str(), request, &digest],
        };
        let rows = self
            .sql
            .run(SqlAccess::Read, "operator.input.check", &[select])
            .await?;
        Ok(rows.first().ok_or(Error::InvalidRecord)?.len() == 1)
    }

    pub async fn verify(&self, page: &mut Page) -> Result<(), Error> {
        page.verify_receipts(&self.chat.load().await?, Some(self))
            .await
    }
}

impl Page {
    pub(crate) async fn verify_receipts(
        &mut self,
        chat: &Conversation,
        operator: Option<&OperatorInputs>,
    ) -> Result<(), Error> {
        if chat.binding.session() != &self.session {
            return Err(Error::WrongSession);
        }
        let receipts = chat
            .turns
            .iter()
            .map(|turn| (turn.request.as_str(), turn.prompt.as_str()))
            .collect::<std::collections::BTreeMap<_, _>>();
        for entry in &mut self.entries {
            if let MessageContent::Steer {
                parent,
                request,
                text,
            } = &mut entry.content
                && let Some(correction) = chat
                    .turns
                    .iter()
                    .find(|t| t.request.as_str() == parent)
                    .and_then(|t| t.corrections.iter().find(|c| c.request.as_str() == request))
                && correction.status == crate::conversation::CorrectionStatus::ModelInput
                && *text == correction.input()
            {
                text.clone_from(&correction.prompt);
                continue;
            }
            let Some((key, text)) = entry.content.receipt() else {
                continue;
            };
            let verified = match (receipts.get(key), operator, &entry.content) {
                (Some(received), _, _) => *received == text,
                (None, Some(inputs), MessageContent::Human { .. }) => {
                    inputs.matches(key, text).await?
                }
                _ => false,
            };
            if verified {
                continue;
            }
            entry.content = MessageContent::Omitted {
                kind: "unverified_input".into(),
            };
        }
        Ok(())
    }
}
