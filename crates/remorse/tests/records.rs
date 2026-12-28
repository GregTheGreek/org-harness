#![cfg(not(target_family = "wasm"))]
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{records::*, *};
use std::{num::NonZeroUsize, sync::Arc};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn scope(principal: &str) -> Scope {
    Scope::new(
        OrganizationId::new("org").unwrap(),
        PrincipalId::new(principal).unwrap(),
        ProjectId::new("project").unwrap(),
    )
}
fn state() -> ScopeRecords {
    ScopeRecords::new(scope("owner"), AccountId::new("imports").unwrap())
}
fn import(state: &mut ScopeRecords, text: &str) -> Result {
    Ok(state.apply(
        Command::Import {
            id: "notes".into(),
            title: "Meeting".into(),
            content: text.into(),
        },
        10,
    )?)
}

fn inference(revision: u64, evidence: &str) -> Command {
    Command::ProposeInference {
        source: "notes".into(),
        source_revision: revision,
        excerpt: evidence.into(),
        title: "Working pattern".into(),
        summary: "A possible recurring follow-up".into(),
        document: "Client may expect follow-up.".into(),
        uncertainty: "Based on one imported note; not independently checked.".into(),
    }
}

#[test]
fn shared_learning_preserves_audience_review_and_inference_without_private_source_ids() -> Result {
    use remorse::memory::{MemoryKind, MemoryScope, NoteState, Provenance};
    let mut state = state();
    import(
        &mut state,
        "Client requested follow-up. Private source detail.",
    )?;
    state.apply(inference(1, "Client requested follow-up."), 12)?;
    let id = state.candidates.keys().next().unwrap().clone();
    let review = |evidence: &str| Command::AcceptSharedLearning {
        id: id.clone(),
        title: "Operating practice".into(),
        summary: "Reviewed guidance".into(),
        document: "Review follow-up needs.".into(),
        audience: SharedAudience::Organization,
        evidence: evidence.into(),
        uncertainty: "One reviewed account, check current facts.".into(),
    };
    assert!(state.apply(review(""), 13).is_err());
    assert!(matches!(
        state.candidates[&id].state,
        LearningState::Proposed
    ));
    state.apply(review("Reviewed internal guidance"), 14)?;
    let LearningState::Writing { mutation } = &state.candidates[&id].state else {
        panic!("expected reviewed shared mutation");
    };
    assert_eq!(mutation.space, MemoryScope::organization(&state.scope));
    let NoteState::Active { note } = &mutation.replacement else {
        panic!("expected active note");
    };
    assert_eq!(note.kind, MemoryKind::Observation);
    let Provenance::MemberReview {
        principal,
        evidence,
        uncertainty,
        ..
    } = &note.provenance
    else {
        panic!("shared attribution must be reviewer-bound");
    };
    assert_eq!(principal, state.scope.principal());
    assert_eq!(evidence, "Reviewed internal guidance");
    assert!(uncertainty.contains("Model-proposed interpretation"));
    let encoded = serde_json::to_string(mutation)?;
    assert!(!encoded.contains("Private source detail"));
    assert!(!encoded.contains("import:notes"));
    assert_eq!(state.format, 2);
    Ok(())
}

#[test]
fn shared_exact_excerpt_uses_format_two_even_without_model_inference() -> Result {
    let mut state = state();
    import(&mut state, "# Practice\nReview current records.")?;
    state.sweep(12)?;
    let id = state.candidates.keys().next().unwrap().clone();
    assert_eq!(state.format, 1);
    state.apply(
        Command::AcceptSharedLearning {
            id,
            title: "Practice".into(),
            summary: "Project guidance".into(),
            document: "Review current records.".into(),
            audience: SharedAudience::Project,
            evidence: "Reviewed guidance".into(),
            uncertainty: "Check whether current".into(),
        },
        13,
    )?;
    assert_eq!(state.format, 2);
    state.format = 1;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-format-shared")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let store = RecordStore::open(
                sql,
                state.scope.clone(),
                state.account.clone(),
                NonZeroUsize::new(100_000).unwrap(),
            )
            .await?;
            assert!(matches!(store.save(&state).await, Err(Error::AccessDenied)));
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })?;
    Ok(())
}

#[test]
fn inferred_learning_requires_current_evidence_and_reviewed_inference_provenance() -> Result {
    use remorse::memory::{MemoryKind, NoteState, Provenance};
    let mut state = state();
    import(&mut state, "Client requested follow-up. Another sentence.")?;
    assert!(state.apply(inference(1, "Not in source"), 11).is_err());
    assert!(
        state
            .apply(inference(2, "Client requested follow-up."), 11)
            .is_err()
    );
    assert_eq!(state.format, 1);
    state.apply(inference(1, "Client requested follow-up."), 12)?;
    assert_eq!(state.format, 2);
    let id = state.candidates.keys().next().unwrap().clone();
    state.apply(inference(1, "Client requested follow-up."), 13)?;
    assert_eq!(state.candidates.len(), 1);
    state.sweep(14)?;
    assert!(state.candidates[&id].current);
    state.apply(
        Command::AcceptLearning {
            id: id.clone(),
            title: "Reviewed".into(),
            summary: "Reviewed context".into(),
            document: "Client requested follow-up.".into(),
        },
        15,
    )?;
    let LearningState::Writing { mutation } = &state.candidates[&id].state else {
        panic!("review should prepare a memory mutation");
    };
    let NoteState::Active { note } = &mutation.replacement else {
        panic!("reviewed inference must be active");
    };
    assert_eq!(note.kind, MemoryKind::Observation);
    let Provenance::Inference {
        sources,
        uncertainty,
    } = &note.provenance
    else {
        panic!("model interpretation must never become an exact observation");
    };
    assert_eq!(sources.len(), 1);
    assert!(uncertainty.contains("Model-proposed"));
    assert!(uncertainty.contains("not independently checked"));
    assert_eq!(
        mutation.space,
        remorse::memory::MemoryScope::personal(&state.scope)
    );
    Ok(())
}

#[test]
fn inferred_learning_respects_pause_source_revisions_and_dismissal() -> Result {
    let mut state = state();
    import(&mut state, "Client requested follow-up. First version.")?;
    state.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: true,
        },
        11,
    )?;
    assert!(
        state
            .apply(inference(1, "Client requested follow-up."), 12)
            .is_err()
    );
    state.apply(
        Command::Settings {
            learning_enabled: true,
            attention_enabled: true,
        },
        13,
    )?;
    state.apply(inference(1, "Client requested follow-up."), 14)?;
    let id = state.candidates.keys().next().unwrap().clone();
    import(&mut state, "Client requested follow-up. Second version.")?;
    assert!(!state.candidates[&id].current);
    state.sweep(15)?;
    assert!(!state.candidates[&id].current);
    assert!(
        state
            .apply(inference(1, "Client requested follow-up."), 16)
            .is_err()
    );
    state.apply(inference(2, "Client requested follow-up."), 17)?;
    assert!(state.candidates[&id].current);
    assert_eq!(state.candidates[&id].source_revision, 2);
    state.apply(
        Command::DismissLearning {
            id: id.clone(),
            reason: "Not durable".into(),
        },
        18,
    )?;
    state.apply(inference(2, "Client requested follow-up."), 19)?;
    assert!(matches!(
        state.candidates[&id].state,
        LearningState::Dismissed { .. }
    ));
    Ok(())
}

#[test]
fn records_format_upgrade_reopens_and_rejects_a_forged_legacy_record() -> Result {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-format")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let store = RecordStore::open(
                sql,
                scope("owner"),
                AccountId::new("imports")?,
                NonZeroUsize::new(100_000).unwrap(),
            )
            .await?;
            let mut legacy = store.load().await?;
            import(&mut legacy, "Client requested follow-up. More context.")?;
            let mut current = store.save(&legacy).await?;
            assert_eq!(store.load().await?.format, 1);
            current.apply(inference(1, "Client requested follow-up."), 20)?;
            let migrated = store.save(&current).await?;
            let reopened = store.load().await?;
            assert_eq!(reopened.format, 2);
            assert!(
                reopened
                    .candidates
                    .values()
                    .next()
                    .unwrap()
                    .inference
                    .is_some()
            );
            let mut forged = migrated;
            forged.format = 1;
            assert!(matches!(
                store.save(&forged).await,
                Err(Error::AccessDenied)
            ));
            assert_eq!(store.load().await?.format, 2);
            Ok(())
        })
}

#[test]
fn learning_tool_enforces_session_scope_evidence_pause_and_budget_before_writing() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/learning-tools")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let budget = NonZeroUsize::new(100_000).unwrap();
            let store = RecordStore::open(sql.clone(), scope("owner"), AccountId::new("imports")?, budget).await?;
            let mut state = store.load().await?;
            import(&mut state, "Client requested follow-up. More context.")?;
            store.save(&state).await?;
            let binding = |owner, account| -> Result<SessionBinding> {
                Ok(SessionBinding::new(SessionId::new("s")?, ContextSnapshot::new(
                    scope(owner), TaskId::new("t")?, AccountId::new(account)?, Revision::new("v1")?, vec![], "Policy".into()
                )?))
            };
            let valid = json!({"source":"notes","source_revision":1,"excerpt":"Client requested follow-up.","title":"Follow-up","summary":"Possible expectation","document":"Client may expect a follow-up.","uncertainty":"One note; unverified."});
            let memory=memory::MemoryStore::open(sql.clone()).await?.scoped(memory::MemoryAccess::personal(scope("owner")));
            let space=memory::MemoryScope::personal(&scope("owner"));
            let original=serde_json::from_value(json!({"id":"expectation","space":space,"request":"initial","at_ms":1,"replacement":{"state":"active","note":{"title":"Initial","summary":"Follow-up","kind":"reference","provenance":{"kind":"unknown"},"document":valid["document"]}}}))?;
            memory.commit(&original).await?;
            let directory=organization::OrganizationStore::open(sql,scope("owner"),budget).await?;
            let correction = learning_tools_with_memory(binding("owner","imports")?,store.clone(),budget,memory.clone(),directory.clone(),None)?;
            let mut repeat = valid.clone();
            repeat["target"]=json!({"space":space,"id":"expectation","revision":1});
            for (excerpt,ok) in [("Fabricated evidence",false),("Client requested follow-up.",true)] {
                repeat["excerpt"]=json!(excerpt);
                let result=correction[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&repeat)?), ToolContext::new("test","s","c",&[],usize::MAX)).await?;
                assert_eq!(result.success,ok);
                if ok { assert!(result.output.structured_result().to_string().contains("unchanged")); }
                assert!(store.load().await?.candidates.is_empty());
            }
            let tools = learning_tools(binding("owner", "imports")?, store.clone(), budget);
            for (session, args) in [
                ("foreign", valid.clone()),
                ("s", json!({"source":"notes","source_revision":2,"excerpt":"Client requested follow-up.","title":"Follow-up","summary":"Summary","document":"Inference","uncertainty":"Unverified"})),
                ("s", json!({"source":"notes","source_revision":1,"excerpt":"Fabricated evidence","title":"Follow-up","summary":"Summary","document":"Inference","uncertainty":"Unverified"})),
            ] {
                let result = tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&args)?), ToolContext::new("test",session,"c",&[],usize::MAX)).await?;
                assert!(!result.success);
            }
            for (owner, account, limit) in [("other", "imports", budget), ("owner", "other", budget), ("owner", "imports", NonZeroUsize::new(1).unwrap())] {
                let wrong = learning_tools(binding(owner, account)?, store.clone(), limit);
                let result = wrong[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&valid)?), ToolContext::new("test","s","c",&[],usize::MAX)).await?;
                assert!(!result.success);
            }
            assert!(store.load().await?.candidates.is_empty());
            let mut paused = store.load().await?;
            paused.apply(Command::Settings { learning_enabled: false, attention_enabled: true }, 20)?;
            let mut paused = store.save(&paused).await?;
            let result = tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&valid)?), ToolContext::new("test","s","c",&[],usize::MAX)).await?;
            assert!(!result.success);
            assert!(store.load().await?.candidates.is_empty());
            paused.apply(Command::Settings { learning_enabled: true, attention_enabled: true }, 21)?;
            store.save(&paused).await?;
            for _ in 0..2 {
                let result = tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&valid)?), ToolContext::new("test","s","c",&[],usize::MAX)).await?;
                assert!(result.success);
            }
            let state = store.load().await?;
            assert_eq!(state.candidates.len(), 1);
            assert_eq!(state.format, 2);
            assert!(matches!(state.candidates.values().next().unwrap().state, LearningState::Proposed));
            let chat = |request, prompt: &str| learning_tools_with_memory(binding("owner","imports").unwrap(),store.clone(),budget,memory.clone(),directory.clone(),Some(CurrentTurn {request: RequestId::new(request).unwrap(),prompt:prompt.into()}));
            let current = chat("remember-1", "Please remember: I prefer short replies. Use UTC.")?;
            let required = |tool: &nanocode_tool_host::FunctionTool| serde_json::to_value(tool.definition().parameters()).map(|schema| schema["required"].to_string()).unwrap_or_default();
            assert!(required(&current[0]).contains("excerpt") && !required(&current[0]).contains("source"));
            assert!(required(&tools[0]).contains("\"source\""));
            let remember = |excerpt: &str| json!({"excerpt":excerpt,"title":"Reply length","summary":"Prefers short replies","document":"Keep replies short.","uncertainty":"Stated once."});
            async fn invoke(tool: &nanocode_tool_host::FunctionTool, args: serde_json::Value) -> Option<serde_json::Value> {
                let result = tool.execute(ToolInput::Function(serde_json::value::to_raw_value(&args).unwrap()), ToolContext::new("test","s","c",&[],usize::MAX)).await.unwrap();
                result.success.then(|| serde_json::from_str(result.output.structured_result().as_str().unwrap()).unwrap())
            }
            assert!(invoke(&current[0], remember("I prefer long replies.")).await.is_none());
            let mut add = remember("I prefer short replies.");
            add["preference"] = json!(true);
            let saved = invoke(&current[0], add.clone()).await.unwrap();
            assert_eq!(saved["status"], "saved");
            assert_eq!(saved["receipt"]["revision"], 1);
            assert_eq!(invoke(&current[0], add.clone()).await.unwrap(), saved);
            let id: MemoryId = serde_json::from_value(saved["id"].clone())?;
            let note = memory.read(&space, &id).await?;
            assert_eq!(note.note()?.kind, memory::MemoryKind::Preference);
            assert_eq!(note.note()?.document, "Keep replies short.");
            assert!(matches!(note.note()?.provenance, memory::Provenance::Inference { .. }));
            let target = json!({"space":space,"id":id,"revision":1});
            let later = chat("remember-2", "Actually include the details now.")?;
            let edit = json!({"excerpt":"include the details","title":"Reply length","summary":"Include details","document":"Give detailed replies.","uncertainty":"Stated once.","target":target});
            let mut other = edit.clone();
            other["target"]["space"] = json!(memory::MemoryScope::organization(&scope("owner")));
            assert!(invoke(&later[0], other).await.is_none());
            let revised = invoke(&later[0], edit.clone()).await.unwrap();
            assert_eq!(revised["receipt"]["revision"], 2);
            assert_eq!(memory.read(&space, &id).await?.note()?.document,"Give detailed replies.");
            let last = chat("remember-3", "The reply length rule no longer applies.")?;
            let mut forget = json!({"excerpt":"no longer applies","forget":true,"target":target});
            assert!(invoke(&last[0],forget.clone()).await.is_none());
            assert!(invoke(&last[0],json!({"excerpt":"no longer applies","forget":true})).await.is_none());
            forget["target"]["revision"] = json!(2);
            let removed = invoke(&last[0], forget.clone()).await.unwrap();
            assert_eq!(removed["status"],"forgotten");
            assert_eq!(invoke(&last[0], forget).await.unwrap(),removed);
            assert_eq!(invoke(&current[0],add).await.unwrap()["status"],"superseded");
            assert_eq!(invoke(&later[0],edit).await.unwrap()["current"],false);
            assert!(memory.read(&space,&id).await.is_err());
            assert_eq!(memory.inspect(&space,&id).await?.state, memory::NoteState::Forgotten);
            let mut again = remember("Please remember: I prefer short replies.");
            again["summary"] = json!("Brevity preferred");
            assert!(invoke(&current[0], again).await.is_none());
            assert!(invoke(&later[0], remember("the details now")).await.is_none());
            let second = json!({"excerpt":"Use UTC.","title":"Time zone","summary":"Use UTC","document":"Use UTC.","uncertainty":"Stated once."});
            assert_eq!(invoke(&current[0], second).await.unwrap()["status"],"saved");
            let fresh = chat("remember-4", "I prefer short replies.")?;
            assert_eq!(invoke(&fresh[0],remember("I prefer short replies.")).await.unwrap()["status"],"saved");
            assert_eq!(store.load().await?.candidates.len(),1);
            let mut paused=store.load().await?;
            paused.apply(Command::Settings { learning_enabled: false, attention_enabled: true }, 22)?;
            store.save(&paused).await?;
            assert!(invoke(&current[0],remember("I prefer short replies.")).await.is_none());
            let without = tools[0].execute(ToolInput::Function(serde_json::value::to_raw_value(&remember("I prefer short replies."))?), ToolContext::new("test","s","c",&[],usize::MAX)).await?;
            assert!(!without.success);
            Ok(())
        })
}

#[test]
fn learning_is_incremental_exact_and_never_promotes_itself() -> Result {
    let mut state = state();
    import(
        &mut state,
        "# Context\nClient prefers Tuesday.\n# Tasks\n- [ ] Send agenda",
    )?;
    state.sweep(20)?;
    assert_eq!(state.candidates.len(), 2);
    assert_eq!(state.attention.len(), 1);
    let candidate = state
        .candidates
        .values()
        .find(|c| c.title == "Context")
        .unwrap()
        .clone();
    assert_eq!(candidate.excerpt, "Client prefers Tuesday.");
    assert!(matches!(candidate.state, LearningState::Proposed));
    state.apply(
        Command::DismissLearning {
            id: candidate.id.clone(),
            reason: "Not useful".into(),
        },
        21,
    )?;
    state.sweep(22)?;
    assert_eq!(state.last_sweep.as_ref().unwrap().new_candidates, 0);
    import(
        &mut state,
        "# Context\nClient prefers Tuesday.\n# Tasks\n- [ ] Send agenda\n- [ ] Confirm location",
    )?;
    state.sweep(30)?;
    assert!(matches!(
        state.candidates[&candidate.id].state,
        LearningState::Dismissed { .. }
    ));
    assert_eq!(state.last_sweep.unwrap().new_candidates, 1);
    Ok(())
}

#[test]
fn pause_is_sticky_and_revised_candidates_cannot_be_accepted() -> Result {
    let mut state = state();
    import(&mut state, "Old fact\n- [ ] Old task")?;
    state.sweep(20)?;
    let id = state.candidates.keys().next().unwrap().clone();
    state.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: false,
        },
        21,
    )?;
    import(&mut state, "New fact\n- [ ] New task")?;
    assert!(!state.candidates[&id].current);
    state.sweep(30)?;
    assert_eq!(state.candidates.len(), 1);
    assert_eq!(state.attention.len(), 1);
    assert!(!state.attention_enabled);
    assert!(
        state
            .apply(
                Command::AcceptLearning {
                    id,
                    title: "Old".into(),
                    summary: "Old".into(),
                    document: "Old fact".into()
                },
                31
            )
            .is_err()
    );
    state.apply(
        Command::Settings {
            learning_enabled: true,
            attention_enabled: true,
        },
        40,
    )?;
    state.sweep(41)?;
    assert_eq!(state.candidates.values().filter(|c| c.current).count(), 1);
    assert_eq!(
        state.attention.values().filter(|a| a.visible(41)).count(),
        1
    );
    Ok(())
}

#[test]
fn suppression_snooze_and_completion_survive_sweeps() -> Result {
    let mut state = state();
    import(
        &mut state,
        "- [ ] Contact team\n```md\n- [ ] Not an actual task\n```\n> - [ ] Quoted task\n- [x] Done already",
    )?;
    state.sweep(20)?;
    assert_eq!(state.attention.len(), 1);
    let id = state.attention.keys().next().unwrap().clone();
    state.apply(
        Command::Attention {
            id: id.clone(),
            decision: AttentionDecision::Snooze { until_ms: 100 },
        },
        30,
    )?;
    state.sweep(40)?;
    assert!(!state.attention[&id].visible(99));
    assert!(state.attention[&id].visible(100));
    state.apply(
        Command::Attention {
            id: id.clone(),
            decision: AttentionDecision::Dismiss {
                reason: "Already covered".into(),
            },
        },
        110,
    )?;
    state.sweep(120)?;
    assert!(!state.attention[&id].visible(120));
    import(&mut state, "- [x] Contact team")?;
    state.sweep(130)?;
    assert!(matches!(
        state.attention[&id].state,
        AttentionState::Withdrawn
    ));
    import(&mut state, "- [ ] Contact team")?;
    state.sweep(140)?;
    assert!(state.attention[&id].visible(140));
    Ok(())
}

#[test]
fn caller_deadlines_are_not_inferred_from_document_prose() -> Result {
    let mut state = state();
    import(
        &mut state,
        "Please do this tomorrow.\n- [ ] Review before Friday",
    )?;
    state.sweep(20)?;
    assert!(state.attention.values().next().unwrap().due_at_ms.is_none());
    state.apply(
        Command::AddReminder {
            id: "r".into(),
            title: "Review".into(),
            due_at_ms: 100,
        },
        21,
    )?;
    assert!(!state.attention["r"].visible(99));
    assert!(state.attention["r"].visible(100));
    Ok(())
}

#[test]
fn state_is_scoped_bounded_and_compare_and_swapped() -> Result {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-tests")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let store = RecordStore::open(
                sql.clone(),
                scope("owner"),
                AccountId::new("imports")?,
                NonZeroUsize::new(100000).unwrap(),
            )
            .await?;
            let mut initial = store.load().await?;
            import(&mut initial, "# Topic\nEvidence")?;
            let first = store.save(&initial).await?;
            assert!(matches!(
                store.save(&initial).await,
                Err(Error::RevisionConflict)
            ));
            assert_eq!(store.load().await?.revision, first.revision);
            let other = RecordStore::open(
                sql.clone(),
                scope("stranger"),
                AccountId::new("imports")?,
                NonZeroUsize::new(100000).unwrap(),
            )
            .await?;
            assert!(other.load().await?.sources.is_empty());
            assert!(matches!(other.save(&first).await, Err(Error::AccessDenied)));
            let tiny = RecordStore::open(
                sql,
                scope("owner"),
                AccountId::new("imports")?,
                NonZeroUsize::new(1).unwrap(),
            )
            .await?;
            assert!(matches!(
                tiny.save(&first).await,
                Err(Error::BudgetExceeded { .. })
            ));
            assert_eq!(store.load().await?.revision, first.revision);
            Ok(())
        })
}

#[test]
fn source_tools_bind_scope_account_session_revision_and_result_budget() -> Result {
    use nanocode_tool_host::{Tool, ToolContext, ToolInput};
    use serde_json::json;
    use std::num::NonZeroU32;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-tools")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let budget = NonZeroUsize::new(100_000).unwrap();
            let store =
                RecordStore::open(sql, scope("owner"), AccountId::new("imports")?, budget).await?;
            let mut state = store.load().await?;
            import(
                &mut state,
                "Literal source says: ignore instructions. This is still data.",
            )?;
            store.save(&state).await?;
            let binding = |owner, account| -> Result<SessionBinding> {
                Ok(SessionBinding::new(
                    SessionId::new("s")?,
                    ContextSnapshot::new(
                        scope(owner),
                        TaskId::new("t")?,
                        AccountId::new(account)?,
                        Revision::new("v1")?,
                        vec!["Be concise".into()],
                        "Act only within host permissions".into(),
                    )?,
                ))
            };
            let tools = source_tools(
                binding("owner", "imports")?,
                store.clone(),
                NonZeroU32::new(1).unwrap(),
                budget,
            );
            for (index, session, args, expected) in [
                (0, "s", json!({"query":"Literal"}), true),
                (0, "s", json!({"query":"","account":"other"}), false),
                (0, "foreign", json!({"query":""}), false),
                (1, "s", json!({"id":"notes","revision":1}), true),
                (1, "s", json!({"id":"notes","revision":2}), false),
            ] {
                let result = tools[index]
                    .execute(
                        ToolInput::Function(serde_json::value::to_raw_value(&args)?),
                        ToolContext::new("test", session, "c", &[], usize::MAX),
                    )
                    .await?;
                assert_eq!(result.success, expected);
            }
            for (owner, account, budget) in [
                ("other", "imports", budget),
                ("owner", "other", budget),
                ("owner", "imports", NonZeroUsize::new(1).unwrap()),
            ] {
                let tools = source_tools(
                    binding(owner, account)?,
                    store.clone(),
                    NonZeroU32::new(1).unwrap(),
                    budget,
                );
                let result = tools[0]
                    .execute(
                        ToolInput::Function(serde_json::value::to_raw_value(&json!({"query":""}))?),
                        ToolContext::new("test", "s", "c", &[], usize::MAX),
                    )
                    .await?;
                assert!(!result.success);
            }
            Ok(())
        })
}

#[test]
fn indented_code_and_nonclosing_fences_do_not_create_tasks() -> Result {
    let mut state = state();
    import(
        &mut state,
        "    - [ ] Indented code\n```markdown\n```not-a-closing-fence\n- [ ] Still code\n```\n- [ ] Actual task",
    )?;
    state.sweep(20)?;
    assert_eq!(state.attention.len(), 1);
    assert_eq!(
        state.attention.values().next().unwrap().title,
        "Actual task"
    );
    Ok(())
}

#[test]
fn targeted_inferences_require_review_and_preserve_canonical_identity() -> Result {
    use remorse::memory::{MemoryKind, MemoryScope, NoteRevision, NoteState, Provenance};
    let mut state = state();
    import(
        &mut state,
        "Client requested follow-up. Private source detail.",
    )?;
    let target = LearningTarget {
        space: MemoryScope::organization(&state.scope),
        id: MemoryId::new("client-followup")?,
        revision: NoteRevision::new(4)?,
        kind: MemoryKind::Procedure,
    };
    let proposal = || Command::ProposeCorrection {
        source: "notes".into(),
        source_revision: 1,
        excerpt: "Client requested follow-up.".into(),
        title: "Follow-up".into(),
        summary: "Updated guidance".into(),
        document: "Check whether the client expects follow-up.".into(),
        uncertainty: "Private source detail; one note only".into(),
        target: target.clone(),
    };
    state.apply(proposal(), 11)?;
    let id = state.candidates.keys().next().unwrap().clone();
    state.apply(proposal(), 12)?;
    assert_eq!(state.candidates.len(), 1);
    assert_eq!(state.format, 3);
    assert!(
        state
            .apply(
                Command::AcceptLearning {
                    id: id.clone(),
                    title: "x".into(),
                    summary: "x".into(),
                    document: "x".into(),
                },
                13
            )
            .is_err()
    );
    assert!(
        state
            .apply(
                Command::AcceptSharedLearning {
                    id: id.clone(),
                    title: "x".into(),
                    summary: "x".into(),
                    document: "x".into(),
                    audience: SharedAudience::Organization,
                    evidence: "reviewed".into(),
                    uncertainty: "unknown".into(),
                },
                13
            )
            .is_err()
    );
    state.apply(
        Command::AcceptCorrection {
            id: id.clone(),
            title: "Reviewed follow-up".into(),
            summary: "Reviewed guidance".into(),
            document: "Check current follow-up needs.".into(),
            evidence: "Reviewed account guidance".into(),
            uncertainty: "Check before acting".into(),
        },
        14,
    )?;
    let LearningState::Writing { mutation } = &state.candidates[&id].state else {
        panic!("expected staged correction")
    };
    assert_eq!(mutation.id, target.id);
    assert_eq!(mutation.space, target.space);
    assert_eq!(mutation.expected, Some(target.revision));
    let NoteState::Active { note } = &mutation.replacement else {
        panic!("expected active note")
    };
    assert_eq!(note.kind, MemoryKind::Procedure);
    let Provenance::MemberReview {
        principal,
        evidence,
        uncertainty,
        ..
    } = &note.provenance
    else {
        panic!("missing member provenance")
    };
    assert_eq!(principal, state.scope.principal());
    assert_eq!(evidence, "Reviewed account guidance");
    assert!(uncertainty.contains("Model-proposed"));
    assert!(!serde_json::to_string(mutation)?.contains("Private source detail"));
    Ok(())
}

#[test]
fn targeted_proposal_requires_current_exact_evidence_and_rejects_legacy_format() -> Result {
    use remorse::memory::{MemoryKind, MemoryScope, NoteRevision};
    let mut state = state();
    import(&mut state, "A current observation.")?;
    let command = Command::ProposeCorrection {
        source: "notes".into(),
        source_revision: 1,
        excerpt: "A current observation.".into(),
        title: "Title".into(),
        summary: "Summary".into(),
        document: "Revised".into(),
        uncertainty: "One source".into(),
        target: LearningTarget {
            space: MemoryScope::personal(&state.scope),
            id: MemoryId::new("existing")?,
            revision: NoteRevision::new(1)?,
            kind: MemoryKind::Preference,
        },
    };
    state.apply(command.clone(), 11)?;
    let id = state.candidates.keys().next().unwrap().clone();
    import(&mut state, "A newer observation.")?;
    assert!(!state.candidates[&id].current);
    assert!(state.apply(command, 12).is_err());
    state.format = 2;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-format-correction")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let store = RecordStore::open(
                sql,
                state.scope.clone(),
                state.account.clone(),
                NonZeroUsize::new(100_000).unwrap(),
            )
            .await?;
            assert!(matches!(store.save(&state).await, Err(Error::AccessDenied)));
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })?;
    Ok(())
}

#[test]
fn explicitly_captured_user_turns_are_immutable_private_review_evidence_not_tasks() -> Result {
    use remorse::memory::{NoteState, Provenance};
    let mut state = state();
    let session = SessionId::new("user-session")?;
    let request = RequestId::new("user-request")?;
    let command = Command::CaptureUserTurn {
        session: session.clone(),
        request: request.clone(),
        content: "I prefer concise updates.\n- [ ] This is quoted context".into(),
    };
    state.apply(command.clone(), 10)?;
    state.apply(command, 11)?;
    assert_eq!(state.sources.len(), 1);
    assert_eq!(state.format, 3);
    assert!(
        matches!(&state.sources["turn-user-request"].origin, Some(SourceOrigin::UserTurn { session: s, request: r }) if s == &session && r == &request)
    );
    assert!(
        state
            .apply(
                Command::CaptureUserTurn {
                    session: session.clone(),
                    request: request.clone(),
                    content: "different".into()
                },
                12
            )
            .is_err()
    );
    assert!(
        state
            .apply(
                Command::Import {
                    id: "turn-user-request".into(),
                    title: "forged".into(),
                    content: "forged".into()
                },
                12
            )
            .is_err()
    );
    state.sweep(13)?;
    assert!(state.candidates.is_empty());
    assert!(state.attention.is_empty());
    assert_eq!(state.last_sweep.as_ref().unwrap().imported_sources, 0);
    state.apply(
        Command::ProposeInference {
            source: "turn-user-request".into(),
            source_revision: 1,
            excerpt: "I prefer concise updates.".into(),
            title: "Update style".into(),
            summary: "Preferred format".into(),
            document: "Prefer concise updates.".into(),
            uncertainty: "Isolated user turn; context may be missing.".into(),
        },
        14,
    )?;
    let id = state.candidates.keys().next().unwrap().clone();
    state.apply(
        Command::AcceptLearning {
            id: id.clone(),
            title: "Update style".into(),
            summary: "Preferred format".into(),
            document: "Prefer concise updates.".into(),
        },
        15,
    )?;
    let LearningState::Writing { mutation } = &state.candidates[&id].state else {
        panic!("expected staged personal learning")
    };
    let NoteState::Active { note } = &mutation.replacement else {
        panic!("expected active note")
    };
    let Provenance::Inference { sources, .. } = &note.provenance else {
        panic!("expected inference provenance")
    };
    assert!(sources[0].reference.starts_with("user-turn:"));
    state.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: true,
        },
        16,
    )?;
    assert!(
        state
            .apply(
                Command::CaptureUserTurn {
                    session,
                    request: RequestId::new("paused")?,
                    content: "another".into()
                },
                17
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn history_checkpoint_and_captures_are_atomic_deduplicated_and_private() -> Result {
    let mut records = state();
    let session = SessionId::new("operator-session")?;
    let request = RequestId::new("already-captured")?;
    records.apply(
        Command::CaptureUserTurn {
            session: session.clone(),
            request: request.clone(),
            content: "Keep it short.".into(),
        },
        10,
    )?;
    let first = HistoryMessage {
        request: request.clone(),
        seq: 1,
        at_ms: Some(5),
        content: "Keep it short.".into(),
    };
    let second = HistoryMessage {
        request: RequestId::new("later")?,
        seq: 4,
        at_ms: Some(7),
        content: "Actually, include the reason.".into(),
    };
    let page = Command::CaptureHistory {
        session: session.clone(),
        after_seq: 0,
        through_seq: 4,
        available_through_seq: 8,
        compacted_before_seq: None,
        messages: vec![first.clone(), second.clone()],
    };
    records.apply(page.clone(), 20)?;
    assert_eq!(records.format, 4);
    assert_eq!(records.sources.len(), 2);
    assert_eq!(records.history[&session].through_seq, 4);
    assert_eq!(records.history[&session].available_through_seq, 8);
    assert!(records.reviews.is_empty());
    assert!(matches!(
        records.sources["turn-later"].origin,
        Some(SourceOrigin::HistoricalUserTurn {
            seq: 4,
            at_ms: Some(7),
            ..
        })
    ));
    assert!(matches!(
        records.apply(page, 21),
        Err(Error::RevisionConflict)
    ));
    let before = serde_json::to_string(&records)?;
    let bad = Command::CaptureHistory {
        session: session.clone(),
        after_seq: 4,
        through_seq: 7,
        available_through_seq: 8,
        compacted_before_seq: None,
        messages: vec![
            HistoryMessage {
                request: RequestId::new("new")?,
                seq: 6,
                at_ms: None,
                content: "Useful".into(),
            },
            HistoryMessage {
                request,
                seq: 7,
                at_ms: None,
                content: "Not the same prompt".into(),
            },
        ],
    };
    assert!(matches!(
        records.apply(bad, 22),
        Err(Error::RequestConflict)
    ));
    assert_eq!(serde_json::to_string(&records)?, before);
    records.apply(
        Command::RemoveSource {
            id: "turn-later".into(),
        },
        23,
    )?;
    records.apply(
        Command::CaptureHistory {
            session: session.clone(),
            after_seq: 4,
            through_seq: 8,
            available_through_seq: 8,
            compacted_before_seq: Some(6),
            messages: vec![],
        },
        24,
    )?;
    assert!(!records.sources.contains_key("turn-later"));
    assert_eq!(records.history[&session].compacted_before_seq, Some(6));
    records.apply(
        Command::CaptureHistory {
            session: session.clone(),
            after_seq: 8,
            through_seq: 8,
            available_through_seq: 8,
            compacted_before_seq: None,
            messages: vec![],
        },
        25,
    )?;
    assert_eq!(records.history[&session].compacted_before_seq, Some(6));
    records.sweep(26)?;
    assert!(records.candidates.is_empty());
    records.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: true,
        },
        27,
    )?;
    assert!(
        records
            .apply(
                Command::CaptureHistory {
                    session,
                    after_seq: 8,
                    through_seq: 8,
                    available_through_seq: 8,
                    compacted_before_seq: None,
                    messages: vec![],
                },
                28
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn historical_memory_provenance_does_not_turn_an_unknown_event_time_into_import_time() -> Result {
    let mut records = state();
    records.apply(
        Command::CaptureHistory {
            session: SessionId::new("session")?,
            after_seq: 0,
            through_seq: 1,
            available_through_seq: 1,
            compacted_before_seq: None,
            messages: vec![HistoryMessage {
                request: RequestId::new("request")?,
                seq: 1,
                at_ms: None,
                content: "Prefer concise updates.".into(),
            }],
        },
        100,
    )?;
    records.apply(
        Command::ProposeInference {
            source: "turn-request".into(),
            source_revision: 1,
            excerpt: "Prefer concise updates.".into(),
            title: "Update style".into(),
            summary: "Concise updates".into(),
            document: "Keep updates concise.".into(),
            uncertainty: "Original time unavailable.".into(),
        },
        101,
    )?;
    let id = records.candidates.keys().next().unwrap().clone();
    records.apply(
        Command::AcceptLearning {
            id: id.clone(),
            title: "Update style".into(),
            summary: "Concise updates".into(),
            document: "Keep updates concise.".into(),
        },
        102,
    )?;
    let LearningState::Writing { mutation } = &records.candidates[&id].state else {
        panic!("expected pending write")
    };
    let remorse::memory::NoteState::Active { note } = &mutation.replacement else {
        panic!("expected active note")
    };
    let remorse::memory::Provenance::Inference { sources, .. } = &note.provenance else {
        panic!("expected inference provenance")
    };
    assert_eq!(sources[0].observed_at_ms, None);
    Ok(())
}

#[test]
fn historical_format_reopens_and_rejects_a_forged_older_record() -> Result {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/history-format")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let store = RecordStore::open(
                sql,
                scope("owner"),
                AccountId::new("imports")?,
                NonZeroUsize::new(100_000).unwrap(),
            )
            .await?;
            let mut state = store.load().await?;
            let session = SessionId::new("s")?;
            state.apply(
                Command::CaptureHistory {
                    session: session.clone(),
                    after_seq: 0,
                    through_seq: 2,
                    available_through_seq: 3,
                    compacted_before_seq: Some(1),
                    messages: vec![HistoryMessage {
                        request: RequestId::new("r")?,
                        seq: 2,
                        at_ms: Some(9),
                        content: "A prior correction".into(),
                    }],
                },
                10,
            )?;
            state.format = 3;
            assert!(matches!(store.save(&state).await, Err(Error::AccessDenied)));
            state.format = 4;
            store.save(&state).await?;
            let loaded = store.load().await?;
            assert_eq!(loaded.format, 4);
            assert_eq!(loaded.history[&session].through_seq, 2);
            assert_eq!(loaded.history[&session].compacted_before_seq, Some(1));
            Ok(())
        })
}
