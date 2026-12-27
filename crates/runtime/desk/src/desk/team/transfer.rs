use super::*;
use org_harness_runtime::{
    catalog::{Catalog, CatalogPin},
    procedures::Procedure,
};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "op", rename_all = "snake_case")]
pub enum Transfer {
    Export { id: ProcedureId, expected: Revision },
    Preview { procedure: Procedure },
    Approve { procedure: Procedure, proof: String },
}

fn portable(id: &ProcedureId) -> Result<()> {
    let name = id.as_str().to_ascii_lowercase();
    if name == "compact" || name.starts_with("org-") {
        return Err(Error::AccessDenied.into());
    }
    Ok(())
}

fn destination(catalog: &Catalog, id: &ProcedureId) -> Result<ProcedureId> {
    portable(id)?;
    let used: BTreeSet<_> = catalog
        .procedures
        .iter()
        .map(|p| p.id.as_str().to_ascii_lowercase())
        .collect();
    let name = id.as_str();
    if !used.contains(&name.to_ascii_lowercase()) {
        return Ok(id.clone());
    }
    for n in 2..=used.len() + 1 {
        let candidate = format!("{name}-{n}");
        if !used.contains(&candidate.to_ascii_lowercase()) {
            return Ok(ProcedureId::new(candidate)?);
        }
    }
    Err(Error::InvalidRecord.into())
}

impl Team {
    pub(super) async fn transfer(
        &self,
        principal: &PrincipalId,
        scope: &Scope,
        pin: CatalogPin,
        command: Transfer,
    ) -> Result<Value> {
        let store = self.catalog(scope).await?;
        let record = store.read().await?.ok_or(Error::NotFound)?;
        if record.pin()? != pin {
            return Err(Error::RevisionConflict.into());
        }
        let mut catalog = record.catalog;
        let (original, approve) = match command {
            Transfer::Export { id, expected } => {
                portable(&id)?;
                let procedure = catalog
                    .procedures
                    .iter()
                    .find(|p| p.id == id && p.revision == expected)
                    .ok_or(Error::RevisionConflict)?;
                return Ok(json!({"procedure":procedure}));
            }
            Transfer::Preview { procedure } => (procedure, None),
            Transfer::Approve { procedure, proof } => (procedure, Some(proof)),
        };
        let mut procedure = original.clone();
        procedure.id = destination(&catalog, &original.id)?;
        procedure.validate(&catalog.available())?;
        let targets: Vec<_> = catalog
            .capabilities
            .iter()
            .filter(|cap| procedure.required.contains(&cap.id))
            .map(|cap| json!({"capability":cap.id,"account":cap.account,"tool":cap.tool.name}))
            .collect();
        catalog.procedures.push(procedure.clone());
        catalog.procedures.sort_by(|a, b| a.id.cmp(&b.id));
        catalog.validate()?;
        let proof = source::digest(&("procedure-transfer", &pin, &original, &procedure))?;
        if let Some(received) = approve {
            if received != proof || self.directory.load().await?.access(principal)?.scope() != scope
            {
                return Err(Error::RevisionConflict.into());
            }
            let installed = store.replace(Some(record.revision), catalog).await?;
            let saved = store.read().await?.ok_or(Error::NotFound)?;
            if installed != saved {
                return Err(Error::RevisionConflict.into());
            }
            Ok(json!({"status":"installed","id":procedure.id,"pin":saved.pin()?}))
        } else {
            Ok(json!({"status":"preview","procedure":procedure,"targets":targets,"proof":proof}))
        }
    }
}
