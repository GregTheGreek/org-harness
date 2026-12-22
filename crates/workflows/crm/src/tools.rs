use super::*;
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext};

struct Tools {
    service: Service,
    binding: SessionBinding,
}
impl Service {
    pub fn tools(self, binding: SessionBinding) -> Result<Vec<FunctionTool>, Error> {
        binding.authorize(&self.scope)?;
        let live = self.sources.is_some();
        let semantic = self.semantic.is_some();
        let handler = Arc::new(Tools {
            service: self,
            binding,
        });
        Ok([
            ("crm_collect_semantic", "Collect one completed UTC day of observed messages through an explicitly authorized ephemeral model. Only the validated paraphrase and IDs are retained, never raw messages in this conversation or shared memory. Returns semantic: evidence for exact-summary CRM review only. Filtering prevents full-day completeness, silence or replies-owed claims. Use crm_context and crm_source_targets first. No CRM or memory write authority.", json!({"type":"object","properties":{"id":{"type":"string"},"target":{"type":"string"},"since":{"type":"integer"},"until":{"type":"integer"},"context_digest":{"type":"string"}},"required":["id","target","since","until","context_digest"],"additionalProperties":false})),
            ("crm_collect_day", "Collect a complete available UTC chat-day through two matching raw history traversals before an explicitly authorized ephemeral model. Only the validated paraphrase and IDs are retained, never raw messages in this conversation or shared memory. Returns semantic: evidence for exact-summary CRM review only. Old readers, filters, gaps, changes, missing text and exhausted budgets block collection. Not account-wide, deleted-history, silence or replies-owed evidence. Human review is required before handing a summary to the existing writer. Use crm_context and crm_source_targets first. No CRM or memory write authority.", json!({"type":"object","properties":{"id":{"type":"string"},"target":{"type":"string"},"since":{"type":"integer"},"until":{"type":"integer"},"context_digest":{"type":"string"}},"required":["id","target","since","until","context_digest"],"additionalProperties":false})),
            ("crm_semantic_source", "Read a private validated semantic receipt. Use its exact summary text for the evidence excerpt, revision 1, and its exact addition (with date and partial-coverage label) for the notes. Include its entire coverage warning in uncertainty. Human confidentiality review and exact CRM approval remain mandatory.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false})),
            ("crm_source_list", "List private collected source receipt metadata. Follow the opaque next cursor with after. For kind metadata use crm_source; for kind semantic use crm_semantic_source. Listing is not freshness or coverage verification; the reader checks current attachment, folder, memory and expiry before use.", json!({"type":"object","properties":{"after":{"type":"string"}},"additionalProperties":false})),
            ("crm_source_targets", "Inspect host-reviewed live source targets and coverage limitations. Never guess company/peer identity or widen scope from historical memory. Collection uses an already authorized reader, never starts a new client or writes to the source.", json!({"type":"object","properties":{},"additionalProperties":false})),
            ("crm_collect", "Collect visible message metadata for completed UTC days from one host-selected peer. First read crm_context and crm_source_targets. Returns a private immutable live: evidence receipt with exact scope, window and coverage limits; no message text is returned or saved. Filtering prevents claims of complete day/account coverage. Do not infer semantic summaries, replies owed, silence or stage from metadata. Missing/capped/repeated pages fail rather than save partial evidence. Same ID retrieves the original receipt, never refreshes its age. This is a read, not CRM write permission.", json!({"type":"object","properties":{"id":{"type":"string"},"target":{"type":"string"},"since":{"type":"integer"},"until":{"type":"integer"},"context_digest":{"type":"string"}},"required":["id","target","since","until","context_digest"],"additionalProperties":false})),
            ("crm_source", "Read one private live source receipt by collection request ID; stale, changed-context or revoked receipts fail. Use its live: id, revision and exact metadata excerpt in crm_prepare. Metadata does not support a semantic conversation summary.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false})),
            ("crm_context", "Read the host-selected CRM procedure and canonical memories before preparing an update. Historical notes are not current authority. Returns the exact context digest required by crm_prepare. The workflow only appends reviewed relationship notes to one existing company list entry; never stages, tasks, new records or communication.", json!({"type":"object","properties":{},"additionalProperties":false})),
            ("crm_prepare", "Prepare a private source-to-CRM notes addition for human review. Use org_sources_search/read for imports, crm_collect/crm_source for metadata, or crm_collect_semantic/crm_semantic_source when installed for validated observed-text summaries. Semantic evidence requires its exact labelled addition and full coverage warning. Cite exact revisions and excerpts, and crm_context for the selected procedure and memory. Specify the known canonical company ID; never guess identity. The adapter verifies the live company, field schema and complete list membership before preserving existing notes and proposing an addition. Imported snapshots do not prove current conversation, silence or live source coverage. This tool cannot approve or dispatch. A saved proposal is not a CRM update. Reuse the request ID after an uncertain reply.", json!({"type":"object","properties":{"id":{"type":"string"},"company":{"type":"string"},"context_digest":{"type":"string"},"addition":{"type":"string"},"uncertainty":{"type":"string"},"evidence":{"type":"array","minItems":1,"items":{"type":"object","properties":{"source":{"type":"string"},"revision":{"type":"integer","minimum":1},"excerpt":{"type":"string"}},"required":["source","revision","excerpt"],"additionalProperties":false}}},"required":["id","company","context_digest","addition","uncertainty","evidence"],"additionalProperties":false})),
            ("crm_read", "Read the exact private CRM proposal, original notes, addition, source evidence, review digest and durable outcome. Pending is not applied. Uncertain outcomes require human readback reconciliation, never another write. Verified means intended notes matched, not business success or memory publication.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false})),
            ("crm_list", "Discover this member's canonical CRM proposals before preparing another. Follow next using after; do not duplicate uncertain or pending work.", json!({"type":"object","properties":{"after":{"type":"string"}},"additionalProperties":false})),
        ].into_iter().filter(|(name,_,_)|semantic || !matches!(*name,"crm_collect_semantic"|"crm_collect_day"|"crm_semantic_source")).filter(|(name,_,_)|live || !matches!(*name,"crm_collect"|"crm_source"|"crm_source_targets"|"crm_source_list")).map(|(name,description,schema)|FunctionTool::new(name,description,schema,handler.clone())).collect())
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
            "crm_collect_day" => {
                self.service
                    .collect_day(serde_json::from_value(input)?)
                    .await?
            }
            "crm_collect_semantic" => {
                self.service
                    .collect_semantic(serde_json::from_value(input)?)
                    .await?
            }
            "crm_semantic_source" => {
                let args: Read = serde_json::from_value(input)?;
                self.service.semantic_read(&args.id).await?
            }
            "crm_source_list" => {
                let args: List = serde_json::from_value(input)?;
                self.service
                    .source_list(args.after.as_deref().unwrap_or(""))
                    .await?
            }
            "crm_source_targets" => {
                let _: Empty = serde_json::from_value(input)?;
                self.service.source_targets().await?
            }
            "crm_collect" => self.service.collect(serde_json::from_value(input)?).await?,
            "crm_source" => {
                let args: Read = serde_json::from_value(input)?;
                self.service.source_read(&args.id).await?
            }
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
