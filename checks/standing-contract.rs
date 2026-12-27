use super::*;

struct Fixture {
    team: Team,
    owner: PrincipalId,
    host: Value,
    assignment: Value,
}
impl Fixture {
    async fn run(&self, id: &str, now: i64, command: Value) -> Result<Value> {
        Box::pin(self.team.standing(
            &self.owner,
            TaskId::new(id)?,
            now,
            serde_json::from_value(self.host.clone())?,
            serde_json::from_value(command)?,
        ))
        .await
    }
    async fn control(&self, id: &str, now: i64, control: Value) -> Result<Value> {
        self.run(id, now, json!({"op":"control","control":control}))
            .await
    }
    async fn preview(&self, id: &str, now: i64, revision: u64) -> Result<Value> {
        self.control(
            id,
            now,
            json!({"op":"preview","revision":revision,"assignment":self.assignment}),
        )
        .await
    }
    async fn schedule(&self, id: &str, now: i64, revision: u64) -> Result<Value> {
        let view = self.preview(id, now, revision).await?;
        assert_eq!(view["status"], "preview");
        assert!(view["alarm_ms"].is_null());
        assert!(self.run(id, now, json!({"op":"poll"})).await?["work"].is_null());
        let mut approve = json!({"op":"approve","revision":view["revision"],"proof":"wrong"});
        assert!(self.control(id, now, approve.clone()).await.is_err());
        approve["proof"] = view["review"]["proof"].clone();
        let state = self.control(id, now, approve.clone()).await?;
        assert!(self.control(id, now, approve).await.is_err());
        assert_eq!(state["status"], "scheduled");
        Ok(state)
    }
}

const START: i64 = 1_710_054_000_000;
const MINUTE: i64 = 60_000;
async fn calendar(f: &mut Fixture) -> Result<()> {
    for cron in [
        "0 12 31 2 *",
        "0/5 * * * *",
        "0 12 17 * 1",
        "0 * * * 8",
        "* * *",
        "*/0 * * * *",
    ] {
        f.assignment["schedule"]["cron"] = json!(cron);
        assert!(f.preview("clock", START, 0).await.is_err());
    }
    f.assignment["schedule"]["cron"] = json!("30 2 * * *");
    let preview = f.preview("clock", START - 100, 0).await?;
    assert_eq!(
        preview["review"]["dates"],
        json!([
            START + 1410 * MINUTE,
            START + 2850 * MINUTE,
            START + 4290 * MINUTE
        ])
    );
    assert!(preview["review"]["warning"].is_null());
    assert_eq!(
        preview["review"]["local"][0],
        "2024-03-11T02:30:00-04:00[America/New_York]"
    );
    let fold = 1_730_611_800_000_i64;
    f.assignment["schedule"]["cron"] = json!("30 1 * * 7");
    let early = f.preview("clock", fold, 1).await?;
    assert_eq!(early["review"]["dates"][0], fold);
    assert_eq!(
        early["review"]["dates"][1],
        fold + (7 * 24 + 1) * 60 * MINUTE
    );
    f.assignment["schedule"]["fold"] = json!("later");
    assert_eq!(
        f.preview("clock", fold, 2).await?["review"]["dates"][0],
        fold + 60 * MINUTE
    );
    f.assignment["schedule"]["cron"] = json!("*/5 * * * *");
    let old = f.preview("clock", START, 3).await?;
    assert_eq!(old["review"]["warning"], "high_frequency");
    assert!(
        f.control(
            "clock",
            START + MINUTE,
            json!({"op":"approve","proof":old["review"]["proof"],"revision":4})
        )
        .await
        .is_err()
    );
    Ok(())
}
async fn recovery(f: &Fixture) -> Result<()> {
    let id = "brief";
    let started = f.schedule(id, START + 502, 0).await?;
    assert_eq!(started["alarm_ms"], START);
    let overlap = START + 40 * MINUTE;
    let later = overlap - 1000;
    let poll = json!({"op":"poll"});
    let first = f.run(id, later, poll.clone()).await?;
    assert_eq!(first["active"]["earliest_due_ms"], START);
    assert_eq!(first["active"]["scheduled_ms"], START + 35 * MINUTE);
    let work = &first["work"];
    assert_eq!(work["kind"], "infer");
    let attempt = &work["attempt"];
    let dispatch = json!({"op":"dispatch","attempt":attempt,"bytes":1234});
    let finish = json!({"op":"finish","attempt":attempt,"report":{"request_id":attempt,"status":"completed","ok":{"message":"Private brief","usage":{"output_tokens":5}}}});
    assert!(f.run(id, later, finish.clone()).await.is_err());
    assert!(
        f.run(
            id,
            later,
            json!({"op":"dispatch","attempt":attempt,"bytes":20000})
        )
        .await
        .is_err()
    );
    f.run(id, later, dispatch.clone()).await?;
    assert!(f.run(id, later, dispatch).await.is_err());
    let mut forged = finish.clone();
    forged["report"]["request_id"] = json!("wrong");
    assert!(f.run(id, later, forged).await.is_err());
    let later = overlap + 1000;
    let next = f.run(id, later, finish.clone()).await?;
    assert_eq!(next["alarm_ms"], START + 45 * MINUTE);
    assert!(f.run(id, later, finish).await.is_err());
    let receipt = f.control(id, later, json!({"op":"run","number":1})).await?;
    assert_eq!(receipt["result"]["message"], "Private brief");
    assert_eq!(receipt["result"]["overlap"], json!([overlap, overlap]));
    assert_eq!(receipt["result"]["usage"]["output_tokens"], 5);
    assert_eq!(&receipt["session"], attempt);
    assert!(f.run(id, later, poll.clone()).await?["work"].is_null());
    let now = START + 45 * MINUTE;
    let second = f.run(id, now, poll.clone()).await?;
    let other = &second["work"]["attempt"];
    assert_ne!(attempt, other);
    assert!(!second.to_string().contains("Private brief"));
    assert!(f.run(id, now, poll.clone()).await?["work"].is_null());
    f.run(
        id,
        now,
        json!({"op":"dispatch","attempt":other,"bytes":2234}),
    )
    .await?;
    let interrupted = f.run(id, now + 5000, poll.clone()).await?;
    assert_eq!(interrupted["status"], "blocked");
    assert!(interrupted["alarm_ms"].is_null());
    let receipt = f
        .control(id, now + 5000, json!({"op":"run","number":2}))
        .await?;
    assert_eq!(receipt["result"]["status"], "interrupted");
    assert_eq!(receipt["stage"]["status"], "dispatched");
    let reapproved = f
        .schedule(id, now + 5001, interrupted["revision"].as_u64().unwrap())
        .await?;
    assert_eq!(reapproved["alarm_ms"], now + 5 * MINUTE);
    let paused = f
        .control(
            id,
            now + 5002,
            json!({"op":"pause","revision":reapproved["revision"]}),
        )
        .await?;
    assert_eq!(paused["status"], "paused");
    assert!(f.run(id, now + 10 * MINUTE, poll).await?["work"].is_null());
    Ok(())
}
async fn approvals(f: &mut Fixture, sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let id = "memory";
    let mut note = json!({"op":"memory_write","audience":"personal","id":"calendar-rule","request":"personal","at_ms":1,
        "kind":"reference","title":"Period policy","summary":"Calendar","document":"PRIVATE_NOTE"});
    call(&mut f.team, &f.owner, note.clone()).await?;
    f.assignment["memory"] = json!([{"id":"calendar-rule","revision":1}]);
    assert!(f.preview(id, START, 0).await.is_err());
    note["audience"] = json!("organization");
    note["request"] = json!("shared");
    note["review"] = json!({"evidence":"approved","uncertainty":"Except when on holiday."});
    note["document"] = json!("CURRENT_RULE");
    call(&mut f.team, &f.owner, note).await?;
    f.assignment["budget"]["request_bytes"] = json!(3);
    assert!(f.preview(id, START, 0).await.is_err());
    f.assignment["budget"]["request_bytes"] = json!(16000);
    f.assignment["expected"] = json!("wrong");
    assert!(f.preview(id, START, 0).await.is_err());
    f.assignment["expected"] = json!("v1");
    f.schedule(id, START, 0).await?;
    let first = f.run(id, START, json!({"op":"poll"})).await?;
    let work = &first["work"];
    let input = work["prompt"].as_str().unwrap();
    assert!(
        input.contains("CURRENT_RULE")
            && input.contains("Except when on holiday.")
            && !input.contains("PRIVATE_NOTE")
    );
    let attempt = &work["attempt"];
    let charge = json!({"op":"dispatch","attempt":attempt,"bytes":1500});
    let before = f.run(id, START, charge).await?;
    let finish = json!({"op":"finish","attempt":attempt,"report":{"request_id":attempt,"status":"completed","ok":{"message":"Reviewed"}}});
    sql.transaction("fixture.standing_note_drift",&[nanocode_durability_core::SqlStatement{
        sql:"CREATE TRIGGER change_standing_note BEFORE INSERT ON org_attention BEGIN UPDATE org_memory SET revision='2' WHERE id='calendar-rule'; END",params:vec![]
    }]).await?;
    assert!(f.run(id, START, finish.clone()).await.is_err());
    sql.transaction(
        "fixture.restore",
        &[nanocode_durability_core::SqlStatement {
            sql: "DROP TRIGGER change_standing_note",
            params: vec![],
        }],
    )
    .await?;
    assert_eq!(f.control(id, START, json!({"op":"read"})).await?, before);
    call(&mut f.team,&f.owner,json!({"op":"memory_forget","audience":"organization","id":"calendar-rule","expected":1,"request":"forget","at_ms":14})).await?;
    assert!(
        f.run(id, START, json!({"op":"check","attempt":attempt}))
            .await
            .is_err()
    );
    assert!(f.run(id, START, finish).await.is_err());
    assert_eq!(
        f.run(id, START, json!({"op":"fail","attempt":attempt}))
            .await?["status"],
        "blocked"
    );
    assert_eq!(
        f.control(id, START, json!({"op":"run","number":1})).await?["result"]["status"],
        "interrupted"
    );
    f.assignment["memory"] = json!([]);
    Ok(())
}

async fn declines(f: &Fixture, registry: &Value) -> Result<()> {
    let mut changed = registry.clone();
    changed["accounts"][0]["self_identity"] = json!("changed-member");
    let mut foreign = registry.clone();
    foreign["scope"]["principal"] = json!("another");
    for (name, status, body, reason) in [
        ("offline", json!(null), Value::Null, "unavailable"),
        ("limited", json!(429), Value::Null, "unavailable"),
        ("down", json!(503), Value::Null, "unavailable"),
        ("expired", json!(401), Value::Null, "access_denied"),
        ("refused", json!(403), Value::Null, "access_denied"),
        (
            "bad",
            json!(200),
            json!({"text":"private error"}),
            "invalid",
        ),
        ("changed", json!(200), changed, "changed"),
        ("foreign", json!(200), foreign, "invalid"),
    ] {
        f.schedule(name, START, 0).await?;
        let attempt = &f.run(name, START, json!({"op":"poll"})).await?["work"]["attempt"];
        let command = json!({"op":"feed_catalog","attempt":attempt,"recheck":false,"status":status,"body":body.to_string()});
        let state = f.run(name, START, command.clone()).await?;
        assert_eq!(state["status"], "blocked");
        assert!(state["alarm_ms"].is_null() && state["work"].is_null());
        assert_eq!(state["last"]["status"], "declined");
        assert!(f.run(name, START, command).await.is_err());
        assert!(
            f.run(
                name,
                START,
                json!({"op":"dispatch","attempt":attempt,"bytes":1})
            )
            .await
            .is_err()
        );
        let receipt = f
            .control(name, START, json!({"op":"run","number":1}))
            .await?;
        assert_eq!(
            receipt["result"],
            json!({"status":"declined","catalog":reason})
        );
        assert!(receipt["sources"].as_array().unwrap().is_empty());
        assert!(!receipt.to_string().contains("private error"));
        assert!(!receipt.to_string().contains("changed-member"));
    }
    Ok(())
}

async fn sources(f: &mut Fixture) -> Result<Value> {
    let id = "feeds";
    f.assignment["accounts"] = json!(["source"]);
    f.assignment["budget"]["pages"] = json!(1);
    f.schedule(id, START, 0).await?;
    let first = f.run(id, START, json!({"op":"poll"})).await?;
    let discovery = &first["work"];
    assert_eq!(discovery["provider"], "catalog");
    let accounts =
        call(&mut f.team, &f.owner, json!({"op":"catalog_read"})).await?["catalog"]["accounts"]
            .clone();
    let registry = json!({"scope":discovery["query"]["scope"],"accounts":accounts});

    let command = json!({"op":"feed_catalog","attempt":discovery["attempt"],"recheck":false,"status":200,"body":registry.to_string()});
    assert!(
        f.run(
            id,
            START,
            json!({"op":"dispatch","attempt":discovery["attempt"],"bytes":1})
        )
        .await
        .is_err()
    );
    let page = f.run(id, START, command.clone()).await?;
    assert!(f.run(id, START, command).await.is_err());
    let work = &page["work"];
    assert_eq!(work["provider"], "feed");
    let query = &work["query"];
    let evidence = json!({"id":"issue","revision":"v1","at_ms":1,"reference":"ref","summary":"Current status","event":{"kind":"work","status":"open"}});
    let page = json!({"scope":query["scope"],"account":query["account"],"after":query["after"],"snapshot":"s1","total":1,"items":[evidence],"next":null});
    let submit = json!({"op":"feed_page","attempt":work["attempt"],"sweep":work["sweep"],"status":200,"body":page.to_string()});
    let mut wrong = submit.clone();
    wrong["sweep"]["used"] = json!(1);
    assert!(f.run(id, START, wrong).await.is_err());
    let infer = f.run(id, START, submit.clone()).await?;
    assert!(f.run(id, START, submit).await.is_err());
    assert!(
        infer["work"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Current status")
    );
    let read = f.control(id, START, json!({"op":"read"})).await?;
    assert!(!read.to_string().contains("Current status"));
    let stop = f
        .control(
            id,
            START,
            json!({"op":"revoke","revision":read["revision"]}),
        )
        .await?;
    assert_eq!(stop["status"], "revoked");
    assert!(
        f.run(
            id,
            START,
            json!({"op":"dispatch","attempt":work["attempt"],"bytes":999})
        )
        .await
        .is_err()
    );
    assert!(
        f.preview(id, START, stop["revision"].as_u64().unwrap())
            .await
            .is_err()
    );
    assert_eq!(
        f.control(id, START, json!({"op":"run","number":1})).await?["result"]["status"],
        "stopped"
    );
    f.schedule("drift", START, 0).await?;
    f.host["reader"] = json!("another.reader");
    assert_eq!(
        f.run("drift", START, json!({"op":"poll"})).await?["status"],
        "blocked"
    );
    f.host["reader"] = json!("reader");
    Ok(registry)
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    policy.request_bytes = std::num::NonZeroUsize::new(16000).unwrap();
    let owner = PrincipalId::new("owner")?;
    policy.scope = Scope::new(
        OrganizationId::new("standing")?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    let mut team = Team::open_hosted(sql.clone(), policy, "initial".into()).await?;
    team.automatic_tasks(Some(owner.clone()));
    let zone = "America/New_York";
    call(
        &mut team,
        &owner,
        json!({"op":"member_clock","command":{"op":"confirm","revision":0,"zone":zone}}),
    )
    .await?;
    let execution = json!({"provider":"codex","model":"fixture-model"});
    let catalog = json!({"execution":execution,
    "accounts":[{"id":"source","service":"work","label":"private-label","self_identity":"private-member","configuration":"config-v1","health":{"status":"available"}}],
    "capabilities":[],"procedures":[{"id":"brief","revision":"v1","title":"Brief","description":"Prepare a private report","required":[],"instructions":"Report current commitments."}],"selected":[],"writing":null});
    call(
        &mut team,
        &owner,
        json!({"op":"catalog_replace","expected":null,"catalog":catalog}),
    )
    .await?;
    let pin = call(&mut team, &owner, json!({"op":"host_health"})).await?["catalog"]["pin"].clone();
    let host = json!({"execution":execution,"project":"private","reader":"reader","timeout_ms":5000,"request_bytes":16000,"max_tokens":1000});
    let assignment = json!({"procedure":"brief","expected":"v1","instruction":"Report blockers","pin":pin,
    "schedule":{"revision":1,"zone":zone,"cron":"* * * * *","gap":"skip","fold":"earlier"},
    "accounts":[],"memory":[],"budget":{"runs":2,"timeout_ms":5000,"request_bytes":16000,"max_tokens":1000,"pages":0,"page_items":1}});
    let mut fixture = Fixture {
        team,
        owner,
        host,
        assignment,
    };
    fixture.assignment["instruction"] = json!("\\".repeat(4400));
    fixture.schedule("oversized", START, 0).await?;
    let blocked = fixture
        .run("oversized", START, json!({"op":"poll"}))
        .await?;
    assert_eq!(blocked["status"], "blocked");
    assert_eq!(blocked["last"]["status"], "interrupted");
    assert!(blocked["alarm_ms"].is_null());
    assert_eq!(
        fixture
            .run("oversized", START, json!({"op":"poll"}))
            .await?,
        blocked
    );
    fixture.assignment["instruction"] = json!("Report blockers");
    Box::pin(calendar(&mut fixture)).await?;
    Box::pin(recovery(&fixture)).await?;
    Box::pin(retention(&mut fixture)).await?;
    Box::pin(approvals(&mut fixture, sql)).await?;
    let registry = Box::pin(sources(&mut fixture)).await?;
    let project = ProjectId::new("private")?;
    let page = |v| serde_json::from_value(v);
    let first = fixture
        .team
        .standing_list(&fixture.owner, &project, page(json!({"limit":1}))?)
        .await?;
    assert_eq!(first["items"][0]["assignment"], "brief");
    assert_eq!(first["items"][0]["last"]["status"], "interrupted");
    assert_eq!(first["next"], "brief");
    let rest = fixture
        .team
        .standing_list(
            &fixture.owner,
            &project,
            page(json!({"limit":5,"after":first["next"]}))?,
        )
        .await?;
    assert!(rest["next"].is_string());
    let final_page = fixture
        .team
        .standing_list(
            &fixture.owner,
            &project,
            page(json!({"limit":1,"after":rest["next"]}))?,
        )
        .await?;
    assert_eq!(final_page["items"][0]["assignment"], "weekly");
    assert!(final_page["next"].is_null());
    assert_eq!(rest["items"][0]["assignment"], "clock");
    assert!(!rest.to_string().contains("Report blockers"));
    assert!(
        fixture
            .team
            .standing_list(
                &fixture.owner,
                &ProjectId::new("wrong")?,
                page(json!({"limit":1}))?
            )
            .await
            .is_err()
    );
    Box::pin(declines(&fixture, &registry)).await?;
    Ok(())
}

async fn retention(f: &mut Fixture) -> Result<()> {
    let id = "weekly";
    f.assignment["budget"]["runs"] = json!(4);
    let run = |command: Value| json!({"op":"retention","command":command});
    let latest = json!({"mode":"latest","keep":1});
    let preview = run(json!({"op":"preview","policy":latest}));
    let apply =
        |view: &Value| run(json!({"op":"apply","proof":view["proof"],"policy":view["policy"]}));
    let page = |archived: bool| run(json!({"op":"history","archived":archived,"limit":5}));
    let pin = |number: u32, revision: u64, pinned: bool| {
        run(json!({"op":"pin","number":number,"revision":revision,"pinned":pinned}))
    };
    assert!(f.control(id, START, page(false)).await.is_err());
    f.schedule(id, START, 0).await?;
    let snapshot = f.control(id, START, preview.clone()).await?;
    assert!(
        f.control(
            id,
            START,
            run(json!({"op":"preview","policy":{"mode":"latest","keep":0}}))
        )
        .await
        .is_err()
    );
    assert!(
        f.control(
            id,
            START,
            run(json!({"op":"history","archived":true,"limit":4294967295u32}))
        )
        .await
        .is_err()
    );
    assert!(f.control("brief", START, apply(&snapshot)).await.is_err());
    let mut stale = Value::Null;
    for i in 0..4 {
        let now = START + i * 5 * MINUTE;
        let work = f.run(id, now, json!({"op":"poll"})).await?;
        let attempt = &work["work"]["attempt"];
        if i == 0 {
            assert!(f.control(id, now, apply(&snapshot)).await.is_err());
            assert!(f.control(id, now, pin(1, 0, true)).await.is_err());
            assert!(
                f.control(id, now, page(false)).await?["items"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        if i == 3 {
            f.run(id, now, json!({"op":"fail","attempt":attempt}))
                .await?;
            break;
        }
        f.run(
            id,
            now,
            json!({"op":"dispatch","attempt":attempt,"bytes":900}),
        )
        .await?;
        let end = f
            .run(
                id,
                now + 100,
                json!({"op":"finish","attempt":attempt,"report":{
                    "request_id":attempt,"status":"completed","ok":{"message":"private details"}
                }}),
            )
            .await?;
        if i == 1 {
            let planned = f.control(id, now + 100, preview.clone()).await?;
            assert_eq!(planned["archived"], 1);
            let protected = f.control(id, now + 100, pin(2, 0, true)).await?;
            assert_eq!(protected["revision"], 1);
            assert!(f.control(id, now + 100, apply(&planned)).await.is_err());
            assert!(f.control(id, now + 100, pin(1, 0, true)).await.is_err());
            let current = f.control(id, now + 100, preview.clone()).await?;
            assert_eq!(current["archived"], 0);
            assert_eq!(current["protected"], 1);
            let mut forged = current.clone();
            forged["policy"]["keep"] = json!(2);
            assert!(f.control(id, now + 100, apply(&forged)).await.is_err());
            stale = apply(&current);
            let saved = f.control(id, now + 100, stale.clone()).await?;
            assert_eq!(saved["revision"], 2);
            assert!(f.control(id, now + 100, stale.clone()).await.is_err());
            assert_eq!(f.control(id, now + 100, json!({"op":"read"})).await?, end);
        }
    }
    let now = START + 20 * MINUTE;
    assert!(f.control(id, now, stale).await.is_err());
    let active = f.control(id, now, page(false)).await?;
    assert_eq!(active["items"].as_array().unwrap().len(), 3);
    assert_eq!(active["items"][0]["status"], "interrupted");
    assert_eq!(active["items"][1]["number"], 3);
    assert_eq!(active["items"][2]["pinned"], true);
    assert!(!active.to_string().contains("private details"));
    let old = f.control(id, now, page(true)).await?;
    assert_eq!(old["items"].as_array().unwrap().len(), 1);
    assert_eq!(old["items"][0]["number"], 1);
    let receipt = f.control(id, now, json!({"op":"run","number":1})).await?;
    assert_eq!(receipt["result"]["message"], "private details");
    let restored = f.control(id, now, pin(1, 2, true)).await?;
    assert_eq!(restored["revision"], 3);
    assert_eq!(f.control(id, now, page(true)).await?["items"], json!([]));
    f.control(id, now, pin(1, 3, false)).await?;
    f.control(id, now, pin(2, 4, false)).await?;
    let mut paged = page(true);
    paged["command"]["limit"] = json!(1);
    let first = f.control(id, now, paged.clone()).await?;
    assert_eq!(first["next"], 2);
    paged["command"]["before"] = first["next"].clone();
    let second = f.control(id, now, paged).await?;
    assert_eq!(second["items"][0]["number"], 1);
    assert!(second["next"].is_null());
    let all = f
        .control(
            id,
            now,
            run(json!({"op":"preview","policy":{"mode":"all"}})),
        )
        .await?;
    assert_eq!(all["visible"], 4);
    f.control(id, now, apply(&all)).await?;
    assert_eq!(
        f.control(id, now, page(false)).await?["items"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        f.control(id, now, json!({"op":"run","number":1})).await?,
        receipt
    );
    assert_eq!(f.control("brief", now, page(false)).await?["revision"], 0);
    f.assignment["budget"]["runs"] = json!(2);
    Ok(())
}
