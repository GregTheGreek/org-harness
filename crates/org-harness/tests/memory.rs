#![cfg(not(target_family = "wasm"))]

use nanocode_durability_core::{Sql, SqlStatement, StoreError, StoreFuture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use org_harness::{memory::*, procedures::*, *};
use serde_json::json;
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn scope(user: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(user).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn sql() -> Result<Arc<Sqlite>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/memory")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&path)?;
    Ok(Arc::new(Sqlite::open(
        &path.join("state.sqlite"),
        Synchronous::Full,
    )?))
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn limits(items: u32, bytes: usize) -> MemoryLimits {
    MemoryLimits {
        page_items: NonZeroU32::new(items).unwrap(),
        result_bytes: NonZeroUsize::new(bytes).unwrap(),
    }
}
fn mutation(
    id: &str,
    request: &str,
    expected: Option<NoteRevision>,
    document: &str,
) -> MemoryMutation {
    MemoryMutation {
        space: MemorySpace::personal(&scope("alice")),
        id: MemoryId::new(id).unwrap(),
        request: RequestId::new(request).unwrap(),
        expected,
        at_ms: 100,
        replacement: NoteState::Active {
            note: Note {
                title: "Writing style".into(),
                summary: "Follow-up tone 100%_literal".into(),
                kind: MemoryKind::Preference,
                document: document.into(),
                provenance: Provenance::Unknown,
            },
        },
    }
}
fn context() -> Result<ContextSnapshot> {
    Ok(ContextSnapshot::new(
        scope("alice"),
        TaskId::new("task")?,
        AccountId::new("crm")?,
        Revision::new("v1")?,
        vec![],
        "Complete authorized work.".into(),
    )?)
}

#[test]
fn markdown_is_verbatim_and_index_changes_with_the_record() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = MemoryStore::open(sql).await?;
        let memory = store.scoped(MemoryAccess::personal(scope("alice")));
        let raw = "---\nunknown_field: keep\n---\n# Untyped note\n\n[original](../reference.md)\n";
        let change = mutation("writing", "save-1", None, raw);
        let receipt = memory.commit(&change).await?;
        assert_eq!(receipt, memory.commit(&change).await?);
        let record = memory.read(&change.space, &change.id).await?;
        assert_eq!(record.note()?.document.as_bytes(), raw.as_bytes());
        assert_eq!(record.note()?.provenance, Provenance::Unknown);
        let mut edit = mutation(
            "writing",
            "save-2",
            Some(receipt.revision),
            "Corrected style.",
        );
        if let NoteState::Active { note } = &mut edit.replacement {
            note.title = "New title".into();
        }
        let next = memory.commit(&edit).await?;
        let page = memory
            .search(&change.space, "New title", None, limits(10, 10_000))
            .await?;
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].revision, next.revision);
        assert!(
            memory
                .search(&change.space, "Writing style", None, limits(10, 10_000))
                .await?
                .entries
                .is_empty()
        );
        assert!(matches!(
            memory
                .commit(&mutation(
                    "writing",
                    "stale",
                    Some(receipt.revision),
                    "Lost update"
                ))
                .await,
            Err(Error::RevisionConflict)
        ));
        Ok(())
    })
}

#[test]
fn scope_is_checked_before_reads_searches_and_writes() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = MemoryStore::open(sql).await?;
        let alice = store.scoped(MemoryAccess::personal(scope("alice")));
        let change = mutation("secret", "save", None, "Private preference");
        alice.commit(&change).await?;
        let foreign_org = Scope::new(
            OrganizationId::new("elsewhere")?,
            PrincipalId::new("alice")?,
            ProjectId::new("project")?,
        );
        for foreign in [scope("bob"), foreign_org] {
            let denied = store.scoped(
                MemoryAccess::personal(foreign)
                    .with_project(Access::Write)
                    .with_organization(Access::Write),
            );
            assert!(matches!(
                denied.read(&change.space, &change.id).await,
                Err(Error::NotFound)
            ));
            assert!(matches!(
                denied
                    .search(&change.space, "", None, limits(10, 10_000))
                    .await,
                Err(Error::NotFound)
            ));
            assert!(matches!(
                denied.commit(&change).await,
                Err(Error::AccessDenied)
            ));
        }
        let another_project = Scope::new(
            OrganizationId::new("org")?,
            PrincipalId::new("alice")?,
            ProjectId::new("other")?,
        );
        assert_eq!(
            store
                .scoped(MemoryAccess::personal(another_project))
                .read(&change.space, &change.id)
                .await?
                .note()?
                .document,
            "Private preference"
        );
        Ok(())
    })
}

#[test]
fn shared_notes_require_explicit_host_grants() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = MemoryStore::open(sql).await?;
        let mut change = mutation("procedure", "shared", None, "Shared procedure");
        change.space = MemorySpace::project(&scope("alice"));
        assert!(matches!(
            store
                .scoped(MemoryAccess::personal(scope("alice")))
                .commit(&change)
                .await,
            Err(Error::AccessDenied)
        ));
        store
            .scoped(MemoryAccess::personal(scope("alice")).with_project(Access::Write))
            .commit(&change)
            .await?;
        let bob = store.scoped(MemoryAccess::personal(scope("bob")).with_project(Access::Read));
        assert_eq!(
            bob.read(&change.space, &change.id).await?.note()?.document,
            "Shared procedure"
        );
        assert!(matches!(
            bob.commit(&change).await,
            Err(Error::AccessDenied)
        ));
        Ok(())
    })
}

#[test]
fn forgotten_notes_do_not_reappear_on_stale_or_duplicate_writes() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let original = mutation("forget", "save", None, "Private contents");
        let saved = memory.commit(&original).await?;
        let forget = MemoryMutation {
            expected: Some(saved.revision),
            request: RequestId::new("forget")?,
            replacement: NoteState::Forgotten,
            ..original.clone()
        };
        let deleted = memory.commit(&forget).await?;
        assert_eq!(memory.commit(&original).await?, saved);
        assert!(matches!(
            memory.read(&original.space, &original.id).await,
            Err(Error::NotFound)
        ));
        assert_eq!(
            memory.inspect(&original.space, &original.id).await?.state,
            NoteState::Forgotten
        );
        assert!(
            memory
                .search(&original.space, "", None, limits(10, 10_000))
                .await?
                .entries
                .is_empty()
        );
        assert!(matches!(
            memory
                .commit(&mutation("forget", "recreate", None, "Resurrection"))
                .await,
            Err(Error::RevisionConflict)
        ));
        let explicit = mutation(
            "forget",
            "restore",
            Some(deleted.revision),
            "Explicit restoration",
        );
        memory.commit(&explicit).await?;
        assert_eq!(
            memory
                .read(&explicit.space, &explicit.id)
                .await?
                .note()?
                .document,
            "Explicit restoration"
        );
        Ok(())
    })
}

#[test]
fn request_ids_cannot_be_reused_for_different_edits() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let original = mutation("a", "same-request", None, "First");
        memory.commit(&original).await?;
        assert!(matches!(
            memory
                .commit(&mutation("a", "same-request", None, "Second"))
                .await,
            Err(Error::RequestConflict)
        ));
        assert!(matches!(
            memory
                .commit(&mutation("b", "same-request", None, "Second"))
                .await,
            Err(Error::RequestConflict)
        ));
        assert!(matches!(
            memory.read(&original.space, &MemoryId::new("b")?).await,
            Err(Error::NotFound)
        ));
        Ok(())
    })
}

#[test]
fn search_is_literal_paged_and_never_silently_truncated() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        for id in ["a", "b", "c"] {
            memory.commit(&mutation(id, id, None, "Document")).await?;
        }
        let space = MemorySpace::personal(&scope("alice"));
        let first = memory.search(&space, "%_", None, limits(2, 10_000)).await?;
        assert_eq!(first.entries.len(), 2);
        let second = memory
            .search(&space, "%_", first.next.as_ref(), limits(2, 10_000))
            .await?;
        assert_eq!(second.entries.len(), 1);
        assert!(second.next.is_none());
        assert!(matches!(
            memory.search(&space, "", None, limits(2, 1)).await,
            Err(Error::BudgetExceeded { .. })
        ));
        Ok(())
    })
}

#[test]
fn latest_edit_is_a_scoped_hint_without_changing_the_search_cursor() -> Result {
    runtime()?.block_on(async {
        let sql = sql()?;
        let store = MemoryStore::open(sql.clone()).await?;
        let memory = store.scoped(MemoryAccess::personal(scope("alice")));
        let space = MemorySpace::personal(&scope("alice"));
        let page = || async {
            let index =
                prompt::MemoryIndex::load(&memory, &space, Access::Read, limits(1, 4096)).await?;
            Ok::<_, Error>(serde_json::to_value(index)?)
        };
        for id in ["a", "b", "c", "d"] {
            memory
                .commit(&mutation(id, id, None, "PRIVATE_BODY"))
                .await?;
        }
        assert!(page().await?.get("latest_off_page_edit").is_none());
        let mut edit = mutation("c", "edit-c", Some(NoteRevision::new(1)?), "PRIVATE_BODY");
        edit.at_ms = 101;
        if let NoteState::Active { note } = &mut edit.replacement {
            note.kind = MemoryKind::Reference;
            note.summary = "New routing guide".into();
            note.provenance = Provenance::Inference {
                sources: vec![],
                uncertainty: "PRIVATE_REASON".into(),
            };
        }
        memory.commit(&edit).await?;
        memory
            .commit(&mutation(
                "d",
                "edit-d",
                Some(NoteRevision::new(1)?),
                "PRIVATE_BODY",
            ))
            .await?;
        let index = page().await?;
        assert_eq!(index["entries"].as_array().unwrap().len(), 1);
        assert_eq!(index["next"], "a");
        assert_eq!(index["latest_off_page_edit"]["id"], "c");
        assert_eq!(
            index["latest_off_page_edit"]["summary"],
            "New routing guide"
        );
        assert!(!index.to_string().contains("PRIVATE_"));
        let cursor = MemoryId::new("a")?;
        let next = memory
            .search(&space, "", Some(&cursor), limits(1, 4096))
            .await?;
        assert_eq!(next.entries[0].id.as_str(), "b");
        let reopened = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        assert_eq!(
            reopened.read(&space, &edit.id).await?.note()?.document,
            "PRIVATE_BODY"
        );
        assert_eq!(
            reopened
                .preferences(NonZeroUsize::new(4096).unwrap())
                .await?
                .len(),
            3
        );
        assert!(
            prompt::MemoryIndex::load(
                &memory,
                &MemorySpace::personal(&scope("bob")),
                Access::Read,
                limits(1, 4096)
            )
            .await
            .is_err()
        );
        let mut forget = mutation("c", "forget-c", Some(NoteRevision::new(2)?), "");
        forget.replacement = NoteState::Forgotten;
        memory.commit(&forget).await?;
        assert_eq!(page().await?["latest_off_page_edit"]["id"], "d");
        memory
            .commit(&mutation(
                "b",
                "edit-b",
                Some(NoteRevision::new(1)?),
                "PRIVATE_BODY",
            ))
            .await?;
        assert_eq!(page().await?["latest_off_page_edit"]["id"], "b");
        assert!(matches!(
            prompt::MemoryIndex::load(&memory, &space, Access::Read, limits(1, 1)).await,
            Err(Error::BudgetExceeded { .. })
        ));
        Ok(())
    })
}

#[test]
fn concurrent_editors_have_one_winner() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let receipt = memory
            .commit(&mutation("a", "create", None, "Base"))
            .await?;
        let mut tasks = Vec::new();
        for request in ["one", "two"] {
            let memory = memory.clone();
            tasks.push(nanocode_executor::spawn(async move {
                memory
                    .commit(&mutation("a", request, Some(receipt.revision), request))
                    .await
            }));
        }
        let mut success = 0;
        let mut conflict = 0;
        for task in tasks {
            match task.await? {
                Ok(_) => success += 1,
                Err(Error::RevisionConflict) => conflict += 1,
                Err(error) => return Err(error.into()),
            }
        }
        assert_eq!((success, conflict), (1, 1));
        Ok(())
    })
}

#[test]
fn concurrent_reviewers_only_publish_an_identical_addition_once() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = MemoryStore::open(sql).await?;
        let mut tasks = Vec::new();
        for reviewer in ["alice", "bob"] {
            let scope = scope(reviewer);
            let mut addition = mutation(reviewer, reviewer, None, "State the decision first.");
            addition.space = MemorySpace::organization(&scope);
            let NoteState::Active { note } = &mut addition.replacement else {
                unreachable!()
            };
            note.provenance = SharedReview {
                evidence: format!("Reviewed by {reviewer}"),
                uncertainty: "Single observation".into(),
            }
            .provenance(&scope, &addition.request);
            let memory =
                store.scoped(MemoryAccess::personal(scope).with_organization(Access::Write));
            tasks.push(nanocode_executor::spawn(async move {
                let result = memory.commit(&addition).await;
                (memory, addition, result)
            }));
        }
        let mut results = (0, 0);
        for task in tasks {
            let (memory, addition, result) = task.await?;
            match result {
                Ok(receipt) => {
                    assert_eq!(memory.commit(&addition).await?, receipt);
                    results.0 += 1;
                }
                Err(Error::RevisionConflict) => {
                    assert!(memory.receipt(&addition).await?.is_none());
                    assert!(matches!(
                        memory.read(&addition.space, &addition.id).await,
                        Err(Error::NotFound)
                    ));
                    results.1 += 1;
                }
                Err(error) => return Err(error.into()),
            }
        }
        assert_eq!(results, (1, 1));
        Ok(())
    })
}

struct LostAcknowledgment {
    inner: Arc<dyn Sql>,
    once: AtomicBool,
}
impl Sql for LostAcknowledgment {
    fn call_bound(&self) -> Option<Duration> {
        self.inner.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<nanocode_durability_core::SqlRow>>, StoreError>>
    {
        Box::pin(async move {
            let result = self.inner.transaction(operation, statements).await?;
            if operation == "memory.commit" && self.once.swap(false, Ordering::SeqCst) {
                return Err(StoreError::Backend("injected lost acknowledgment".into()));
            }
            Ok(result)
        })
    }
}

#[test]
fn lost_write_acknowledgment_can_be_reconciled_without_repeating_mutation() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let faulty = Arc::new(LostAcknowledgment {
            inner: sql,
            once: AtomicBool::new(true),
        });
        let memory = MemoryStore::open(faulty)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let change = mutation("a", "write", None, "Durable despite lost acknowledgment");
        assert!(matches!(memory.commit(&change).await, Err(Error::Store(_))));
        let reconciled = memory.commit(&change).await?;
        assert_eq!(reconciled.revision.get(), 1);
        assert_eq!(
            memory.read(&change.space, &change.id).await?.revision,
            reconciled.revision
        );
        Ok(())
    })
}

#[test]
fn selected_context_is_revision_checked_scoped_and_budgeted() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let original = mutation("style", "write", None, "Warm and concise");
        let receipt = memory.commit(&original).await?;
        let selected = [MemorySelection {
            space: original.space.clone(),
            id: original.id.clone(),
            revision: receipt.revision,
        }];
        let snapshot = assemble_context(
            context()?,
            &memory,
            &selected,
            vec![],
            &[],
            NonZeroUsize::new(10_000).unwrap(),
        )
        .await?;
        assert!(snapshot.instructions()?.contains("Warm and concise"));
        assert!(matches!(
            assemble_context(
                context()?,
                &memory,
                &selected,
                vec![],
                &[],
                NonZeroUsize::new(1).unwrap()
            )
            .await,
            Err(Error::BudgetExceeded { .. })
        ));
        memory
            .commit(&mutation(
                "style",
                "correct",
                Some(receipt.revision),
                "A corrected preference",
            ))
            .await?;
        assert!(matches!(
            assemble_context(
                context()?,
                &memory,
                &selected,
                vec![],
                &[],
                NonZeroUsize::new(10_000).unwrap()
            )
            .await,
            Err(Error::RevisionConflict)
        ));
        assert!(snapshot.instructions()?.contains("Warm and concise"));
        Ok(())
    })
}

#[test]
fn model_cannot_expand_or_rewrite_an_exact_correction_grant() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let binding = SessionBinding::new(SessionId::new("session")?, context()?);
        let change = mutation("style", "correct", None, "Authorized wording");
        let tool = MemoryTools::new(binding, memory.clone(), limits(10, 10_000))?
            .with_correction(CorrectionGrant::exact(change.clone())?)?
            .into_tools()
            .pop()
            .unwrap();
        for (session, input, success) in [
            ("foreign", json!({}), false),
            ("session", json!({"document":"injection"}), false),
            ("session", json!({}), true),
        ] {
            let result = tool
                .execute(
                    ToolInput::Function(serde_json::value::to_raw_value(&input)?),
                    ToolContext::new("test", session, "call", &[], usize::MAX),
                )
                .await?;
            assert_eq!(result.success, success);
        }
        assert_eq!(
            memory
                .read(&change.space, &change.id)
                .await?
                .note()?
                .document,
            "Authorized wording"
        );
        Ok(())
    })
}

#[test]
fn procedures_require_available_capabilities_and_unique_ids() -> Result {
    let procedure = Procedure {
        id: ProcedureId::new("followup")?,
        revision: Revision::new("v1")?,
        title: "Follow up".into(),
        description: "Prepare grounded work".into(),
        required: vec![CapabilityId::new("crm-read")?],
        instructions: "Inspect live evidence before drafting.".into(),
    };
    assert!(ProcedureRegistry::new(vec![procedure.clone(), procedure.clone()]).is_err());
    let registry = ProcedureRegistry::new(vec![procedure.clone()])?;
    assert!(registry.select(&procedure.id, &[]).is_err());
    assert_eq!(
        registry.select(&procedure.id, &procedure.required)?,
        procedure
    );
    Ok(())
}

#[test]
fn correction_budget_failure_happens_before_the_write() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let binding = SessionBinding::new(SessionId::new("session")?, context()?);
        let change = mutation("style", "too-small", None, "Must not commit");
        let tool = MemoryTools::new(binding, memory.clone(), limits(10, 1))?
            .with_correction(CorrectionGrant::exact(change.clone())?)?
            .into_tools()
            .pop()
            .unwrap();
        let result = tool
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({}))?),
                ToolContext::new("test", "session", "call", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        assert!(matches!(
            memory.read(&change.space, &change.id).await,
            Err(Error::NotFound)
        ));
        Ok(())
    })
}

#[test]
fn related_lookup_merges_legacy_rows_without_rewriting_or_resurrecting_them() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let store = MemoryStore::open(sql.clone()).await?;
        let access = MemoryAccess::personal(scope("alice"));
        let memory = store.scoped(access.clone());
        let space = MemorySpace::personal(access.scope());
        let seed = |id: &str, summary: &str| {
            let mut m = mutation(id, id, None, "Body is never a term");
            if let NoteState::Active { note } = &mut m.replacement {
                note.title = "Site handoff".into();
                note.summary = summary.into();
            }
            m
        };
        let original = seed("z", "İzmir warehouse");
        let saved = memory.commit(&original).await?;
        for id in ["a", "c", "b"] {
            memory.commit(&seed(id, "İzmir")).await?;
        }
        sql.transaction(
            "fixture.upgrade",
            &[SqlStatement {
                sql: "DELETE FROM org_memory_terms",
                params: vec![],
            }],
        )
        .await?;
        let current = MemoryStore::open(sql.clone()).await?.scoped(access);
        current.commit(&seed("d", "Warehouse")).await?;
        let query = "İZMIR warehouse";
        let page = limits(1, 10_000);
        let preview = current
            .related_with_preview(&space, "BODY warehouse", None, page)
            .await?;
        assert_eq!(preview.entries[0].entry.id, MemoryId::new("d")?);
        let next = preview.next.as_deref().unwrap();
        assert!(
            current
                .related(&space, "BODY warehouse", Some(next), page)
                .await
                .is_err()
        );
        let legacy = current
            .related_with_preview(&space, "BODY warehouse", Some(next), page)
            .await?;
        assert_eq!(legacy.entries[0].entry.id, original.id);
        assert_eq!(legacy.entries[0].matched, ["body", "warehouse"]);
        assert!(!serde_json::to_string(&legacy)?.contains("never a term"));
        let mut after = None;
        let mut ids = vec![];
        loop {
            let matches = current
                .related(&space, query, after.as_deref(), page)
                .await?;
            ids.extend(matches.entries.into_iter().map(|item| item.entry.id));
            after = matches.next;
            if after.is_none() {
                break;
            }
        }
        assert_eq!(
            ids.iter().map(MemoryId::as_str).collect::<Vec<_>>(),
            ["z", "a", "b", "c", "d"]
        );
        assert!(
            current
                .related(&space, "Body", None, page)
                .await?
                .entries
                .is_empty()
        );
        assert!(current.related(&space, "---", None, page).await.is_err());
        assert!(matches!(
            current.related(&space, query, None, limits(1, 1)).await,
            Err(Error::BudgetExceeded { .. })
        ));
        assert!(matches!(
            current
                .related(&MemorySpace::personal(&scope("bob")), query, None, page)
                .await,
            Err(Error::NotFound)
        ));
        let terms = |id: &'static str| async {
            sql.transaction(
                "fixture.postings",
                &[SqlStatement {
                    sql: "SELECT term FROM org_memory_terms WHERE id=$1",
                    params: vec![id],
                }],
            )
            .await
        };
        assert!(terms("z").await?[0].is_empty());
        let mut change = seed("z", "Replacement");
        change.expected = Some(saved.revision);
        change.request = RequestId::new("replace")?;
        let revised = current.commit(&change).await?;
        current.commit(&original).await?;
        let mut conflict = change.clone();
        conflict.request = RequestId::new("stale")?;
        conflict.replacement = original.replacement.clone();
        assert!(current.commit(&conflict).await.is_err());
        assert_eq!(
            current
                .related(&space, "replacement", None, page)
                .await?
                .entries[0]
                .entry
                .id,
            original.id
        );
        let mut forget = change.clone();
        forget.expected = Some(revised.revision);
        forget.request = RequestId::new("forget")?;
        forget.replacement = NoteState::Forgotten;
        current.commit(&forget).await?;
        current.commit(&change).await?;
        assert!(
            current
                .related(&space, "replacement", None, page)
                .await?
                .entries
                .is_empty()
        );
        assert!(terms("z").await?[0].is_empty());
        Ok(())
    })
}

#[test]
fn compare_surfaces_a_specific_difference_without_resolving_ambiguity() {
    let NoteState::Active { mut note } =
        mutation("id", "req", None, "Returns\nRoute: North").replacement
    else {
        unreachable!()
    };
    assert_eq!(
        note.compare("Returns\r\nRoute: North\r\n"),
        Comparison::SameText
    );
    assert_eq!(
        note.compare("Route: South"),
        Comparison::PossibleConflict {
            basis: Basis::DifferentValues,
            line: 2,
            other_line: 1
        }
    );
    for text in [
        "Delivery: South",
        "Route: North\nRoute: South",
        "Routing south",
        "",
    ] {
        assert_eq!(note.compare(text), Comparison::Unresolved);
    }
    note.document = "Always notify support.".into();
    assert_eq!(
        note.compare("Never notify support."),
        Comparison::PossibleConflict {
            basis: Basis::OppositeInstructions,
            line: 1,
            other_line: 1
        }
    );
    assert_eq!(
        note.compare("Never notify support on holidays."),
        Comparison::Unresolved
    );
}

#[test]
fn distinctive_terms_find_a_distant_note_among_many_partial_matches() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory=MemoryStore::open(sql.clone()).await?.scoped(MemoryAccess::personal(scope("alice")));
        let seed = mutation("common","seed",None,"Unrelated");
        memory.commit(&seed).await?;
        let mut rare = mutation("z-guide","rare",None,"Read to verify");
        if let NoteState::Active{note} = &mut rare.replacement {
            note.summary="Mailing conventions for Lisbon".into();
        }
        memory.commit(&rare).await?;
        sql.transaction("fixture.populate",&[
            SqlStatement{sql:"CREATE TEMP TABLE fixtures AS WITH RECURSIVE seq(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM seq WHERE x<10000) SELECT 'a-' || x AS id FROM seq",params:vec![]},
            SqlStatement{sql:"INSERT INTO org_memory SELECT m.space,f.id,m.revision,m.state,m.search_text,json_replace(m.record,'$.id',f.id) FROM org_memory m CROSS JOIN fixtures f WHERE m.id='common'",params:vec![]},
            SqlStatement{sql:"INSERT INTO org_memory_terms SELECT t.space,f.id,t.revision,t.term FROM org_memory_terms t CROSS JOIN fixtures f WHERE t.id='common'",params:vec![]},
        ]).await?;
        let rows=sql.transaction("fixture.index",&[SqlStatement{
            sql:"SELECT count(DISTINCT id) FROM org_memory_terms WHERE term='p'",params:vec![]
        }]).await?;
        assert_eq!(rows[0][0][0].as_deref(),Some("10002"));
        let preview=memory.related_with_preview(&seed.space,"writing VERIFY writing",None,limits(1,1024)).await?;
        assert_eq!(preview.entries[0].entry.id,rare.id);
        assert_eq!(preview.entries[0].matched,["verify","writing"]);
        let page=memory.related(&seed.space,"writing LISBON writing",None,limits(1,1024)).await?;
        assert_eq!(page.entries[0].entry.id,rare.id);
        assert_eq!(page.entries[0].matched,["lisbon","writing"]);
        assert!(page.next.is_some());
        Ok(())
    })
}

#[test]
fn opening_words_are_scoped_bounded_and_removed_with_the_revision() -> Result {
    let sql = sql()?;
    runtime()?.block_on(async {
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope("alice")));
        let first = mutation(
            "note",
            "seed",
            None,
            &format!("{}  \t   Écho\n{}", "🦉".repeat(116), "other"),
        );
        let saved = memory.commit(&first).await?;
        let page = limits(1, 1024);
        let result = memory
            .related_with_preview(&first.space, "ÉCHO other", None, page)
            .await?;
        assert_eq!(result.entries[0].matched, ["écho"]);
        assert!(
            memory
                .related_with_preview(&MemorySpace::personal(&scope("bob")), "Écho", None, page)
                .await
                .is_err()
        );
        let next = mutation(
            "note",
            "replace",
            Some(saved.revision),
            &format!("{} Last", "a".repeat(235)),
        );
        let replaced = memory.commit(&next).await?;
        let result = memory
            .related_with_preview(&first.space, "Écho Last", None, page)
            .await?;
        assert_eq!(result.entries[0].matched, ["last"]);
        assert_eq!(result.entries[0].entry.revision, replaced.revision);
        let mut forget = mutation("note", "forget", Some(replaced.revision), "");
        forget.replacement = NoteState::Forgotten;
        memory.commit(&forget).await?;
        memory.commit(&first).await?;
        assert!(
            memory
                .related_with_preview(&first.space, "Écho Last", None, page)
                .await?
                .entries
                .is_empty()
        );
        Ok(())
    })
}
