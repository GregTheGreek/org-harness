use super::*;
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext};

struct Tools {
    service: Service,
    binding: SessionBinding,
}
impl Service {
    pub fn tools(self, binding: SessionBinding) -> Result<Vec<FunctionTool>, Error> {
        binding.authorize(&self.scope)?;
        let handler = Arc::new(Tools {
            service: self,
            binding,
        });
        Ok([
            ("crm_context", "Read the host-selected CRM procedure and canonical memories before preparing an update. Historical notes are not current authority. Returns the exact context digest required by crm_prepare. The workflow only appends reviewed relationship notes to one existing company list entry; never stages, tasks, new records or communication.", json!({"type":"object","properties":{},"additionalProperties":false})),
            ("crm_prepare", "Prepare a private source-to-CRM notes addition for human review. Use org_sources_search/read to inspect imported evidence, cite exact revisions and excerpts, and crm_context for the selected procedure and memory. Specify the known canonical company ID; never guess identity. The adapter verifies the live company, field schema and complete list membership before preserving existing notes and proposing an addition. Imported snapshots do not prove current conversation, silence or live source coverage. This tool cannot approve or dispatch. A saved proposal is not a CRM update. Reuse the request ID after an uncertain reply.", json!({"type":"object","properties":{"id":{"type":"string"},"company":{"type":"string"},"context_digest":{"type":"string"},"addition":{"type":"string"},"uncertainty":{"type":"string"},"evidence":{"type":"array","minItems":1,"items":{"type":"object","properties":{"source":{"type":"string"},"revision":{"type":"integer","minimum":1},"excerpt":{"type":"string"}},"required":["source","revision","excerpt"],"additionalProperties":false}}},"required":["id","company","context_digest","addition","uncertainty","evidence"],"additionalProperties":false})),
            ("crm_read", "Read the exact private CRM proposal, original notes, addition, source evidence, review digest and durable outcome. Pending is not applied. Uncertain outcomes require human readback reconciliation, never another write. Verified means intended notes matched, not business success or memory publication.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false})),
            ("crm_list", "Discover this member's canonical CRM proposals before preparing another. Follow next using after; do not duplicate uncertain or pending work.", json!({"type":"object","properties":{"after":{"type":"string"}},"additionalProperties":false})),
        ].into_iter().map(|(name,description,schema)|FunctionTool::new(name,description,schema,handler.clone())).collect())
    }
}
impl FunctionHandler for Tools {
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
impl Tools {
    async fn execute(
        &self,
        name: &str,
        input: Value,
        context: ToolContext<'_>,
    ) -> Result<Value, Error> {
        self.binding.check_call(context.session_id())?;
        let result = match name {
            "crm_context" => {
                let _: Empty = serde_json::from_value(input)?;
                self.service.context().await?
            }
            "crm_prepare" => {
                serde_json::to_value(self.service.prepare(serde_json::from_value(input)?).await?)?
            }
            "crm_read" => {
                let args: Read = serde_json::from_value(input)?;
                self.service.read(&args.id).await?
            }
            "crm_list" => {
                let args: List = serde_json::from_value(input)?;
                self.service
                    .list(args.after.as_deref().unwrap_or(""))
                    .await?
            }
            _ => return Err(Error::AccessDenied),
        };
        self.service.authorize(false).await?;
        self.service.budget(&result)?;
        Ok(result)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    id: RequestId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    after: Option<String>,
}
