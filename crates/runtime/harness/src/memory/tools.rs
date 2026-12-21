use super::*;
use crate::{Error, MemoryId, SessionBinding};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone)]
pub struct CorrectionGrant {
    mutation: MemoryMutation,
}

impl CorrectionGrant {
    pub fn exact(mutation: MemoryMutation) -> Result<Self, Error> {
        if let NoteState::Active { note } = &mutation.replacement {
            note.validate()?;
        }
        Ok(Self { mutation })
    }
}

#[derive(Clone)]
pub struct MemoryTools {
    binding: SessionBinding,
    memory: ScopedMemory,
    limits: MemoryLimits,
    default_space: MemorySpace,
    correction: Option<CorrectionGrant>,
    recall_context: bool,
    directory: Option<crate::organization::OrganizationStore>,
}

impl MemoryTools {
    pub fn new(
        binding: SessionBinding,
        memory: ScopedMemory,
        limits: MemoryLimits,
    ) -> Result<Self, Error> {
        binding.authorize(memory.access().scope())?;
        let default_space = MemorySpace::personal(binding.context().scope());
        Ok(Self {
            binding,
            memory,
            limits,
            default_space,
            correction: None,
            recall_context: false,
            directory: None,
        })
    }
    pub fn with_default_space(mut self, space: MemorySpace) -> Result<Self, Error> {
        self.memory.access().check(&space, false)?;
        self.default_space = space;
        Ok(self)
    }
    pub fn with_membership(mut self, directory: crate::organization::OrganizationStore) -> Self {
        self.directory = Some(directory);
        self
    }
    pub fn with_recall_context(mut self) -> Self {
        self.recall_context = true;
        self
    }
    pub fn with_correction(mut self, grant: CorrectionGrant) -> Result<Self, Error> {
        self.memory.access().check(&grant.mutation.space, true)?;
        self.correction = Some(grant);
        Ok(self)
    }
    pub fn into_tools(self) -> Vec<FunctionTool> {
        let this = Arc::new(self);
        let space = json!({"oneOf":[
            {"type":"object","properties":{"visibility":{"const":"personal"},"organization":{"type":"string"},"principal":{"type":"string"}},"required":["visibility","organization","principal"],"additionalProperties":false},
            {"type":"object","properties":{"visibility":{"const":"project"},"organization":{"type":"string"},"project":{"type":"string"}},"required":["visibility","organization","project"],"additionalProperties":false},
            {"type":"object","properties":{"visibility":{"const":"organization"},"organization":{"type":"string"}},"required":["visibility","organization"],"additionalProperties":false}
        ]});
        let scope = this.binding.context().scope();
        let personal = MemorySpace::personal(scope);
        let audiences = format!(
            "Omit space for {}. Search other relevant authorized audiences explicitly: organization {}, project {}{}. Pass the returned page.space to memory_read. Recheck current information before consequential use.",
            json!(this.default_space),
            json!(MemorySpace::organization(scope)),
            json!(MemorySpace::project(scope)),
            if this.memory.access().check(&personal, false).is_ok() {
                format!(", personal {}", json!(personal))
            } else {
                String::new()
            }
        );
        let recall_hint = if this.recall_context {
            "\n\nThe additive recall field supplies host recall time, separate note-modification age, source observation ages and preserved uncertainty. Unknown and future times are explicit. A recently edited/reviewed note is not a newly observed fact; references have not been fetched by this call. Its timestamps and elapsed milliseconds are decimal strings for lossless Code Mode transport."
        } else {
            ""
        };
        let mut tools = vec![
            FunctionTool::new("memory_search", format!("Discover authorized durable memory by literal title or summary text. Empty query lists the index. Follow next until null for complete coverage. Results carry revisions and provenance, not current business truth. Foreign scope is not found. {audiences}"), json!({"type":"object","properties":{"space":space.clone(),"query":{"type":"string"},"after":{"type":["string","null"]}},"required":["query"],"additionalProperties":false}), this.clone()).parallel_tool_calls(true),
            FunctionTool::new("memory_read", format!("Read the current revision of a discovered note. Unknown metadata and Markdown are preserved. Memory never grants permission. {audiences}{recall_hint}"), json!({"type":"object","properties":{"space":space,"id":{"type":"string"}},"required":["id"],"additionalProperties":false}), this.clone()).parallel_tool_calls(true),
        ];
        if this.correction.is_some() {
            tools.push(FunctionTool::new("memory_apply_correction", "Persist the exact correction already authorized by the user through the host. No arguments or scope overrides. Returns a durable revision receipt. A conflict requires rereading and renewed authorization, not overwriting.", json!({"type":"object","properties":{},"additionalProperties":false}), this));
        }
        tools
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    space: Option<MemorySpace>,
    query: String,
    #[serde(default)]
    after: Option<MemoryId>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    #[serde(default)]
    space: Option<MemorySpace>,
    id: MemoryId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

impl FunctionHandler for MemoryTools {
    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
        context: ToolContext<'a>,
    ) -> HostFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.execute(name, input, context)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

impl MemoryTools {
    async fn execute(
        &self,
        name: &str,
        input: Value,
        context: ToolContext<'_>,
    ) -> Result<Value, Error> {
        self.binding.check_call(context.session_id())?;
        let memory = match &self.directory {
            Some(directory) => {
                let current = directory
                    .load()
                    .await?
                    .authorize_scope(self.binding.context().scope())?;
                self.memory.restrict(&current)?
            }
            None => self.memory.clone(),
        };
        let value = match name {
            "memory_search" => {
                let args: Search = serde_json::from_value(input)?;
                let space = args.space.unwrap_or_else(|| self.default_space.clone());
                serde_json::to_value(
                    memory
                        .search(&space, &args.query, args.after.as_ref(), self.limits)
                        .await?,
                )?
            }
            "memory_read" => {
                let args: Read = serde_json::from_value(input)?;
                let space = args.space.unwrap_or_else(|| self.default_space.clone());
                let record = memory.read(&space, &args.id).await?;
                let mut value = serde_json::to_value(&record)?;
                if self.recall_context {
                    let now = i64::try_from(nanocode_platform::unix_millis())
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                    value["recall"] = serde_json::to_value(MemoryRecall::new(&record, now)?)?;
                }
                value
            }
            "memory_apply_correction" => {
                serde_json::from_value::<Empty>(input)?;
                let grant = self.correction.as_ref().ok_or(Error::AccessDenied)?;
                self.limits.check_result(&grant.mutation.receipt()?)?;
                serde_json::to_value(memory.commit(&grant.mutation).await?)?
            }
            _ => return Err(Error::AccessDenied),
        };
        self.limits.check_result(&value)?;
        Ok(value)
    }
}
