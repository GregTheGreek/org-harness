#![cfg(not(target_family = "wasm"))]
use nanocode_durability_core::{Sql, SqlStatement, StoreError, StoreFuture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{artifacts::*, *};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn scope(member: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(member).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn binding(member: &str, session: &str, account: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(session)?,
        ContextSnapshot::new(
            scope(member),
            TaskId::new("report")?,
            AccountId::new(account)?,
            Revision::new("v1")?,
            vec![],
            "Do the authorized work".into(),
        )?,
    ))
}
fn bytes(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).unwrap()
}
fn write(id: &str, expected: Option<u64>, body: &str) -> ArtifactWrite {
    ArtifactWrite {
        id: ArtifactId::new(id).unwrap(),
        expected,
        document: ArtifactDocument {
            title: "Renewal analysis".into(),
            summary: "Unverified synthetic analysis".into(),
            kind: ArtifactKind::Markdown,
            body: body.into(),
            evidence: "Imported synthetic note, revision 1".into(),
            uncertainty: "No live source validation".into(),
        },
    }
}
fn path() -> Result<std::path::PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/artifacts")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("state.sqlite"))
}
async fn open(
    sql: Arc<dyn Sql + Send + Sync>,
    member: &str,
    account: &str,
) -> Result<ScopedArtifacts> {
    Ok(ScopedArtifacts::open(sql, scope(member), AccountId::new(account)?, bytes(10_000)).await?)
}
#[test]
fn versioned_deliverables_survive_restart_and_reject_stale_or_foreign_edits() -> Result {
    runtime()?.block_on(async {
        let path = path()?;
        let sql = Arc::new(Sqlite::open(&path, Synchronous::Full)?);
        let store = open(sql.clone(), "alice", "work").await?;
        let binding = binding("alice", "session", "work")?;
        let first = store
            .write(
                &binding,
                write(
                    "report",
                    None,
                    "# Grounded report\nαβ\n<script>untrusted</script>",
                ),
                1,
            )
            .await?;
        assert_eq!(first.revision, 1);
        assert_eq!(first.filename(), "artifact-report-r1.md");
        assert!(matches!(
            store
                .write(&binding, write("report", None, "duplicate"), 2)
                .await,
            Err(Error::RevisionConflict)
        ));
        let id = first.id;
        let original = store.read(&id, Some(1)).await?;
        store
            .write(&binding, write("report", Some(1), "Revised report"), 2)
            .await?;
        assert_eq!(store.read(&id, Some(1)).await?, original);
        assert!(matches!(
            store
                .write(&binding, write("report", Some(1), "stale"), 3)
                .await,
            Err(Error::RevisionConflict)
        ));
        assert!(matches!(
            store
                .write(&binding, write("report", Some(0), "invalid"), 3)
                .await,
            Err(Error::InvalidInput(_))
        ));
        for (member, account) in [("bob", "work"), ("alice", "other")] {
            let other = open(sql.clone(), member, account).await?;
            assert!(matches!(other.read(&id, None).await, Err(Error::NotFound)));
            assert!(matches!(
                other
                    .write(&binding, write("report", None, "foreign"), 3)
                    .await,
                Err(Error::AccessDenied | Error::NotFound)
            ));
            assert!(
                other
                    .list(None, NonZeroU32::new(1).unwrap(), bytes(10_000))
                    .await?
                    .entries
                    .is_empty()
            );
        }
        drop(store);
        sql.close().await?;
        let sql = Arc::new(Sqlite::open(&path, Synchronous::Full)?);
        let store = open(sql.clone(), "alice", "work").await?;
        assert_eq!(store.read(&id, None).await?.document.body, "Revised report");
        assert_eq!(store.read(&id, Some(1)).await?, original);
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn pagination_budgets_and_document_validation_do_not_silently_drop_content() -> Result {
    runtime()?.block_on(async {
        let sql = Arc::new(Sqlite::open(&path()?, Synchronous::Full)?);
        let store = open(sql.clone(), "alice", "work").await?;
        let binding = binding("alice", "session", "work")?;
        for id in ["a", "b", "c"] {
            store.write(&binding, write(id, None, "body"), 1).await?;
        }
        let page = store
            .list(None, NonZeroU32::new(2).unwrap(), bytes(10_000))
            .await?;
        assert_eq!(page.entries.len(), 2);
        let end = store
            .list(
                page.next.as_ref(),
                NonZeroU32::new(2).unwrap(),
                bytes(10_000),
            )
            .await?;
        assert_eq!(end.entries[0].id.as_str(), "c");
        assert!(end.next.is_none());
        let one = store
            .list(None, NonZeroU32::new(1).unwrap(), bytes(10_000))
            .await?;
        let limited = bytes(serde_json::to_vec(&one)?.len());
        let byte_page = store
            .list(None, NonZeroU32::new(3).unwrap(), limited)
            .await?;
        assert_eq!(byte_page, one);
        let next_byte_page = store
            .list(
                byte_page.next.as_ref(),
                NonZeroU32::new(3).unwrap(),
                limited,
            )
            .await?;
        assert_eq!(next_byte_page.entries[0].id.as_str(), "b");

        assert!(matches!(
            store
                .list(None, NonZeroU32::new(2).unwrap(), bytes(1))
                .await,
            Err(Error::BudgetExceeded { .. })
        ));
        assert!(matches!(
            store
                .write(&binding, write("oversized", None, &"x".repeat(10_001)), 1)
                .await,
            Err(Error::BudgetExceeded { .. })
        ));
        assert!(matches!(
            store.read(&ArtifactId::new("oversized")?, None).await,
            Err(Error::NotFound)
        ));
        for body in ["", "nul\0body"] {
            assert!(
                store
                    .write(&binding, write("invalid", None, body), 1)
                    .await
                    .is_err()
            );
        }
        let mut invalid = write("invalid", None, "not json");
        invalid.document.kind = ArtifactKind::Json;
        assert!(store.write(&binding, invalid, 1).await.is_err());
        assert!(ArtifactId::new("../../private").is_err());
        sql.close().await?;
        Ok(())
    })
}
#[test]
fn concurrent_revisions_have_one_winner_and_keep_both_saved_versions() -> Result {
    runtime()?.block_on(async {
        let sql = Arc::new(Sqlite::open(&path()?, Synchronous::Full)?);
        let store = open(sql.clone(), "alice", "work").await?;
        let binding = binding("alice", "session", "work")?;
        store
            .write(&binding, write("report", None, "base"), 1)
            .await?;
        let mut tasks = Vec::new();
        for body in ["one", "two"] {
            let store = store.clone();
            let binding = binding.clone();
            tasks.push(nanocode_executor::spawn(async move {
                store
                    .write(&binding, write("report", Some(1), body), 2)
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
        assert_eq!(
            store
                .read(&ArtifactId::new("report")?, None)
                .await?
                .info
                .revision,
            2
        );
        assert_eq!(
            store
                .read(&ArtifactId::new("report")?, Some(1))
                .await?
                .document
                .body,
            "base"
        );
        sql.close().await?;
        Ok(())
    })
}
struct LostAck {
    inner: Arc<dyn Sql>,
    once: AtomicBool,
}
impl Sql for LostAck {
    fn call_bound(&self) -> Option<std::time::Duration> {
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
            if operation == "artifacts.write" && self.once.swap(false, Ordering::SeqCst) {
                return Err(StoreError::Backend("lost response".into()));
            }
            Ok(result)
        })
    }
}
#[test]
fn lost_response_requires_readback_instead_of_repeating_the_write() -> Result {
    runtime()?.block_on(async {
        let sql = Arc::new(Sqlite::open(&path()?, Synchronous::Full)?);
        let store = open(
            Arc::new(LostAck {
                inner: sql.clone(),
                once: AtomicBool::new(true),
            }),
            "alice",
            "work",
        )
        .await?;
        let binding = binding("alice", "session", "work")?;
        assert!(matches!(
            store
                .write(&binding, write("report", None, "durable"), 1)
                .await,
            Err(Error::Store(_))
        ));
        assert_eq!(
            store
                .read(&ArtifactId::new("report")?, None)
                .await?
                .document
                .body,
            "durable"
        );
        assert!(matches!(
            store
                .write(&binding, write("report", None, "durable"), 2)
                .await,
            Err(Error::RevisionConflict)
        ));
        assert_eq!(
            store
                .read(&ArtifactId::new("report")?, None)
                .await?
                .info
                .revision,
            1
        );
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn binary_identity_is_over_bytes_and_download_is_explicit() -> Result {
    runtime()?.block_on(async {
        let sql = Arc::new(Sqlite::open(&path()?, Synchronous::Full)?);
        let store = open(sql.clone(), "alice", "work").await?;
        let binding = binding("alice", "session", "work")?;
        let binary = |text: &str| {
            let mut request = write("file", None, text);
            request.document.kind = ArtifactKind::Binary;
            request
        };
        for invalid in [
            "",
            "A===",
            "AB==",
            "AP+AQQ",
            "data:text/plain;base64,QQ==",
            "AA==\n",
        ] {
            assert!(store.write(&binding, binary(invalid), 1).await.is_err());
        }
        for body in [
            "javascript:void(0)",
            "file:///etc/hosts",
            "https://user:private@example.test/",
            "https://example.test/?token=private",
            "https://example.test/\nextra",
        ] {
            let mut link = write("resource", None, body);
            link.document.kind = ArtifactKind::Link;
            assert!(store.write(&binding, link, 1).await.is_err());
        }
        let saved = store.write(&binding, binary("AP+AQQ=="), 1).await?;
        assert_eq!(saved.bytes, 4);
        let artifact = store.read(&saved.id, Some(1)).await?;
        assert_eq!(artifact.document.bytes()?.as_ref(), &[0, 255, 128, 65]);
        assert_eq!(artifact.download()?["base64"], "AP+AQQ==");
        assert!(!artifact.inspection().to_string().contains("AP+AQQ"));
        assert!(matches!(
            store.write(&binding, binary(&"AAAA".repeat(3000)), 2).await,
            Err(Error::BudgetExceeded { .. })
        ));
        sql.close().await?;
        Ok(())
    })
}
