#![cfg(not(target_family = "wasm"))]
use nanocode::{
    gates::{self, log::*},
    log_query::QueryBounds,
    loop_guard::{self, GuardDecision, GuardEvent, GuardInvocation},
};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use nanocode_tool_host::{FunctionTool, Tool, ToolContext, ToolInput};
use remorse::{
    actions::*, brain::*, history::member_history_tool, memory::*, organization::*,
    prompt::HarnessPolicy, records::*, spaces::*, tasks::*, *,
};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SPACE_ACCOUNT: &str = "pricing-space-imports";

fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn limits() -> BrainLimits {
    BrainLimits {
        state_bytes: NonZeroUsize::new(1_000_000).unwrap(),
        memory: MemoryLimits {
            page_items: NonZeroU32::new(10).unwrap(),
            result_bytes: NonZeroUsize::new(100_000).unwrap(),
        },
    }
}
fn org() -> OrganizationId {
    OrganizationId::new("org").unwrap()
}
fn who(member: &str) -> PrincipalId {
    PrincipalId::new(member).unwrap()
}
fn scope(member: &str, project: &str) -> Scope {
    Scope::new(org(), who(member), ProjectId::new(project).unwrap())
}
fn space_id() -> SpaceId {
    SpaceId::new("pricing").unwrap()
}
fn space() -> Scope {
    Scope::space(org(), &space_id())
}
fn binding(scope: Scope, session: &str, account: &str) -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(session)?,
        ContextSnapshot::new(
            scope,
            TaskId::new(session)?,
            AccountId::new(account)?,
            Revision::new("space-v1")?,
            vec![],
            "Work with the founders on shared research".into(),
        )?,
    ))
}
#[test]
fn only_a_matching_reserved_pair_identifies_a_space() {
    let member = scope("member", "pricing");
    assert!(member.is_member());
    assert_eq!(member.space_id(), None);
    assert!(!space().is_member());
    assert_eq!(space().space_id(), Some("pricing"));
    for mixed in [
        scope("member", "space:pricing"),
        scope("space:pricing", "pricing"),
        scope("space:pricing", "space:other"),
    ] {
        assert!(!mixed.is_member());
        assert_eq!(mixed.space_id(), None);
        assert!(binding(mixed, "bad-scope", SPACE_ACCOUNT).is_err());
    }
}
fn active(project: &str, access: Access) -> Membership {
    Membership::Active {
        project: ProjectId::new(project).unwrap(),
        project_access: access,
        organization_access: Access::Write,
    }
}
fn note(space: MemoryScope, id: &str) -> MemoryMutation {
    MemoryMutation {
        space,
        id: MemoryId::new(id).unwrap(),
        expected: None,
        request: RequestId::new(id).unwrap(),
        at_ms: 1,
        replacement: NoteState::Active {
            note: Note {
                title: id.into(),
                summary: id.into(),
                kind: MemoryKind::Reference,
                document: id.into(),
                provenance: Provenance::Unknown,
            },
        },
    }
}
/// Everyone works in one self-hosted organization. Alice creates the pricing
/// space and adds the owner and carol, who works on another project, as
/// contributors and bob as a viewer. Dave is a member who is not in the space.
async fn founders() -> Result<(Arc<Sqlite>, OrganizationStore)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/spaces")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&root)?;
    let sql = Arc::new(Sqlite::open(&root.join("org.sqlite"), Synchronous::Full)?);
    let owner = scope("owner", "founders");
    let directory =
        OrganizationStore::open(sql.clone(), owner.clone(), limits().state_bytes).await?;
    let mut organization = directory.load().await?;
    for (member, membership) in [
        ("alice", active("founders", Access::Write)),
        ("bob", active("founders", Access::Read)),
        ("carol", active("research", Access::Write)),
        ("dave", active("founders", Access::Write)),
    ] {
        organization.set_member(owner.principal(), who(member), membership)?;
    }
    organization.create_space(
        &who("alice"),
        space_id(),
        "Pricing research".into(),
        "Decide launch pricing".into(),
        AccountId::new(SPACE_ACCOUNT)?,
    )?;
    for (member, role) in [
        ("owner", SpaceRole::Contributor),
        ("carol", SpaceRole::Contributor),
        ("bob", SpaceRole::Viewer),
    ] {
        organization.set_space_member(&who("alice"), &space_id(), who(member), Some(role))?;
    }
    directory.save(&organization).await?;
    Ok((sql, directory))
}
struct Factory(SessionBinding);
impl TaskBindingFactory for Factory {
    fn bind(&self, task: TaskId, session: SessionId) -> std::result::Result<SessionBinding, Error> {
        Ok(SessionBinding::new(
            session,
            self.0.context().clone().with_task(task),
        ))
    }
}
async fn call(tools: &[FunctionTool], name: &str, input: Value) -> Result<(bool, String)> {
    let tool = tools
        .iter()
        .find(|tool| tool.definition().name() == name)
        .ok_or("missing tool")?;
    let output = tool
        .execute(
            ToolInput::Function(serde_json::value::to_raw_value(&input)?),
            ToolContext::new("spaces-check", "space-session", "call", &[], 100_000),
        )
        .await?;
    Ok((
        output.success,
        output.output.structured_result().to_string(),
    ))
}

#[test]
fn members_name_only_themselves_and_revoked_names_stay_hidden() -> Result {
    runtime()?.block_on(async {
        let (_, directory) = founders().await?;
        let before = directory.load().await?;
        // A directory saved before names existed loads, and one without names stores none.
        assert!(!serde_json::to_string(&before)?.contains("names"));
        let mut organization = before.clone();
        organization.set_name(&who("alice"), "  Alice \n Liddell ")?;
        organization.set_name(&who("bob"), "Bob")?;
        assert!(
            organization
                .set_name(&who("carol"), &"é".repeat(65))
                .is_err()
        );
        organization.set_name(&who("carol"), &"é".repeat(64))?;
        assert!(organization.set_name(&who("stranger"), "Eve").is_err());
        organization.set_name(&who("bob"), "")?;
        let saved = directory.save(&organization).await?;
        let reloaded = directory.load().await?;
        assert_eq!(reloaded.revision, saved.revision);
        assert_eq!(
            reloaded.names.get(&who("alice")).map(String::as_str),
            Some("Alice Liddell")
        );
        assert!(!reloaded.names.contains_key(&who("bob")));
        let mut organization = reloaded;
        organization.set_member(&who("owner"), who("alice"), Membership::Revoked)?;
        let visible = organization.active_names();
        assert_eq!(
            visible.keys().map(|p| p.as_str()).collect::<Vec<_>>(),
            ["carol"]
        );
        assert!(organization.set_name(&who("alice"), "Back").is_err());
        Ok(())
    })
}

#[test]
fn any_member_creates_spaces_that_owners_manage_archive_and_delete() -> Result {
    runtime()?.block_on(async {
        let (_, directory) = founders().await?;
        let mut organization = directory.load().await?;
        let account = || AccountId::new(SPACE_ACCOUNT).unwrap();
        let create = |organization: &mut Organization, actor: &str, id: &str| {
            organization.create_space(
                &who(actor),
                SpaceId::new(id).unwrap(),
                "Scratch".into(),
                String::new(),
                account(),
            )
        };
        create(&mut organization, "dave", "scratch")?;
        for taken in ["bob", "research", "pricing"] {
            assert!(create(&mut organization, "dave", taken).is_err(), "{taken}");
        }
        assert!(
            organization
                .set_member(&who("owner"), who("erin"), active("pricing", Access::Write))
                .is_err(),
            "a member's project never reuses a space ID"
        );
        assert!(
            organization
                .set_member(
                    &who("owner"),
                    who("pricing"),
                    active("founders", Access::Write)
                )
                .is_err()
        );

        for outsider in ["bob", "carol", "dave"] {
            assert!(matches!(
                organization.set_space_member(
                    &who(outsider),
                    &space_id(),
                    who("dave"),
                    Some(SpaceRole::Viewer)
                ),
                Err(Error::AccessDenied)
            ));
        }
        assert!(
            organization
                .set_space_member(&who("alice"), &space_id(), who("alice"), None)
                .is_err(),
            "the space owner stays a contributor"
        );
        assert!(
            organization
                .set_space_member(
                    &who("alice"),
                    &space_id(),
                    who("erin"),
                    Some(SpaceRole::Viewer)
                )
                .is_err(),
            "only active organization members can join"
        );
        organization.set_space_member(
            &who("owner"),
            &space_id(),
            who("dave"),
            Some(SpaceRole::Viewer),
        )?;
        organization.set_space_member(&who("alice"), &space_id(), who("dave"), None)?;

        let access = organization.authorize_scope(&space())?;
        assert!(
            access
                .check(&MemoryScope::personal(&space()), false)
                .is_err()
        );
        access.check(&MemoryScope::project(&space()), false)?;
        access.check(&MemoryScope::organization(&space()), false)?;
        assert!(access.check(&MemoryScope::project(&space()), true).is_err());
        assert_eq!(
            organization.space_member(&space(), &who("bob"))?,
            SpaceRole::Viewer
        );
        assert!(
            organization
                .space_contributor(&space(), &who("bob"))
                .is_err()
        );
        assert!(organization.space_member(&space(), &who("dave")).is_err());
        organization.space_contributor(&space(), &who("carol"))?;

        organization.archive_space(&who("alice"), &space_id(), true)?;
        assert!(organization.authorize_scope(&space()).is_err());
        assert!(
            organization
                .space_contributor(&space(), &who("carol"))
                .is_err()
        );
        assert_eq!(organization.member_spaces(&who("bob")).len(), 1);
        organization.archive_space(&who("alice"), &space_id(), false)?;
        organization.authorize_scope(&space())?;

        let mut revoked = organization.clone();
        revoked.set_member(&who("owner"), who("carol"), Membership::Revoked)?;
        assert!(revoked.space_member(&space(), &who("carol")).is_err());

        let mut corrupt = organization.clone();
        corrupt
            .spaces
            .get_mut(&space_id())
            .ok_or("missing space")?
            .members
            .remove(&who("alice"));
        assert!(matches!(
            directory.save(&corrupt).await,
            Err(Error::InvalidRecord)
        ));

        let scratch = SpaceId::new("scratch")?;
        assert!(matches!(
            organization.delete_space(&who("carol"), &scratch),
            Err(Error::AccessDenied)
        ));
        organization.delete_space(&who("dave"), &scratch)?;
        assert!(organization.member_spaces(&who("dave")).is_empty());
        assert!(create(&mut organization, "dave", "scratch").is_err());
        directory.save(&organization).await?;
        Ok(())
    })
}

#[test]
fn space_guard_rechecks_every_sender_of_the_running_turn() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let organization = directory.load().await?;
        let alice = who("alice");
        let store = MemoryStore::open(sql.clone()).await?;
        let alice_memory = store.scoped(organization.access(&alice)?);
        alice_memory
            .commit(&note(
                MemoryScope::personal(&scope("alice", "founders")),
                "alice-private",
            ))
            .await?;
        alice_memory
            .commit(&note(MemoryScope::organization(&space()), "shared-rule"))
            .await?;
        store
            .scoped(organization.space_reviewer(&space(), &alice)?)
            .commit(&note(MemoryScope::project(&space()), "pricing-plan"))
            .await?;
        let owner = scope("owner", "founders");
        assert!(matches!(
            Brain::open(
                sql.clone(),
                owner.clone(),
                binding(space(), "space-session", "local-imports")?,
                limits()
            )
            .await,
            Err(Error::AccessDenied)
        ));
        let bound = binding(space(), "space-session", SPACE_ACCOUNT)?;
        let brain = Arc::new(
            Brain::open(sql.clone(), owner, bound.clone(), limits())
                .await?
                .for_space_turn(RequestId::new("turn-1")?),
        );
        let policy = HarnessPolicy::from_brain(brain.clone())?;
        let mut invocation = GuardInvocation {
            session_id: "space-session".into(),
            root_session_id: "space-session".into(),
            turn_id: "turn-1".into(),
            event: GuardEvent::TurnStart,
        };
        let blocked = |decision: GuardDecision| matches!(decision, GuardDecision::Block { .. });
        assert!(
            blocked(loop_guard::check(Some(&policy), &invocation).await?),
            "a space turn without a recorded sender must not run"
        );

        let turns = SpaceTurns::open(sql.clone()).await?;
        let first = RequestId::new("turn-1")?;
        for outsider in ["bob", "dave"] {
            assert!(
                turns
                    .admit(&organization, &bound, first.clone(), who(outsider), 1)
                    .await
                    .is_err(),
                "{outsider} cannot send a turn"
            );
        }
        turns
            .admit(&organization, &bound, first.clone(), alice.clone(), 1)
            .await?;
        turns
            .admit(&organization, &bound, first.clone(), alice.clone(), 2)
            .await?;
        assert!(
            turns
                .admit(
                    &organization,
                    &bound,
                    RequestId::new("turn-2")?,
                    who("owner"),
                    2
                )
                .await
                .is_err(),
            "a later message steers the running turn instead of opening another"
        );
        let context = loop_guard::check(Some(&policy), &invocation)
            .await?
            .admitted()?
            .join("\n");
        assert!(context.contains(r#""sender":"alice""#), "{context}");
        assert!(context.contains("Decide launch pricing"));
        assert!(context.contains("pricing-plan") && context.contains("shared-rule"));
        assert!(!context.contains("alice-private"));

        let steer = RequestId::new("steer-1")?;
        assert!(
            turns
                .steer(&organization, &bound, steer.clone(), who("bob"), 3)
                .await
                .is_err(),
            "viewers cannot steer"
        );
        let steered = turns
            .steer(&organization, &bound, steer.clone(), who("carol"), 3)
            .await?;
        assert_eq!(steered.turn, first);
        turns
            .steer(&organization, &bound, steer.clone(), who("carol"), 4)
            .await?;
        assert!(matches!(
            turns
                .steer(&organization, &bound, steer, who("owner"), 4)
                .await,
            Err(Error::RequestConflict)
        ));

        let tools = brain.tools(Arc::new(Factory(bound.clone())))?;
        assert!(
            call(&tools, "memory_read", json!({"id":"shared-rule"}))
                .await?
                .0
        );
        assert!(
            call(
                &tools,
                "memory_read",
                json!({"space":MemoryScope::project(&space()),"id":"pricing-plan"})
            )
            .await?
            .0
        );
        for personal in [
            MemoryScope::personal(&scope("alice", "founders")),
            MemoryScope::personal(&space()),
        ] {
            let (ok, result) = call(
                &tools,
                "memory_read",
                json!({"space":personal,"id":"alice-private"}),
            )
            .await?;
            assert!(!ok, "{result}");
        }
        let search = tools
            .iter()
            .find(|tool| tool.definition().name() == "memory_search")
            .ok_or("missing search")?;
        assert!(!search.definition().description().contains("personal"));

        invocation.event = GuardEvent::BeforeTool {
            call_id: "call".into(),
            name: "memory_read".into(),
            input: "{}".into(),
        };
        let mut changed = directory.load().await?;
        changed.set_space_member(&alice, &space_id(), who("carol"), None)?;
        directory.save(&changed).await?;
        assert!(
            blocked(loop_guard::check(Some(&policy), &invocation).await?),
            "a removed steer sender stops the turn"
        );
        invocation.event = GuardEvent::Resume;
        assert!(blocked(
            loop_guard::check(Some(&policy), &invocation).await?
        ));
        let mut changed = directory.load().await?;
        changed.set_space_member(
            &alice,
            &space_id(),
            who("carol"),
            Some(SpaceRole::Contributor),
        )?;
        directory.save(&changed).await?;
        assert!(!blocked(
            loop_guard::check(Some(&policy), &invocation).await?
        ));
        let mut changed = directory.load().await?;
        changed.archive_space(&alice, &space_id(), true)?;
        directory.save(&changed).await?;
        assert!(blocked(
            loop_guard::check(Some(&policy), &invocation).await?
        ));
        let mut changed = directory.load().await?;
        changed.archive_space(&alice, &space_id(), false)?;
        changed.set_member(&who("owner"), alice.clone(), Membership::Revoked)?;
        directory.save(&changed).await?;
        assert!(blocked(
            loop_guard::check(Some(&policy), &invocation).await?
        ));

        turns.finish(&bound, &first).await?;
        let current = directory.load().await?;
        turns
            .admit(&current, &bound, RequestId::new("turn-2")?, who("owner"), 5)
            .await?;
        assert!(
            blocked(loop_guard::check(Some(&policy), &invocation).await?),
            "an old request cannot borrow a newly admitted turn's sender"
        );
        assert_eq!(turns.read(bound.session(), &first).await?.sender, alice);
        assert!(
            turns
                .admit(&current, &bound, first, who("owner"), 6)
                .await
                .is_err(),
            "a finished request keeps its recorded sender"
        );
        Ok(())
    })
}

#[test]
fn older_chat_suggestions_settle_once_using_only_the_original_space_post() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let org = directory.load().await?;
        let bytes = limits().state_bytes;
        let posts = SpaceMessages::open(sql.clone()).await?;
        let request = RequestId::new("early-post")?;
        let text = "The launch price is per seat.";
        posts
            .post(
                &org,
                &space(),
                request.clone(),
                who("alice"),
                text.into(),
                0,
                None,
                1,
                bytes,
            )
            .await?;
        let records =
            RecordStore::open(sql.clone(), space(), AccountId::new(SPACE_ACCOUNT)?, bytes).await?;
        let mut state = records.load().await?;
        state.apply(
            Command::CaptureUserTurn {
                session: SessionId::new("space-session")?,
                request,
                content: format!("Earlier context. {text}"),
            },
            1,
        )?;
        for excerpt in [text, "Earlier context."] {
            state.apply(
                Command::ProposeInference {
                    source: "turn-early-post".into(),
                    source_revision: 1,
                    excerpt: excerpt.into(),
                    title: "Price".into(),
                    summary: excerpt.into(),
                    document: excerpt.into(),
                    uncertainty: "One contributor".into(),
                },
                1,
            )?;
        }
        records.save(&state).await?;
        let reader = who("carol");
        let memory = MemoryStore::open(sql)
            .await?
            .scoped(org.space_reviewer(&space(), &reader)?);
        let settle =
            || automatic::settle_pending(&records, &memory, Some((&org, &reader, &posts)), bytes);
        let result = settle().await?;
        assert_eq!(result.candidates.len(), 2);
        for c in result.candidates.values() {
            if c.excerpt == text {
                let LearningState::Saved { receipt } = &c.state else {
                    return Err("expected a saved space note".into());
                };
                assert_eq!(receipt.space, MemoryScope::project(&space()));
                let record = memory.read(&receipt.space, &receipt.id).await?;
                assert_eq!(record.note()?.document, text);
                assert!(matches!(
                    record.note()?.provenance,
                    Provenance::Inference { .. }
                ));
            } else {
                assert!(matches!(c.state, LearningState::Dismissed { .. }));
            }
        }
        assert_eq!(settle().await?.revision, result.revision);
        Ok(())
    })
}

#[test]
fn space_review_records_the_contributor_who_decided() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let bytes = limits().state_bytes;
        let account = AccountId::new(SPACE_ACCOUNT)?;
        let member = |name| SpaceMember::new(directory.clone(), space(), who(name));
        let (alice, bob, dave) = (member("alice"), member("bob"), member("dave"));

        let records = RecordStore::open(sql.clone(), space(), account.clone(), bytes).await?;
        let mut state = records.load().await?;
        state.apply(
            Command::Import {
                id: "interview".into(),
                title: "Interview notes".into(),
                content: "# Pricing\n\nCustomers compare us with spreadsheets.".into(),
            },
            1,
        )?;
        state.sweep(1)?;
        let state = records.save(&state).await?;
        let id = state.candidates.keys().next().ok_or("no proposal")?.clone();
        let accept = || Command::AcceptSharedLearning {
            id: id.clone(),
            title: "Pricing comparison".into(),
            summary: "Customers compare us with spreadsheets".into(),
            document: "Customers compare us with spreadsheets.".into(),
            audience: SharedAudience::Project,
            evidence: "Interview notes".into(),
            uncertainty: "One interview".into(),
        };
        let memory = MemoryStore::open(sql.clone()).await?;
        for outsider in [&bob, &dave] {
            assert!(matches!(
                outsider
                    .review_learning(&records, &memory, state.revision, accept(), 2)
                    .await,
                Err(Error::AccessDenied)
            ));
        }
        assert!(
            alice
                .review_learning(
                    &records,
                    &memory,
                    state.revision,
                    Command::AcceptLearning {
                        id: id.clone(),
                        title: "t".into(),
                        summary: "s".into(),
                        document: "d".into()
                    },
                    2
                )
                .await
                .is_err(),
            "a space proposal never lands in personal memory"
        );
        let reviewed = alice
            .review_learning(&records, &memory, state.revision, accept(), 2)
            .await?;
        let LearningState::Saved { receipt } = &reviewed.candidates[&id].state else {
            panic!("proposal was not saved: {:?}", reviewed.candidates[&id].state);
        };
        assert_eq!(receipt.space, MemoryScope::project(&space()));
        let saved = memory
            .scoped(directory.load().await?.authorize_scope(&space())?)
            .read(&receipt.space, &receipt.id)
            .await?;
        assert!(matches!(
            &saved.note()?.provenance,
            Provenance::MemberReview { principal, .. } if principal.as_str() == "alice"
        ));
        assert!(
            memory
                .scoped(directory.load().await?.access(&who("dave"))?)
                .read(&receipt.space, &receipt.id)
                .await
                .is_err(),
            "space notes stay in the space"
        );

        let actions = ActionStore::open(sql.clone()).await?.scoped(space());
        let draft = actions
            .prepare(
                ActionId::new("intro")?,
                SessionId::new("space-session")?,
                TaskId::new("space-session")?,
                MessageDraft {
                    account: account.clone(),
                    destination: Destination::NewMessage {
                        recipient: "investor".into(),
                    },
                    body: "Shared update from both founders".into(),
                },
            )
            .await?;
        let authority = |scope| AccountAuthority {
            scope,
            account: account.clone(),
            connection_revision: Revision::new("space-grant-v1").unwrap(),
            expires_at_ms: 100,
            send_enabled: true,
        };
        assert!(matches!(
            alice
                .approve_draft(
                    &actions,
                    &draft.id,
                    draft.revision,
                    &authority(scope("alice", "founders")),
                    1,
                    50
                )
                .await,
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            bob.approve_draft(&actions, &draft.id, draft.revision, &authority(space()), 1, 50)
                .await,
            Err(Error::AccessDenied)
        ));
        let approved = alice
            .approve_draft(&actions, &draft.id, draft.revision, &authority(space()), 1, 50)
            .await?;
        assert!(matches!(
            approved.state,
            ActionState::Approved { review } if review.actor.as_str() == "alice"
        ));

        let tasks = ScopedTasks::open(sql.clone(), space(), bytes).await?;
        let task_binding = binding(space(), "space-task", SPACE_ACCOUNT)?;
        let mut task = tasks
            .create(
                task_binding.clone(),
                TaskDetails {
                    title: "Compare pricing".into(),
                    rationale: "Both founders need one answer".into(),
                    description: "Collect evidence and propose a price".into(),
                },
            )
            .await?;
        task = alice
            .change_task(&tasks, &task_binding, task.revision(), TaskChange::Start {}, 1)
            .await?;
        let question = RequestId::new("which-market")?;
        let ask = || TaskChange::RequestInput {
            request: question.clone(),
            message: "Which market?".into(),
        };
        assert!(
            alice
                .change_task(&tasks, &task_binding, task.revision(), ask(), 2)
                .await
                .is_err(),
            "only the task's session asks questions"
        );
        task = tasks
            .change(&task_binding, task.revision(), ask(), 2)
            .await?;
        let answer = TaskChange::Answer {
            request: question.clone(),
            answer: "Europe first".into(),
        };
        assert!(
            bob.change_task(&tasks, &task_binding, task.revision(), answer.clone(), 3)
                .await
                .is_err()
        );
        task = alice
            .change_task(&tasks, &task_binding, task.revision(), answer, 3)
            .await?;
        assert!(matches!(
            task.state(),
            TaskState::Running { cause: ResumeCause::InputAnswered { answered_by: Some(by), .. } } if by.as_str() == "alice"
        ));
        task = tasks
            .change(
                &task_binding,
                task.revision(),
                TaskChange::Outcome {
                    summary: "Price at 20 EUR".into(),
                },
                4,
            )
            .await?;
        task = alice
            .change_task(&tasks, &task_binding, task.revision(), TaskChange::Accept {}, 5)
            .await?;
        assert!(matches!(
            task.state(),
            TaskState::Completed { accepted_by: Some(by), .. } if by.as_str() == "alice"
        ));
        Ok(())
    })
}

async fn seed(gates: Arc<MemoryGates>, session: &str, prompt: &str) -> Result {
    let mut writer = gates::GateSession::open(
        gates,
        Session::new(session),
        gates::Policy {
            codec: Codec::Plain,
            at_risk: AtRisk::DISABLED,
            seen: gates::Window::Turns(10),
            thinking: ThinkingRetention::Session,
        },
    )
    .await?;
    let mut framed = Vec::new();
    let turn = "prior-turn";
    let metadata = br#"{"actor":"user"}"#;
    put_var(&mut framed, turn.len() as u64);
    framed.extend_from_slice(turn.as_bytes());
    put_var(&mut framed, 0);
    put_var(&mut framed, 0);
    put_var(&mut framed, metadata.len() as u64);
    framed.extend_from_slice(metadata);
    framed.extend_from_slice(&serde_json::to_vec(&json!({"instruction":prompt}))?);
    writer.input(InputClass::Prompt, gates::prompt_id(turn), &framed)?;
    writer
        .output(1, vec![Block::Text("Earlier answer".into())], 1, true)
        .await?;
    writer.reply(Outcome::Completed).await?;
    writer.published()?;
    Ok(())
}

#[test]
fn space_members_find_space_sessions_but_spaces_never_find_private_ones() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let registry = SessionRegistry::open(sql.clone()).await?;
        let gates = Arc::new(MemoryGates::new());
        let sessions = [
            (
                binding(space(), "space-earlier", SPACE_ACCOUNT)?,
                "SPACE_DECISION",
            ),
            (
                binding(scope("alice", "founders"), "alice-earlier", "local-imports")?,
                "ALICE_PRIVATE",
            ),
            (
                binding(scope("bob", "founders"), "bob-current", "local-imports")?,
                "BOB_PRIVATE",
            ),
            (
                binding(scope("dave", "founders"), "dave-current", "local-imports")?,
                "DAVE_PRIVATE",
            ),
            (
                binding(space(), "space-current", SPACE_ACCOUNT)?,
                "SPACE_CURRENT",
            ),
        ];
        for (bound, prompt) in &sessions {
            registry.register(bound).await?;
            seed(gates.clone(), bound.session().as_str(), prompt).await?;
        }
        let visible = async |caller: &SessionBinding| -> Result<String> {
            let session = caller.session().as_str();
            let result = member_history_tool(
                caller.clone(),
                sql.clone(),
                directory.clone(),
                gates.clone(),
                QueryBounds {
                    max_rows: 20,
                    max_bytes: 100_000,
                    ..QueryBounds::default()
                },
                limits().state_bytes,
            )?
            .execute(
                ToolInput::Function(serde_json::value::to_raw_value(&json!({
                    "sql":"SELECT scope, prompt FROM nanocode_log_turns ORDER BY scope",
                    "params":[]
                }))?),
                ToolContext::new("spaces-check", session, "call", &[], 100_000)
                    .with_root_session_id(Some(session)),
            )
            .await?;
            assert!(result.success);
            Ok(result.output.structured_result().to_string())
        };
        let shared = visible(&sessions[4].0).await?;
        assert!(shared.contains("SPACE_DECISION"), "{shared}");
        assert!(!shared.contains("PRIVATE"), "{shared}");
        let mut archived = directory.load().await?;
        archived.archive_space(&who("alice"), &space_id(), true)?;
        directory.save(&archived).await?;
        let bob = visible(&sessions[2].0).await?;
        assert!(
            bob.contains("SPACE_DECISION") && bob.contains("SPACE_CURRENT"),
            "viewers still read an archived space: {bob}"
        );
        assert!(!bob.contains("ALICE_PRIVATE"));
        let dave = visible(&sessions[3].0).await?;
        assert!(!dave.contains("SPACE_"), "{dave}");
        Ok(())
    })
}

#[test]
fn deleting_a_space_removes_its_work_and_keeps_members_private_work() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let bytes = limits().state_bytes;
        let account = AccountId::new(SPACE_ACCOUNT)?;
        let organization = directory.load().await?;
        let registry = SessionRegistry::open(sql.clone()).await?;
        let bound = binding(space(), "space-session", SPACE_ACCOUNT)?;
        let private = binding(scope("alice", "founders"), "alice-session", "local-imports")?;
        registry.register(&bound).await?;
        registry.register(&private).await?;
        let turns = SpaceTurns::open(sql.clone()).await?;
        let request = RequestId::new("turn-1")?;
        turns
            .admit(&organization, &bound, request.clone(), who("alice"), 1)
            .await?;
        let records = RecordStore::open(sql.clone(), space(), account.clone(), bytes).await?;
        let mut state = records.load().await?;
        state.apply(
            Command::Import {
                id: "notes".into(),
                title: "Notes".into(),
                content: "Space-only research".into(),
            },
            1,
        )?;
        records.save(&state).await?;
        let actions = ActionStore::open(sql.clone()).await?.scoped(space());
        actions
            .prepare(
                ActionId::new("intro")?,
                bound.session().clone(),
                bound.context().task().clone(),
                MessageDraft {
                    account: account.clone(),
                    destination: Destination::NewMessage {
                        recipient: "investor".into(),
                    },
                    body: "Draft".into(),
                },
            )
            .await?;
        let tasks = ScopedTasks::open(sql.clone(), space(), bytes).await?;
        let recorded = tasks
            .create(
                bound.clone(),
                TaskDetails {
                    title: "Compare".into(),
                    rationale: "Shared".into(),
                    description: "Compare prices".into(),
                },
            )
            .await?;
        let running = tasks
            .change(&bound, recorded.revision(), TaskChange::Start {}, 1)
            .await?;
        let attempts = TaskAttempts::open(sql.clone(), space(), bytes).await?;
        let reserved = attempts.reserve(&tasks, &running, 2).await?.unwrap();
        attempts.finish(&bound, &reserved, Ok(()), 3).await?;
        let memory = MemoryStore::open(sql.clone()).await?;
        let plan = note(MemoryScope::project(&space()), "pricing-plan");
        memory
            .scoped(organization.space_reviewer(&space(), &who("alice"))?)
            .commit(&plan)
            .await?;

        assert!(
            purge(sql.clone(), &organization, &space(), bytes)
                .await
                .is_err(),
            "an open space is never purged"
        );
        let mut deleting = directory.load().await?;
        assert!(matches!(
            deleting.delete_space(&who("bob"), &space_id()),
            Err(Error::AccessDenied)
        ));
        deleting.delete_space(&who("alice"), &space_id())?;
        let deleted = directory.save(&deleting).await?;
        assert!(matches!(
            Brain::open(
                sql.clone(),
                scope("owner", "founders"),
                bound.clone(),
                limits()
            )
            .await,
            Err(Error::AccessDenied)
        ));
        let removed = purge(sql.clone(), &deleted, &space(), bytes).await?;
        assert_eq!(removed, vec![bound.session().clone()]);
        let tombstone = deleted.space_of(&space()).unwrap().1;
        assert!(tombstone.name.is_empty() && tombstone.goal.is_empty());
        let reopened = SessionRegistry::open(sql.clone()).await?;
        assert_eq!(
            reopened
                .retired_space_sessions(&deleted, &space(), bytes)
                .await?,
            removed
        );
        assert!(
            reopened
                .retired_space_sessions(&organization, &space(), bytes)
                .await
                .is_err()
        );
        let reused = binding(
            scope("alice", "founders"),
            bound.session().as_str(),
            "local-imports",
        )?;
        assert!(reopened.prepare(&reused).await.is_err());
        assert!(reopened.register(&reused).await.is_err());
        let receipts = nanocode_durability_core::Sql::run(
            &*sql,
            nanocode_durability_core::SqlAccess::Read,
            "space.receipts.purged",
            &[nanocode_durability_core::SqlStatement {
                sql: "SELECT COUNT(*) FROM org_task_attempt_finishes WHERE scope = $1",
                params: vec![&serde_json::to_string(&space())?],
            }],
        )
        .await?;
        assert_eq!(receipts[0][0][0].as_deref(), Some("0"));

        assert!(
            purge(sql.clone(), &deleted, &space(), bytes)
                .await?
                .is_empty()
        );

        assert_eq!(
            reopened
                .retired_space_sessions(&deleted, &space(), bytes)
                .await?,
            removed
        );
        assert!(records.load().await?.sources.is_empty());
        assert!(matches!(
            actions.read(&ActionId::new("intro")?).await,
            Err(Error::NotFound)
        ));
        assert!(tasks.list().await?.is_empty());
        assert!(matches!(
            memory
                .scoped(MemoryAccess::shared(space()).with_project(Access::Read))
                .read(&plan.space, &plan.id)
                .await,
            Err(Error::NotFound)
        ));
        assert!(registry.sessions(&space(), bytes).await?.is_empty());
        assert!(matches!(
            turns.read(bound.session(), &request).await,
            Err(Error::NotFound)
        ));
        assert_eq!(
            registry
                .load(private.context().scope(), private.session())
                .await?,
            private
        );
        let mut again = directory.load().await?;
        assert!(
            again
                .create_space(
                    &who("alice"),
                    space_id(),
                    "Pricing again".into(),
                    String::new(),
                    account
                )
                .is_err(),
            "a deleted space's ID is never reused"
        );
        Ok(())
    })
}

#[test]
fn first_pass_considers_each_message_once_within_daily_caps() -> Result {
    runtime()?.block_on(async {
        let (sql, directory) = founders().await?;
        let organization = directory.load().await?;
        let space = space();
        let messages = SpaceMessages::open(sql.clone()).await?;
        let triage = SpaceTriage::open(sql.clone()).await?;
        let day = 20_000 * 86_400_000;
        let mut posted = vec![];
        for n in 0..4 {
            let request = RequestId::new(format!("m{n}"))?;
            messages
                .post(
                    &organization,
                    &space,
                    request.clone(),
                    who("carol"),
                    format!("note {n}"),
                    0,
                    None,
                    day,
                    NonZeroUsize::new(1000).unwrap(),
                )
                .await?;
            posted.push(request);
        }
        // A message is considered once, and only while the space has passes left today.
        assert!(triage.consider(&space, &posted[0], day, 2).await?);
        assert!(!triage.consider(&space, &posted[0], day + 1, 2).await?);
        assert!(triage.consider(&space, &posted[1], day + 2, 2).await?);
        assert!(!triage.consider(&space, &posted[2], day + 3, 2).await?);
        assert!(
            triage
                .consider(&space, &posted[2], day + 86_400_000, 2)
                .await?
        );
        assert!(
            !triage
                .consider(&space, &RequestId::new("never-posted")?, day, 2)
                .await?
        );
        // Acts past the daily cap record as quiet, and a decision never changes.
        assert_eq!(
            triage.decide(&space, &posted[0], Act::Reply, 1).await?,
            Act::Reply
        );
        assert_eq!(
            triage.decide(&space, &posted[1], Act::Task, 1).await?,
            Act::Quiet
        );
        assert_eq!(
            triage.decide(&space, &posted[0], Act::Quiet, 1).await?,
            Act::Reply
        );
        assert_eq!(
            triage.decide(&space, &posted[2], Act::Remember, 1).await?,
            Act::Remember
        );
        let seen = triage.triaged(&space, &[&posted[0], &posted[3]]).await?;
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[&posted[0]].act, Some(Act::Reply));
        Ok(())
    })
}
