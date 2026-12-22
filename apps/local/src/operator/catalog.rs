use super::*;
use crate::model;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use org_harness::tasks::{ScopedTasks, TaskAttempts, TaskState};
use org_harness::{
    MemoryId, RequestId,
    memory::{
        Access, MemoryAccess, MemoryKind, MemoryMutation, Note, NoteState, Provenance,
        SourceReference,
    },
};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

struct Model {
    calls: Arc<AtomicU64>,
    inspect: bool,
}
impl HttpTransport for Model {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let inspect = self.inspect;
        Box::pin(async move {
            let body: Value = serde_json::from_str(&request.body)?;
            let wire = body.to_string();
            if !wire.contains("Recording only preserves work for later explicit user start") {
                return Err(model::invalid("missing effective catalog workflow"));
            }
            if !wire.contains("The additive recall field supplies host recall time") {
                return Err(model::invalid(
                    "effective tool description lacks recall context",
                ));
            }
            let response = match (inspect, call) {
                (false, 0) => code(
                    r#"
                    const notes = await tools.memory_search({query:'Operating assumption'});
                    if (notes.entries.length !== 1) throw new Error('missing scoped memory');
                    const note = await tools.memory_read({id:notes.entries[0].id,space:notes.space});
                    if (note.recall.evidence.kind !== 'inference' || note.recall.evidence.uncertainty !== 'Unverified root cause') throw new Error('memory inference lost its uncertainty');
                    if (note.recall.evidence.sources[0].observed.relation !== 'elapsed' || BigInt(note.recall.note_modified.milliseconds) >= BigInt(note.recall.evidence.sources[0].observed.milliseconds)) throw new Error('recent storage age replaced old observation age');
                    if (note.state.note.document !== 'Check current sources before relying on this diagnosis') throw new Error('recall rewrote the memory');
                    const before = await tools.list_tasks({});
                    if (before.entries.length || before.next) throw new Error('unexpected existing tasks');
                    const details = {title:'Initial task',rationale:'Supported by retained source A',description:'Read source A and prepare an evidence-backed outcome; no live source or approval assumed'};
                    const first = await tools.create_task({request_id:'withdraw-intent',details});
                    const retry = await tools.create_task({request_id:'withdraw-intent',details});
                    if (retry.id !== first.id || retry.revision !== 1 || first.state.status !== 'recorded') throw new Error('creation was not idempotent recording');
                    const changed = await tools.update_task({id:first.id,revision:first.revision,details:{...details,title:'Same task revised'}});
                    const readback = await tools.read_task({id:first.id});
                    if (changed.id !== first.id || readback.revision !== 2 || readback.details.title !== 'Same task revised') throw new Error('same-ID update failed');
                    await tools.dismiss_task({id:readback.id,revision:readback.revision,reason:'User explicitly abandoned this task'});
                    const kept = await tools.create_task({request_id:'keep-intent',details:{...details,title:'Keep for explicit user start'}});
                    if (kept.state.status !== 'recorded') throw new Error('task implicitly started');
                    text('CATALOG_RECORDED_WITHOUT_START');
                "#,
                ),
                (true, 0) => code(
                    r#"
                    const notes = await tools.memory_search({query:'Operating assumption'});
                    if (notes.entries.length !== 1) throw new Error('missing scoped memory');
                    const note = await tools.memory_read({id:notes.entries[0].id,space:notes.space});
                    if (note.recall.evidence.kind !== 'inference' || note.recall.evidence.uncertainty !== 'Unverified root cause') throw new Error('memory inference lost its uncertainty');
                    if (note.recall.evidence.sources[0].observed.relation !== 'elapsed' || BigInt(note.recall.note_modified.milliseconds) >= BigInt(note.recall.evidence.sources[0].observed.milliseconds)) throw new Error('recent storage age replaced old observation age');
                    if (note.state.note.document !== 'Check current sources before relying on this diagnosis') throw new Error('recall rewrote the memory');
                    const page = await tools.list_tasks({});
                    if (page.entries.length !== 2 || page.next) throw new Error('task coverage changed after reopen');
                    const kept = page.entries.find(t => t.details.title === 'Keep for explicit user start');
                    const withdrawn = page.entries.find(t => t.details.title === 'Same task revised');
                    if (kept.state.status !== 'recorded' || withdrawn.state.status !== 'cancelled') throw new Error('canonical state lost');
                    const details = {title:'Keep for explicit user start',rationale:'Supported by retained source A',description:'Read source A and prepare an evidence-backed outcome; no live source or approval assumed'};
                    const same = await tools.create_task({request_id:'keep-intent',details});
                    if (same.id !== kept.id || same.revision !== 1) throw new Error('reopen duplicated task');
                    text('CATALOG_REOPEN_NO_DUPLICATE');
                "#,
                ),
                (false, 1) if wire.contains("CATALOG_RECORDED_WITHOUT_START") => model::answer(
                    "Recorded the requested follow-up for your explicit start; withdrew only the abandoned task. No execution or sending occurred.",
                ),
                (true, 1) if wire.contains("CATALOG_REOPEN_NO_DUPLICATE") => model::answer(
                    "The same task remains recorded, not executing. The other task is withdrawn.",
                ),
                _ => {
                    return Err(model::invalid(
                        "catalog tool execution failed or unexpected dispatch",
                    ));
                }
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(response.into_bytes())
                })),
            ))
        })
    }
}
fn code(code: &str) -> String {
    model::events(
        json!({"type":"tool_use","id":"toolu_catalog","name":"exec","input":{}}),
        json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
        "tool_use",
    )
}
fn client(calls: Arc<AtomicU64>, inspect: bool) -> Result<ClaudeClient> {
    Ok(ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic-no-key",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Model { calls, inspect }))
}
#[test]
fn native_catalog_records_revises_and_reopens_without_starting_or_changing_department() -> Result<()>
{
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        for (name, legacy) in [("executive", crate::roles::LegacyRole::Executive), ("business-development", crate::roles::LegacyRole::BusinessDevelopment)] {
            let role = org_harness::RoleId::new(name)?;
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../output/catalog-native").join(nanocode_platform::uuid_v4().to_string());
            nanocode_executor::fs::create_dir_all(&root).await?;
            let policy = Policy::local()?;
            let sql = Arc::new(Sqlite::open(&root.join("desk.sqlite"), Synchronous::Full)?);
            let memory = MemoryStore::open(sql.clone()).await?.scoped(MemoryAccess::personal(policy.scope.clone()).with_organization(Access::Write));
            memory.commit(&MemoryMutation {
                space: MemorySpace::organization(&policy.scope), id: MemoryId::new("operating-assumption")?, expected: None,
                request: RequestId::new("seed-assumption")?, at_ms: crate::desk::now()?,
                replacement: NoteState::Active { note: Note {
                    title: "Operating assumption".into(), summary: "Prior uncertain diagnosis".into(), kind: MemoryKind::Observation,
                    document: "Check current sources before relying on this diagnosis".into(),
                    provenance: Provenance::Inference { sources: vec![SourceReference { account: AccountId::new("local-imports")?, reference: "old-source-revision".into(), observed_at_ms: Some(1) }], uncertainty: "Unverified root cause".into() },
                } },
            }).await?;
            drop(memory);
            sql.close().await?;
            let mut session = None;
            for inspect in [false, true] {
                let calls = Arc::new(AtomicU64::new(0));
                turn(&root, policy.clone(), policy.scope.principal().clone(), session.clone(), role.clone(), if inspect { "Inspect the same preserved task" } else { "Record this follow-up, revise the title, and abandon only the first item; do not start work" }.into(), client(calls.clone(), inspect)?, ClaudeModel::Haiku55, NonZeroU32::new(128).unwrap(), run::policy(15_000, policy.request_bytes.get())?, false).await?;
                assert_eq!(calls.load(Ordering::SeqCst), 2);
                let sql = Arc::new(Sqlite::open(&root.join("desk.sqlite"), Synchronous::Full)?);
                let registry = SessionRegistry::open(sql.clone()).await?;
                let sessions = registry.sessions(&policy.scope, policy.workspace_bytes).await?;
                assert_eq!(sessions.len(), 1);
                session = Some(sessions[0].clone());
                let tasks = ScopedTasks::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
                let records = tasks.list().await?;
                assert_eq!(records.len(), 2);
                assert!(records.iter().any(|task| matches!(task.state(), TaskState::Cancelled { .. })));
                assert!(records.iter().any(|task| matches!(task.state(), TaskState::Recorded {})));
                for task in records {
                    assert!(tasks.pending_events(task.binding()).await?.is_empty());
                    let parent = registry.load(&policy.scope, &sessions[0]).await?;
                    assert_eq!(parent.context().revision().as_str(), format!("role.1.{name}"));
                    assert_eq!(parent.context().operating_policy(), legacy.policy(crate::roles::PromptVersion::V2));
                    assert_eq!(task.binding().context(), &parent.context().clone().with_task(task.binding().context().task().clone()));
                    assert_ne!(task.binding().session(), &sessions[0]);
                }
                assert!(TaskAttempts::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?.list().await?.is_empty());
                assert!(ActionStore::open(sql.clone()).await?.scoped(policy.scope.clone()).list(policy.workspace_bytes).await?.is_empty());
                drop((tasks, registry));
                sql.close().await?;
            }
        }
        Ok(())
    })
}
