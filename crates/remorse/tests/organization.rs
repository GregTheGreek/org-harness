#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use remorse::{memory::*, organization::*, *};
use serde_json::json;
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn scope(member: &str, project: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(member).unwrap(),
        ProjectId::new(project).unwrap(),
    )
}
fn active(project: &str, access: Access) -> Membership {
    Membership::Active {
        project: ProjectId::new(project).unwrap(),
        project_access: access,
        organization_access: Access::Read,
    }
}
fn budget() -> NonZeroUsize {
    NonZeroUsize::new(100_000).unwrap()
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
async fn fixture() -> Result<(OrganizationStore, MemoryStore)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/organization")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(&root.join("org.sqlite"), Synchronous::Full)?);
    Ok((
        OrganizationStore::open(sql.clone(), scope("owner", "executive"), budget()).await?,
        MemoryStore::open(sql).await?,
    ))
}
fn mutation(space: MemoryScope, id: &str, document: &str) -> MemoryMutation {
    MemoryMutation {
        space,
        id: MemoryId::new(id).unwrap(),
        expected: None,
        request: RequestId::new(id).unwrap(),
        at_ms: 100,
        replacement: NoteState::Active {
            note: Note {
                title: id.into(),
                summary: id.into(),
                kind: MemoryKind::Reference,
                document: document.into(),
                provenance: Provenance::Unknown,
            },
        },
    }
}
fn context(member: &str) -> Result<ContextSnapshot> {
    Ok(ContextSnapshot::new(
        scope(member, "executive"),
        TaskId::new("fresh-task")?,
        AccountId::new("local-imports")?,
        Revision::new("current")?,
        vec![],
        "Use relevant knowledge; recheck mutable facts; prepare useful work.".into(),
    )?)
}

#[test]
fn membership_is_scoped_persisted_and_compare_and_swapped() -> Result {
    runtime()?.block_on(async {
        let (directory, _) = fixture().await?;
        let mut org = directory.load().await?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("alice")?,
            active("executive", Access::Write),
        )?;
        let saved = directory.save(&org).await?;
        assert_eq!(saved.revision, 1);
        assert!(matches!(
            directory.save(&org).await,
            Err(Error::RevisionConflict)
        ));
        let mut loaded = directory.load().await?;
        let alice = loaded.access(&PrincipalId::new("alice")?)?;
        alice.check(&MemoryScope::project(&scope("alice", "executive")), true)?;
        assert!(
            alice
                .check(
                    &MemoryScope::organization(&scope("alice", "executive")),
                    true
                )
                .is_err()
        );
        assert!(loaded.authorize_scope(&scope("alice", "foreign")).is_err());
        assert!(
            loaded
                .set_member(
                    &PrincipalId::new("alice")?,
                    PrincipalId::new("mallory")?,
                    active("executive", Access::Write)
                )
                .is_err()
        );
        assert!(
            loaded
                .set_member(
                    &PrincipalId::new("owner")?,
                    PrincipalId::new("owner")?,
                    Membership::Revoked
                )
                .is_err()
        );
        loaded
            .members
            .insert(PrincipalId::new("owner")?, Membership::Revoked);
        assert!(matches!(
            directory.save(&loaded).await,
            Err(Error::InvalidRecord)
        ));
        Ok(())
    })
}

#[test]
fn fresh_member_context_uses_shared_knowledge_without_private_preferences() -> Result {
    runtime()?.block_on(async {
        let (directory, store) = fixture().await?;
        let mut org = directory.load().await?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("alice")?,
            active("executive", Access::Write),
        )?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("bob")?,
            active("executive", Access::Read),
        )?;
        org.set_member(
            &PrincipalId::new("owner")?,
            PrincipalId::new("carol")?,
            active("research", Access::Read),
        )?;
        let org = directory.save(&org).await?;
        let alice = store.scoped(org.access(&PrincipalId::new("alice")?)?);
        let private = mutation(
            MemoryScope::personal(&scope("alice", "executive")),
            "style",
            "private writing preference",
        );
        alice.commit(&private).await?;
        let shared = mutation(
            MemoryScope::project(&scope("alice", "executive")),
            "handoff",
            "Check the current record before changing the CRM.",
        );
        let receipt = alice.commit(&shared).await?;
        let bob = store.scoped(org.access(&PrincipalId::new("bob")?)?);
        assert!(matches!(
            bob.read(&private.space, &private.id).await,
            Err(Error::NotFound)
        ));
        assert!(matches!(
            bob.commit(&shared).await,
            Err(Error::AccessDenied)
        ));
        let selected = [MemorySelection {
            space: shared.space.clone(),
            id: shared.id.clone(),
            revision: receipt.revision,
        }];
        let assembled =
            assemble_context(context("bob")?, &bob, &selected, vec![], &[], budget()).await?;
        assert!(assembled.instructions()?.contains("current record"));
        assert!(
            !assembled
                .instructions()?
                .contains("private writing preference")
        );
        let carol = store.scoped(org.access(&PrincipalId::new("carol")?)?);
        assert!(matches!(
            carol.read(&shared.space, &shared.id).await,
            Err(Error::NotFound)
        ));
        Ok(())
    })
}

#[test]
fn retained_native_tools_refresh_membership_and_knowledge_on_every_call() -> Result {
    runtime()?.block_on(async {
        let (directory, store) = fixture().await?;
        let owner = PrincipalId::new("owner")?;
        let bob = PrincipalId::new("bob")?;
        let mut org = directory.load().await?;
        org.set_member(&owner, bob.clone(), active("executive", Access::Write))?;
        let mut org = directory.save(&org).await?;
        let memory = store.scoped(org.access(&bob)?);
        let shared = mutation(
            MemoryScope::project(&scope("bob", "executive")),
            "shared",
            "Version one",
        );
        let receipt = memory.commit(&shared).await?;
        let binding = SessionBinding::new(SessionId::new("session")?, context("bob")?);
        let tools = MemoryTools::new(
            binding,
            memory.clone(),
            MemoryLimits {
                page_items: NonZeroU32::new(10).unwrap(),
                result_bytes: budget(),
            },
        )?
        .with_membership(directory.clone())
        .into_tools();
        let read = &tools[1];
        let input = json!({"space":shared.space,"id":shared.id});
        let call = || ToolInput::Function(serde_json::value::to_raw_value(&input).unwrap());
        assert!(
            read.execute(
                call(),
                ToolContext::new("check", "session", "read-1", &[], usize::MAX)
            )
            .await?
            .success
        );
        assert!(
            !read
                .execute(
                    call(),
                    ToolContext::new("check", "other-session", "read-2", &[], usize::MAX)
                )
                .await?
                .success
        );
        let mut edit = shared.clone();
        edit.expected = Some(receipt.revision);
        edit.request = RequestId::new("edit")?;
        if let NoteState::Active { note } = &mut edit.replacement {
            note.document = "Version two".into();
        }
        memory.commit(&edit).await?;
        let result = read
            .execute(
                call(),
                ToolContext::new("check", "session", "read-3", &[], usize::MAX),
            )
            .await?;
        assert!(result.success);
        assert!(
            result
                .structured_result()
                .to_string()
                .contains("Version two")
        );
        org.set_member(&owner, bob.clone(), Membership::Revoked)?;
        directory.save(&org).await?;
        assert!(
            !read
                .execute(
                    call(),
                    ToolContext::new("check", "session", "read-4", &[], usize::MAX)
                )
                .await?
                .success
        );
        Ok(())
    })
}

#[test]
fn stale_correction_grant_cannot_write_after_membership_downgrade() -> Result {
    runtime()?.block_on(async {
        let (directory, store) = fixture().await?;
        let owner = PrincipalId::new("owner")?;
        let alice = PrincipalId::new("alice")?;
        let mut org = directory.load().await?;
        org.set_member(&owner, alice.clone(), active("executive", Access::Write))?;
        let mut org = directory.save(&org).await?;
        let memory = store.scoped(org.access(&alice)?);
        let shared = mutation(
            MemoryScope::project(&scope("alice", "executive")),
            "never-written",
            "Not authorized anymore",
        );
        let tool = MemoryTools::new(
            SessionBinding::new(SessionId::new("session")?, context("alice")?),
            memory.clone(),
            MemoryLimits {
                page_items: NonZeroU32::new(10).unwrap(),
                result_bytes: budget(),
            },
        )?
        .with_membership(directory.clone())
        .with_correction(CorrectionGrant::exact(shared.clone())?)?
        .into_tools()
        .pop()
        .unwrap();
        org.set_member(&owner, alice, active("executive", Access::Read))?;
        directory.save(&org).await?;
        let result = tool
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({}))?),
                ToolContext::new("check", "session", "write", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        assert!(matches!(
            memory.read(&shared.space, &shared.id).await,
            Err(Error::NotFound)
        ));
        Ok(())
    })
}

#[test]
fn membership_never_expands_a_personal_only_task_grant() -> Result {
    runtime()?.block_on(async {
        let (directory, store) = fixture().await?;
        let owner = PrincipalId::new("owner")?;
        let alice = PrincipalId::new("alice")?;
        let mut org = directory.load().await?;
        org.set_member(&owner, alice.clone(), active("executive", Access::Write))?;
        let org = directory.save(&org).await?;
        let shared = mutation(
            MemoryScope::project(&scope("alice", "executive")),
            "shared",
            "Not in this task's selection",
        );
        store.scoped(org.access(&alice)?).commit(&shared).await?;
        let tools = MemoryTools::new(
            SessionBinding::new(SessionId::new("session")?, context("alice")?),
            store.scoped(MemoryAccess::personal(scope("alice", "executive"))),
            MemoryLimits {
                page_items: NonZeroU32::new(10).unwrap(),
                result_bytes: budget(),
            },
        )?
        .with_membership(directory)
        .into_tools();
        let result = tools[1]
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(
                    &json!({"space":shared.space,"id":shared.id}),
                )?),
                ToolContext::new("check", "session", "read", &[], usize::MAX),
            )
            .await?;
        assert!(!result.success);
        Ok(())
    })
}

#[test]
fn organization_default_remains_authorized_and_tracks_revocation() -> Result {
    runtime()?.block_on(async {
        let (directory, store) = fixture().await?;
        let owner = PrincipalId::new("owner")?;
        let bob = PrincipalId::new("bob")?;
        let mut org = directory.load().await?;
        org.set_member(&owner, bob.clone(), active("executive", Access::Read))?;
        let mut org = directory.save(&org).await?;
        let space = MemoryScope::organization(&scope("bob", "executive"));
        let shared = mutation(space.clone(), "shared", "Common organization practice");
        store.scoped(org.access(&owner)?).commit(&shared).await?;
        let limits = MemoryLimits {
            page_items: NonZeroU32::new(10).unwrap(),
            result_bytes: budget(),
        };
        assert!(
            MemoryTools::new(
                SessionBinding::new(SessionId::new("personal-only")?, context("bob")?),
                store.scoped(MemoryAccess::personal(scope("bob", "executive"))),
                limits,
            )?
            .with_default_memory_scope(space.clone())
            .is_err()
        );
        let tools = MemoryTools::new(
            SessionBinding::new(SessionId::new("session")?, context("bob")?),
            store.scoped(org.access(&bob)?),
            limits,
        )?
        .with_default_memory_scope(space)?
        .with_membership(directory.clone())
        .into_tools();
        let read = || {
            ToolInput::Function(serde_json::value::to_raw_value(&json!({"id":"shared"})).unwrap())
        };
        let result = tools[1]
            .execute(
                read(),
                ToolContext::new("check", "session", "before", &[], usize::MAX),
            )
            .await?;
        assert!(
            result.success
                && result
                    .structured_result()
                    .to_string()
                    .contains("Common organization practice")
        );
        org.set_member(&owner, bob, Membership::Revoked)?;
        directory.save(&org).await?;
        assert!(
            !tools[1]
                .execute(
                    read(),
                    ToolContext::new("check", "session", "after", &[], usize::MAX)
                )
                .await?
                .success
        );
        Ok(())
    })
}
