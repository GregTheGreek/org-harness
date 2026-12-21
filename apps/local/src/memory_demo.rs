use crate::{Result, fixture, hand, model};
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode::code_mode::remote::SocketPolicy;
use nanocode::{ClaudeClient, ClaudeModel, PromptRequest, Thinking, gates};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::actions::{ActionState, ActionStore};
use org_harness::{memory::*, procedures::*, *};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

const OLD: &str = "Use formal, lengthy introductions.";
const CORRECTED: &str = "Use short, warm messages. Never invent urgency.";
const LEARN_SESSION: &str = "019b0000-0000-7000-8000-000000000002";
const RECALL_SESSION: &str = "019b0000-0000-7000-8000-000000000003";

pub async fn phase(root: &Path, recall: bool, policy: SocketPolicy) -> Result<()> {
    configured_phase(root, recall, policy, None).await
}

pub async fn live_phase(root: &Path, recall: bool, policy: SocketPolicy) -> Result<()> {
    let config = crate::live::LiveConfig::from_env()?;
    let metadata = config.metadata();
    let result = configured_phase(root, recall, policy, Some(config)).await;
    if let Err(error) = &result {
        nanocode_executor::fs::write(
            root.join(if recall {
                "live-recall-failed.json"
            } else {
                "live-learn-failed.json"
            }),
            serde_json::to_vec_pretty(
                &json!({"configuration":metadata,"error":error.to_string(),"passed":false}),
            )?,
        )
        .await?;
    }
    result
}

async fn configured_phase(
    root: &Path,
    recall: bool,
    policy: SocketPolicy,
    live: Option<crate::live::LiveConfig>,
) -> Result<()> {
    let sql = Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?);
    let store = MemoryStore::open(sql.clone()).await?;
    let scope = fixture::scope("demo-user")?;
    let space = MemorySpace::personal(&scope);
    let memory = store.scoped(MemoryAccess::personal(scope.clone()));
    let id = MemoryId::new("writing-style")?;
    let limits = MemoryLimits {
        page_items: NonZeroU32::new(10).unwrap(),
        result_bytes: NonZeroUsize::new(policy.max_frame_bytes).ok_or("zero frame budget")?,
    };
    if !recall {
        memory
            .commit(&MemoryMutation {
                space: space.clone(),
                id: id.clone(),
                expected: None,
                request: RequestId::new("initial-preference")?,
                at_ms: 0,
                replacement: NoteState::Active {
                    note: note(OLD, Provenance::Unknown),
                },
            })
            .await?;
    }
    let page = memory.search(&space, "writing", None, limits).await?;
    if page.next.is_some() || page.entries.len() != 1 {
        return Err("unexpected preference index coverage".into());
    }
    let selected = vec![MemorySelection {
        space: space.clone(),
        id: id.clone(),
        revision: page.entries[0].revision,
    }];
    let capability = CapabilityId::new("source-read")?;
    let procedure = Procedure {
        id: ProcedureId::new("prepare-followup")?,
        revision: Revision::new("v1")?,
        title: "Prepare a grounded follow-up".into(),
        description: "Inspect evidence and prepare reviewable work".into(),
        required: vec![capability.clone()],
        instructions: include_str!("../../../packs/executive/prepare-followup.md").into(),
    };
    let registry = ProcedureRegistry::new(vec![procedure.clone()])?;
    let role = if recall {
        include_str!("../../../packs/business_development/operating.md")
    } else {
        include_str!("../../../packs/executive/operating.md")
    };
    let context = assemble_context(
        ContextSnapshot::new(
            scope.clone(),
            TaskId::new(if recall {
                "new-followup-task"
            } else {
                "correct-writing"
            })?,
            AccountId::new(fixture::ACCOUNT)?,
            Revision::new(if recall { "memory-v2" } else { "memory-v1" })?,
            vec![],
            format!(
                "{role}\n{}",
                include_str!("../../../packs/executive/memory.md")
            ),
        )?,
        &memory,
        &selected,
        vec![registry.select(&procedure.id, std::slice::from_ref(&capability))?],
        &[capability],
        limits.result_bytes,
    )
    .await?;
    let binding = SessionBinding::new(
        SessionId::new(if recall {
            RECALL_SESSION
        } else {
            LEARN_SESSION
        })?,
        context,
    );
    SessionRegistry::open(sql.clone())
        .await?
        .register(&binding)
        .await?;
    let actions = ActionStore::open(sql).await?;
    let mut tools = MemoryTools::new(binding.clone(), memory.clone(), limits)?;
    if !recall {
        tools = tools.with_correction(CorrectionGrant::exact(MemoryMutation {
            space: space.clone(),
            id: id.clone(),
            expected: Some(page.entries[0].revision),
            request: RequestId::new("user-correction")?,
            at_ms: 1,
            replacement: NoteState::Active {
                note: note(
                    CORRECTED,
                    Provenance::UserStatement {
                        session: binding.session().clone(),
                        request: RequestId::new("user-correction")?,
                    },
                ),
            },
        })?)?;
    }
    let other = store.scoped(MemoryAccess::personal(fixture::scope("another-user")?));
    if !matches!(other.read(&space, &id).await, Err(Error::NotFound)) {
        return Err("personal memory leaked".into());
    }
    let (sessions, logs) = gates::gate_sessions(
        gates::home_gates(&root.join("runtime")).await?,
        Arc::new(gates::ClaudeExtract::new(Vec::new())),
    );
    let requests = Arc::new(AtomicU64::new(0));
    let client = if let Some(config) = &live {
        config.client(policy.request_timeout, requests.clone())?
    } else {
        ClaudeClient::messages_api(
            "http://scripted.invalid/v1",
            "synthetic-no-credential",
            policy.request_timeout,
            policy.request_timeout,
        )?
        .with_transport(MemoryModel {
            recall,
            requests: requests.clone(),
            space: serde_json::to_string(&space)?,
        })
    };
    let hand = hand::connect(&root.join("hand"), &binding, policy).await?;
    let mut exposed = tools.into_tools();
    if recall {
        exposed
            .extend(ActionTools::new(binding.clone(), &actions, limits.result_bytes).into_tools());
    }
    let runtime = compose_claude_configured(
        &binding,
        client,
        ClaudeOptions {
            model: live.as_ref().map_or(ClaudeModel::Haiku55, |c| c.model),
            thinking: Thinking::Low,
            max_output_tokens: live.as_ref().map(|c| c.max_output_tokens),
        },
        Arc::clone(logs.facts()),
        Some(hand.host),
        exposed,
    )
    .await?;
    let operation: Result<Value> = async {
        let (agent,_events) = runtime.spawn().session_id(binding.session().as_str()).build().await?;
        let prompt = if recall && live.is_some() { "Read the current synthetic source and prepare one canonical, editable follow-up draft for Example Works. Use my saved preferences. Inspect existing actions first to avoid duplicates. Do not send anything." } else if recall { "Prepare the follow-up work using my saved preferences and the current source. Do not send anything." } else { "Please correct my writing preference: Use short, warm messages. Never invent urgency. Save that for future tasks." };
        let answer = agent.prompt(PromptRequest::new(prompt).request_id(if recall {"fresh-task"} else {"user-correction"})).await?.result().await?;
        agent.flush().await?;
        let current = memory.read(&space,&id).await?;
        if current.revision.get() != 2 || current.note()?.document != CORRECTED { return Err("correction was not durably applied".into()); }
        let reads = hand.reads.load(Ordering::SeqCst);
        if live.is_none() && reads != u64::from(recall) { return Err("unexpected source reads".into()); }
        if live.is_none() && requests.load(Ordering::SeqCst) != 2 { return Err("unexpected model requests".into()); }
        if live.is_some() && recall && reads == 0 { return Err("live model did not inspect current source evidence".into()); }
        if recall {
            let proposal = if live.is_some() {
                let mut drafts = actions.scoped(scope.clone()).list(limits.result_bytes).await?;
                if drafts.len() != 1 { return Err("live scenario requires one canonical proposal, not zero or duplicates".into()); }
                let proposal = drafts.remove(0);
                if proposal.message.account.as_str() != fixture::ACCOUNT || !matches!(&proposal.message.destination,org_harness::actions::Destination::NewMessage{recipient} if recipient == "lead-001") { return Err("live draft destination was not the synthetic source record".into()); }
                proposal
            } else { actions.scoped(scope.clone()).read(&ActionId::new("followup-example")?).await? };
            if !matches!(proposal.state,ActionState::PendingReview) { return Err("proposal was not awaiting review".into()); }
            nanocode_executor::fs::write(root.join("action-prepared.json"),serde_json::to_vec_pretty(&proposal)?).await?;
        }
        Ok(json!({"mode":if live.is_some() {"live-model-synthetic-source"} else {"scripted-model-real-nanocode"},"live_configuration":live.as_ref().map(|c|c.metadata()),"human_quality_review_required":live.is_some(),"sdk_revision":include_str!("../../../nanocode.rev").trim(),"phase":if recall {"fresh-session-recall"} else {"explicit-correction"},"session_id":binding.session(),"role":if recall {"business-development"} else {"executive"},"memory_revision":current.revision,"provenance":current.note()?.provenance,"wrong_principal_denied":true,"model_requests":requests.load(Ordering::SeqCst),"local_hand_reads":reads,"effective_context_memory_revision":binding.context().memories()[0].revision,"selected_procedure":binding.context().procedures()[0].id,"result":answer.final_message()}))
    }.await;
    let shutdown = runtime.shutdown().await;
    hand.task.abort();
    drop(runtime);
    drop(sessions);
    drop(logs);
    let report = operation?;
    shutdown?;
    nanocode_executor::fs::write(
        root.join(if recall {
            "memory-recall.json"
        } else {
            "memory-learn.json"
        }),
        serde_json::to_vec_pretty(&report)?,
    )
    .await?;
    println!("{}", report["result"].as_str().ok_or("missing result")?);
    Ok(())
}

fn note(document: &str, provenance: Provenance) -> Note {
    Note {
        title: "Writing style".into(),
        summary: "Preferred follow-up wording and tone".into(),
        kind: MemoryKind::Preference,
        document: document.into(),
        provenance,
    }
}

struct MemoryModel {
    recall: bool,
    requests: Arc<AtomicU64>,
    space: String,
}

impl MemoryModel {
    fn response(&self, request: HttpRequest) -> std::result::Result<String, HttpError> {
        let n = self.requests.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_str(&request.body)?;
        let text = body.to_string();
        let system = body["system"]
            .as_array()
            .ok_or_else(|| model::invalid("missing native system prompt"))?;
        for block in nanocode::claude::upstream::system_blocks() {
            let expected = block["text"]
                .as_str()
                .ok_or_else(|| model::invalid("missing native text"))?;
            if !system.iter().any(|block| {
                block["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(expected))
            }) {
                return Err(model::invalid("native prompt changed"));
            }
        }
        if !text.contains("prepare-followup") || !text.contains("Inspect the authorized account") {
            return Err(model::invalid("procedure was not in effective context"));
        }
        if self.recall
            && (!text.contains(CORRECTED)
                || text.contains(OLD)
                || !text.contains("Business development operation"))
        {
            return Err(model::invalid(
                "fresh task did not receive corrected memory and second role",
            ));
        }
        if n == 0 {
            let code = if self.recall {
                format!(
                    "const index = await tools.memory_search({{space:{},query:'writing'}}); const note = await tools.memory_read({{space:{},id:index.entries[0].id}}); const context = await tools.org_context({{}}); const source = await tools.demo_source_read({{account:context.read_account}}); if(source.coverage !== 'complete') throw new Error('source coverage incomplete'); const proposal = await tools.actions_prepare({{id:'followup-example',destination:{{kind:'new_message',recipient:source.records[0].id}},body:'Hi Example Works team, following up on our conversation. What would be a useful next step?'}}); text(JSON.stringify({{note,source,proposal}}));",
                    self.space, self.space
                )
            } else {
                format!(
                    "const before = await tools.memory_read({{space:{},id:'writing-style'}}); const receipt = await tools.memory_apply_correction({{}}); const after = await tools.memory_read({{space:{},id:'writing-style'}}); text(JSON.stringify({{before,receipt,after}}));",
                    self.space, self.space
                )
            };
            return Ok(model::events(
                json!({"type":"tool_use","id":"toolu_memory","name":"exec","input":{}}),
                json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
                "tool_use",
            ));
        }
        if n != 1 || !text.contains(CORRECTED) || !text.contains("user_statement") {
            return Err(model::invalid("missing real correction result"));
        }
        if self.recall {
            if !text.contains("pending_review") || !text.contains("followup-example") {
                return Err(model::invalid("missing canonical draft result"));
            }
            if !text.contains("lead-001") || !text.contains("lead-002") {
                return Err(model::invalid("missing current source evidence"));
            }
            Ok(model::answer(
                "New task, new process, different role: retrieved the corrected preference, read the synthetic source, and prepared a canonical follow-up draft awaiting review. No message was sent. Scripted model; not a quality evaluation.",
            ))
        } else {
            if !text.contains("mutation_digest") {
                return Err(model::invalid("missing durable receipt"));
            }
            Ok(model::answer(
                "Saved and read back writing preference revision 2: short, warm messages, with no invented urgency. The current session snapshot remains revision 1; new tasks will select the correction.",
            ))
        }
    }
}

impl HttpTransport for MemoryModel {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let response = self.response(request);
        Box::pin(async move {
            let bytes = response?.into_bytes();
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move { Ok(bytes) })),
            ))
        })
    }
}
