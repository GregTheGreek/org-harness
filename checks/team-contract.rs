#[path = "deferred-contract.rs"]
mod deferred;
#[path = "transfer-contract.rs"]
mod transfer;
#[path = "branch-contract.rs"]
mod branch;
#[path = "recovery-contract.rs"]
mod recovery;
#[path = "organization-work-contract.rs"]
mod organization_work;
#[path = "task-input-contract.rs"]
mod task_input_contract;
#[path = "guidance-contract.rs"]
mod guidance_contract;
#[path = "space-learning-contract.rs"]
mod space_learning_contract;
#[path = "action-wait-contract.rs"]
mod action_wait_contract;
#[path = "attention-contract.rs"]
mod attention_contract;
#[path = "standing-contract.rs"]
mod standing_contract;
#[path = "correction-contract.rs"]
mod correction_contract;
#[path = "learning-contract.rs"]
mod learning_contract;
use nanocode_durability_core::Sql;
use remorse::{
    catalog::{Catalog, ExecutionProfile},
    memory::Access,
    organization::{Membership, OrganizationStore},
    *,
};
use remorse_team::{
    Operation, Policy, Team,
    api::host::{Context, FutureResult, Host},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

type Result<T> = remorse_team::Result<T>;

#[derive(Default)]
struct Calls {
    dispatch: AtomicUsize,
    revoke: AtomicUsize,
    recover: AtomicUsize,
    fail_revoke: AtomicBool,
}
struct Probe(Arc<Calls>);
impl Host for Probe {
    fn recover<'a>(&'a mut self, _: &'a records::RecordStore, _: &'a Policy) -> FutureResult<'a, ()> {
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
                    context.policy.state_bytes,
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
    Box::pin(team.handle(principal, serde_json::from_value(operation)?))
        .await
}

async fn import_coverage(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    use records::Command;
    let scope = Scope::new(
        OrganizationId::new("coverage")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let account = AccountId::new("imports")?;
    let bytes = Policy::local()?.state_bytes;
    let store = records::RecordStore::open(sql.clone(), scope.clone(), account.clone(), bytes).await?;
    let mut records = store.load().await?;
    let import = |id: &str, content: &str| Command::Import {
        id: id.into(),
        title: "Notes".into(),
        content: content.into(),
    };
    records.apply(import("alpha", "- [ ] Review dates"), 1)?;
    records.apply(import("beta", "Check requirements"), 1)?;
    records.apply(
        Command::CaptureUserTurn {
            session: SessionId::new("private")?,
            request: RequestId::new("one")?,
            content: "Keep private".into(),
        },
        1,
    )?;
    records.sweep(2)?;
    assert!(!records.needs_sweep());
    assert_eq!(records.last_sweep.as_ref().unwrap().source_revisions.len(), 2);
    let mut records = store.save(&records).await?;
    records.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: true,
        },
        3,
    )?;
    records.apply(import("alpha", "- [ ] Review prices"), 3)?;
    records.sweep(4)?;
    let mut records = store.save(&records).await?;
    assert!(!records.needs_sweep());
    let receipt = records.last_sweep.as_ref().unwrap();
    assert_eq!(receipt.coverage.len(), 2);
    assert_eq!(receipt.coverage["alpha"].learning_revision, Some(1));
    assert_eq!(receipt.coverage["alpha"].attention_revision, Some(2));
    assert_eq!(receipt.coverage["beta"].attention_revision, Some(1));
    let mut stale = records.clone();
    records.apply(
        Command::Settings {
            learning_enabled: false,
            attention_enabled: false,
        },
        5,
    )?;
    records.apply(import("alpha", "- [ ] Verify names"), 5)?;
    records.sweep(6)?;
    store.save(&records).await?;
    stale.apply(
        Command::Settings {
            learning_enabled: true,
            attention_enabled: true,
        },
        7,
    )?;
    stale.sweep(8)?;
    assert!(store.save(&stale).await.is_err());
    let store = records::RecordStore::open(sql, scope, account, bytes).await?;
    let mut resumed = store.load().await?;
    let receipt = resumed.last_sweep.as_ref().unwrap();
    assert!(receipt.source_revisions.is_empty());
    assert_eq!(receipt.coverage["alpha"].learning_revision, Some(1));
    assert_eq!(receipt.coverage["alpha"].attention_revision, Some(2));
    resumed.apply(
        Command::Settings {
            learning_enabled: true,
            attention_enabled: false,
        },
        9,
    )?;
    assert!(resumed.needs_sweep());
    resumed.sweep(10)?;
    let receipt = resumed.last_sweep.as_ref().unwrap();
    assert_eq!(receipt.coverage["alpha"].learning_revision, Some(3));
    assert_eq!(receipt.coverage["alpha"].attention_revision, Some(2));
    resumed.apply(Command::RemoveSource { id: "alpha".into() }, 11)?;
    assert!(
        !resumed
            .last_sweep
            .as_ref()
            .unwrap()
            .coverage
            .contains_key("alpha")
    );
    resumed.apply(import("alpha", "Replacement"), 12)?;
    assert!(resumed.needs_sweep());
    resumed.sweep(13)?;
    let mut legacy = serde_json::to_value(&resumed)?;
    legacy["last_sweep"]
        .as_object_mut()
        .unwrap()
        .remove("coverage");
    assert!(serde_json::from_value::<records::ScopeRecords>(legacy)?.needs_sweep());
    Ok(())
}

async fn task_quota_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("meter")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let owner = policy.scope.principal().clone();
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "quota".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let now = remorse_team::api::now()?;
    let stale = std::num::NonZeroU32::new(60000).unwrap();
    let reset = now + i64::from(stale.get());
    let quota = Some(r#"{"window_ms":60000,"turns":1,"requests":2}"#);
    let changed = Some(r#"{"window_ms":60000,"turns":2,"requests":2}"#);
    let invalid = Some(r#"{"window_ms":60000,"turns":0,"requests":2}"#);
    for id in ["a", "b"] {
        call(&mut team, &owner, json!({"op":"tasks","command":{"command":"delegate","id":id,"role":"executive","details":{"title":"Inspect","description":"Check draft","rationale":"Verify evidence"}}})).await?;
    }
    assert!(team.task_pass_with_quota(&owner, now, stale, invalid).await.is_err());
    let first = team.task_pass_with_quota(&owner, now, stale, quota).await?;
    assert_eq!(first["state"], "start");
    let binding = serde_json::from_value(first["task"]["binding"].clone())?;
    let request = serde_json::from_value(first["task"]["request"].clone())?;
    let attempt: tasks::TaskAttempt = serde_json::from_value(first["task"]["attempt"].clone())?;
    assert!(team.task_dispatch(&owner, &binding, &RequestId::new("wrong")?, &attempt, now, stale, quota).await.is_err());
    assert!(team.task_dispatch(&PrincipalId::new("peer")?, &binding, &request, &attempt, now, stale, quota).await.is_err());
    let mut altered = attempt.clone();
    altered.state = tasks::AttemptState::Reserved { started_at_ms: now + 1 };
    assert!(team.task_dispatch(&owner, &binding, &request, &altered, now + 1, stale, quota).await.is_err());
    assert!(team.task_dispatch(&owner, &binding, &request, &attempt, reset, stale, quota).await.is_err());
    team.task_dispatch(&owner, &binding, &request, &attempt, now, stale, quota).await?;
    drop(team);
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "resume".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    for limits in [None, changed] {
        assert!(team.task_dispatch(&owner, &binding, &request, &attempt, now, stale, limits).await.is_err());
    }
    team.task_dispatch(&owner, &binding, &request, &attempt, now, stale, quota).await?;
    assert!(team.task_dispatch(&owner, &binding, &request, &attempt, now, stale, quota).await.is_err());
    assert_eq!(team.task_pass(&owner, reset, stale).await?["state"], "settle");
    team.task_finish(&owner, &binding, &attempt, Some("Unconfirmed".into())).await?;
    assert!(team.task_dispatch(&owner, &binding, &request, &attempt, now, stale, quota).await.is_err());
    assert!(team.task_pass(&owner, now, stale).await.is_err());
    assert!(team.task_pass_with_quota(&owner, now, stale, changed).await.is_err());
    assert_eq!(team.task_pass_with_quota(&owner, reset - 1, stale, quota).await?, json!({"state":"waiting","next_due_ms":reset}));
    assert_eq!(team.task_active(&owner).await?, None);
    let second = team.task_pass_with_quota(&owner, reset, stale, changed).await?;
    assert_eq!(second["state"], "start");
    let binding = serde_json::from_value(second["task"]["binding"].clone())?;
    let request = serde_json::from_value(second["task"]["request"].clone())?;
    let attempt: tasks::TaskAttempt = serde_json::from_value(second["task"]["attempt"].clone())?;
    assert_eq!(attempt.task.as_str(), "b");
    team.task_dispatch(&owner, &binding, &request, &attempt, reset, stale, changed).await?;
    call(&mut team, &owner, json!({"op":"tasks","command":{"command":"change","id":"b","revision":attempt.revision,"change":{"command":"cancel","reason":"Withdraw"}}})).await?;
    drop(team);
    let mut team = Team::open_hosted(sql, policy, "cancelled".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    assert!(team.task_dispatch(&owner, &binding, &request, &attempt, reset, stale, changed).await.is_err());
    for _ in 0..2 {
        team.task_finish(&owner, &binding, &attempt, None).await?;
    }
    let snapshot = call(&mut team, &owner, json!({"op":"snapshot"})).await?;
    assert_eq!(snapshot["task_worker"]["quota"]["turns"], 1);
    assert_eq!(snapshot["task_worker"]["quota"]["requests"], 1);
    assert_eq!(snapshot["task_attempts"][1]["state"]["status"], "failed");
    assert_eq!(team.task_pass(&owner, reset, stale).await?["state"], "idle");
    Ok(())
}

async fn missed_schedule_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("schedule-contract")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let owner = policy.scope.principal().clone();
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "schedule".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let now = remorse_team::api::now()?;
    let stale = std::num::NonZeroU32::new(60_000).unwrap();
    let due = now + i64::from(stale.get());
    let change = |id: &str, revision: u64, change: Value| json!({"op":"tasks","command":{"command":"change","id":id,"revision":revision,"change":change}});
    for id in ["a", "b", "c"] {
        let record = json!({"op":"tasks","command":{"command":"create","id":id,"role":"executive","details":{"title":"Review status","rationale":"Evidence may change","description":"Check once and return a draft."}}});
        call(&mut team, &owner, record).await?;
        call(&mut team, &owner, change(id, 1, json!({"command":"start"}))).await?;
        call(&mut team,&owner,change(id,2,json!({"command":"schedule","id":"check","run_at_ms":due,"instruction":"Check current evidence."}))).await?;
    }
    assert_eq!(
        team.task_pass(&owner, now, stale).await?,
        json!({"state":"idle","next_due_ms":due})
    );
    call(
        &mut team,
        &owner,
        change("a", 3, json!({"command":"cancel","reason":"Withdrawn"})),
    )
    .await?;
    drop(team);
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "restart".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let late = due + i64::from(stale.get());
    let first = team.task_pass(&owner, late, stale).await?;
    assert_eq!(first["state"], "start");
    assert_eq!(first["task"]["event"]["task"], "b");
    assert_eq!(first["task"]["event"]["cause"]["scheduled_at_ms"], due);
    assert_eq!(first["task"]["event"]["revision"], 4);
    call(
        &mut team,
        &owner,
        change(
            "b",
            4,
            json!({"command":"cancel","reason":"Stopped before handoff"}),
        ),
    )
    .await?;
    drop(team);
    let mut team = Team::open_hosted(sql, policy, "settle".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let deadline = first["next_due_ms"].as_i64().unwrap();
    assert_eq!(
        team.task_pass(&owner, deadline - 1, stale).await?["state"],
        "waiting"
    );
    let uncertain = team.task_pass(&owner, deadline, stale).await?;
    assert_eq!(uncertain["state"], "settle");
    assert_eq!(uncertain["task"], first["task"]);
    let binding = serde_json::from_value(first["task"]["binding"].clone())?;
    let attempt = serde_json::from_value(first["task"]["attempt"].clone())?;
    team.task_finish(&owner, &binding, &attempt, Some("Cancelled".into()))
        .await?;
    let second = team.task_pass(&owner, deadline, stale).await?;
    assert_eq!(second["state"], "start");
    assert_eq!(second["task"]["event"]["task"], "c");
    assert_ne!(second["task"]["request"], first["task"]["request"]);
    assert_eq!(second["task"]["event"]["revision"], 4);
    call(
        &mut team,
        &owner,
        change(
            "c",
            4,
            json!({"command":"outcome","summary":"Check complete"}),
        ),
    )
    .await?;
    let binding = serde_json::from_value(second["task"]["binding"].clone())?;
    let attempt = serde_json::from_value(second["task"]["attempt"].clone())?;
    team.task_finish(&owner, &binding, &attempt, None).await?;
    assert_eq!(
        team.task_pass(&owner, deadline, stale).await?,
        json!({"state":"idle","next_due_ms":null})
    );
    Ok(())
}

/// Task turns run beside each other up to the host's limit, one per task, and a
/// follow-up to a running task waits for its turn to finish, then runs as its sender.
async fn parallel_task_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("parallel-contract")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let owner = policy.scope.principal().clone();
    let mut team = Team::open_hosted(sql, policy, "parallel".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let now = remorse_team::api::now()?;
    let stale = std::num::NonZeroU32::new(60_000).unwrap();
    let two = std::num::NonZeroU32::new(2).unwrap();
    let change = |id: &str, revision: u64, change: Value| json!({"op":"tasks","command":{"command":"change","id":id,"revision":revision,"change":change}});
    for id in ["a", "b", "c"] {
        let record = json!({"op":"tasks","command":{"command":"create","id":id,"role":"executive","details":{"title":"Change the code","rationale":"Requested","description":"Make the change and push it."}}});
        call(&mut team, &owner, record).await?;
        call(&mut team, &owner, change(id, 1, json!({"command":"start"}))).await?;
    }
    macro_rules! pass {
        () => {
            team.task_pass_parallel(&owner, now, stale, None, two).await?
        };
    }
    let first = pass!();
    let second = pass!();
    assert_eq!(first["state"], "start");
    assert_eq!(second["state"], "start");
    assert_ne!(first["task"]["binding"]["session"], second["task"]["binding"]["session"]);
    let started = [first["task"]["event"]["task"].clone(), second["task"]["event"]["task"].clone()];
    assert_eq!(started, [json!("a"), json!("b")]);
    // Both slots are busy: the third task waits, and one slot is the default.
    assert_eq!(pass!()["state"], "waiting");
    assert_eq!(team.task_pass(&owner, now, stale).await?["state"], "waiting");
    // A follow-up to the running task does not start a second turn of it.
    call(&mut team, &owner, change("a", 2, json!({"command":"followup","message":"Also rename the route."}))).await?;
    let finish = |task: &Value| -> Result<_> {
        Ok((serde_json::from_value::<remorse::SessionBinding>(task["binding"].clone())?,
            serde_json::from_value::<remorse::tasks::TaskAttempt>(task["attempt"].clone())?))
    };
    let (binding, attempt) = finish(&second["task"])?;
    team.task_finish(&owner, &binding, &attempt, None).await?;
    let third = pass!();
    assert_eq!(third["task"]["event"]["task"], "c");
    assert_eq!(pass!()["state"], "waiting");
    // Once the first turn of `a` ends, its follow-up runs in the same session, as the member who sent it.
    let (binding, attempt) = finish(&first["task"])?;
    team.task_finish(&owner, &binding, &attempt, Some("Interrupted by a follow-up".into())).await?;
    let followed = pass!();
    assert_eq!(followed["state"], "start");
    assert_eq!(followed["task"]["binding"]["session"], first["task"]["binding"]["session"]);
    assert_eq!(followed["task"]["event"]["cause"]["kind"], "user_followup");
    assert_eq!(followed["task"]["event"]["cause"]["followed_by"], "owner");
    assert_eq!(followed["task"]["sender"], "owner");

    use remorse::tasks::TurnLimit;
    let mut current = followed;
    for number in 1..=7 {
        let (binding, attempt) = finish(&current["task"])?;
        let revision = attempt.revision;
        assert!(!team.task_continue(&owner, &binding, revision, TurnLimit::Deadline).await?);
        team.task_finish(&owner, &binding, &attempt, Some(TurnLimit::Deadline.reason().into())).await?;
        assert!(!team.task_continue(&owner, &binding, revision, TurnLimit::Requests).await?);
        let queued = team.task_continue(&owner, &binding, revision, TurnLimit::Deadline).await?;
        assert_eq!(queued, number <= 6);
        assert!(!team.task_continue(&owner, &binding, revision, TurnLimit::Deadline).await?);
        if !queued { break; }
        let next = pass!();
        assert_eq!(next["task"]["binding"], current["task"]["binding"]);
        assert_eq!(next["task"]["sender"], "owner");
        assert_eq!(next["task"]["event"]["cause"], json!({"kind":"host_continuation",
            "previous":current["task"]["request"],"number":number,"limit":"deadline"}));
        current = next;
    }
    Ok(())
}

async fn external_event_contract(sql:Arc<dyn Sql+Send+Sync>)->Result<Value>{
    let mut policy=Policy::local()?;
    policy.scope=Scope::new(OrganizationId::new("event-contract")?,PrincipalId::new("owner")?,ProjectId::new("private")?);
    let owner=policy.scope.principal().clone();
    let mut team=Team::open_hosted(sql.clone(),policy.clone(),"owner".into()).await?;
    let create=json!({"op":"tasks","command":{"command":"create","id":"watch","role":"executive","details":{"title":"Check the release","rationale":"Need a reliable update","description":"Check the new evidence when notified. Draft only."}}});
    let task=call(&mut team,&owner,create).await?;
    let notification=json!({"op":"tasks","command":{"command":"notify","id":"watch","revision":2,"source":"tracker","event":"release-1"}});
    assert!(call(&mut team,&owner,notification.clone()).await.is_err());
    let wait=json!({"op":"tasks","command":{"command":"change","id":"watch","revision":task["revision"],"change":{"command":"wait_for_event","source":"tracker","event":"release-1"}}});
    assert_eq!(call(&mut team,&owner,wait).await?["state"]["status"],"waiting_for_event");
    let mut wrong=notification.clone();
    wrong["command"]["source"]="elsewhere".into();
    assert!(call(&mut team,&owner,wrong).await.is_err());
    assert!(team.task_admit(&owner).await?["task"].is_null());
    let persisted=call(&mut team,&owner,notification.clone()).await?;
    assert_eq!(persisted["worker"],"persisted");
    assert_eq!(persisted["outbox_acknowledged"],false);
    assert_eq!(persisted["model_input"],"unconfirmed");
    assert_eq!(persisted["duplicate"],false);
    drop(team);
    let mut team=Team::open_hosted(sql.clone(),policy.clone(),"restart".into()).await?;
    let replay=call(&mut team,&owner,notification.clone()).await?;
    assert_eq!(replay["request"],persisted["request"]);
    assert_eq!(replay["duplicate"],true);
    let admitted=team.task_admit(&owner).await?["task"].clone();
    assert_eq!(admitted["event"]["cause"]["kind"],"external_event");
    assert_eq!(admitted["request"],persisted["request"]);
    let receipt=json!({"op":"tasks","command":{"command":"event_receipt","id":"watch","revision":persisted["revision"]}});
    let reserved=call(&mut team,&owner,receipt.clone()).await?;
    assert_eq!(reserved["worker"],"reserved");
    assert_eq!(reserved["outbox_acknowledged"],true);
    assert_eq!(reserved["model_input"],"unconfirmed");
    let states=Box::pin(task_input_contract::verify(sql,&policy,&admitted)).await?;
    assert!(team.task_admit(&owner).await?["task"].is_null());
    team.task_finish(&owner,&serde_json::from_value(admitted["binding"].clone())?,&serde_json::from_value(admitted["attempt"].clone())?,Some("No confirmed response".into())).await?;
    assert_eq!(call(&mut team,&owner,notification).await?["worker"],"failed");
    assert!(team.task_admit(&owner).await?["task"].is_null());
    let failed=call(&mut team,&owner,receipt).await?;
    assert_eq!(failed["model_input"],"model_responded");
    assert_eq!(failed["worker"],"failed");
    assert_eq!(failed["request"],persisted["request"]);
    Ok(states)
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
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.state_bytes).await?;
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
    let now = remorse_team::api::now()?;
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
    use remorse_team::alarm::{Alarm, Command, Source, execute};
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
    let watch = |due_ms| Command::Watch { due_ms };
    assert_eq!(run(231, review(Some(252))).await?, idle(Some(252)));
    assert_eq!(run(232, watch(Some(241))).await?, idle(Some(241)));
    assert_eq!(run(233, Command::TaskReady).await?, idle(Some(233)));
    assert_eq!(run(234, poll(true)).await?, task(241));
    assert_eq!(run(235, Command::TaskDrained).await?, idle(Some(241)));
    assert_eq!(
        run(241, poll(false)).await?,
        Alarm {
            dispatch: Some(Source::Watch),
            next_due_ms: Some(252)
        }
    );
    assert_eq!(run(252, poll(false)).await?, memory(341));
    assert_eq!(run(253, review(None)).await?, idle(Some(341)));
    assert_eq!(
        run(341, poll(false)).await?,
        Alarm {
            dispatch: Some(Source::Watch),
            next_due_ms: Some(441)
        }
    );
    assert_eq!(run(342, watch(None)).await?, idle(None));
    Ok(
        json!({"alarm_coalescing":true,"pause_preserves_task":true,"drain_preserves_review":true,"legacy_task_recovered":true}),
    )
}

async fn writer_contract(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    use remorse::actions::*;
    let scope = Scope::new(
        OrganizationId::new("portable-writer")?,
        PrincipalId::new("member")?,
        ProjectId::new("work")?,
    );
    let authority = AccountAuthority {
        scope: scope.clone(),
        account: AccountId::new("messages")?,
        connection_revision: Revision::new("connection-v1")?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    let actions = ActionStore::open(sql.clone()).await?.scoped(scope.clone());
    let draft = actions
        .prepare(
            ActionId::new("draft")?,
            SessionId::new("writer")?,
            TaskId::new("review")?,
            MessageDraft {
                account: authority.account.clone(),
                body: "Reviewed copy".into(),
                destination: Destination::Reply {
                    conversation: "thread".into(),
                    parent_message: "parent".into(),
                },
            },
        )
        .await?;
    let preview = actions.writer_preview(&draft.id, 1, &authority, 1).await?;
    assert!(
        actions
            .approve_preview(&draft.copy_preview()?, &authority, 2, 40)
            .await
            .is_err()
    );
    let approved = actions.approve_preview(&preview, &authority, 2, 40).await?;
    let mut rebound = authority.clone();
    rebound.connection_revision = Revision::new("connection-v2")?;
    let attempt = RequestId::new("one")?;
    assert!(
        actions
            .claim(&draft.id, approved.revision, &rebound, 3, attempt.clone())
            .await
            .is_err()
    );
    let ticket = actions
        .claim(&draft.id, approved.revision, &authority, 3, attempt.clone())
        .await?;
    assert_eq!(ticket.preview()?, preview);
    let provider_id = "fixture".to_owned();
    let accepted = actions
        .finish(
            ticket,
            ProviderOutcome::Accepted(ProviderReceipt {
                attempt,
                provider_id: provider_id.clone(),
                account: authority.account,
                payload_digest: preview.payload_digest.clone(),
                accepted_at_ms: 4,
            }),
        )
        .await?;
    let reopened = ActionStore::open(sql).await?.scoped(scope);
    let verified = reopened
        .verify(
            &draft.id,
            accepted.revision,
            Readback {
                message: draft.message,
                provider_id,
                observed_at_ms: 5,
            },
        )
        .await?;
    assert_eq!(verified.reviewed_preview()?, preview);
    Ok(serde_json::to_value(preview)?)
}

async fn task_decision_contract(
    team: &mut Team,
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    owner: &PrincipalId,
    peer: &PrincipalId,
) -> Result<()> {
    use remorse::tasks::{ScopedTasks, TaskChange, TaskDetails};
    let tasks = ScopedTasks::open(sql, scope.clone(), Policy::local()?.state_bytes).await?;
    let binding = SessionBinding::new(
        SessionId::new("space-task")?,
        ContextSnapshot::new(scope, TaskId::new("plan")?, AccountId::new("shared-source")?,
            Revision::new("fixture-v1")?, vec![], "Review the work".into())?,
    );
    let recorded = tasks.create(binding.clone(), TaskDetails {
        title: "Choose date".into(), rationale:"Plan the event".into(), description:"Check availability".into(),
    }).await?;
    let action = |revision:u64,change:Value| json!({"op":"space_task_change","space":"shared-work","id":"plan","revision":revision,"change":change});
    let start=action(recorded.revision(),json!({"command":"start"}));
    assert!(call(team,peer,start.clone()).await.is_err());
    let started=call(team,owner,start).await?;
    assert_eq!(started["task"]["state"]["cause"]["started_by"], owner.as_str());
    let running=tasks.read(&TaskId::new("plan")?).await?;
    let waiting=tasks.change(&binding,running.revision(),TaskChange::RequestInput{
        request:RequestId::new("date")?,message:"What date?".into()
    },2).await?;
    let answer=action(waiting.revision(),json!({"command":"answer","request":"date","answer":"Tuesday"}));
    assert!(call(team,peer,answer.clone()).await.is_err());
    let saved=call(team,owner,answer.clone()).await?;
    assert_eq!(saved["worker_admitted"],false);
    assert_eq!(saved["task"]["state"]["cause"]["answered_by"],owner.as_str());
    assert!(call(team,owner,answer).await.is_err());
    // A contributor steers the running task with a follow-up; its next turn runs as them.
    let answered=tasks.read(binding.context().task()).await?;
    let followup=action(answered.revision(),json!({"command":"followup","message":"Also check Wednesday."}));
    assert!(call(team,peer,followup.clone()).await.is_err());
    let steered=call(team,owner,followup).await?;
    assert_eq!(steered["task"]["state"]["cause"]["followed_by"],owner.as_str());
    let steering=tasks.read(binding.context().task()).await?;
    let asking=tasks.change(&binding,steering.revision(),TaskChange::RequestInput{
        request:RequestId::new("time")?,message:"Which time?".into()
    },3).await?;
    let more=call(team,owner,action(asking.revision(),json!({"command":"followup","message":"Include coverage."}))).await?;
    assert_eq!(more["task"]["state"]["status"], "waiting_for_input");
    assert_eq!(more["task"]["state"]["request"], "time");
    assert!(more["task"]["details"]["description"].as_str().unwrap().contains("Include coverage."));
    let replied=call(team,owner,action(asking.revision()+1,json!({"command":"answer","request":"time","answer":"option 2"}))).await?;
    assert_eq!(replied["task"]["state"]["cause"]["kind"],"input_answered");
    assert_eq!(replied["task"]["state"]["cause"]["request"],"time");
    assert_eq!(replied["task"]["state"]["cause"]["answer"],"option 2");
    assert_eq!(replied["task"]["state"]["cause"]["answered_by"],owner.as_str());
    let task=tasks.read(binding.context().task()).await?;
    assert!(call(team,owner,action(task.revision(),json!({"command":"outcome","summary":"forged"}))).await.is_err());
    let ready=tasks.change(&binding,task.revision(),TaskChange::Outcome{summary:"Reviewed schedule".into()},3).await?;
    let accept=action(ready.revision(),json!({"command":"accept"}));
    assert!(call(team,peer,accept.clone()).await.is_err());
    let accepted=call(team,owner,accept).await?;
    assert_eq!(accepted["task"]["state"]["accepted_by"], owner.as_str());
    // Archive is a contributor's mark on the space's task: a viewer is refused, the
    // caller's private scope never reaches it, and every member's activity shows it.
    let archive=|archived:bool|json!({"op":"archive_task","space":"shared-work","id":"plan","archived":archived});
    let marked=|reply:Value|reply["places"].as_array().into_iter().flatten().filter(|p|p["space"]=="shared-work")
        .flat_map(|p|p["tasks"].as_array().cloned().unwrap_or_default()).find(|t|t["id"]=="plan").map(|t|t["archived"].clone());
    assert!(call(team,peer,archive(true)).await.is_err());
    assert!(call(team,owner,json!({"op":"archive_task","id":"plan","archived":true})).await.is_err());
    assert!(call(team,owner,json!({"op":"archive_task","space":"shared-work","id":"missing","archived":true})).await.is_err());
    call(team,owner,archive(true)).await?;
    call(team,owner,archive(true)).await?;
    assert_eq!(marked(call(team,peer,json!({"op":"activity"})).await?),Some(json!(true)));
    call(team,owner,archive(false)).await?;
    assert_eq!(marked(call(team,owner,json!({"op":"activity"})).await?),Some(json!(false)));
    Ok(())
}

async fn space_writer_contract(
    team: &mut Team, owner:&PrincipalId, peer:&PrincipalId, org:&organization::Organization
) -> Result<()> {
    let command=|command:Value|json!({"op":"space_writer","space":"shared-work","command":command});
    let draft=command(json!({"op":"draft","id":"notice","destination":{"kind":"new_message","recipient":"team@example.test"},"body":"Check the proposed date"}));
    assert!(call(team,peer,draft.clone()).await.is_err());
    let saved=call(team,owner,draft).await?;
    assert_eq!(saved["revision"],1);
    let preview=command(json!({"op":"preview","id":"notice","revision":1}));
    let grant=json!({"organization":org.organization,"space":"shared-work","account":"shared-source","connection_revision":"grant-v1","send_enabled":true,"expires_at_ms":i64::MAX});
    let grants=json!([grant]).to_string();
    let mut spoofed=preview.clone();
    spoofed["space_writers"]=json!([grant]);
    assert!(serde_json::from_value::<Operation>(spoofed).is_err());
    assert!(call(team,owner,preview.clone()).await.is_err());
    for (key,wrong) in [("organization",json!("other-org")),("space",json!("different")),("account",json!("private")),("send_enabled",json!(false)),("expires_at_ms",json!(1))] {
        let mut invalid=grant.clone();
        invalid[key]=wrong;
        assert!(Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(preview.clone())?,Some(&json!([invalid]).to_string()))).await.is_err());
    }
    assert!(Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(preview.clone())?,Some(&json!([grant,grant]).to_string()))).await.is_err());
    let value=Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(preview)?,Some(&grants))).await?;
    let approve=command(json!({"op":"approve","preview":value["preview"],"expires_at_ms":i64::MAX-1}));
    let mut changed=approve.clone();
    changed["command"]["preview"]["message"]["body"]="Altered".into();
    let mut rotated=grant.clone();
    rotated["connection_revision"]="grant-v2".into();
    assert!(Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(approve.clone())?,Some(&json!([rotated]).to_string()))).await.is_err());
    assert!(Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(changed)?,Some(&grants))).await.is_err());
    assert!(Box::pin(team.handle_with_space_writers(peer,serde_json::from_value(approve.clone())?,Some(&grants))).await.is_err());
    assert!(call(team,owner,approve.clone()).await.is_err());
    let decision=Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(approve.clone())?,Some(&grants))).await?;
    assert_eq!(decision["approved_by"],owner.as_str());
    assert_eq!(decision["dispatched"],false);
    assert!(Box::pin(team.handle_with_space_writers(owner,serde_json::from_value(approve)?,Some(&grants))).await.is_err());
    let listed=call(team,owner,command(json!({"op":"list"}))).await?;
    assert_eq!(listed["actions"][0]["state"]["review"]["actor"],owner.as_str());
    Ok(())
}

async fn space_history_contract(
    sql: Arc<dyn Sql + Send + Sync>,
    team: &mut Team,
    peer: &PrincipalId,
    scope: Scope,
) -> Result<Value> {
    let registry = SessionRegistry::open(sql).await?;
    for (id,account,prepared) in [
        ("space-a","shared-source",true),
        ("space-b","shared-source",true),
        ("space-other","other-account",true),
        ("space-background","shared-source",false),
    ] {
        let binding=SessionBinding::new(
            SessionId::new(id)?,
            ContextSnapshot::new(scope.clone(), TaskId::new(id)?, AccountId::new(account)?,
                Revision::new("fixture-v1")?, vec![], "Never release the context".into())?,
        );
        if prepared {
            registry.prepare(&binding).await?;
        } else {
            registry.register(&binding).await?;
        }
    }
    let first=json!({"op":"space_history","space":"shared-work","limit":1});
    let page=call(team,peer,first.clone()).await?;
    assert_eq!(page["sessions"],json!(["space-a"]));
    let mut second=first;
    second["after"]=page["next"].clone();
    assert_eq!(call(team,peer,second.clone()).await?,json!({"sessions":["space-b"],"next":null}));
    let mut wrong=second.clone();
    wrong["after"]["space"]="different".into();
    assert!(call(team,peer,wrong).await.is_err());
    Ok(second)
}

async fn document_contract(
    sql: Arc<dyn Sql + Send + Sync>,
    team: &mut Team,
    directory: &OrganizationStore,
    owner: &PrincipalId,
    peer: &PrincipalId,
) -> Result<()> {
    let space = SpaceId::new("shared-work")?;
    let mut org = directory.load().await?;
    org.create_space(owner, space.clone(), "Team".into(), "Prepare a plan".into(), AccountId::new("shared-source")?)?;
    org.set_space_member(owner, &space, peer.clone(), Some(organization::SpaceRole::Viewer))?;
    directory.save(&org).await?;
    let document = json!({"title":"Plan","summary":"Check the schedule","kind":"text","body":"Review dates","evidence":"Team discussion","uncertainty":"Pending confirmation"});
    let mut write = json!({"op":"space_artifact","space":space,"command":{"op":"write","write":{"id":"plan","expected":null,"document":document}}});
    let read = json!({"op":"space_artifact","space":space,"command":{"op":"read","id":"plan","revision":1}});
    assert!(call(team, peer, write.clone()).await.is_err());
    let saved = call(team, owner, write.clone()).await?;
    assert_eq!(saved["info"]["account"], "shared-source");
    assert_eq!(saved["contributor"], owner.as_str());
    let original = call(team, peer, read.clone()).await?;
    assert_eq!(original["artifact"]["document"], document);
    assert_eq!(original["contributor"], owner.as_str());
    Box::pin(space_learning_contract::verify(sql.clone(), team, directory, owner, peer)).await?;
    let org = directory.load().await?;
    Box::pin(space_writer_contract(team,owner,peer,&org)).await?;
    let next=Box::pin(space_history_contract(sql.clone(),team,peer,Scope::space(org.organization.clone(),&space))).await?;
    Box::pin(task_decision_contract(team, sql.clone(), Scope::space(org.organization.clone(), &space), owner, peer)).await?;
    let archive=json!({"op":"archive_space","id":space,"revision":org.revision,"archived":true});
    assert!(call(team,peer,archive.clone()).await.is_err());
    let saved=call(team,owner,archive.clone()).await?;
    assert!(call(team,owner,archive).await.is_err());
    let drafts=json!({"op":"space_writer","space":space,"command":{"op":"list"}});
    assert!(call(team,peer,drafts.clone()).await.is_err());
    assert_eq!(call(team,owner,drafts).await?["actions"][0]["state"]["review"]["actor"],owner.as_str());
    assert!(call(team,owner,json!({"op":"space_writer","space":space,"command":{"op":"dismiss","id":"notice","revision":2,"reason":"archive"}})).await.is_err());
    write["command"]["write"]["expected"] = 1.into();
    assert!(call(team, owner, write).await.is_err());
    assert_eq!(call(team, peer, read).await?, original);
    assert!(call(team,peer,next).await.is_err());
    let list=json!({"op":"space_history","space":space});
    assert_eq!(call(team,peer,list).await?,json!({"sessions":["space-a","space-b"],"next":null}));
    call(team,owner,json!({"op":"archive_space","id":space,"revision":saved["revision"],"archived":false})).await?;
    // Only the space's owner deletes it; a repeat after a lost reply finishes with the same sessions.
    let delete=json!({"op":"delete_space","id":space,"revision":directory.load().await?.revision});
    assert!(call(team,peer,delete.clone()).await.is_err());
    let deleted=call(team,owner,delete.clone()).await?;
    assert_eq!(deleted["sessions"].as_array().map(Vec::len),Some(4));
    assert_eq!(call(team,owner,delete).await?["sessions"],deleted["sessions"]);
    let org=directory.load().await?;
    let scope=Scope::space(org.organization.clone(),&space);
    let max=Policy::local()?.state_bytes;
    let reopened=SessionRegistry::open(sql).await?;
    assert_eq!(json!(reopened.retired_space_sessions(&org,&scope,max).await?),deleted["sessions"]);
    assert!(reopened.sessions(&scope,max).await?.is_empty());
    assert!(call(team,peer,json!({"op":"space_history","space":space})).await.is_err());
    Ok(())
}

async fn health_contract(team: &mut Team, owner: &PrincipalId, peer: &PrincipalId) -> Result<()> {
    let health = json!({"op":"host_health"});
    assert_eq!(call(team, owner, health.clone()).await?["catalog"]["status"], "unconfigured");
    let source = json!({
        "execution":{"provider":"codex","model":"fixture-model"},
        "accounts":[{"id":"source","service":"issues","label":"private-label","self_identity":"private-member","configuration":"config-v1","health":{"status":"unavailable","reason":"private-error"}}],
        "capabilities":[{"id":"lookup","account":"source","tool":{"name":"issue_lookup","description":"private-description","parameters":{"type":"object"}}}],
        "procedures":[],"selected":[],"writing":null
    });
    call(team, peer, json!({"op":"catalog_replace","expected":null,"catalog":source})).await?;
    let diagnostic = call(team, peer, health.clone()).await?;
    assert_eq!(diagnostic["catalog"]["accounts"][0]["configuration"], "config-v1");
    assert_eq!(diagnostic["catalog"]["accounts"][0]["status"], "unavailable");
    assert_eq!(diagnostic["catalog"]["available"], json!([]));
    assert_eq!(diagnostic["catalog"]["capabilities"][0]["id"], "lookup");
    assert!(!diagnostic.to_string().contains("private-"));
    let mut inspect = json!({"op":"account_recovery","account":"source","configuration":"config-v1","pin":diagnostic["catalog"]["pin"]});
    let plan = call(team, peer, inspect.clone()).await?;
    assert_eq!(plan["next"], "repair_connector");
    assert_eq!(plan["capabilities"], json!(["lookup"]));
    assert!(!plan.to_string().contains("private-"));
    assert!(call(team, owner, inspect.clone()).await.is_err());
    let previous="01a29970-b4fd-7569-bbcb-214eb1e7ed11";
    let preview=call(team,peer,json!({"op":"session_review","session":previous,"role":"executive"})).await?;
    call(team,peer,json!({"op":"session_create","session":previous,"role":"executive","digest":preview["digest"]})).await?;
    let prior=diagnostic["catalog"]["pin"].clone();
    let mut repaired = source.clone();
    repaired["accounts"][0]["health"] = json!({"status":"available"});
    repaired["accounts"][0]["configuration"] = json!("config-v2");
    call(team, peer, json!({"op":"catalog_replace","expected":1,"catalog":repaired})).await?;
    assert!(call(team, peer, inspect.clone()).await.is_err());
    inspect["pin"] = call(team, peer, health.clone()).await?["catalog"]["pin"].clone();
    assert!(call(team, peer, inspect.clone()).await.is_err());
    let refresh=json!({"op":"catalog_refresh","pin":inspect["pin"],"from":prior});
    let plan=call(team,peer,refresh.clone()).await?;
    assert_eq!(plan["expected_tools"],json!(["issue_lookup"]));
    assert_eq!(plan["review"],json!([{"previous":previous,"from":prior,"role":"executive"}]));
    assert_eq!(plan["rebound"],false);
    assert!(call(team,owner,refresh.clone()).await.is_err());
    let mut excluded=refresh.clone();
    excluded["exclude"]=json!(previous);
    assert_eq!(call(team,peer,excluded).await?["review"],json!([]));
    assert!(call(team,peer,json!({"op":"catalog_refresh","pin":prior})).await.is_err());
    inspect["configuration"] = json!("config-v2");
    let ready = call(team, peer, inspect).await?;
    assert_eq!(ready["next"], "verify_installation");
    assert_eq!(ready["live_verified"], false);
    assert_eq!(ready["recorded_available"], true);
    assert_eq!(call(team, owner, health).await?["catalog"]["status"], "unconfigured");
    Ok(())
}

fn boxed<F: std::future::Future>(build: impl FnOnce() -> F) -> std::pin::Pin<Box<F>> {
    Box::pin(build())
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    boxed(|| deferred::verify(sql.clone())).await?;
    boxed(|| transfer::verify(sql.clone())).await?;
    boxed(|| organization_work::verify(sql.clone())).await?;
    let guidance = boxed(|| guidance_contract::verify(sql.clone())).await?;
    let writer = boxed(|| writer_contract(sql.clone())).await?;
    let alarms = boxed(|| session_alarm_contract(sql.clone())).await?;
    let attempts = boxed(|| task_attempts_contract::verify(sql.clone())).await?;
    boxed(|| learning_contract::verify(sql.clone())).await?;
    boxed(|| correction_contract::verify(sql.clone())).await?;
    boxed(|| action_wait_contract::verify(sql.clone())).await?;
    boxed(|| branch::verify(sql.clone())).await?;
    boxed(|| recovery::verify(sql.clone())).await?;
    boxed(|| attention_contract::verify(sql.clone())).await?;
    boxed(|| standing_contract::verify(sql.clone())).await?;
    let multi = boxed(|| attention_contract::multi::verify(sql.clone())).await?;
    let recent = boxed(|| attention_contract::recent::verify(sql.clone())).await?;
    boxed(|| import_coverage(sql.clone())).await?;
    boxed(|| task_quota_contract(sql.clone())).await?;
    boxed(|| missed_schedule_contract(sql.clone())).await?;
    boxed(|| parallel_task_contract(sql.clone())).await?;
    let inputs = boxed(|| external_event_contract(sql.clone())).await?;
    let hosted_tasks = boxed(|| task_host_contract(sql.clone())).await?;
    let mut policy = Policy::local()?;
    policy.scope = Scope::new(
        OrganizationId::new("portable-records")?,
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
        OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.state_bytes).await?;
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
    Box::pin(document_contract(sql.clone(), &mut team, &directory, &owner, &peer)).await?;
    Box::pin(health_contract(&mut team, &owner, &peer)).await?;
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
    let see = json!({"op":"copy_preview","id":"draft","revision":revision});
    assert!(call(&mut team, &peer, see.clone()).await.is_err());
    let copy = call(&mut team, &owner, see).await?;
    assert_eq!(copy["preview"]["message"], draft["message"]);
    assert_eq!(copy["preview"]["route"]["status"], "disconnected");
    assert_eq!(copy["send_authorized"], false);
    assert_eq!(copy["task"], draft["task"]);
    assert_eq!(copy["origin"], draft["origin"]);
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
    let private=team.handle(&peer, Operation::Sessions {}).await?;
    assert_eq!(private["entries"].as_array().unwrap().len(),1);
    assert_eq!(private["entries"][0]["session"],"01a29970-b4fd-7569-bbcb-214eb1e7ed11");
    assert_eq!(private["entries"][0]["catalog_drift"],true);
    assert!(!private.to_string().contains(session));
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
        json!({"multi_source":multi,"recent_sessions":recent,"task_inputs":inputs,"guidance":guidance,"writer_preview":writer,"session_alarms":alarms,"hostless_refuses_native_effects":true,"admission_before_host":true,"host_recovery_and_revoke":true,"scope_drift_withholds_result":true,"revocation_withholds_result":true,"private_memory_and_sessions":true,"shared_publication_requires_review":true,"offline_endorsement_not_send":true,"immutable_binding_restart":true,"strict_operation":true,"failed_cleanup_cannot_keep_links":true,"attempt_finalization":attempts,"hosted_tasks":hosted_tasks}),
    )
}
#[path = "task-attempts-contract.rs"]
mod task_attempts_contract;
