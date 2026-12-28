#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{Tool, ToolContext, ToolInput};
use remorse::{memory::*, *};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn scope() -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new("alice").unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn record(provenance: Provenance) -> MemoryRecord {
    MemoryRecord {
        format: 1,
        space: MemoryScope::organization(&scope()),
        id: MemoryId::new("reference").unwrap(),
        revision: NoteRevision::new(2).unwrap(),
        modified_at_ms: 2_000,
        state: NoteState::Active {
            note: Note {
                title: "Prior diagnosis".into(),
                summary: "Recheck the operating assumptions".into(),
                kind: MemoryKind::Reference,
                document: "Retain the full original Markdown.".into(),
                provenance,
            },
        },
    }
}
fn source(time: Option<i64>) -> SourceReference {
    SourceReference {
        account: AccountId::new("account").unwrap(),
        reference: "record/source".into(),
        observed_at_ms: time,
    }
}
#[test]
fn recall_separates_storage_age_from_all_source_observation_times() -> Result {
    let record = record(Provenance::SourceObservation {
        sources: vec![source(Some(1_000)), source(None), source(Some(4_000))],
    });
    let before = record.clone();
    let recall = MemoryRecall::new(&record, 3_000)?;
    assert_eq!(
        recall.note_modified,
        RelativeTime::Elapsed {
            at_ms: 2_000,
            milliseconds: 1_000
        }
    );
    let RecallEvidence::SourceObservation { sources } = &recall.evidence else {
        return Err("wrong evidence kind".into());
    };
    assert_eq!(
        sources[0].observed,
        RelativeTime::Elapsed {
            at_ms: 1_000,
            milliseconds: 2_000
        }
    );
    assert_eq!(sources[1].observed, RelativeTime::Unknown {});
    assert_eq!(
        sources[2].observed,
        RelativeTime::Ahead {
            at_ms: 4_000,
            milliseconds: 1_000
        }
    );
    assert!(
        recall
            .guidance
            .contains("storage age, never source observation age")
    );
    assert!(recall.guidance.contains("not newly fetched"));
    assert_eq!(record, before);
    Ok(())
}
#[test]
fn recall_retains_inference_uncertainty_and_never_dates_review_or_user_facts_from_storage() -> Result
{
    let inferred = MemoryRecall::new(
        &record(Provenance::Inference {
            sources: vec![source(None)],
            uncertainty: "Association is not causation".into(),
        }),
        3_000,
    )?;
    assert!(
        matches!(inferred.evidence, RecallEvidence::Inference { uncertainty, .. } if uncertainty == "Association is not causation")
    );
    for provenance in [
        Provenance::MemberReview {
            principal: PrincipalId::new("alice")?,
            request: RequestId::new("review")?,
            evidence: "Member reviewed the uncertain diagnosis".into(),
            uncertainty: "Unverified root cause".into(),
        },
        Provenance::UserStatement {
            session: SessionId::new("historical")?,
            request: RequestId::new("historical-prompt")?,
        },
        Provenance::Unknown,
    ] {
        let recall = MemoryRecall::new(&record(provenance), 3_000)?;
        match recall.evidence {
            RecallEvidence::MemberReview {
                observed: RelativeTime::Unknown {},
                uncertainty,
                ..
            } => assert_eq!(uncertainty, "Unverified root cause"),
            RecallEvidence::UserStatement {
                observed: RelativeTime::Unknown {},
                ..
            }
            | RecallEvidence::Unknown {} => {}
            _ => return Err("fabricated observation time".into()),
        }
    }
    Ok(())
}
#[test]
fn recall_surfaces_future_storage_and_full_range_without_clamping() -> Result {
    let mut record = record(Provenance::Unknown);
    let recall = MemoryRecall::new(&record, 1_000)?;
    assert_eq!(
        recall.note_modified,
        RelativeTime::Ahead {
            at_ms: 2_000,
            milliseconds: 1_000
        }
    );
    record.modified_at_ms = i64::MIN;
    assert_eq!(
        MemoryRecall::new(&record, i64::MAX)?.note_modified,
        RelativeTime::Elapsed {
            at_ms: i64::MIN,
            milliseconds: u64::MAX
        }
    );
    let wire = serde_json::to_value(MemoryRecall::new(&record, i64::MAX)?)?;
    assert_eq!(wire["recalled_at_ms"], i64::MAX.to_string());
    assert_eq!(wire["note_modified"]["at_ms"], i64::MIN.to_string());
    assert_eq!(wire["note_modified"]["milliseconds"], u64::MAX.to_string());
    assert!(MemoryRecall::new(&record, -1).is_err());
    record.state = NoteState::Forgotten;
    assert!(MemoryRecall::new(&record, 3_000).is_err());
    record.format = 2;
    assert!(MemoryRecall::new(&record, 3_000).is_err());
    Ok(())
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
async fn read(
    tools: Vec<nanocode_tool_host::FunctionTool>,
    session: &str,
) -> Result<(bool, Value)> {
    let tool = tools
        .iter()
        .find(|tool| tool.definition().name() == "memory_read")
        .ok_or("missing memory read")?;
    let result = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&json!({"id":"reference"}))?),
            ToolContext::new("recall", session, "call", &[], usize::MAX),
        )
        .await?;
    let output = result.output.structured_result();
    let text = output.as_str().ok_or("expected text")?;
    Ok((
        result.success,
        if result.success {
            serde_json::from_str(text)?
        } else {
            Value::String(text.into())
        },
    ))
}
#[test]
fn memory_recall_is_opt_in_scoped_bounded_and_preserves_the_canonical_record() -> Result {
    runtime()?.block_on(async {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../output/memory-recall")
            .join(nanocode::platform::uuid_v4().to_string());
        std::fs::create_dir_all(&root)?;
        let sql = Arc::new(Sqlite::open(&root.join("state.sqlite"), Synchronous::Full)?);
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(MemoryAccess::personal(scope()).with_organization(Access::Write));
        let original = record(Provenance::Inference {
            sources: vec![source(Some(1))],
            uncertainty: "Still a hypothesis".into(),
        });
        let receipt = memory
            .commit(&MemoryMutation {
                space: original.space.clone(),
                id: original.id.clone(),
                expected: None,
                request: RequestId::new("save")?,
                at_ms: original.modified_at_ms,
                replacement: original.state,
            })
            .await?;
        let current = memory.read(&original.space, &original.id).await?;
        let binding = SessionBinding::new(
            SessionId::new("session")?,
            ContextSnapshot::new(
                scope(),
                TaskId::new("task")?,
                AccountId::new("account")?,
                Revision::new("v1")?,
                vec![],
                "Operating policy".into(),
            )?,
        );
        let limits = |bytes| MemoryLimits {
            page_items: NonZeroU32::new(10).unwrap(),
            result_bytes: NonZeroUsize::new(bytes).unwrap(),
        };
        let tools = |bytes| -> std::result::Result<MemoryTools, Error> {
            MemoryTools::new(binding.clone(), memory.clone(), limits(bytes))?
                .with_default_memory_scope(original.space.clone())
        };
        let (ok, legacy) = read(tools(100_000)?.into_tools(), "session").await?;
        assert!(ok);
        assert_eq!(
            serde_json::from_value::<MemoryRecord>(legacy.clone())?,
            current
        );
        assert!(legacy.get("recall").is_none());
        let (ok, mut annotated) = read(
            tools(100_000)?.with_recall_context().into_tools(),
            "session",
        )
        .await?;
        assert!(ok);
        let recall = annotated
            .as_object_mut()
            .ok_or("not object")?
            .remove("recall")
            .ok_or("missing recall")?;
        assert_eq!(annotated, legacy);
        let guidance = recall["guidance"].as_str().unwrap();
        assert!(guidance.contains("scope behind each name"));
        assert!(guidance.contains("cannot prove completion or activation"));
        assert_eq!(recall["evidence"]["kind"], "inference");
        assert_eq!(recall["evidence"]["uncertainty"], "Still a hypothesis");
        assert!(
            recall["recalled_at_ms"].as_str().unwrap().parse::<i64>()? >= current.modified_at_ms
        );
        let exact_legacy_bytes = serde_json::to_vec(&legacy)?.len();
        assert!(
            read(tools(exact_legacy_bytes)?.into_tools(), "session")
                .await?
                .0
        );
        assert!(
            !read(
                tools(exact_legacy_bytes)?
                    .with_recall_context()
                    .into_tools(),
                "session"
            )
            .await?
            .0
        );
        assert!(
            !read(
                tools(100_000)?.with_recall_context().into_tools(),
                "foreign"
            )
            .await?
            .0
        );
        assert_eq!(memory.read(&original.space, &original.id).await?, current);
        assert_eq!(current.revision, receipt.revision);
        Ok(())
    })
}
