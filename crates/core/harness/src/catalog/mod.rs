mod guide;
mod server;
pub use guide::Guide;
pub use server::{ServerInstructions, admit_catalog};
mod store;
use crate::{
    AccountId, CapabilityId, Error, MemoryId, ProcedureId, Revision, Scope, SessionBinding,
    procedures::{Procedure, ProcedureRegistry},
};
use nanocode_tool_host::ToolDefinition;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
pub use store::CatalogStore;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionProfile {
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Health {
    Available,
    Unavailable { reason: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub id: AccountId,
    pub service: String,
    pub label: String,
    pub self_identity: String,
    pub configuration: Revision,
    pub health: Health,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolContract {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}
impl ToolContract {
    pub fn from_definition(tool: &ToolDefinition) -> Result<Self, Error> {
        if !matches!(tool, ToolDefinition::Function { .. }) {
            return Err(Error::InvalidInput(
                "catalog requires structured tool definitions".into(),
            ));
        }
        Ok(Self {
            name: tool.name().into(),
            description: tool.description().into(),
            parameters: serde_json::to_value(tool.parameters().ok_or(Error::InvalidRecord)?)?,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    pub id: CapabilityId,
    pub account: AccountId,
    pub tool: ToolContract,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WritingProfile {
    pub platform: String,
    pub preferences: Vec<MemoryId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub execution: ExecutionProfile,
    pub accounts: Vec<Account>,
    pub capabilities: Vec<Capability>,
    pub procedures: Vec<Procedure>,
    pub selected: Vec<ProcedureId>,
    pub writing: Option<WritingProfile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRecord {
    pub scope: Scope,
    pub account: AccountId,
    pub revision: u64,
    pub catalog: Catalog,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogPin {
    pub revision: u64,
    pub digest: String,
}

fn nonempty(value: &str) -> Result<(), Error> {
    if value.trim().is_empty() {
        return Err(Error::InvalidInput("catalog text must be nonempty".into()));
    }
    Ok(())
}
fn ordered<T: Ord>(items: impl IntoIterator<Item = T>) -> Result<(), Error> {
    let mut previous = None;
    for item in items {
        if previous.as_ref().is_some_and(|old| old >= &item) {
            return Err(Error::InvalidInput(
                "catalog identities must be unique and sorted".into(),
            ));
        }
        previous = Some(item);
    }
    Ok(())
}
impl Catalog {
    pub fn validate(&self) -> Result<(), Error> {
        nonempty(&self.execution.provider)?;
        nonempty(&self.execution.model)?;
        ordered(self.accounts.iter().map(|a| &a.id))?;
        ordered(self.capabilities.iter().map(|c| &c.id))?;
        ordered(self.procedures.iter().map(|p| &p.id))?;
        ordered(&self.selected)?;
        for account in &self.accounts {
            for text in [&account.service, &account.label, &account.self_identity] {
                nonempty(text)?;
            }
            if let Health::Unavailable { reason } = &account.health {
                nonempty(reason)?;
            }
        }
        let mut names = BTreeSet::new();
        for cap in &self.capabilities {
            if !self.accounts.iter().any(|a| a.id == cap.account) || !names.insert(&cap.tool.name) {
                return Err(Error::InvalidInput(
                    "capability has missing account or duplicate tool routing".into(),
                ));
            }
            nonempty(&cap.tool.name)?;
            nonempty(&cap.tool.description)?;
            if !cap.tool.parameters.is_object() {
                return Err(Error::InvalidInput(
                    "capability requires an object schema".into(),
                ));
            }
        }
        let declared = self
            .capabilities
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        for procedure in &self.procedures {
            ordered(&procedure.required)?;
            procedure.validate(&declared)?;
            self.check_guide(procedure)?;
        }
        let registry = ProcedureRegistry::new(self.procedures.clone())?;
        for id in &self.selected {
            registry.select(id, &declared)?;
        }
        if let Some(writing) = &self.writing {
            nonempty(&writing.platform)?;
            if writing.preferences.is_empty() {
                return Err(Error::InvalidInput(
                    "writing profile requires explicit personal preferences".into(),
                ));
            }
            ordered(&writing.preferences)?;
        }
        Ok(())
    }
    pub(crate) fn check_preferences(&self, context: &crate::ContextSnapshot) -> Result<(), Error> {
        if let Some(writing) = &self.writing {
            for id in &writing.preferences {
                if !context.memories().iter().any(|m| {
                    &m.id == id
                        && m.space == crate::memory::MemoryScope::personal(context.scope())
                        && m.note()
                            .is_ok_and(|n| n.kind == crate::memory::MemoryKind::Preference)
                }) {
                    return Err(Error::InvalidInput(
                        "writing profile must select pinned personal preferences".into(),
                    ));
                }
            }
        }
        Ok(())
    }
    pub fn available(&self) -> Vec<CapabilityId> {
        self.capabilities
            .iter()
            .filter(|c| {
                self.accounts
                    .iter()
                    .any(|a| a.id == c.account && a.health == Health::Available)
            })
            .map(|c| c.id.clone())
            .collect()
    }
    pub fn selected_procedures(&self) -> Result<Vec<Procedure>, Error> {
        let registry = ProcedureRegistry::new(self.procedures.clone())?;
        let available = self.available();
        self.selected
            .iter()
            .map(|id| registry.select(id, &available))
            .collect()
    }
    pub fn installation(
        &self,
        provider: &str,
        model: &str,
        tools: &[ToolContract],
    ) -> Result<(), Error> {
        self.validate()?;
        if self.execution.provider != provider || self.execution.model != model {
            return Err(Error::InvalidInput("catalog backend/model differs from installed runtime; review a replacement session".into()));
        }
        let mut names = BTreeSet::new();
        if tools.iter().any(|t| !names.insert(&t.name)) {
            return Err(Error::InvalidInput("duplicate installed tool".into()));
        }
        let available = self.available();
        for capability in &self.capabilities {
            if !available.contains(&capability.id)
                && tools.iter().any(|tool| tool.name == capability.tool.name)
            {
                return Err(Error::InvalidInput("unavailable account tool remains installed; remove it or revalidate the account".into()));
            }
            if available.contains(&capability.id)
                && !tools.iter().any(|tool| tool == &capability.tool)
            {
                return Err(Error::InvalidInput(format!(
                    "catalog tool contract is not installed: {}; review current account/schema and replace the session",
                    capability.tool.name
                )));
            }
        }
        Ok(())
    }
}
impl CatalogRecord {
    pub fn pin(&self) -> Result<CatalogPin, Error> {
        self.catalog.validate()?;
        if self.revision == 0 {
            return Err(Error::InvalidRecord);
        }
        Ok(CatalogPin {
            revision: self.revision,
            digest: nanocode_digest::blake3(&serde_json::to_vec(self)?)
                .to_hex()
                .to_string(),
        })
    }
    pub fn authorize(&self, binding: &SessionBinding) -> Result<(), Error> {
        binding.authorize(&self.scope)?;
        self.catalog.check_preferences(binding.context())?;
        if binding.context().read_account() != &self.account
            || binding.context().catalog() != Some(&self.pin()?)
            || binding.context().procedures() != self.catalog.selected_procedures()?
        {
            return Err(Error::InvalidInput(
                "effective catalog changed or was not reviewed; prepare a new immutable session"
                    .into(),
            ));
        }
        Ok(())
    }
}
