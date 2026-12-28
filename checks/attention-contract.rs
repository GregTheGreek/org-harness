#[path = "captures-contract.rs"]
mod captures;
#[path = "attention-clock-contract.rs"]
mod clock;
#[path = "attention-multi-contract.rs"]
pub mod multi;
#[path = "attention-priority-contract.rs"]
mod priority;
#[path = "attention-recent-contract.rs"]
pub mod recent;
#[path = "time-contract.rs"]
mod time_contract;
use super::*;
use remorse::evidence::github::Source;

fn issue(id: &str, number: u32) -> Value {
    json!({"id":id,"state":"OPEN","number":number,"title":"Verify release","body":"NEVER_INCLUDE",
        "updatedAt":"2026-01-01T12:00:00Z","url":format!("https://github.com/example/product/issues/{number}")})
}

fn page(work: &Value, items: Vec<Value>, count: usize, cursor: Option<&str>) -> Value {
    let data = json!({"viewer":{"id":"U_owner","login":"operator"},
        "node":{"id":"R_product","nameWithOwner":"example/product","issues":{"totalCount":count,
        "pageInfo":{"hasNextPage":cursor.is_some(),"endCursor":cursor},"nodes":items}}});
    json!({"op":"page","attempt":work["attempt"],"sweep":work["sweep"],"status":200,"body":json!({"data":data}).to_string()})
}

struct Fixture {
    team: Team,
    owner: PrincipalId,
    host: Value,
    pin: Value,
    registry: catalog::CatalogStore,
}

impl Fixture {
    async fn run(&self, now: i64, cmd: Value) -> Result<Value> {
        Box::pin(self.with_catalog(now, cmd)).await
    }

    async fn with_catalog(&self, now: i64, cmd: Value) -> Result<Value> {
        let response = self.raw(now, cmd).await?;
        let work = &response["work"];
        if work["provider"] != "catalog" {
            return Ok(response);
        }
        let scope = &work["query"]["scope"];
        let record = self.registry.read().await?.unwrap();
        let body = json!({"scope":scope,"accounts":record.catalog.accounts});
        self.raw(now, json!({"op":"feed_catalog","attempt":work["attempt"],"recheck":work["recheck"],"status":200,"body":body.to_string()})).await
    }

    async fn raw(&self, now: i64, cmd: Value) -> Result<Value> {
        Box::pin(self.team.attention(
            &self.owner,
            now,
            serde_json::from_value(self.host.clone())?,
            serde_json::from_value(cmd)?,
        ))
        .await
    }

    async fn read(&self) -> Result<Value> {
        self.run(1, json!({"op":"control","control":{"op":"read"}}))
            .await
    }

    async fn start(&self, now: i64, pages: usize) -> Result<Value> {
        let control = json!({"op":"enable","revision":self.read().await?["revision"],"pin":self.pin,
            "policy":{"attempts":2,"pages":pages,"interval_ms":2000,"timeout_ms":5000,"page_items":1,"request_bytes":4200}});
        let cmd = json!({"op":"control","control":control});
        assert_eq!(self.run(now, cmd.clone()).await?["status"], "scheduled");
        assert!(self.run(now, cmd).await.is_err());
        let started = self.run(now, json!({"op":"poll"})).await?;
        assert_eq!(started["status"], "running");
        assert_eq!(started["work"]["kind"], "read");
        assert!(self.run(now, json!({"op":"poll"})).await?["work"].is_null());
        Ok(started["work"].clone())
    }
}

async fn fixture(
    sql: Arc<dyn Sql + Send + Sync>,
    org: &str,
) -> Result<(Fixture, Policy, catalog::CatalogStore, Catalog)> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    let scope = Scope::new(
        OrganizationId::new(org)?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    policy.scope = scope.clone();
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "initial".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let source: Source = serde_json::from_value(
        json!({"scope":scope,"account":"release","configuration":"v1","login":"operator",
        "viewer_id":"U_owner","repository":"example/product","repository_id":"R_product"}),
    )?;
    let execution = ExecutionProfile {
        provider: "codex".into(),
        model: "test-model".into(),
    };
    let account = AccountId::new("local-imports")?;
    let store = catalog::CatalogStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.workspace_bytes,
    )
    .await?;
    let catalog = source.catalog(&scope, execution.clone())?;
    let pin = json!(store.replace(None, catalog.clone()).await?.pin()?);
    let host = json!({"source":source,"execution":execution,"timeout_ms":5000});
    Ok((
        Fixture {
            team,
            owner,
            host,
            pin,
            registry: store.clone(),
        },
        policy,
        store,
        catalog,
    ))
}

async fn renewal(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (f, _, _, _) = fixture(sql, "default-monitor").await?;
    let mut status = f.run(1, json!({"op":"control","control":{"op":"enable","revision":0,"pin":f.pin,
        "policy":{"attempts":2,"pages":1,"interval_ms":2000,"timeout_ms":5000,"page_items":1,"request_bytes":4200}}})).await?;
    for count in 1..=5 {
        let due = status["alarm_ms"].as_i64().unwrap();
        let work = f.run(due, json!({"op":"poll_default"})).await?;
        status = f.run(due + 1, page(&work["work"], vec![], 0, None)).await?;
        assert_eq!(status["attempts"], count);
        assert_eq!(status["status"], "scheduled");
        assert_eq!(status["alarm_ms"], due+2001);
    }
    let at = status["alarm_ms"].as_i64().unwrap();
    let paused = f.run(at-1, json!({"op":"control","control":{"op":"pause","revision":status["revision"]}})).await?;
    assert!(paused["alarm_ms"].is_null());
    assert_eq!(f.run(at,json!({"op":"poll_default"})).await?["status"], "paused");
    Ok(())
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    Box::pin(renewal(sql.clone())).await?;
    Box::pin(captures::verify(sql.clone())).await?;
    Box::pin(clock::verify(sql.clone())).await?;
    Box::pin(priority::verify(sql.clone())).await?;
    Box::pin(time_contract::verify(sql.clone())).await?;
    let (mut f, policy, store, catalog) = fixture(sql.clone(), "attention").await?;
    assert_eq!(f.read().await?["status"], "paused");
    assert!(
        f.run(1, json!({"op":"control","control":{"op":"finish"}}))
            .await
            .is_err()
    );
    assert!(
        Box::pin(f.team.attention(
            &PrincipalId::new("peer")?,
            1,
            serde_json::from_value(f.host.clone())?,
            serde_json::from_value(json!({"op":"poll"}))?
        ))
        .await
        .is_err()
    );
    let a = issue("I_plan", 9);
    let b = issue("I_other", 10);
    for (i, (id, count)) in [("I_plan", 2), ("I_other", 3), ("I_other", 2)]
        .into_iter()
        .enumerate()
    {
        let read = f.start(10, if i == 2 { 1 } else { 2 }).await?;
        let first = page(&read, vec![a.clone()], 2, Some("next"));
        let mut forged = first.clone();
        forged["sweep"]["total"] = json!(2);
        assert!(f.run(11, forged).await.is_err());
        let mut reply = f.run(11, first.clone()).await?;
        if i != 2 {
            assert!(f.run(11, first).await.is_err());
            assert_eq!(reply["work"]["query"]["variables"]["after"], "next");
            reply = f
                .run(12, page(&reply["work"], vec![issue(id, 10)], count, None))
                .await?;
        }
        assert_eq!(reply["status"], "incomplete");
        assert!(reply["coverage"].is_null());
        assert_eq!(reply["requests"], 0);
    }
    let read = f.start(20, 2).await?;
    let first = f
        .run(21, page(&read, vec![a.clone()], 2, Some("next")))
        .await?;
    let ready = f
        .run(22, page(&first["work"], vec![b.clone()], 2, None))
        .await?;
    let work = &ready["work"];
    assert_eq!(work["kind"], "infer");
    assert!(!work.to_string().contains("NEVER_INCLUDE"));
    assert_eq!(ready["coverage"]["records"], 2);
    let check = json!({"op":"check","attempt":work["attempt"]});
    f.host["execution"]["model"] = json!("other");
    assert!(f.run(23, check.clone()).await.is_err());
    f.host["execution"]["model"] = json!("test-model");
    assert_eq!(f.run(23, check.clone()).await?["authorized"], true);
    let charge =
        |work: &Value, bytes| json!({"op":"dispatch","attempt":work["attempt"],"bytes":bytes});
    assert!(f.run(23, charge(work, 4201)).await.is_err());
    assert_eq!(f.run(23, charge(work, 100)).await?["requests"], 1);
    assert!(f.run(23, charge(work, 100)).await.is_err());
    let finish = |work: &Value, decision: Value| {
        json!({"op":"finish","attempt":work["attempt"],"report":{
        "request_id":work["attempt"],"status":"completed","ok":{"message":decision.to_string()}}})
    };
    let proposal = |id: &str| json!({"decision":"propose","source_id":id,"details":{"title":"Read release plan","rationale":"Verify dates","description":"Check current issue"}});
    assert!(f.run(24, finish(work, proposal("foreign"))).await.is_err());
    let done = f.run(25, finish(work, proposal("I_plan"))).await?;
    assert_eq!(done["last"]["outcome"], "proposed");
    assert_eq!(done["alarm_ms"], 2025);
    assert!(f.run(26, finish(work, proposal("I_plan"))).await.is_err());
    let snapshot = call(&mut f.team, &f.owner, json!({"op":"snapshot"})).await?;
    assert_eq!(snapshot["tasks"][0]["state"]["status"], "recorded");
    assert_eq!(snapshot["task_attempts"], json!([]));
    assert!(f.run(2024, json!({"op":"poll"})).await?["work"].is_null());
    let again = f.run(2025, json!({"op":"poll"})).await?;
    let first = f
        .run(2026, page(&again["work"], vec![a.clone()], 2, Some("next")))
        .await?;
    let next = f
        .run(2027, page(&first["work"], vec![b.clone()], 2, None))
        .await?;
    let remaining = &next["work"];
    let prompt: Value = serde_json::from_str(remaining["prompt"].as_str().unwrap())?;
    assert_eq!(prompt["changes"].as_array().unwrap().len(), 1);
    assert_eq!(prompt["changes"][0]["id"], "I_other");
    assert_eq!(prompt["handoff"], done["last"]);
    f.run(2028, charge(remaining, 100)).await?;
    let quiet = f
        .run(2029, finish(remaining, json!({"decision":"quiet"})))
        .await?;
    assert_eq!(quiet["status"], "exhausted");
    let read = f.start(3000, 2).await?;
    let first = f
        .run(3001, page(&read, vec![a.clone()], 2, Some("next")))
        .await?;
    let same = f
        .run(3002, page(&first["work"], vec![b.clone()], 2, None))
        .await?;
    assert!(same["work"].is_null());
    assert_eq!(same["requests"], 2);
    assert_eq!(same["handoff"], done["last"]);
    let read = f.run(5002, json!({"op":"poll"})).await?;
    let mut changed = page(&read["work"], vec![a.clone()], 1, None);
    changed["body"] = json!(
        changed["body"]
            .as_str()
            .unwrap()
            .replace("U_owner", "U_peer")
    );
    let denied = f.run(5003, changed).await?;
    assert_eq!(denied["status"], "incomplete");
    assert_eq!(denied["coverage"], same["coverage"]);
    let c = issue("I_new", 11);
    let read = f.start(6000, 1).await?;
    let ready = f.run(6001, page(&read, vec![c.clone()], 1, None)).await?;
    f.run(6002, charge(&ready["work"], 100)).await?;
    f.team = Team::open_hosted(sql.clone(), policy.clone(), "restart".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    assert!(f.run(6003, json!({"op":"poll"})).await?["work"].is_null());
    let expired = f.run(11000, json!({"op":"poll"})).await?;
    assert_eq!(expired["status"], "incomplete");
    assert_eq!(expired["requests"], 3);
    assert!(
        f.run(11001, finish(&ready["work"], proposal("I_new")))
            .await
            .is_err()
    );
    let read = f.start(12000, 1).await?;
    let ready = f.run(12001, page(&read, vec![c], 1, None)).await?;
    let sent = f.run(12002, charge(&ready["work"], 100)).await?;
    f.run(
        12003,
        json!({"op":"control","control":{"op":"pause","revision":sent["revision"]}}),
    )
    .await?;
    assert!(
        f.run(12004, finish(&ready["work"], proposal("I_new")))
            .await
            .is_err()
    );
    let read = f.start(13000, 1).await?;
    let records = records::RecordStore::open(
        sql.clone(),
        policy.scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    for enabled in [false, true] {
        let mut state = records.load().await?;
        state.apply(
            records::Command::Settings {
                learning_enabled: false,
                attention_enabled: enabled,
            },
            13001,
        )?;
        records.save(&state).await?;
    }
    assert!(
        f.run(13002, page(&read, vec![a.clone()], 1, None))
            .await
            .is_err()
    );
    f.run(13003, json!({"op":"fail","attempt":read["attempt"]}))
        .await?;
    let mut updated = a.clone();
    updated["updatedAt"] = json!("2026-01-05T12:00:00Z");
    let read = f.start(13100, 1).await?;
    let busy = f
        .run(13101, page(&read, vec![updated.clone()], 1, None))
        .await?;
    assert!(busy["work"].is_null());
    assert_eq!(busy["last"]["outcome"], "quiet");
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"tasks","command":{"command":"change","id":done["last"]["task"],
        "revision":1,"change":{"command":"cancel","reason":"Superseded"}}}),
    )
    .await?;
    let stale = f.run(15101, json!({"op":"poll"})).await?;
    let ready = f
        .run(15102, page(&stale["work"], vec![updated], 1, None))
        .await?;
    let work = &ready["work"];
    assert_eq!(work["kind"], "infer");
    f.run(15103, charge(work, 100)).await?;
    let newer = f.run(15104, finish(work, proposal("I_plan"))).await?;
    assert_eq!(newer["last"]["outcome"], "proposed");
    assert_ne!(newer["last"]["task"], done["last"]["task"]);
    let separate = issue("I_separate", 29);
    let read = f.start(16000, 1).await?;
    let collision = f
        .run(16001, page(&read, vec![separate.clone()], 1, None))
        .await?;
    let work = &collision["work"];
    f.run(16002, charge(work, 100)).await?;
    let deferred = f.run(16003, finish(work, proposal("I_separate"))).await?;
    assert_eq!(deferred["last"]["outcome"], "possible_duplicate");
    assert_eq!(deferred["last"]["task"], newer["last"]["task"]);
    f.team = Team::open_hosted(sql.clone(), policy.clone(), "still-active".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    let read = f.run(18003, json!({"op":"poll"})).await?;
    let held = f
        .run(18004, page(&read["work"], vec![separate.clone()], 1, None))
        .await?;
    assert!(held["work"].is_null());
    assert_eq!(held["requests"], deferred["requests"]);
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"tasks","command":{"command":"change","id":newer["last"]["task"],
        "revision":1,"change":{"command":"cancel","reason":"Other issue closed"}}}),
    )
    .await?;
    let read = f.start(19000, 1).await?;
    let released = f.run(19001, page(&read, vec![separate], 1, None)).await?;
    let work = &released["work"];
    assert_eq!(work["kind"], "infer");
    f.run(19002, charge(work, 100)).await?;
    let separate = f.run(19003, finish(work, proposal("I_separate"))).await?;
    assert_eq!(separate["last"]["outcome"], "proposed");
    assert_ne!(separate["last"]["task"], newer["last"]["task"]);
    f.run(
        19004,
        json!({"op":"control","control":{"op":"pause","revision":separate["revision"]}}),
    )
    .await?;
    let read = f.start(20000, 1).await?;
    f.host["source"]["task_reads"] = json!(true);
    assert!(
        f.run(20001, page(&read, vec![a.clone()], 1, None))
            .await
            .is_err()
    );
    f.host["source"]["task_reads"] = json!(false);
    let pending = f
        .run(20002, page(&read, vec![issue("I_last", 16)], 1, None))
        .await?;
    let pending = &pending["work"];
    f.run(20003, charge(pending, 100)).await?;

    call(&mut f.team, &f.owner, json!({"op":"tasks","command":{"command":"delegate","id":"verify","role":"executive",
        "details":{"title":"Check current dates","rationale":"Verify","description":"Read current records"}}})).await?;
    assert!(
        f.run(20004, json!({"op":"check","attempt":pending["attempt"]}))
            .await
            .is_err()
    );
    assert!(
        f.run(20004, finish(pending, proposal("I_last")))
            .await
            .is_err()
    );
    f.run(20005, json!({"op":"fail","attempt":pending["attempt"]}))
        .await?;
    let read = f.start(21000, 1).await?;
    let now = remorse_team::api::now()?;
    let timeout = std::num::NonZeroU32::new(60000).unwrap();
    let pass = f.team.task_pass(&f.owner, now, timeout).await?;
    let task = &pass["task"];
    let attempt = serde_json::from_value(task["attempt"].clone())?;
    let request = serde_json::from_value(task["request"].clone())?;
    let binding = serde_json::from_value(task["binding"].clone())?;
    f.team
        .task_dispatch(&f.owner, &binding, &request, &attempt, now, timeout, None)
        .await?;
    let mut offline = catalog.clone();
    offline.accounts[0].health = catalog::Health::Unavailable {
        reason: "Revoked".into(),
    };
    store.replace(Some(1), offline).await?;
    assert!(
        f.team
            .task_dispatch(&f.owner, &binding, &request, &attempt, now + 1, timeout, None)
            .await
            .is_err()
    );
    store.replace(Some(2), catalog).await?;
    f.team = Team::open_hosted(sql, policy, "reconnected".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    assert!(
        f.team
            .task_dispatch(&f.owner, &binding, &request, &attempt, now + 2, timeout, None)
            .await
            .is_err()
    );
    f.team
        .task_finish(&f.owner, &binding, &attempt, None)
        .await?;
    let snapshot = call(&mut f.team, &f.owner, json!({"op":"snapshot"})).await?;
    assert_eq!(snapshot["task_attempts"][0]["state"]["status"], "failed");
    assert!(f.run(21001, page(&read, vec![a], 1, None)).await.is_err());
    assert_eq!(snapshot["tasks"].as_array().unwrap().len(), 4);
    Ok(())
}
