use super::*;
use crate::{
    ProcedureId, Revision,
    catalog::{Catalog, CatalogRecord},
    prompt::{TURN_HEADER, procedure_command},
};
use serde_json::{Value, json};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProcedureUse {
    pub request: RequestId,
    pub id: ProcedureId,
    pub revision: Revision,
}

fn fingerprint(invoked: &Value) -> Result<String, Error> {
    Ok(nanocode_digest::blake3(&serde_json::to_vec(invoked)?)
        .to_hex()
        .to_string())
}

impl ConversationLog {
    pub fn procedure_candidate(&self, prompt: &str) -> bool {
        let context = self.binding.context();
        context.catalog().is_some()
            && !context.scope().principal().as_str().starts_with("space:")
            && procedure_command(&self.binding, prompt).is_some()
    }

    pub async fn observe_procedure(
        &self,
        request: &RequestId,
        context: &[String],
        received: impl FnOnce(&str, &str) -> bool,
    ) -> Result<bool, Error> {
        let log = self.load().await?;
        let turn = log.turns.last().ok_or(Error::NotFound)?;
        if &turn.request != request || !matches!(turn.state, TurnState::Running { .. }) {
            return Err(Error::RevisionConflict);
        }
        if turn.programmatic() || !self.procedure_candidate(&turn.prompt) {
            return Ok(false);
        }
        let mut blocks = context.iter().filter(|s| s.starts_with(TURN_HEADER));
        let Some(block) = blocks.next() else {
            return Ok(false);
        };
        if blocks.next().is_some() || !received(&turn.prompt, block) {
            return Ok(false);
        }
        let snapshot: Value =
            serde_json::from_str(block.lines().last().ok_or(Error::InvalidRecord)?)?;
        let current = self.binding.context();
        let Some(invoked) = snapshot["catalog"].get("invoked") else {
            return Ok(false);
        };
        if snapshot["session"] != self.binding.session().as_str()
            || snapshot["scope"] != json!(current.scope())
            || snapshot["read_account"] != current.read_account().as_str()
            || snapshot["catalog"]["pin"] != json!(current.catalog())
            || !invoked["id"].as_str().is_some_and(|id| {
                procedure_command(&self.binding, &turn.prompt)
                    .is_some_and(|cmd| id.eq_ignore_ascii_case(cmd))
            })
        {
            return Ok(false);
        }
        self.mark(request, "procedure", &fingerprint(invoked)?)
            .await?;
        Ok(true)
    }

    pub async fn procedure_uses(
        &self,
        turns: &[Turn],
        catalog: &Catalog,
    ) -> Result<Vec<ProcedureUse>, Error> {
        let mut uses = Vec::new();
        let current = self.binding.context();
        let Some(pin) = current.catalog() else {
            return Ok(uses);
        };
        if turns.is_empty() || current.scope().principal().as_str().starts_with("space:") {
            return Ok(uses);
        }
        CatalogRecord {
            scope: current.scope().clone(),
            account: current.read_account().clone(),
            revision: pin.revision,
            catalog: catalog.clone(),
        }
        .authorize(&self.binding)?;
        let log = self.load().await?;
        if !log.turns.windows(turns.len()).any(|window| window == turns) {
            return Err(Error::RevisionConflict);
        }
        for turn in turns {
            if turn.programmatic()
                || !matches!(&turn.state, TurnState::Completed { answer, .. } if !answer.trim().is_empty())
            {
                continue;
            }
            let Some(id) = procedure_command(&self.binding, &turn.prompt) else {
                continue;
            };
            let Some((procedure, invoked)) = catalog.invocation(id)? else {
                continue;
            };
            let observed = self.sql.run(SqlAccess::Read, "procedure.uses", &[SqlStatement {
                sql: "SELECT item FROM org_turn_observations WHERE session=$1 AND request=$2 AND signal='procedure'",
                params: vec![self.binding.session().as_str(), turn.request.as_str()],
            }]).await?;
            let rows = observed.first().ok_or(Error::InvalidRecord)?;
            if let [row] = rows.as_slice()
                && row.first().and_then(Option::as_deref) == Some(fingerprint(&invoked)?.as_str())
            {
                uses.push(ProcedureUse {
                    request: turn.request.clone(),
                    id: procedure.id.clone(),
                    revision: procedure.revision.clone(),
                });
            }
        }
        Ok(uses)
    }
}
