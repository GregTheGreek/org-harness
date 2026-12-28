use super::*;
use remorse::evidence::github::Source;

fn issue(id: &str, number: u32) -> Value {
    json!({"id":id,"state":"OPEN","number":number,"title":format!("PRIVATE TITLE {number}"),"body":"NEVER_INCLUDE",
        "updatedAt":"2026-01-01T12:00:00Z","url":format!("https://github.com/example/product/issues/{number}")})
}

fn page(work: &Value, items: Vec<Value>, count: usize, cursor: Option<&str>) -> Value {
    let data = json!({"viewer":{"id":"U_owner","login":"operator"},
        "node":{"id":"R_product","nameWithOwner":"example/product","issues":{"totalCount":count,
        "pageInfo":{"hasNextPage":cursor.is_some(),"endCursor":cursor},"nodes":items}}});
    json!({"op":"page","attempt":work["attempt"],"status":200,"body":json!({"data":data}).to_string()})
}

struct Fixture {
    team: Team,
    owner: PrincipalId,
    host: Value,
    pin: Value,
}

impl Fixture {
    async fn run(&self, now: i64, cmd: Value) -> Result<Value> {
        Box::pin(self.team.connection_learning(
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

    async fn control(&self, control: Value) -> Result<Value> {
        self.run(101, json!({"op":"control","control":control}))
            .await
    }
    async fn start(&self) -> Result<Value> {
        let control = json!({"op":"start","revision":self.read().await?["revision"],"pin":self.pin,
            "account":"release","configuration":"v1",
            "policy":{"items":2,"timeout_ms":5000,"request_bytes":4200}});
        let started = self.control(control.clone()).await?;
        assert!(self.control(control).await.is_err());
        let work = &started["work"];
        assert_eq!(work["kind"], "read");
        assert_eq!(work["query"]["variables"]["login"], "operator");
        assert!(!work["query"]["query"].as_str().unwrap().contains(" body"));
        Ok(work.clone())
    }
    async fn infer(&self) -> Result<Value> {
        let read = self.start().await?;
        let cmd = page(
            &read,
            vec![issue("I_one", 9), issue("I_two", 10)],
            6,
            Some("next"),
        );
        let ready = self.run(102, cmd.clone()).await?;
        assert!(self.run(102, cmd).await.is_err());
        assert!(!self.read().await?.to_string().contains("PRIVATE TITLE"));
        assert!(!ready.to_string().contains("NEVER_INCLUDE"));
        let work = &ready["work"];
        assert_eq!(work["kind"], "infer");
        let attempt = &work["attempt"];
        assert_eq!(
            self.run(102, json!({"op":"check","attempt":attempt}))
                .await?["authorized"],
            true
        );
        assert!(
            self.run(103, json!({"op":"dispatch","attempt":attempt,"bytes":4201}))
                .await
                .is_err()
        );
        let cmd = json!({"op":"dispatch","attempt":attempt,"bytes":4200});
        self.run(103, cmd.clone()).await?;
        assert!(self.run(103, cmd).await.is_err());
        Ok(work.clone())
    }
    async fn discard(&self) -> Result<()> {
        self.control(json!({"op":"discard","revision":self.read().await?["revision"]}))
            .await?;
        Ok(())
    }
}

fn propose() -> Value {
    json!({"decision":"propose","sources":["I_one","I_two"],"uncertainty":"Assignments are a sample.",
      "observation":{"title":"Delivery review","summary":"Release dependencies","document":"Verify dates."},
      "guide":{"title":"Release brief","description":"Prepare for a release",
        "instructions":"Check fresh issues and prepare a draft for review."}})
}

fn workflow(title: &str, sources: Value) -> Value {
    json!({"sources":sources,"evidence":"Repeated requests to confirm release dates.",
        "draft":{"title":title,"description":"Before a release, identify open dates.",
                 "instructions":"Read current evidence. List outstanding dates for human review."},
        "run_prompt":"Which dates still need confirmation?"})
}

fn finish(work: &Value, decision: Value) -> Value {
    json!({"op":"finish","attempt":work["attempt"],"titles":work["titles"],"report":{"request_id":work["attempt"],"status":"completed","ok":{"message":decision.to_string()}}})
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    let scope = Scope::new(
        OrganizationId::new("connection")?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    policy.scope = scope.clone();
    let team = Team::open_hosted(sql.clone(), policy.clone(), "initial".into()).await?;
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
    let mut f = Fixture {
        team,
        owner,
        host,
        pin,
    };
    assert_eq!(f.read().await?["status"], "idle");
    assert!(
        f.control(
            json!({"op":"start","revision":0,"pin":f.pin,"account":"release","configuration":"v1",
        "policy":{"items":2,"timeout_ms":5000,"request_bytes":4200,"retain_private_session":false}})
        )
        .await
        .is_err()
    );
    let a = issue("I_one", 9);
    let b = issue("I_two", 10);
    let mut closed = b.clone();
    closed["state"] = json!("CLOSED");
    for duplicate_or_closed in [closed, issue("I_one", 10)] {
        let read = f.start().await?;
        assert_eq!(
            f.run(
                102,
                page(&read, vec![a.clone(), duplicate_or_closed], 2, None)
            )
            .await?["status"],
            "incomplete"
        );
    }
    let read = f.start().await?;
    let mut denied = page(&read, vec![a.clone()], 1, None);
    denied["status"] = json!(403);
    assert_eq!(f.run(102, denied).await?["status"], "incomplete");
    let read = f.start().await?;
    let quiet = f.run(102, page(&read, vec![a.clone()], 1, None)).await?;
    assert_eq!(quiet["status"], "quiet");
    assert!(quiet["work"].is_null());
    assert!(!quiet.to_string().contains("I_one"));
    let work = f.infer().await?;
    let late = finish(&work, propose());
    let timeout = f.run(5101, late.clone()).await?;
    assert_eq!(timeout["status"], "incomplete");
    assert_eq!(timeout["reserved"], true);
    assert!(f.run(5102, late).await.is_err());
    let work = f.infer().await?;
    let result = finish(&work, propose());
    f.host["source"]["viewer_id"] = json!("U_other");
    assert_eq!(f.read().await?["status"], "blocked");
    assert!(f.run(104, result.clone()).await.is_err());
    f.host["source"]["viewer_id"] = json!("U_owner");
    let records =
        records::RecordStore::open(sql.clone(), scope.clone(), account, policy.workspace_bytes).await?;
    for enabled in [false, true] {
        let mut state = records.load().await?;
        state.apply(
            records::Command::Settings {
                learning_enabled: enabled,
                attention_enabled: true,
            },
            104,
        )?;
        records.save(&state).await?;
        assert_eq!(f.read().await?["status"], "blocked");
        assert!(f.run(105, result.clone()).await.is_err());
    }
    f.discard().await?;
    assert!(f.run(105, result).await.is_err());
    let work = f.infer().await?;
    let mut altered = finish(&work, propose());
    altered["titles"] = json!([]);
    assert!(f.run(104, altered).await.is_err());
    for invalid in [
        json!(["I_one"]),
        json!(["I_one", "I_one"]),
        json!(["I_one", "other"]),
    ] {
        let mut draft = propose();
        draft["sources"] = invalid;
        assert!(f.run(104, finish(&work, draft)).await.is_err());
    }
    let mut wrong_route = finding(1);
    wrong_route["sources"] = json!(["I_one", "I_two"]);
    assert!(
        f.run(
            104,
            finish(
                &work,
                json!({"decision":"propose","observations":[wrong_route]})
            )
        )
        .await
        .is_err()
    );
    let mut off_route = propose();
    off_route["workflows"] = json!([workflow("Release review", json!(["I_one", "I_two"]))]);
    assert!(f.run(104, finish(&work, off_route)).await.is_err());
    let mut copied = propose();
    copied["guide"]["instructions"] = json!("Resume private   TITLE 10 tomorrow.");
    assert!(f.run(104, finish(&work, copied)).await.is_err());
    assert_eq!(
        f.run(104, finish(&work, json!({"decision":"quiet"})))
            .await?["status"],
        "quiet"
    );

    for (omitted, absent) in [("observation", "memory"), ("guide", "guide")] {
        let work = f.infer().await?;
        let mut single = propose();
        single[omitted] = Value::Null;
        let pending = f.run(104, finish(&work, single)).await?;
        assert_eq!(pending["status"], "review");
        assert!(pending["review"][absent].is_null());
        f.discard().await?;
    }
    let mut target = Value::Null;
    let mut previous = Value::Null;
    for round in 1..=2 {
        let work = f.infer().await?;
        assert_eq!(
            work["prompt"]
                .as_str()
                .unwrap()
                .contains("Reviewed guidance"),
            round == 2
        );
        let pending = f.run(104, finish(&work, propose())).await?;
        assert_eq!(pending["status"], "review");
        assert_eq!(pending["review"]["previous"], previous);
        assert!(!pending.to_string().contains("PRIVATE TITLE"));
        assert_eq!(f.read().await?, pending);
        let rev = &pending["revision"];
        let mut copy = json!({"audience":"organization","target":target,"kind":"observation","title":"Delivery",
            "summary":"Dates","document":format!("Verify the dates {round}"),"evidence":"unverified","uncertainty":"sample"});
        assert!(
            f.control(json!({"op":"edit_memory","revision":rev,"copy":copy}))
                .await
                .is_err()
        );
        copy["audience"] = json!("personal");
        if round == 2 {
            let mut stale = copy.clone();
            stale["target"]["revision"] = json!(2);
            assert!(
                f.control(json!({"op":"edit_memory","revision":rev,"copy":stale}))
                    .await
                    .is_err()
            );
        }
        assert!(
            f.control(json!({"op":"approve_memory","revision":rev}))
                .await
                .is_err()
        );
        let edited = f
            .control(json!({"op":"edit_memory","revision":rev,"copy":copy}))
            .await?;
        assert!(
            edited["review"]["memory"]["copy"]["evidence"]
                .as_str()
                .unwrap()
                .contains("issues/9")
        );
        assert!(
            f.control(json!({"op":"approve_memory","revision":rev}))
                .await
                .is_err()
        );
        let saved = f
            .control(json!({"op":"approve_memory","revision":edited["revision"]}))
            .await?;
        let receipt = &saved["review"]["memory"]["receipt"];
        assert_eq!(receipt["revision"], round);
        let personal = memory::MemorySpace::personal(&scope);
        assert_eq!(receipt["space"], json!(personal));
        let memory = memory::MemoryStore::open(sql.clone())
            .await?
            .scoped(memory::MemoryAccess::personal(scope.clone()));
        let id = serde_json::from_value(receipt["id"].clone())?;
        assert_eq!(
            memory.read(&personal, &id).await?.note()?.document,
            copy["document"]
        );
        target = json!({"id":id,"revision":round});
        let mut guide = propose()["guide"].clone();
        guide["instructions"] = json!(format!("Reviewed guidance {round}"));
        let edit=f.control(json!({"op":"edit_guide","revision":saved["revision"],"copy":guide,"select":round==1})).await?;
        assert_eq!(json!(store.read().await?.unwrap().pin()?), f.pin);
        let approved = f
            .control(json!({"op":"approve_guide","revision":edit["revision"]}))
            .await?;
        let updated = &approved["review"]["guide"];
        assert_eq!(updated["status"], "saved");
        assert_eq!(updated["selected"], round == 1);
        assert_ne!(updated["procedure"]["revision"], previous["revision"]);
        previous = updated["procedure"].clone();
        let record = store.read().await?.unwrap();
        f.pin = json!(record.pin()?);
        assert_eq!(f.pin, updated["pin"]);
        assert_eq!(record.catalog.selected.len(), usize::from(round == 1));
        let mut changed = record.catalog.clone();
        changed.accounts[0].configuration = Revision::new("v2")?;
        assert!(changed.validate().is_err());
        changed = record.catalog;
        changed.procedures[0].instructions.push('!');
        assert!(changed.validate().is_err());
        f.discard().await?;
    }
    let work = f.infer().await?;
    let proposal = f.run(104, finish(&work, propose())).await?;
    let mut correction = json!({"audience":"personal","target":target,"kind":"observation",
        "title":"Delivery","summary":"Dates","document":"Superseded","evidence":"source","uncertainty":"sample"});
    let edited = f
        .control(json!({"op":"edit_memory","revision":proposal["revision"],"copy":correction}))
        .await?;
    correction["document"] = json!("Newer personal correction");
    let concurrent: memory::hosted::publication::ReviewedCopy = serde_json::from_value(correction)?;
    let memory = memory::MemoryStore::open(sql.clone())
        .await?
        .scoped(memory::MemoryAccess::personal(scope.clone()));
    let mutation = concurrent.mutation(&scope)?;
    memory.commit(&mutation).await?;
    let review = f
        .control(json!({"op":"approve_memory","revision":edited["revision"]}))
        .await?;
    assert_eq!(review["review"]["memory"]["conflict"], true);
    assert!(
        f.control(json!({"op":"approve_memory","revision":review["revision"]}))
            .await
            .is_err()
    );
    assert_eq!(
        memory
            .read(&mutation.space, &mutation.id)
            .await?
            .note()?
            .document,
        "Newer personal correction"
    );
    let current = store.read().await?.unwrap();
    store
        .replace(Some(current.revision), current.catalog)
        .await?;
    let blocked = f.read().await?;
    assert_eq!(blocked["status"], "blocked");
    assert!(blocked["review"].is_null());
    assert!(f.control(json!({"op":"edit_guide","revision":review["revision"],"copy":propose()["guide"],"select":true})).await.is_err());
    f.discard().await?;
    assert!(f.start().await.is_err());
    let mut current = store.read().await?.unwrap();
    current.catalog.accounts = serde_json::from_value(json!([
        {"id":"mail","service":"inbox","label":"Messages","self_identity":"owner","configuration":"c1","health":{"status":"available"}},
        {"id":"work","service":"tasks","label":"UNSELECTED","self_identity":"other","configuration":"c2","health":{"status":"available"}}
    ]))?;
    current.catalog.capabilities.clear();
    current.catalog.procedures.clear();
    current.catalog.selected.clear();
    f.pin = json!(
        store
            .replace(Some(current.revision), current.catalog)
            .await?
            .pin()?
    );
    f.host["source"] = Value::Null;
    f.host["reader"] = json!("https://reader.invalid");
    feed(&mut f).await
}

async fn feed(f: &mut Fixture) -> Result<()> {
    let start = |fixture: &Fixture, revision: Value| {
        json!({
            "op":"start","revision":revision,"pin":fixture.pin,
            "account":"mail","configuration":"c1",
            "policy":{"provider":"feed","retain_private_session":true,"items":11,"request_bytes":4200,"timeout_ms":5000}
        })
    };
    let mut refused = start(f, f.read().await?["revision"].clone());
    refused["policy"]["retain_private_session"] = json!(false);
    assert!(f.control(refused.clone()).await.is_err());
    refused["policy"]
        .as_object_mut()
        .unwrap()
        .remove("retain_private_session");
    assert!(f.control(refused).await.is_err());
    let mut stale = start(f, f.read().await?["revision"].clone());
    stale["configuration"] = json!("old");
    assert!(f.control(stale).await.is_err());
    let message = |id: &str, thread: &str| {
        json!({
            "id":id,"reference":format!("record:{id}"),"revision":"r1","at_ms":80,
            "summary":format!("PRIVATE REVIEW {id}"),"event":{"kind":"message","thread":thread,"author":"owner","in_reply_to":null}
        })
    };
    let first = message("first", "a");
    let other = message("second", "b");
    let mut copied = other.clone();
    copied["summary"] = json!("private  review FIRST");
    let mut raw = other.clone();
    raw["body"] = json!("NEVER_ACCEPT_BODY");
    let mut foreign = other.clone();
    foreign["event"] =
        json!({"kind":"observation","subject":{"account":"work","thread":"b","id":"foreign"}});
    let mut reserved = Value::Null;
    for (items, expected) in [
        (vec![first.clone(), raw], "incomplete"),
        (vec![first.clone(), foreign], "incomplete"),
        (vec![first.clone(), first.clone()], "incomplete"),
        (vec![first.clone(), copied], "quiet"),
        (vec![first.clone(), message("second", "a")], "quiet"),
        (vec![first, other], "running"),
    ] {
        let grant = start(f, f.read().await?["revision"].clone());
        let work = f.control(grant).await?["work"].clone();
        assert_eq!(work["provider"], "feed");
        assert_eq!(work["query"]["account"]["id"], "mail");
        assert_eq!(work["query"]["limit"], 11);
        assert!(!work.to_string().contains("UNSELECTED"));
        assert!(f.run(102, page(&work, vec![], 0, None)).await.is_err());
        let body = json!({"scope":work["query"]["scope"],"account":work["query"]["account"],"after":null,"snapshot":"exact","total":17,"items":items,"next":"unread"});
        let result=f.run(102,json!({"op":"feed_page","attempt":work["attempt"],"status":200,"body":body.to_string()})).await?;
        assert_eq!(result["status"], expected);
        assert!(!f.read().await?.to_string().contains("PRIVATE REVIEW"));
        if expected != "running" {
            assert!(result["work"].is_null());
            continue;
        }
        let infer = &result["work"];
        let prompt: Value = serde_json::from_str(infer["prompt"].as_str().unwrap())?;
        assert_eq!(prompt["records"][0]["direction"], "outbound");
        assert_eq!(prompt["records"][1]["id"], "2");
        assert_eq!(prompt["total"], 17);
        assert_eq!(prompt["sampled"], 2);
        assert!(!infer.to_string().contains("record:first"));
        let dispatch = json!({"op":"dispatch","attempt":work["attempt"],"bytes":400});
        f.run(103, dispatch.clone()).await?;
        assert!(f.run(103, dispatch).await.is_err());
        reserved = infer.clone();
    }
    let mut proposal = propose();
    proposal["sources"] = json!(["1", "2"]);
    assert!(
        f.run(104, finish(&reserved, proposal.clone()))
            .await
            .is_err()
    );
    proposal["guide"] = Value::Null;
    let mut copied = proposal.clone();
    copied["observation"]["summary"] = json!("PRIVATE REVIEW second");
    assert!(f.run(104, finish(&reserved, copied)).await.is_err());
    for invalid in [json!(["1", "1"]), json!(["1", "3"]), json!(["1"])] {
        let mut bad = proposal.clone();
        bad["sources"] = invalid;
        assert!(f.run(104, finish(&reserved, bad)).await.is_err());
    }
    let done = finish(&reserved, proposal);
    f.host["reader"] = json!("https://changed.invalid");
    assert_eq!(f.read().await?["status"], "blocked");
    assert!(f.run(104, done.clone()).await.is_err());
    f.host["reader"] = json!("https://reader.invalid");
    let pending = f.run(104, done).await?;
    assert_eq!(pending["status"], "review");
    assert!(pending["review"]["guide"].is_null());
    assert!(
        pending["review"]["evidence"]
            .as_str()
            .unwrap()
            .contains("record:first")
    );
    assert!(!pending.to_string().contains("PRIVATE REVIEW"));
    let revision = &pending["revision"];
    assert!(
        f.control(json!({"op":"approve_memory","revision":revision}))
            .await
            .is_err()
    );
    let mut copy = json!({"audience":"organization","kind":"observation","title":"Pattern","summary":"Recurring review","document":"Confirm dates.","target":null,"uncertainty":"Limited sample","evidence":"not authoritative"});
    assert!(
        f.control(json!({"op":"edit_memory","revision":revision,"copy":copy}))
            .await
            .is_err()
    );
    copy["audience"] = json!("personal");
    let edited = f
        .control(json!({"op":"edit_memory","revision":revision,"copy":copy}))
        .await?;
    let saved = f
        .control(json!({"op":"approve_memory","revision":edited["revision"]}))
        .await?;
    assert_eq!(
        saved["review"]["memory"]["receipt"]["space"]["visibility"],
        "personal"
    );
    assert!(!saved.to_string().contains("PRIVATE REVIEW"));
    assert!(saved["review"]["proposal"].get("workflows").is_none());
    f.discard().await?;
    for grouped in [false, true] {
        let grant = start(f, f.read().await?["revision"].clone());
        let work = f.control(grant).await?["work"].clone();
        let body = json!({"scope":work["query"]["scope"],"account":work["query"]["account"],
        "after":null,"snapshot":"exact","total":3,"next":null,
        "items":[message("first", "a"),message("second", "b"),message("third", "c")]});
        let infer = f
            .run(
                102,
                json!({"op":"feed_page","attempt":work["attempt"],"status":200,
        "body":body.to_string()}),
            )
            .await?["work"]
            .clone();
        assert!(
            infer["instructions"]
                .as_str()
                .unwrap()
                .contains("workflows")
        );
        f.run(
            103,
            json!({"op":"dispatch","attempt":work["attempt"],"bytes":400}),
        )
        .await?;
        if grouped {
            Box::pin(observation_review(f, &infer)).await?;
        } else {
            Box::pin(workflow_review(f, &infer)).await?;
        }
    }
    Ok(())
}

async fn workflow_review(f: &mut Fixture, work: &Value) -> Result<()> {
    let mut proposal = propose();
    proposal["sources"] = json!(["1", "2"]);
    proposal["guide"] = Value::Null;
    let mut valid = workflow("Release review", json!(["2", "3"]));
    valid["cadence"] = json!("Before each release");
    let mut copied = valid.clone();
    copied["run_prompt"] = json!("Review private    REVIEW third");
    let mut action = valid.clone();
    action["execute"] = json!(true);
    let mut blank = valid.clone();
    blank["draft"]["instructions"] = json!("   ");
    let another = workflow("Check dates", json!(["1", "2"]));
    let last = workflow("Prepare timeline", json!(["1", "3"]));
    for invalid in [
        json!([workflow("Review", json!(["1"]))]),
        json!([workflow("Review", json!(["1", "1"]))]),
        json!([workflow("Review", json!(["1", "4"]))]),
        json!([valid, workflow("release  REVIEW", json!(["1", "3"]))]),
        json!([valid, another, last, workflow("Extra", json!(["1", "3"]))]),
        json!([copied]),
        json!([blank]),
        json!([action]),
    ] {
        proposal["workflows"] = invalid;
        assert!(f.run(104, finish(work, proposal.clone())).await.is_err());
    }
    proposal["observation"] = Value::Null;
    proposal["workflows"] = json!([]);
    assert!(f.run(104, finish(work, proposal.clone())).await.is_err());
    proposal["workflows"] = json!([valid, another, last]);
    let pending = f.run(104, finish(work, proposal.clone())).await?;
    assert_eq!(pending["status"], "review");
    assert_eq!(
        f.read().await?["review"]["proposal"]["workflows"],
        proposal["workflows"]
    );
    assert!(pending["review"]["guide"].is_null());
    assert!(pending["review"]["memory"].is_null());
    assert!(
        f.control(json!({"op":"approve_memory","revision":pending["revision"]}))
            .await
            .is_err()
    );
    assert!(!pending.to_string().contains("PRIVATE REVIEW"));
    let revision = &pending["revision"];
    assert!(
        f.control(
            json!({"op":"edit_guide","revision":revision,"copy":valid["draft"],"select":true})
        )
        .await
        .is_err()
    );
    assert!(
        f.control(json!({"op":"approve_guide","revision":revision}))
            .await
            .is_err()
    );
    f.host["reader"] = json!("https://other.invalid");
    let blocked = f.read().await?;
    assert_eq!(blocked["status"], "blocked");
    assert!(blocked["review"].is_null());
    f.host["reader"] = json!("https://reader.invalid");
    f.discard().await?;
    assert_eq!(f.read().await?["status"], "idle");
    Ok(())
}

fn finding(i: usize) -> Value {
    json!({"sources":if i == 1 { ["2","3"] } else { ["1","2"] },
        "title":format!("Concept {i}"),"summary":"Repeated work",
        "document":format!("Check pattern {i}"),"uncertainty":"Limited sample"})
}

async fn observation_review(f: &mut Fixture, work: &Value) -> Result<()> {
    let propose = |items: Value| json!({"decision":"propose","observations":items});
    let observations = (0..7).map(finding).collect::<Vec<_>>();
    let mut mixed = propose(json!(observations));
    mixed["observation"] = json!(null);
    assert!(f.run(104, finish(work, mixed)).await.is_err());
    for bad in [json!([]), json!((0..8).map(finding).collect::<Vec<_>>())] {
        assert!(f.run(104, finish(work, propose(bad))).await.is_err());
    }
    for (key, value) in [
        ("sources", json!(["2"])),
        ("sources", json!(["2", "2"])),
        ("sources", json!(["1", "4"])),
        ("title", json!("CONCEPT  0")),
        ("summary", json!("   ")),
        ("document", json!("CHECK pattern 0")),
        ("uncertainty", json!("Private Review THIRD")),
        ("approve", json!(true)),
    ] {
        let mut bad = finding(1);
        bad[key] = value;
        assert!(
            f.run(104, finish(work, propose(json!([finding(0), bad]))))
                .await
                .is_err()
        );
    }
    let mut valid = propose(json!(observations));
    valid["workflows"] = json!([workflow("Check dates", json!(["1", "3"]))]);
    let pending = f.run(104, finish(work, valid)).await?;
    assert_eq!(
        pending["review"]["proposal"]["observations"],
        json!(observations)
    );
    assert_eq!(
        pending["review"]["observations"].as_array().unwrap().len(),
        7
    );
    assert!(pending["review"]["memory"].is_null());
    assert!(!pending.to_string().contains("PRIVATE REVIEW"));
    let revision = &pending["revision"];
    let copy = json!({"audience":"personal","kind":"observation","title":"Reviewed","summary":"Personal pattern","document":"Check again.","target":null,"uncertainty":"Not verified","evidence":"invented"});
    let edit = |index: usize, rev: &Value, copy: &Value| json!({"op":"edit_observation","index":index,"revision":rev,"copy":copy});
    let approve = |index: usize, rev: &Value| json!({"op":"approve_observation","index":index,"revision":rev});
    let mut public = copy.clone();
    public["audience"] = json!("organization");
    for control in [
        approve(1, revision),
        edit(7, revision, &copy),
        edit(1, revision, &public),
        json!({"op":"edit_memory","copy":copy,"revision":revision}),
        json!({"op":"approve_memory","revision":revision}),
        json!({"op":"approve_observation","revision":revision}),
    ] {
        assert!(f.control(control).await.is_err());
    }
    let edited = f.control(edit(1, revision, &copy)).await?;
    let evidence = edited["review"]["observations"][1]["memory"]["copy"]["evidence"]
        .as_str()
        .unwrap();
    assert!(evidence.contains("record:second") && evidence.contains("record:third"));
    assert!(!evidence.contains("record:first") && !evidence.contains("invented"));
    assert!(f.control(approve(1, revision)).await.is_err());
    assert!(f.control(approve(0, &edited["revision"])).await.is_err());
    let approval = approve(1, &edited["revision"]);
    f.host["reader"] = json!("https://other.invalid");
    assert_eq!(f.read().await?["status"], "blocked");
    assert!(f.control(approval.clone()).await.is_err());
    f.host["reader"] = json!("https://reader.invalid");
    let first = f.control(approval.clone()).await?;
    let saved = &first["review"]["observations"][1]["memory"];
    assert_eq!(saved["status"], "saved");
    assert_eq!(saved["receipt"]["space"]["visibility"], "personal");
    assert_eq!(
        f.read().await?["review"]["observations"][1]["memory"],
        *saved
    );
    assert!(f.control(approval).await.is_err());
    assert!(f.control(edit(1, &first["revision"], &copy)).await.is_err());
    assert_eq!(
        first["review"]["observations"][0]["memory"]["status"],
        "editing"
    );
    let mut second = copy;
    second["title"] = json!("Another personal pattern");
    second["document"] = json!("Different conditions");
    let second = f.control(edit(0, &first["revision"], &second)).await?;
    let second = f.control(approve(0, &second["revision"])).await?;
    let states = &second["review"]["observations"];
    assert_eq!(states[1]["memory"], *saved);
    assert_ne!(states[0]["memory"]["receipt"]["id"], saved["receipt"]["id"]);
    assert_ne!(
        states[0]["memory"]["receipt"]["request"],
        saved["receipt"]["request"]
    );
    assert_eq!(states[6]["memory"]["status"], "editing");
    f.discard().await?;
    Ok(())
}
