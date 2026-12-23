use super::{checks::*, *};
use nanocode::loop_guard::{GuardDecision, GuardEvent, GuardFuture, GuardInvocation, LoopGuard};
use nanocode_tool_host::{FunctionHandler, FunctionTool, ToolContext, embedded::HostFuture};
use serde_json::{Value, json};

#[derive(Default)]
struct Observed {
    guards: nanocode_sync::Atom<Vec<GuardInvocation>>,
    tools: nanocode_sync::Atom<Vec<String>>,
}
impl LoopGuard for Observed {
    fn check<'a>(&'a self, invocation: &'a GuardInvocation) -> GuardFuture<'a> {
        Box::pin(async move {
            self.guards.update(|items| items.push(invocation.clone()));
            Ok(GuardDecision::Continue {
                context: if matches!(invocation.event, GuardEvent::TurnStart) {
                    vec!["Executive operation current-memory-guard".into()]
                } else {
                    vec![]
                },
            })
        })
    }
}
impl FunctionHandler for Observed {
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: Value,
        context: ToolContext<'a>,
    ) -> HostFuture<'a, std::result::Result<Value, String>> {
        Box::pin(async move {
            self.tools
                .update(|items| items.push(context.turn_id().unwrap_or_default().into()));
            Ok(json!({"ok":true}))
        })
    }
}

#[test]
fn native_guards_preserve_request_identity_without_rewriting_tool_execution_ids() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        for kind in ["codex", "pi"] {
            for request_id in [Some("host-request-guard"), None] {
                let script = Arc::new(Script {kind:kind.into(),round:AtomicU64::new(0),observed:nanocode_sync::Atom::new(Vec::new())});
                let observed = Arc::new(Observed::default());
                let builder = nanocode::Nanocode::builder().without_runners()
                    .durability(nanocode::durability::MemoryStore::new()?)
                    .loop_guard(observed.clone())
                    .harness_model(ModelSelection::new(nanocode::BackendId::new(kind), "gpt-6.2-astra"))
                    .tools(nanocode::Tools::builder().without_defaults().tool(FunctionTool::new("org_context", "Inspect fixture context", json!({"type":"object","properties":{},"additionalProperties":false}), observed.clone())).build()?);
                let builder = if kind == "codex" {
                    builder.harness(nanocode::CodexHarness::new(nanocode::OpenAi::builder(OpenAiAuth::api_key("synthetic"))
                        .model("gpt-6.2-astra".parse()?).transport(ResponsesTransport::Https).host_transport(Http(script.clone())).build()?)
                        .headless(true).direct_tools_for(|_| true))
                } else {
                    builder.harness(nanocode::pi::PiHarness::new().openai(nanocode::pi::OpenAiEndpoint {api_key:Some("synthetic".into()),..Default::default()}).sender(script.clone()).headless(true))
                };
                let runtime = builder.build_async().await?;
                let (agent, _events) = runtime.spawn().build().await?;
                let prompt = nanocode::PromptRequest::new("Inspect the fixture");
                let prompt = match request_id {Some(id)=>prompt.request_id(id),None=>prompt};
                agent.prompt(prompt).await?.result().await?;
                let guards = observed.guards.get();
                let expected = request_id.unwrap_or(&guards[0].turn_id);
                assert!(!expected.is_empty());
                assert!(guards.iter().all(|guard| guard.turn_id == expected), "{kind}: {guards:?}");
                for event in ["turn_start", "before_tool", "turn_stop"] {
                    assert!(guards.iter().any(|guard| serde_json::to_value(&guard.event).unwrap()["event"] == event), "missing {event}");
                }
                assert_eq!(observed.tools.get().len(),1);
                assert!(!observed.tools.get()[0].is_empty());
                if request_id.is_some() { assert_ne!(observed.tools.get()[0],expected, "execution identity must remain distinct"); }
                assert_eq!(script.round.load(Ordering::SeqCst),2);
                runtime.shutdown().await?;
            }
        }
        Ok(())
    })
}
