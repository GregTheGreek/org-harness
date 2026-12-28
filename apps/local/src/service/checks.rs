use super::{
    backend::{Backend, Operation},
    *,
};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{actions::*, memory::*, records::*, *};
use std::sync::Arc;

fn sql() -> Result<Arc<Sqlite>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/local-host-checks")
        .join(nanocode_platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    Ok(Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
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
        let mut state = b.records.load().await?;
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
        let state = b.records.save(&state).await?;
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
            reopened.records.load().await?.candidates[&candidate.id].state,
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
            let mut state = b.records.load().await?;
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
            let state = b.records.save(&state).await?;
            let LearningState::Writing { mutation } = &state.candidates[&id].state else {
                panic!("shared write not staged");
            };
            if committed {
                b.memory.commit(mutation).await?;
            }
            b.memory = store.scoped(MemoryAccess::personal(scope).with_organization(Access::Read));
            b.recover().await?;
            let state = b.records.load().await?;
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
        let s = b.records.load().await?;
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
        let state = b.records.load().await?;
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
            b.records.load().await?.endorsements["draft"].revision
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
        let s = b.records.load().await?;
        b.sweep().await?;
        assert_eq!(b.records.load().await?.revision, s.revision);
        b.handle(Operation::Change {
            revision: s.revision,
            command: Command::AddReminder {
                id: "reminder".into(),
                title: "Follow up".into(),
                due_at_ms: 1,
            },
        })
        .await?;
        let snapshot = b
            .handle(Operation::Snapshot {
                format: Some(backend::SnapshotFormat::Records),
            })
            .await?;
        assert_eq!(
            snapshot["visible_attention"],
            serde_json::json!(["reminder"])
        );
        let s = b.records.load().await?;
        b.handle(Operation::Change {
            revision: s.revision,
            command: Command::Settings {
                learning_enabled: false,
                attention_enabled: false,
            },
        })
        .await?;
        let snapshot = b
            .handle(Operation::Snapshot {
                format: Some(backend::SnapshotFormat::Records),
            })
            .await?;
        assert_eq!(snapshot["visible_attention"], serde_json::json!([]));
        assert_eq!(b.records.load().await?.attention.len(), 1);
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
        let snapshot = b
            .handle(Operation::Snapshot {
                format: Some(backend::SnapshotFormat::Records),
            })
            .await?;
        assert_eq!(snapshot["actions"].as_array().unwrap().len(), 1);
        assert_eq!(snapshot["actions"][0]["task"], "agenda");
        assert_eq!(snapshot["visible_attention"], serde_json::json!(["agenda"]));
        b.handle(Operation::Endorse {
            id: ActionId::new("task-agenda")?,
            revision: 1,
        })
        .await?;
        let snapshot = b
            .handle(Operation::Snapshot {
                format: Some(backend::SnapshotFormat::Records),
            })
            .await?;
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
            let state = b.records.load().await?;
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
            let state = b.records.load().await?;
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
            let state = b.records.load().await?;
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
        let snapshot=b.handle(Operation::Snapshot { format: Some(backend::SnapshotFormat::Records) }).await?;
        assert_eq!(snapshot["actions"],serde_json::json!([]));
        assert!(snapshot["records"]["sources"].as_object().unwrap().is_empty());
        assert!(snapshot["records"]["candidates"].as_object().unwrap().is_empty());
        sql.close().await?;
        Ok(())
    })
}

#[test]
fn team_preference_review_rebinds_only_new_private_sessions() -> Result<()> {
    runtime()?.block_on(async {
        let sql = sql()?;
        let policy = Policy::local()?;
        let mut team = team::Team::open(sql.clone(), policy.clone(), "owner-token".into()).await?;
        let owner = policy.scope.principal();
        let write = |id: &str, expected, document: &str| Operation::MemoryWrite {
            review: None,
            audience: backend::Audience::Personal,
            id: MemoryId::new(id).unwrap(),
            expected,
            request: RequestId::new(nanocode_platform::uuid_v4().to_string()).unwrap(),
            at_ms: 1,
            title: id.into(),
            summary: "Private preference".into(),
            document: document.into(),
            kind: MemoryKind::Preference,
        };
        team.handle(
            owner,
            write(
                "style",
                None,
                "Prefer concise drafts; never infer approval.",
            ),
        )
        .await?;
        let session = SessionId::new("00000000-0000-4000-8000-000000000001")?;
        let review = team
            .handle(
                owner,
                Operation::SessionReview {
                    session: session.clone(),
                    role: remorse::RoleId::new("executive")?,
                    previous: None,
                },
            )
            .await?;
        let executive = remorse::RoleId::new("executive")?;
        let create = |digest: String| Operation::SessionCreate {
            session: session.clone(),
            role: executive.clone(),
            previous: None,
            digest,
        };
        let digest = review["digest"].as_str().unwrap().to_owned();
        team.handle(
            owner,
            write(
                "style",
                Some(NoteRevision::new(1)?),
                "Prefer warmer drafts.",
            ),
        )
        .await?;
        assert!(team.handle(owner, create(digest)).await.is_err());
        assert!(
            SessionRegistry::open(sql.clone())
                .await?
                .load(&policy.scope, &session)
                .await
                .is_err()
        );
        let review = team
            .handle(
                owner,
                Operation::SessionReview {
                    session: session.clone(),
                    role: remorse::RoleId::new("executive")?,
                    previous: None,
                },
            )
            .await?;
        let digest = review["digest"].as_str().unwrap().to_owned();
        team.handle(owner, create(digest.clone())).await?;
        team.handle(owner, write("additional", None, "Private new preference"))
            .await?;
        team.handle(owner, create(digest.clone())).await?;
        let list = team.handle(owner, Operation::Sessions {}).await?;
        assert_eq!(list["entries"][0]["preference_drift"], true);
        assert_eq!(list["entries"][0]["digest"], digest);
        assert_eq!(list["entries"][0]["start"], "prepared");
        let new_id = SessionId::new("00000000-0000-4000-8000-000000000002")?;
        let new = team
            .handle(
                owner,
                Operation::SessionReview {
                    session: new_id.clone(),
                    role: remorse::RoleId::new("executive")?,
                    previous: Some(session.clone()),
                },
            )
            .await?;
        team.handle(
            owner,
            Operation::SessionCreate {
                session: new_id.clone(),
                role: remorse::RoleId::new("executive")?,
                previous: Some(session.clone()),
                digest: new["digest"].as_str().unwrap().into(),
            },
        )
        .await?;
        let registry = SessionRegistry::open(sql.clone()).await?;
        let old = registry.load(&policy.scope, &session).await?;
        let replacement = registry.load(&policy.scope, &new_id).await?;
        assert_eq!(old.context().memories().len(), 1);
        assert_eq!(replacement.context().memories().len(), 2);
        assert_eq!(replacement.context().task().as_str(), new_id.as_str());
        assert!(
            ActionStore::open(sql.clone())
                .await?
                .scoped(policy.scope.clone())
                .list(policy.workspace_bytes)
                .await?
                .is_empty()
        );
        team.handle(
            owner,
            Operation::MemoryForget {
                audience: backend::Audience::Personal,
                id: MemoryId::new("style")?,
                expected: NoteRevision::new(2)?,
                request: RequestId::new("forget")?,
                at_ms: 2,
            },
        )
        .await?;
        assert!(
            team.handle(owner, Operation::Sessions {}).await?["entries"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["preference_drift"] == true)
        );
        let foreign = PrincipalId::new("member")?;
        team.handle(
            owner,
            Operation::TeamSet {
                revision: remorse::organization::OrganizationStore::open(
                    sql.clone(),
                    policy.scope.clone(),
                    policy.workspace_bytes,
                )
                .await?
                .load()
                .await?
                .revision,
                principal: foreign.clone(),
                membership: remorse::organization::Membership::Active {
                    project: policy.scope.project().clone(),
                    project_access: Access::Read,
                    organization_access: Access::Read,
                },
            },
        )
        .await?;
        let theirs = team.handle(&foreign, Operation::Sessions {}).await?;
        assert_eq!(theirs["entries"], serde_json::json!([]));
        assert_eq!(theirs["preferences"], serde_json::json!([]));
        assert!(
            team.handle(
                &foreign,
                Operation::SessionReview {
                    session: SessionId::new("00000000-0000-4000-8000-000000000003")?,
                    role: remorse::RoleId::new("executive")?,
                    previous: Some(session.clone())
                }
            )
            .await
            .is_err()
        );
        let mut corrupt = serde_json::to_value(&replacement)?;
        corrupt["context"]["memories"][0]["state"]["note"]["document"] = "unreviewed".into();
        assert!(serde_json::from_value::<SessionBinding>(corrupt).is_err());
        assert!(
            replacement
                .context()
                .clone()
                .with_preference_profile(vec![], policy.request_bytes)
                .is_err()
        );
        // Archive and delete reach only the member's own chat. A deleted chat's ID is never bound again.
        let archive = |archived| Operation::ArchiveSession {
            session: session.clone(),
            archived,
        };
        assert!(team.handle(&foreign, archive(true)).await.is_err());
        let delete_new = || Operation::DeleteSession {
            session: new_id.clone(),
        };
        assert!(team.handle(&foreign, delete_new()).await.is_err());
        team.handle(owner, archive(true)).await?;
        let listed = |rows: serde_json::Value| -> Vec<(String, bool)> {
            rows["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    (
                        row["session"].as_str().unwrap().to_owned(),
                        row["archived"] == true,
                    )
                })
                .collect()
        };
        let rows = listed(team.handle(owner, Operation::Sessions {}).await?);
        assert!(rows.contains(&(session.as_str().to_owned(), true)));
        assert!(rows.contains(&(new_id.as_str().to_owned(), false)));
        team.handle(owner, delete_new()).await?;
        // A repeat succeeds, so a host can finish erasing the transcript after a lost reply.
        team.handle(owner, delete_new()).await?;
        assert!(team.handle(&foreign, delete_new()).await.is_err());
        assert!(registry.load(&policy.scope, &new_id).await.is_err());
        assert!(registry.register(&replacement).await.is_err());
        drop(team);
        let mut team = team::Team::open(sql, policy.clone(), "new-token".into()).await?;
        assert_eq!(
            listed(team.handle(owner, Operation::Sessions {}).await?),
            vec![(session.as_str().to_owned(), true)]
        );
        team.handle(owner, archive(false)).await?;
        Ok(())
    })
}

#[test]
fn catalog_controls_review_the_exact_replacement_without_rebinding_or_publication() -> Result<()> {
    use remorse::catalog::*;
    runtime()?.block_on(async {
        let sql = sql()?;
        let p = Policy::local()?;
        let principal = p.scope.principal().clone();
        let mut team =
            super::team::Team::open(sql.clone(), p.clone(), "fixture-token".into()).await?;
        let catalog = Catalog {
            execution: ExecutionProfile {
                provider: "codex".into(),
                model: "gpt-6.2-astra".into(),
            },
            accounts: vec![],
            capabilities: vec![],
            procedures: vec![procedures::Procedure {
                id: ProcedureId::new("procedure")?,
                revision: Revision::new("one")?,
                title: "Procedure".into(),
                description: "Reviewed procedure".into(),
                required: vec![],
                instructions: "Use existing approvals".into(),
            }],
            selected: vec![ProcedureId::new("procedure")?],
            writing: None,
        };
        let record = team
            .handle(
                &principal,
                Operation::CatalogReplace {
                    expected: None,
                    catalog: Box::new(catalog.clone()),
                },
            )
            .await?;
        assert_eq!(record["revision"], 1);
        assert_eq!(
            team.handle(&principal, Operation::CatalogRead {}).await?,
            record
        );
        let review = team
            .handle(
                &principal,
                Operation::SessionNew {
                    role: remorse::RoleId::new("executive")?,
                    previous: None,
                },
            )
            .await?;
        assert_eq!(review["catalog"], record);
        let session = SessionId::new(review["session"].as_str().unwrap())?;
        let digest = review["digest"].as_str().unwrap().to_string();
        team.handle(
            &principal,
            Operation::CatalogReplace {
                expected: Some(1),
                catalog: Box::new(catalog),
            },
        )
        .await?;
        assert!(
            team.handle(
                &principal,
                Operation::SessionCreate {
                    session: session.clone(),
                    role: remorse::RoleId::new("executive")?,
                    previous: None,
                    digest
                }
            )
            .await
            .is_err()
        );
        assert!(
            SessionRegistry::open(sql.clone())
                .await?
                .load(&p.scope, &session)
                .await
                .is_err()
        );
        let review = team
            .handle(
                &principal,
                Operation::SessionReview {
                    session: session.clone(),
                    role: remorse::RoleId::new("executive")?,
                    previous: None,
                },
            )
            .await?;
        team.handle(
            &principal,
            Operation::SessionCreate {
                session: session.clone(),
                role: remorse::RoleId::new("executive")?,
                previous: None,
                digest: review["digest"].as_str().unwrap().into(),
            },
        )
        .await?;
        let binding = SessionRegistry::open(sql.clone())
            .await?
            .load(&p.scope, &session)
            .await?;
        assert_eq!(binding.context().catalog().unwrap().revision, 2);
        let role_store = crate::roles::open(sql.clone(), &p).await?;
        let legacy = SessionBinding::new(
            SessionId::new("legacy-catalog")?,
            ContextSnapshot::new(
                p.scope.clone(),
                TaskId::new("legacy-catalog")?,
                AccountId::new("local-imports")?,
                Revision::new("desk-v3")?,
                vec![],
                crate::roles::LegacyRole::Executive.policy(crate::roles::PromptVersion::V3),
            )?
            .with_preference_profile(vec![], p.request_bytes)?
            .with_catalog(
                &serde_json::from_value(team.handle(&principal, Operation::CatalogRead {}).await?)?,
                p.request_bytes,
            )?,
        );
        assert!(crate::roles::is_operator_binding(&role_store, &legacy).await?);
        let legacy_child = remorse::tasks::TaskBindingFactory::bind(
            &crate::task::PinnedBindingFactory(legacy.context().clone()),
            TaskId::new("legacy-child")?,
            SessionId::new("legacy-child-session")?,
        )?;
        assert_eq!(
            crate::roles::for_binding(&role_store, &legacy_child)
                .await?
                .id,
            RoleId::new("executive")?
        );
        assert_eq!(legacy_child.context().catalog(), legacy.context().catalog());
        assert!(!crate::roles::is_operator_binding(&role_store, &legacy_child).await?);
        let tasks =
            remorse::tasks::ScopedTasks::open(sql.clone(), p.scope.clone(), p.workspace_bytes)
                .await?;
        crate::task::apply(
            &p,
            sql.clone(),
            &principal,
            crate::task::Command::Create {
                id: TaskId::new("catalog-task")?,
                role: remorse::RoleId::new("executive")?,
                details: remorse::tasks::TaskDetails {
                    title: "Inspect sources".into(),
                    rationale: "Explicit user task".into(),
                    description: "Draft only".into(),
                },
            },
            1,
        )
        .await?;
        let role_store = crate::roles::open(sql.clone(), &p).await?;
        let task = tasks.read(&TaskId::new("catalog-task")?).await?;
        assert_eq!(
            task.binding().context().catalog(),
            binding.context().catalog()
        );
        assert_eq!(
            crate::roles::for_binding(&role_store, task.binding())
                .await?
                .id,
            remorse::RoleId::new("executive")?
        );
        assert!(!crate::roles::is_operator_binding(&role_store, task.binding()).await?);
        let derived = remorse::tasks::TaskBindingFactory::bind(
            &crate::task::PinnedBindingFactory(binding.context().clone()),
            TaskId::new("follow-up")?,
            SessionId::new("derived")?,
        )?;
        assert_eq!(derived.context().catalog(), binding.context().catalog());
        assert_eq!(
            derived.context().procedures(),
            binding.context().procedures()
        );

        let listing = team.handle(&principal, Operation::Sessions {}).await?;
        assert_eq!(listing["entries"][0]["catalog_drift"], false);
        Ok(())
    })
}

#[test]
fn role_seeding_recovers_partial_initialization_without_rewriting_edits() -> Result<()> {
    runtime()?.block_on(async {
        use remorse::roles::{RoleDraft, RoleStore};
        let sql = sql()?;
        let policy = Policy::local()?;
        let org = remorse::organization::OrganizationStore::open(
            sql.clone(),
            policy.scope.clone(),
            policy.workspace_bytes,
        )
        .await?
        .load()
        .await?;
        let store = RoleStore::open(
            sql.clone(),
            policy.scope.organization().clone(),
            policy.workspace_bytes,
        )
        .await?;
        let saved = store
            .publish(
                &org,
                &org.owner,
                RoleDraft {
                    id: RoleId::new("executive")?,
                    expected: None,
                    name: "Executive".into(),
                    instructions: "Existing owner-authored instructions".into(),
                },
                1,
            )
            .await?;
        let recovered = crate::roles::open(sql.clone(), &policy).await?;
        assert_eq!(recovered.list().await?.len(), 2);
        assert_eq!(recovered.read(&saved.id, None).await?, saved);
        assert_eq!(
            crate::roles::open(sql, &policy).await?.list().await?,
            recovered.list().await?
        );
        Ok(())
    })
}

#[test]
fn workflows_list_real_triggers_and_persist_only_their_switches() -> Result<()> {
    runtime()?.block_on(async {
        let sql = sql()?;
        let policy = Policy::local()?;
        let owner = policy.scope.principal().clone();
        let mut team = team::Team::open(sql.clone(), policy.clone(), "owner-token".into()).await?;
        let snapshot = team
            .handle(
                &owner,
                Operation::Snapshot {
                    format: Some(backend::SnapshotFormat::Records),
                },
            )
            .await?;
        team.handle(
            &owner,
            Operation::Change {
                revision: snapshot["records"]["revision"].as_u64().unwrap(),
                command: Command::Import {
                    id: "notes".into(),
                    title: "Notes".into(),
                    content: "# Vendor\nRenewal is in March.\n- [ ] Call the vendor".into(),
                },
            },
        )
        .await?;
        let list = |value: serde_json::Value| value["workflows"].as_array().unwrap().clone();
        let find = |all: &[serde_json::Value], id: &str| {
            all.iter().find(|w| w["id"] == id).unwrap().clone()
        };
        let all = list(team.handle(&owner, Operation::Workflows {}).await?);
        let learning = find(&all, "source-learning");
        assert_eq!(learning["status"], "on");
        assert_eq!(
            learning["runs"][0]["summary"],
            "Read 1 source; 1 new suggestion"
        );
        let attention = find(&all, "source-attention");
        assert_eq!(attention["detail"], "1 open follow-up.");
        // No task worker was started, so due tasks are not claimed to run.
        assert_eq!(find(&all, "task-runs")["status"], "off");
        let templates: Vec<_> = all.iter().filter(|w| w["status"] == "template").collect();
        assert_eq!(templates.len(), 3);
        for template in templates {
            assert_eq!(template["control"]["kind"], "none");
            assert_eq!(template["runs"], serde_json::json!([]));
            let refused = team
                .handle(
                    &owner,
                    Operation::WorkflowSet {
                        id: template["id"].as_str().unwrap().into(),
                        enabled: true,
                        revision: learning["control"]["revision"].as_u64().unwrap(),
                    },
                )
                .await;
            assert!(refused.is_err());
        }

        let revision = learning["control"]["revision"].as_u64().unwrap();
        team.handle(
            &owner,
            Operation::WorkflowSet {
                id: "source-learning".into(),
                enabled: false,
                revision,
            },
        )
        .await?;
        // A switch sent against an older revision must not apply.
        assert!(
            team.handle(
                &owner,
                Operation::WorkflowSet {
                    id: "source-attention".into(),
                    enabled: false,
                    revision,
                },
            )
            .await
            .is_err()
        );
        drop(team);
        let mut reopened = team::Team::open(sql, policy, "new-token".into()).await?;
        let all = list(reopened.handle(&owner, Operation::Workflows {}).await?);
        assert_eq!(find(&all, "source-learning")["status"], "paused");
        assert_eq!(find(&all, "source-learning")["control"]["enabled"], false);
        assert_eq!(
            find(&all, "source-learning")["runs"][0]["outcome"],
            "skipped"
        );
        assert_eq!(find(&all, "source-attention")["status"], "on");
        assert_eq!(find(&all, "source-attention")["control"]["enabled"], true);
        Ok(())
    })
}

#[test]
fn activity_shows_recorded_origins_and_only_work_the_member_may_see_now() -> Result<()> {
    use remorse::{organization::*, tasks::*};
    runtime()?.block_on(async {
        let sql = sql()?;
        let policy = Policy::local()?;
        let mut team = team::Team::open(sql.clone(), policy.clone(), "owner-token".into()).await?;
        let owner = policy.scope.principal().clone();
        let bob = PrincipalId::new("bob")?;
        let directory =
            OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                .await?;
        let mut org = directory.load().await?;
        let active = Membership::Active {
            project: ProjectId::new("bob-project")?,
            project_access: Access::Write,
            organization_access: Access::Read,
        };
        org.set_member(&owner, bob.clone(), active)?;
        let space_id = SpaceId::new("launch")?;
        let space = org.create_space(
            &owner,
            space_id.clone(),
            "Launch".into(),
            "Ship it".into(),
            AccountId::new("launch-account")?,
        )?;
        org.set_space_member(&owner, &space_id, bob.clone(), Some(SpaceRole::Viewer))?;
        directory.save(&org).await?;
        let bind = |scope: &Scope, task: &str, session: &str| -> Result<SessionBinding> {
            Ok(SessionBinding::new(
                SessionId::new(session)?,
                ContextSnapshot::new(
                    scope.clone(),
                    TaskId::new(task)?,
                    AccountId::new("local-imports")?,
                    Revision::new("task-v1")?,
                    vec![],
                    "policy".into(),
                )?,
            ))
        };
        let details = |title: &str| TaskDetails {
            title: title.into(),
            rationale: "Because".into(),
            description: "Do it".into(),
        };
        // Bob's own private task sits in his scope and must never reach the owner.
        let bob_scope = org.access(&bob)?.scope().clone();
        ScopedTasks::open(sql.clone(), bob_scope.clone(), policy.workspace_bytes)
            .await?
            .create_from(
                bind(&bob_scope, "bob-private", "bob-task")?,
                details("BOB_PRIVATE"),
                &bind(&bob_scope, "foreground", "bob-chat")?,
            )
            .await?;
        let mine =
            ScopedTasks::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
        mine.create_from(
            bind(&policy.scope, "from-chat", "child-session")?,
            details("From chat"),
            &bind(&policy.scope, "foreground", "parent-chat")?,
        )
        .await?;
        // A chat session from another scope cannot be named as an origin.
        assert!(
            mine.create_from(
                bind(&policy.scope, "forged", "forged-session")?,
                details("Forged"),
                &bind(&bob_scope, "foreground", "bob-chat")?,
            )
            .await
            .is_err()
        );
        mine.create(
            bind(&policy.scope, "by-hand", "hand-session")?,
            details("By hand"),
        )
        .await?;
        ScopedTasks::open(sql.clone(), space.clone(), policy.workspace_bytes)
            .await?
            .create_from(
                bind(&space, "space-task", "space-task-session")?,
                details("Space work"),
                &bind(&space, "foreground", "space-chat")?,
            )
            .await?;

        let view = team.handle(&owner, Operation::Activity {}).await?;
        let text = view.to_string();
        assert!(
            !text.contains("BOB_PRIVATE") && !text.contains("bob-chat"),
            "{text}"
        );
        let places = view["places"].as_array().unwrap();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0]["kind"], "private");
        let private = places[0]["tasks"].as_array().unwrap();
        let task = |id: &str| private.iter().find(|t| t["id"] == id).unwrap().clone();
        assert_eq!(private.len(), 2);
        assert_eq!(task("from-chat")["origin"], "parent-chat");
        assert_eq!(task("from-chat")["session"], "child-session");
        assert!(task("by-hand")["origin"].is_null());
        assert_eq!(places[1]["space"], "launch");
        assert_eq!(places[1]["tasks"][0]["origin"], "space-chat");
        assert!(!places[1].to_string().contains("From chat"));

        // A viewer sees the space's work and none of the owner's private work.
        let theirs = team.handle(&bob, Operation::Activity {}).await?;
        let text = theirs.to_string();
        assert!(
            !text.contains("From chat") && !text.contains("parent-chat"),
            "{text}"
        );
        assert_eq!(theirs["places"][0]["tasks"][0]["id"], "bob-private");
        assert_eq!(theirs["places"][1]["role"], "viewer");
        assert_eq!(theirs["places"][1]["tasks"][0]["id"], "space-task");

        // Removal takes effect on the next read.
        let mut org = directory.load().await?;
        org.set_space_member(&owner, &space_id, bob.clone(), None)?;
        directory.save(&org).await?;
        let removed = team.handle(&bob, Operation::Activity {}).await?;
        assert_eq!(removed["places"].as_array().unwrap().len(), 1);
        assert!(!removed.to_string().contains("Space work"));
        let mut org = directory.load().await?;
        org.set_member(&owner, bob.clone(), Membership::Revoked)?;
        directory.save(&org).await?;
        assert!(team.handle(&bob, Operation::Activity {}).await.is_err());
        Ok(())
    })
}
