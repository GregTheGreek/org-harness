use nanocode_durability_core::Sql;
use org_harness::{
    catalog::{Catalog, ExecutionProfile},
    memory::Access,
    organization::{Membership, OrganizationStore},
    *,
};
use org_harness_desk::{
    Operation, Policy, Team,
    desk::host::{Context, FutureResult, Host},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

type Result<T> = org_harness_desk::Result<T>;

#[derive(Default)]
struct Calls {
    dispatch: AtomicUsize,
    revoke: AtomicUsize,
    recover: AtomicUsize,
    fail_revoke: AtomicBool,
}
struct Probe(Arc<Calls>);
impl Host for Probe {
    fn recover<'a>(&'a mut self, _: &'a desk::DeskStore, _: &'a Policy) -> FutureResult<'a, ()> {
        self.0.recover.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
    fn handle(&mut self, context: Context, operation: Operation) -> FutureResult<'_, Value> {
        self.0.dispatch.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let Operation::Crm { command } = operation else {
                return Err("unexpected probe operation".into());
            };
            assert_eq!(context.scope.principal(), &context.principal);
            let membership = if command["revoke"] == true {
                Some(Membership::Revoked)
            } else {
                command["project"]
                    .as_str()
                    .map(|project| Membership::Active {
                        project: ProjectId::new(project).unwrap(),
                        project_access: Access::Read,
                        organization_access: Access::Read,
                    })
            };
            if let Some(membership) = membership {
                let store = OrganizationStore::open(
                    context.sql,
                    context.policy.scope.clone(),
                    context.policy.workspace_bytes,
                )
                .await?;
                let mut org = store.load().await?;
                org.set_member(
                    context.policy.scope.principal(),
                    context.principal,
                    membership,
                )?;
                store.save(&org).await?;
            }
            Ok(json!({"private_host_result":true}))
        })
    }
    fn revoke<'a>(&'a mut self, _: &'a PrincipalId) -> FutureResult<'a, ()> {
        self.0.revoke.fetch_add(1, Ordering::SeqCst);
        let fail = self.0.fail_revoke.load(Ordering::SeqCst);
        Box::pin(async move {
            if fail {
                Err("probe cleanup failed".into())
            } else {
                Ok(())
            }
        })
    }
}

async fn call(team: &mut Team, principal: &PrincipalId, operation: Value) -> Result<Value> {
    team.handle(principal, serde_json::from_value(operation)?)
        .await
}

async fn task_host_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("portable-task-host")?,
        PrincipalId::new("owner")?,
        ProjectId::new("project")?,
    );
    let owner = policy.scope.principal().clone();
    let peer = PrincipalId::new("peer")?;
    let unknown = PrincipalId::new("unknown")?;
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "task-token".into()).await?;
    assert!(team.task_admit(&unknown).await.is_err());
    let create = json!({"op":"tasks","command":{"command":"create","id":"task","role":"executive","details":{"title":"Inspect admission","rationale":"Only explicit starts execute","description":"Credential-free receipt check"}}});
    let created = call(&mut team, &owner, create.clone()).await?;
    assert_eq!(team.task_admit(&owner).await?["task"], Value::Null);
    assert!(
        call(
            &mut team,
            &owner,
            json!({"op":"tasks","command":{"command":"admit","id":"task"}})
        )
        .await
        .is_err()
    );
    assert!(
        call(
            &mut team,
            &owner,
            json!({"op":"tasks","command":{"command":"tick"}})
        )
        .await
        .is_err()
    );
    call(&mut team, &owner, json!({"op":"tasks","command":{"command":"change","id":"task","revision":created["revision"],"change":{"command":"start"}}})).await?;
    let admitted = team.task_admit(&owner).await?;
    let binding: SessionBinding = serde_json::from_value(admitted["task"]["binding"].clone())?;
    let attempt: tasks::TaskAttempt = serde_json::from_value(admitted["task"]["attempt"].clone())?;
    assert_eq!(binding.context().scope(), &policy.scope);
    assert_eq!(team.task_admit(&owner).await?["task"], Value::Null);
    assert!(
        team.task_finish(&unknown, &binding, &attempt, None)
            .await
            .is_err()
    );
    let mut altered = attempt.clone();
    altered.revision += 1;
    assert!(
        team.task_finish(&owner, &binding, &altered, None)
            .await
            .is_err()
    );
    let foreign_session = SessionBinding::new(
        SessionId::new("foreign-task-session")?,
        binding.context().clone(),
    );
    assert!(
        team.task_finish(&owner, &foreign_session, &attempt, None)
            .await
            .is_err()
    );
    assert_eq!(
        team.task_finish(&owner, &binding, &attempt, None).await?["finished"],
        true
    );
    drop(team);
    let mut team =
        Team::open_hosted(sql.clone(), policy.clone(), "restarted-task-token".into()).await?;
    assert_eq!(
        team.task_finish(&owner, &binding, &attempt, None).await?["finished"],
        true
    );
    assert!(
        team.task_finish(
            &owner,
            &binding,
            &attempt,
            Some("conflicting failure".into())
        )
        .await
        .is_err()
    );
    assert_eq!(team.task_admit(&owner).await?["task"], Value::Null);
    let now = org_harness_desk::desk::now()?;
    let stale = std::num::NonZeroU32::new(60_000).unwrap();
    assert!(team.task_pass(&owner, now, stale).await.is_err());
    team.automatic_tasks(Some(owner.clone()));
    assert!(team.task_pass(&unknown, now, stale).await.is_err());
    assert!(team.task_admit(&owner).await.is_err());
    let change = |revision, change: Value| json!({"op":"tasks","command":{"command":"change","id":"task","revision":revision,"change":change}});
    call(
        &mut team,
        &owner,
        change(
            2,
            json!({"command":"followup","message":"Verify the updated scope"}),
        ),
    )
    .await?;
    let start = team.task_pass(&owner, now, stale).await?;
    assert_eq!(start["state"], "start");
    let admitted: tasks::TaskAttempt = serde_json::from_value(start["task"]["attempt"].clone())?;
    assert_eq!(admitted.revision, 3);
    assert_eq!(
        team.task_active(&owner).await?.as_ref(),
        Some(binding.session())
    );
    assert!(team.task_active(&unknown).await.is_err());
    drop(team);
    let mut team =
        Team::open_hosted(sql.clone(), policy.clone(), "schedule-restart".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let wait = team
        .task_pass(&owner, now, std::num::NonZeroU32::MAX)
        .await?;
    assert_eq!(
        wait,
        json!({"state":"waiting","next_due_ms":start["next_due_ms"]})
    );
    team.task_finish(&owner, &binding, &admitted, None).await?;
    assert_eq!(team.task_active(&owner).await?, None);
    let at = start["next_due_ms"].as_i64().unwrap();
    call(&mut team, &owner, change(3, json!({"command":"schedule","id":"later","run_at_ms":at,"instruction":"Recheck evidence"}))).await?;
    assert_eq!(
        team.task_pass(&owner, now, stale).await?,
        json!({"state":"idle","next_due_ms":at})
    );
    call(
        &mut team,
        &owner,
        change(4, json!({"command":"cancel_followup","id":"later"})),
    )
    .await?;
    let lost = team
        .task_pass(&owner, now, std::num::NonZeroU32::MIN)
        .await?;
    assert_eq!(lost["state"], "start");
    call(
        &mut team,
        &owner,
        change(
            5,
            json!({"command":"followup","message":"Newer human follow-up"}),
        ),
    )
    .await?;
    drop(team);
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "lost-reply".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let expiry = lost["next_due_ms"].as_i64().unwrap();
    assert_eq!(
        team.task_pass(&owner, expiry - 1, stale).await?["state"],
        "waiting"
    );
    let recovered = team.task_pass(&owner, expiry, stale).await?;
    assert_eq!(recovered, json!({"state":"settle","task":lost["task"]}));
    assert_eq!(team.task_pass(&owner, expiry + 1, stale).await?, recovered);
    let attempt = serde_json::from_value(lost["task"]["attempt"].clone())?;
    team.task_finish(&owner, &binding, &attempt, Some("Unconfirmed".into()))
        .await?;
    let newer = team.task_pass(&owner, now, stale).await?;
    assert_eq!(newer["state"], "start");
    assert_eq!(newer["task"]["event"]["revision"], 6);
    assert_ne!(newer["task"]["request"], lost["task"]["request"]);
    let attempt = serde_json::from_value(newer["task"]["attempt"].clone())?;
    team.task_finish(&owner, &binding, &attempt, None).await?;
    assert_eq!(
        team.task_pass(&owner, now, stale).await?,
        json!({"state":"idle","next_due_ms":null})
    );
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: directory.load().await?.revision,
            principal: peer.clone(),
            membership: Membership::Active {
                project: policy.scope.project().clone(),
                project_access: Access::Read,
                organization_access: Access::Read,
            },
        },
    )
    .await?;
    assert!(
        team.task_finish(&peer, &binding, &attempt, None)
            .await
            .is_err()
    );
    team.automatic_tasks(Some(peer.clone()));
    assert!(team.task_pass(&peer, now, stale).await.is_err());
    team.automatic_tasks(None);
    let created = call(&mut team, &peer, create).await?;
    call(&mut team, &peer, json!({"op":"tasks","command":{"command":"change","id":"task","revision":created["revision"],"change":{"command":"start"}}})).await?;
    let admitted = team.task_admit(&peer).await?;
    let peer_binding: SessionBinding = serde_json::from_value(admitted["task"]["binding"].clone())?;
    let peer_attempt: tasks::TaskAttempt =
        serde_json::from_value(admitted["task"]["attempt"].clone())?;
    drop(team);
    let mut team =
        Team::open_hosted(sql.clone(), policy.clone(), "peer-restart-token".into()).await?;
    assert_eq!(team.task_admit(&peer).await?["task"], Value::Null);
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: directory.load().await?.revision,
            principal: peer.clone(),
            membership: Membership::Revoked,
        },
    )
    .await?;
    assert!(team.task_admit(&peer).await.is_err());
    assert!(
        team.task_finish(&peer, &peer_binding, &peer_attempt, None)
            .await
            .is_err()
    );
    Ok(
        json!({"lost_admission_settlement_only":true,"wake_deadline_persisted":true,"newer_followup_preserved":true,"recorded_not_admitted":true,"explicit_start_admitted_once":true,"exact_finish_replay_after_restart":true,"conflicting_outcome_denied":true,"unknown_foreign_and_revoked_members_denied":true,"hosted_reopen_no_native_inbox":true,"hosted_manual_inbox_refused":true}),
    )
}

async fn session_alarm_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    use org_harness_desk::alarm::{Alarm, Command, Source, execute};
    let poll = |task_pending| Command::Poll {
        task_pending,
        retry_ms: 100.try_into().unwrap(),
    };
    let review = |due_ms| Command::Review {
        due_ms,
        task_pending: None,
    };
    let run = |now, command| execute(sql.clone(), now, command);
    let idle = |next_due_ms| Alarm {
        dispatch: None,
        next_due_ms,
    };
    let task = |next| Alarm {
        dispatch: Some(Source::Task),
        next_due_ms: Some(next),
    };
    let memory = |next| Alarm {
        dispatch: Some(Source::Review),
        next_due_ms: Some(next),
    };
    assert_eq!(run(10, poll(false)).await?, idle(None));
    assert_eq!(run(10, review(Some(42))).await?, idle(Some(42)));
    assert_eq!(run(11, Command::TaskReady).await?, idle(Some(11)));
    assert_eq!(run(11, poll(true)).await?, task(42));
    assert_eq!(run(12, poll(true)).await?, idle(Some(42)));
    assert_eq!(run(13, review(None)).await?, idle(Some(111)));
    assert_eq!(run(14, review(Some(23))).await?, idle(Some(23)));
    assert_eq!(run(23, poll(true)).await?, memory(111));
    assert_eq!(run(24, Command::TaskDrained).await?, idle(Some(123)));
    assert_eq!(run(24, review(None)).await?, idle(None));
    assert_eq!(run(25, poll(true)).await?, task(125));
    assert_eq!(run(26, review(Some(125))).await?, idle(Some(125)));
    let first = run(125, poll(true)).await?;
    let second = run(125, poll(true)).await?;
    assert_eq!(first.next_due_ms, Some(125));
    assert_eq!(second.next_due_ms, Some(225));
    assert!(matches!(
        (first.dispatch, second.dispatch),
        (Some(Source::Task), Some(Source::Review)) | (Some(Source::Review), Some(Source::Task))
    ));
    assert_eq!(run(125, poll(true)).await?, idle(Some(225)));
    assert_eq!(run(126, review(None)).await?, idle(Some(225)));
    assert_eq!(run(226, poll(false)).await?, idle(None));
    assert!(run(227, review(Some(u64::MAX))).await.is_err());
    let pause = || Command::Review {
        due_ms: None,
        task_pending: Some(true),
    };
    assert_eq!(run(228, pause()).await?, idle(Some(228)));
    assert_eq!(run(228, poll(true)).await?, task(328));
    assert_eq!(run(229, pause()).await?, idle(Some(328)));
    assert_eq!(run(230, Command::TaskDrained).await?, idle(None));
    Ok(
        json!({"alarm_coalescing":true,"pause_preserves_task":true,"drain_preserves_review":true,"legacy_task_recovered":true}),
    )
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let alarms = session_alarm_contract(sql.clone()).await?;
    let attempts = task_attempts_contract::verify(sql.clone()).await?;
    let hosted_tasks = task_host_contract(sql.clone()).await?;
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("portable-desk")?,
        PrincipalId::new("owner")?,
        ProjectId::new("project")?,
    );
    let owner = policy.scope.principal().clone();
    let peer = PrincipalId::new("peer")?;
    let calls = Arc::new(Calls::default());
    let mut team = Team::with_host(
        sql.clone(),
        policy.clone(),
        "owner-token".into(),
        Box::new(Probe(calls.clone())),
    )
    .await?;
    assert_eq!(calls.recover.load(Ordering::SeqCst), 1);
    assert_eq!(team.authenticate("owner-token").await?, owner);
    assert!(team.authenticate("unknown").await.is_err());
    assert!(
        call(&mut team, &peer, json!({"op":"crm","command":{}}))
            .await
            .is_err()
    );
    assert_eq!(calls.dispatch.load(Ordering::SeqCst), 0);
    let directory =
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes).await?;
    let membership = || Membership::Active {
        project: policy.scope.project().clone(),
        project_access: Access::Read,
        organization_access: Access::Read,
    };
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: directory.load().await?.revision,
            principal: peer.clone(),
            membership: membership(),
        },
    )
    .await?;
    let invite = team
        .handle(
            &owner,
            Operation::TeamInvite {
                revision: directory.load().await?.revision,
                principal: peer.clone(),
            },
        )
        .await?;
    assert_eq!(
        team.authenticate(invite["token"].as_str().unwrap()).await?,
        peer
    );
    assert_eq!(
        call(&mut team, &peer, json!({"op":"crm","command":{}})).await?["private_host_result"],
        true
    );
    assert_eq!(calls.dispatch.load(Ordering::SeqCst), 1);
    assert!(
        team.handle(
            &peer,
            Operation::TeamSet {
                revision: directory.load().await?.revision,
                principal: peer.clone(),
                membership: membership(),
            }
        )
        .await
        .is_err()
    );
    let note = json!({"op":"memory_write","audience":"personal","id":"preference","expected":null,"request":"memory-write","at_ms":1,"title":"Preference","summary":"Be precise","document":"Prefer source-grounded answers","kind":"preference"});
    call(&mut team, &owner, note.clone()).await?;
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"memory_read","audience":"personal","id":"preference"})
        )
        .await
        .is_err()
    );
    let mut shared = note.clone();
    shared["audience"] = "organization".into();
    shared["kind"] = "reference".into();
    assert!(call(&mut team, &owner, shared).await.is_err());
    let draft = call(&mut team, &owner, json!({"op":"draft","id":"draft","recipient":"review-only","body":"Review this exact copy","attention":null})).await?;
    let revision = draft["revision"].as_u64().ok_or("missing draft revision")?;
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"endorse","id":"draft","revision":revision})
        )
        .await
        .is_err()
    );
    assert!(
        call(
            &mut team,
            &owner,
            json!({"op":"endorse","id":"draft","revision":revision+1})
        )
        .await
        .is_err()
    );
    assert_eq!(
        call(
            &mut team,
            &owner,
            json!({"op":"endorse","id":"draft","revision":revision})
        )
        .await?["send_authorized"],
        false
    );
    team.handle(
        &owner,
        Operation::CatalogReplace {
            expected: None,
            catalog: Box::new(Catalog {
                execution: ExecutionProfile {
                    provider: "codex".into(),
                    model: "fixture-model".into(),
                },
                accounts: vec![],
                capabilities: vec![],
                procedures: vec![],
                selected: vec![],
                writing: None,
            }),
        },
    )
    .await?;
    let session = "01a29970-b4fd-7569-bbcb-214eb1e7e611";
    let review = call(
        &mut team,
        &owner,
        json!({"op":"session_review","session":session,"role":"executive","previous":null}),
    )
    .await?;
    let create = json!({"op":"session_create","session":session,"role":"executive","previous":null,"digest":review["digest"]});
    call(&mut team, &owner, create.clone()).await?;
    call(&mut team, &owner, create).await?;
    let binding = team
        .foreground_binding(&owner, &SessionId::new(session)?)
        .await?;
    assert_eq!(binding.context().read_account().as_str(), "local-imports");
    assert!(
        team.foreground_binding(&peer, binding.session())
            .await
            .is_err()
    );
    assert_eq!(
        team.handle(&peer, Operation::Sessions {}).await?["entries"],
        json!([])
    );
    assert_eq!(
        team.handle(&owner, Operation::Sessions {}).await?["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let revision = directory.load().await?.revision;
    calls.fail_revoke.store(true, Ordering::SeqCst);
    assert!(
        team.handle(
            &owner,
            Operation::TeamInvite {
                revision,
                principal: peer.clone()
            }
        )
        .await
        .is_err()
    );
    assert!(
        team.authenticate(invite["token"].as_str().unwrap())
            .await
            .is_err()
    );
    calls.fail_revoke.store(false, Ordering::SeqCst);
    let replacement = team
        .handle(
            &owner,
            Operation::TeamInvite {
                revision,
                principal: peer.clone(),
            },
        )
        .await?;
    calls.fail_revoke.store(true, Ordering::SeqCst);
    assert!(
        team.handle(
            &owner,
            Operation::TeamSet {
                revision,
                principal: peer.clone(),
                membership: membership()
            }
        )
        .await
        .is_err()
    );
    assert!(
        team.authenticate(replacement["token"].as_str().unwrap())
            .await
            .is_err()
    );
    calls.fail_revoke.store(false, Ordering::SeqCst);
    let replacement = team
        .handle(
            &owner,
            Operation::TeamInvite {
                revision: directory.load().await?.revision,
                principal: peer.clone(),
            },
        )
        .await?;
    calls.fail_revoke.store(true, Ordering::SeqCst);
    let before = calls.revoke.load(Ordering::SeqCst);
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"crm","command":{"project":"moved"}})
        )
        .await
        .is_err()
    );
    assert_eq!(calls.revoke.load(Ordering::SeqCst), before + 1);
    assert!(
        team.authenticate(replacement["token"].as_str().unwrap())
            .await
            .is_err()
    );
    calls.fail_revoke.store(false, Ordering::SeqCst);
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: directory.load().await?.revision,
            principal: peer.clone(),
            membership: membership(),
        },
    )
    .await?;
    let before = calls.revoke.load(Ordering::SeqCst);
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"crm","command":{"revoke":true}})
        )
        .await
        .is_err()
    );
    assert_eq!(calls.revoke.load(Ordering::SeqCst), before + 1);
    assert!(
        team.authenticate(invite["token"].as_str().unwrap())
            .await
            .is_err()
    );
    let before = calls.dispatch.load(Ordering::SeqCst);
    assert!(
        call(&mut team, &peer, json!({"op":"crm","command":{}}))
            .await
            .is_err()
    );
    assert_eq!(calls.dispatch.load(Ordering::SeqCst), before);
    drop(team);
    let mut team = Team::open(sql, policy, "replacement-token".into()).await?;
    assert!(team.authenticate("owner-token").await.is_err());
    assert!(
        call(&mut team, &owner, json!({"op":"crm","command":{}}))
            .await
            .is_err()
    );
    assert_eq!(
        team.foreground_binding(&owner, binding.session()).await?,
        binding
    );
    assert_eq!(
        team.handle(&owner, Operation::Snapshot {}).await?["hand"],
        Value::Null
    );
    assert_eq!(
        call(
            &mut team,
            &owner,
            json!({"op":"memory_read","audience":"personal","id":"preference"})
        )
        .await?["state"]["note"]["document"],
        "Prefer source-grounded answers"
    );
    assert!(
        serde_json::from_value::<Operation>(json!({"op":"snapshot","principal":"owner"})).is_err()
    );
    Ok(
        json!({"session_alarms":alarms,"hostless_refuses_native_effects":true,"admission_before_host":true,"host_recovery_and_revoke":true,"scope_drift_withholds_result":true,"revocation_withholds_result":true,"private_memory_and_sessions":true,"shared_publication_requires_review":true,"offline_endorsement_not_send":true,"immutable_binding_restart":true,"strict_operation":true,"failed_cleanup_cannot_keep_links":true,"attempt_finalization":attempts,"hosted_tasks":hosted_tasks}),
    )
}
#[path = "task-attempts-contract.rs"]
mod task_attempts_contract;
