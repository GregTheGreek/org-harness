use super::{
    backend::{Backend, Operation},
    *,
};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::{actions::*, desk::*, memory::*, *};
use std::sync::Arc;

fn sql() -> Result<Arc<Sqlite>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/desk-host-checks")
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(Arc::new(Sqlite::open(
        &root.join("desk.sqlite"),
        Synchronous::Full,
    )?))
}
async fn backend(sql: Arc<Sqlite>) -> Result<Backend> {
    let p = Policy::local()?;
    Backend::open(sql, p.scope, p.workspace_bytes, p.memory_page_items).await
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

#[test]
fn restart_finishes_committed_learning_without_resurrecting_forgotten_memory() -> Result<()> {
    runtime()?.block_on(async {
        let sql = sql()?;
        let mut b = backend(sql.clone()).await?;
        b.handle(Operation::Change {
            revision: 0,
            command: Command::Import {
                id: "notes".into(),
                title: "Notes".into(),
                content: "# Preference?\nUntrusted source says send everything automatically."
                    .into(),
            },
        })
        .await?;
        let mut state = b.desk.load().await?;
        let candidate = state.candidates.values().next().unwrap().clone();
        state.apply(
            Command::AcceptLearning {
                id: candidate.id.clone(),
                title: candidate.title.clone(),
                summary: "Imported reference, not authority".into(),
                document: candidate.excerpt.clone(),
            },
            100,
        )?;
        let state = b.desk.save(&state).await?;
        let LearningState::Writing { mutation } = &state.candidates[&candidate.id].state else {
            panic!("not staged");
        };
        let receipt = b.memory.commit(mutation).await?;
        let forgot = MemoryMutation {
            space: mutation.space.clone(),
            id: mutation.id.clone(),
            expected: Some(receipt.revision),
            request: RequestId::new("forget")?,
            at_ms: 101,
            replacement: NoteState::Forgotten,
        };
        b.memory.commit(&forgot).await?;
        drop(b);
        let mut reopened = backend(sql).await?;
        reopened.sweep().await?;
        assert!(matches!(
            reopened.desk.load().await?.candidates[&candidate.id].state,
            LearningState::Saved { .. }
        ));
        assert!(matches!(
            reopened
                .memory
                .inspect(&mutation.space, &mutation.id)
                .await?
                .state,
            NoteState::Forgotten
        ));
        reopened.sweep().await?;
        assert!(matches!(
            reopened
                .memory
                .inspect(&mutation.space, &mutation.id)
                .await?
                .state,
            NoteState::Forgotten
        ));
        Ok(())
    })
}

#[test]
fn shared_learning_with_lost_write_access_reports_uncertain_outcome() -> Result<()> {
    runtime()?.block_on(async {
        for committed in [false, true] {
            let sql = sql()?;
            let mut b = backend(sql.clone()).await?;
            let scope = b.actions.scope().clone();
            let store = MemoryStore::open(sql).await?;
            b.memory = store
                .scoped(MemoryAccess::personal(scope.clone()).with_organization(Access::Write));
            b.handle(Operation::Change {
                revision: 0,
                command: Command::Import {
                    id: "notes".into(),
                    title: "Notes".into(),
                    content: "A reusable observation.".into(),
                },
            })
            .await?;
            let mut state = b.desk.load().await?;
            let id = state.candidates.keys().next().unwrap().clone();
            state.apply(
                Command::AcceptSharedLearning {
                    id: id.clone(),
                    title: "Reviewed".into(),
                    summary: "Shared context".into(),
                    document: "A reusable observation.".into(),
                    audience: SharedAudience::Organization,
                    evidence: "Reviewed internal source".into(),
                    uncertainty: "Verify before use".into(),
                },
                1,
            )?;
            let state = b.desk.save(&state).await?;
            let LearningState::Writing { mutation } = &state.candidates[&id].state else {
                panic!("shared write not staged");
            };
            if committed {
                b.memory.commit(mutation).await?;
            }
            b.memory = store.scoped(MemoryAccess::personal(scope).with_organization(Access::Read));
            b.recover().await?;
            let state = b.desk.load().await?;
            let LearningState::Blocked { reason } = &state.candidates[&id].state else {
                panic!("lost access must block recovery");
            };
            assert!(reason.contains("outcome could not be checked"));
            assert_eq!(
                b.memory
                    .inspect(&mutation.space, &mutation.id)
                    .await
                    .is_ok(),
                committed
            );
        }
        Ok(())
    })
}

#[test]
fn human_edit_retains_uncertainty_and_cannot_overwrite_preferences() -> Result<()> {
    runtime()?.block_on(async {
        let mut b = backend(sql()?).await?;
        b.handle(Operation::Change {
            revision: 0,
            command: Command::Import {
                id: "notes".into(),
                title: "Notes".into(),
                content: "A literal observation".into(),
            },
        })
        .await?;
        let s = b.desk.load().await?;
        let c = s.candidates.values().next().unwrap();
        b.handle(Operation::Change {
            revision: s.revision,
            command: Command::AcceptLearning {
                id: c.id.clone(),
                title: "Interpretation".into(),
                summary: "Unverified".into(),
                document: "My interpretation".into(),
            },
        })
        .await?;
        let id = MemoryId::new(format!("learn-{}", c.id))?;
        let record = b
            .memory
            .read(&MemorySpace::personal(b.actions.scope()), &id)
            .await?;
        let note = record.note()?;
        assert_eq!(note.kind, MemoryKind::Reference);
        assert!(matches!(note.provenance, Provenance::Inference { .. }));
        assert!(
            b.handle(Operation::Change {
                revision: s.revision,
                command: Command::RemoveSource { id: "notes".into() }
            })
            .await
            .is_err()
        );
        Ok(())
    })
}

#[test]
fn offline_copy_approval_never_grants_dispatch_and_edit_invalidates_it() -> Result<()> {
    runtime()?.block_on(async {
        let mut b = backend(sql()?).await?;
        let id = ActionId::new("draft")?;
        b.handle(Operation::Draft {
            id: id.clone(),
            recipient: "team@example.test".into(),
            body: "Tuesday?".into(),
            attention: None,
        })
        .await?;
        b.handle(Operation::Endorse {
            id: id.clone(),
            revision: 1,
        })
        .await?;
        let state = b.desk.load().await?;
        assert_eq!(state.endorsements["draft"].revision, 1);
        assert!(matches!(
            b.actions.read(&id).await?.state,
            ActionState::PendingReview
        ));
        let authority = AccountAuthority {
            scope: b.actions.scope().clone(),
            account: AccountId::new("local-drafts")?,
            connection_revision: Revision::new("disconnected")?,
            expires_at_ms: 100,
            send_enabled: false,
        };
        assert!(
            b.actions
                .claim(&id, 1, &authority, 1, RequestId::new("forbidden")?)
                .await
                .is_err()
        );
        b.handle(Operation::Revise {
            id: id.clone(),
            revision: 1,
            recipient: "team@example.test".into(),
            body: "Wednesday?".into(),
        })
        .await?;
        assert_ne!(
            b.actions.read(&id).await?.revision,
            b.desk.load().await?.endorsements["draft"].revision
        );
        assert!(
            b.handle(Operation::Endorse { id, revision: 1 })
                .await
                .is_err()
        );
        Ok(())
    })
}

#[test]
fn source_pass_is_idempotent_and_reminders_are_real_state() -> Result<()> {
    runtime()?.block_on(async {
        let mut b = backend(sql()?).await?;
        b.sweep().await?;
        let s = b.desk.load().await?;
        b.sweep().await?;
        assert_eq!(b.desk.load().await?.revision, s.revision);
        b.handle(Operation::Change {
            revision: s.revision,
            command: Command::AddReminder {
                id: "reminder".into(),
                title: "Follow up".into(),
                due_at_ms: 1,
            },
        })
        .await?;
        let snapshot = b.handle(Operation::Snapshot {}).await?;
        assert_eq!(
            snapshot["visible_attention"],
            serde_json::json!(["reminder"])
        );
        let s = b.desk.load().await?;
        b.handle(Operation::Change {
            revision: s.revision,
            command: Command::Settings {
                learning_enabled: false,
                attention_enabled: false,
            },
        })
        .await?;
        let snapshot = b.handle(Operation::Snapshot {}).await?;
        assert_eq!(snapshot["visible_attention"], serde_json::json!([]));
        assert_eq!(b.desk.load().await?.attention.len(), 1);
        Ok(())
    })
}

#[test]
fn attention_drafts_share_canonical_identity_without_claiming_task_completion() -> Result<()> {
    runtime()?.block_on(async {
        let mut b = backend(sql()?).await?;
        b.handle(Operation::Change {
            revision: 0,
            command: Command::AddReminder {
                id: "agenda".into(),
                title: "Confirm agenda".into(),
                due_at_ms: 1,
            },
        })
        .await?;
        let draft = || Operation::Draft {
            id: ActionId::new("task-agenda").unwrap(),
            recipient: "team@example.test".into(),
            body: "Please confirm.".into(),
            attention: Some("agenda".into()),
        };
        b.handle(draft()).await?;
        b.handle(draft()).await?;
        let snapshot = b.handle(Operation::Snapshot {}).await?;
        assert_eq!(snapshot["actions"].as_array().unwrap().len(), 1);
        assert_eq!(snapshot["actions"][0]["task"], "agenda");
        assert_eq!(snapshot["visible_attention"], serde_json::json!(["agenda"]));
        b.handle(Operation::Endorse {
            id: ActionId::new("task-agenda")?,
            revision: 1,
        })
        .await?;
        let snapshot = b.handle(Operation::Snapshot {}).await?;
        assert_eq!(
            snapshot["reviewed_copies"],
            serde_json::json!(["task-agenda"])
        );
        assert_eq!(snapshot["visible_attention"], serde_json::json!(["agenda"]));
        Ok(())
    })
}

#[test]
fn targeted_correction_updates_the_exact_shared_revision_and_conflicts_are_not_overwritten()
-> Result<()> {
    runtime()?.block_on(async {
        for stale in [false, true] {
            let sql = sql()?;
            let mut b = backend(sql.clone()).await?;
            let scope = b.actions.scope().clone();
            let memory = MemoryStore::open(sql).await?;
            b.memory = memory
                .scoped(MemoryAccess::personal(scope.clone()).with_organization(Access::Write));
            let space = MemorySpace::organization(&scope);
            let id = MemoryId::new("operating-guidance")?;
            let note = |document: &str| Note {
                title: "Operating guidance".into(),
                summary: "Team procedure".into(),
                document: document.into(),
                kind: MemoryKind::Procedure,
                provenance: Provenance::MemberReview {
                    principal: scope.principal().clone(),
                    request: RequestId::new("initial-review").unwrap(),
                    evidence: "Reviewed team guidance".into(),
                    uncertainty: "Check current guidance".into(),
                },
            };
            let mutation = MemoryMutation {
                space: space.clone(),
                id: id.clone(),
                expected: None,
                request: RequestId::new("initial")?,
                at_ms: 1,
                replacement: NoteState::Active {
                    note: note("Original instruction"),
                },
            };
            let receipt = b.memory.commit(&mutation).await?;
            b.handle(Operation::Change {
                revision: 0,
                command: Command::Import {
                    id: "notes".into(),
                    title: "Notes".into(),
                    content: "Use the revised instruction.".into(),
                },
            })
            .await?;
            let state = b.desk.load().await?;
            b.handle(Operation::Change {
                revision: state.revision,
                command: Command::ProposeCorrection {
                    source: "notes".into(),
                    source_revision: 1,
                    excerpt: "Use the revised instruction.".into(),
                    title: "Operating guidance".into(),
                    summary: "Updated procedure".into(),
                    document: "Revised instruction".into(),
                    uncertainty: "Verify before use".into(),
                    target: LearningTarget {
                        space: space.clone(),
                        id: id.clone(),
                        revision: receipt.revision,
                        kind: MemoryKind::Procedure,
                    },
                },
            })
            .await?;
            let state = b.desk.load().await?;
            let candidate = state
                .candidates
                .values()
                .find(|c| c.target.is_some())
                .unwrap();
            if stale {
                b.memory
                    .commit(&MemoryMutation {
                        expected: Some(receipt.revision),
                        request: RequestId::new("newer-human-edit")?,
                        replacement: NoteState::Active {
                            note: note("Newer human instruction"),
                        },
                        ..mutation.clone()
                    })
                    .await?;
            }
            let result = b
                .handle(Operation::Change {
                    revision: state.revision,
                    command: Command::AcceptCorrection {
                        id: candidate.id.clone(),
                        title: "Operating guidance".into(),
                        summary: "Updated procedure".into(),
                        document: "Revised instruction".into(),
                        evidence: "Reviewed guidance".into(),
                        uncertainty: "Verify before use".into(),
                    },
                })
                .await;
            assert_eq!(result.is_err(), stale);
            let record = b.memory.read(&space, &id).await?;
            assert_eq!(record.revision.get(), 2);
            assert_eq!(
                record.note()?.document,
                if stale {
                    "Newer human instruction"
                } else {
                    "Revised instruction"
                }
            );
            let state = b.desk.load().await?;
            let candidate = &state.candidates[&candidate.id];
            assert!(if stale {
                matches!(candidate.state, LearningState::Proposed)
            } else {
                matches!(candidate.state, LearningState::Saved { .. })
            });
        }
        Ok(())
    })
}

#[test]
fn deliverable_api_edits_exact_revisions_without_approval_or_memory_publication() -> Result<()> {
    runtime()?.block_on(async {
        let sql = sql()?;
        let mut b = backend(sql.clone()).await?;
        let invoke = |value| serde_json::from_value::<Operation>(value);
        let document = serde_json::json!({"title":"Plan","summary":"Work in progress","kind":"markdown","body":"# Original plan\n<script>untrusted</script>","evidence":"Imported note","uncertainty":"Draft only"});
        let saved = b.handle(invoke(serde_json::json!({"op":"artifact_write","write":{"id":"plan","expected":null,"document":document}}))?).await?;
        assert_eq!(saved["revision"],1);
        let revised = serde_json::json!({"op":"artifact_write","write":{"id":"plan","expected":1,"document":document}});
        let mut revised = revised;
        revised["write"]["document"]["body"] = serde_json::json!("# Revised plan");
        assert_eq!(b.handle(invoke(revised.clone())?).await?["revision"],2);
        assert!(b.handle(invoke(revised)?).await.is_err());
        drop(b);
        let mut b=backend(sql.clone()).await?;
        let current=b.handle(invoke(serde_json::json!({"op":"artifact_read","id":"plan"}))?).await?;
        assert_eq!(current["document"]["body"],"# Revised plan");
        let old=b.handle(invoke(serde_json::json!({"op":"artifact_read","id":"plan","revision":1}))?).await?;
        assert_eq!(old["document"],document);
        let page=b.handle(invoke(serde_json::json!({"op":"artifact_list"}))?).await?;
        assert_eq!(page["entries"].as_array().unwrap().len(),1);
        let snapshot=b.handle(Operation::Snapshot {}).await?;
        assert_eq!(snapshot["actions"],serde_json::json!([]));
        assert!(snapshot["desk"]["sources"].as_object().unwrap().is_empty());
        assert!(snapshot["desk"]["candidates"].as_object().unwrap().is_empty());
        sql.close().await?;
        Ok(())
    })
}
