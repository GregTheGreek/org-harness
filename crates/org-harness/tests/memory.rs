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
