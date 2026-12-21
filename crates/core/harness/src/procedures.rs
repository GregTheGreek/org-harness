use crate::{CapabilityId, Error, ProcedureId, Revision};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Procedure {
    pub id: ProcedureId,
    pub revision: Revision,
    pub title: String,
    pub description: String,
    pub required: Vec<CapabilityId>,
    pub instructions: String,
}

impl Procedure {
    pub fn validate(&self, available: &[CapabilityId]) -> Result<(), Error> {
        if self.title.trim().is_empty()
            || self.description.trim().is_empty()
            || self.instructions.trim().is_empty()
        {
            return Err(Error::InvalidInput(
                "procedure title, description and instructions are required".into(),
            ));
        }
        let missing: Vec<_> = self
            .required
            .iter()
            .filter(|capability| !available.contains(capability))
            .map(CapabilityId::as_str)
            .collect();
        if !missing.is_empty() {
            return Err(Error::InvalidInput(format!(
                "procedure requires unavailable capabilities: {}",
                missing.join(", ")
            )));
        }
        Ok(())
    }
}

pub struct ProcedureRegistry {
    procedures: BTreeMap<ProcedureId, Procedure>,
}

impl ProcedureRegistry {
    pub fn new(procedures: Vec<Procedure>) -> Result<Self, Error> {
        let mut registry = BTreeMap::new();
        for procedure in procedures {
            procedure.validate(&procedure.required)?;
            if registry.insert(procedure.id.clone(), procedure).is_some() {
                return Err(Error::InvalidInput("duplicate procedure ID".into()));
            }
        }
        Ok(Self {
            procedures: registry,
        })
    }
    pub fn select(&self, id: &ProcedureId, available: &[CapabilityId]) -> Result<Procedure, Error> {
        let procedure = self.procedures.get(id).ok_or(Error::NotFound)?;
        procedure.validate(available)?;
        Ok(procedure.clone())
    }
}
