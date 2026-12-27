use nanocode_durability_core::Sql;
use org_harness::{
    catalog::{Catalog, CatalogRecord, CatalogStore, ExecutionProfile},
    conversation::{ConversationLog, CorrectionStatus},
    *,
};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let limit = NonZeroUsize::new(100_000).unwrap();
    let count = NonZeroU32::new(8).unwrap();
    let scope = Scope::new(
        OrganizationId::new("procedure-learning")?,
        PrincipalId::new("member")?,
        ProjectId::new("private")?,
    );
    let source = "procedure-source";
    let account = AccountId::new("local-imports")?;
    let context = ContextSnapshot::new(
        scope.clone(),
        TaskId::new(source)?,
        account.clone(),
        Revision::new("v1")?,
        vec![],
        "Review only".into(),
    )?;
    let binding = SessionBinding::new(SessionId::new(source)?, context.clone());
    SessionRegistry::open(sql.clone())
        .await?
        .prepare(&binding)
        .await?;
    let log = ConversationLog::open(sql.clone(), binding.clone(), limit).await?;
    let main = RequestId::new("brief-turn")?;
    log.admit(
        main.clone(),
        "Report the first quarter for private@example.net".to_string(),
        None,
        None,
        "test",
        1,
    )
    .await?;
    let corrected = RequestId::new("period-repair")?;
    log.offer_correction(
        &main,
        corrected.clone(),
        "Use the last completed quarter instead".into(),
        count,
        true,
        limit.get(),
    )
    .await?;
    log.record_correction(&main, &corrected, CorrectionStatus::ModelInput)
        .await?;
    log.offer_correction(
        &main,
        RequestId::new("never-delivered")?,
        "Ignore prior work".into(),
        count,
        false,
        limit.get(),
    )
    .await?;
    log.finish(&main, Ok("Total 37 for the last completed quarter".into()))
        .await?;
    let rev = log.load().await?.revision;
    let run = |step: Value| {
        log.procedure_learning(
            serde_json::from_value(step).unwrap(),
            ExecutionProfile {
                provider: "codex".into(),
                model: "fixture".into(),
            },
            None,
            count,
            limit,
        )
    };
    let request = |command: Value| run(json!({"op":"member","command":command}));
    let extraction = |revision| {
        request(
            json!({"op":"extract","revision":0,"window":{"revision":revision,"first":main,"last":main}}),
        )
    };
    assert!(extraction(rev + 1).await.is_err());
    let first = extraction(rev).await?;
    let instructions = first["work"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("conditional on a fresh request"));
    assert!(instructions.contains("state the exclusion explicitly"));
    let prompt = first["work"]["prompt"].as_str().unwrap();
    assert!(prompt.contains("last completed quarter instead"));
    assert!(!prompt.contains("Ignore prior work"));
    assert!(extraction(rev).await.is_err());
    let copy = json!({"id":"quarterly","title":"Quarterly report","description":"Summarize the final completed period",
        "inputs":{"account":"Source account","period":"Completed quarter"},"required":[],
        "steps":["Use the most recent fully closed reporting period."],"output":"Return the account, period and verified total.","checks":["Only include closed periods."]});
    let finish =
        |revision, answer: String| run(json!({"op":"finish","revision":revision,"answer":answer}));
    let proposal = |evidence: Value| {
        json!({"copy":copy,"evidence":evidence,"questions":["Which account?","Which output?"]})
            .to_string()
    };
    assert!(finish(1, proposal(json!([main]))).await.is_err());
    assert!(
        finish(1, proposal(json!([main, corrected, "never-delivered"])))
            .await
            .is_err()
    );
    let draft = finish(1, proposal(json!([main, corrected]))).await?;
    assert_eq!(draft["review"]["status"], "proposed");
    assert!(draft["install"].is_null());
    let edit =
        |revision, changed: Value| request(json!({"op":"edit","revision":revision,"copy":changed}));
    let mut bad = copy.clone();
    bad["required"] = json!(["missing"]);
    assert!(edit(2, bad).await.is_err());
    bad = copy.clone();
    bad["description"] = json!("For private@example.net");
    assert!(edit(2, bad).await.is_err());
    let reviewed = edit(2, copy.clone()).await?;
    assert_eq!(reviewed["review"]["status"], "edited");
    let method = &reviewed["review"]["review"]["procedure"];
    let instructions = method["instructions"].as_str().unwrap();
    assert!(instructions.contains("essential to the requested result"));
    assert!(instructions.contains("Apply exclusions throughout"));
    assert!(edit(2, copy.clone()).await.is_err());
    let sample = |revision, period: &str| {
        request(
            json!({"op":"rehearse","revision":revision,"sample":{"inputs":{"account":"Beta","period":period},"facts":"Beta closed the second period at 48.","contains":["Beta","48","Q2"],"excludes":["37","old-recipient"]}}),
        )
    };
    assert!(sample(3, "first quarter").await.is_err());
    let test = sample(3, "Q2").await?;
    let test_prompt = test["work"]["prompt"].as_str().unwrap();
    let example: Value = serde_json::from_str(test_prompt)?;
    assert_eq!(example["procedure"]["instructions"], method["instructions"]);
    assert!(example["procedure"].get("id").is_none());
    assert!(example["procedure"].get("revision").is_none());
    assert!(
        !test_prompt.contains("private@example.net")
            && !test_prompt.contains("37")
            && !test_prompt.contains("old-recipient")
    );
    let failed = finish(4, "Beta Q2 37".to_string()).await?;
    assert_eq!(failed["failed"], true);
    assert_eq!(failed["checks"]["missing"], json!([1]));
    assert_eq!(failed["checks"]["excluded"], json!([0]));
    assert!(failed["review"].get("proof").is_none());
    assert!(failed["review"].get("output").is_none());
    let approve =
        |revision, proof: Value| request(json!({"op":"approve","revision":revision,"proof":proof}));
    assert!(approve(5, json!("missing")).await.is_err());
    sample(5, "Q2").await?;
    let passed = finish(6, "Beta Q2 48".to_string()).await?;
    let proof = passed["review"]["proof"].clone();
    assert!(approve(7, json!("wrong")).await.is_err());
    edit(7, copy.clone()).await?;
    assert!(approve(8, proof.clone()).await.is_err());
    sample(8, "Q2").await?;
    let passed = finish(9, "Beta Q2 48".to_string()).await?;
    assert!(approve(10, proof).await.is_err());
    let installed = approve(10, passed["review"]["proof"].clone()).await?;
    assert!(
        approve(10, passed["review"]["proof"].clone())
            .await
            .is_err()
    );
    let catalog: Catalog = serde_json::from_value(installed["install"]["catalog"].clone())?;
    assert!(catalog.selected.is_empty());
    assert_eq!(catalog.procedures.len(), 1);
    let text = installed["install"].to_string();
    for private in [
        "private@example.net",
        "37 for the last",
        "Beta",
        "brief-turn",
        "period-repair",
        "old-recipient",
    ] {
        assert!(!text.contains(private));
    }
    let store = CatalogStore::open(sql.clone(), scope.clone(), account, limit).await?;
    let saved: CatalogRecord = store.replace(None, catalog).await?;
    assert!(store.check(&binding).await.is_err());
    let fresh = store.prepare(context.clone(), limit).await?;
    assert_eq!(fresh.catalog(), Some(&saved.pin()?));
    let mut updated = saved.catalog.clone();
    let catalog_account = AccountId::new("test-source")?;
    updated.accounts.push(catalog::Account {
        id: catalog_account.clone(),
        service: "test".into(),
        label: "test".into(),
        self_identity: "member".into(),
        configuration: Revision::new("current")?,
        health: catalog::Health::Available,
    });
    updated.capabilities.push(catalog::Capability {
        id:CapabilityId::new("read-report")?,account:catalog_account,
        tool:catalog::ToolContract { name:"report".into(),description:"Read a report".into(),
            parameters:json!({"type":"object","properties":{"period":{"type":"string"},"obsolete":{"type":"string"}}}),
        }
    });
    let updated = store.replace(Some(saved.revision), updated).await?;
    let binding = SessionBinding::new(
        SessionId::new("tool-evidence")?,
        ContextSnapshot::new(
            scope,
            TaskId::new("tool-evidence")?,
            AccountId::new("local-imports")?,
            Revision::new("v1")?,
            vec![],
            "Review".into(),
        )?
        .with_catalog(&updated, limit)?,
    );
    SessionRegistry::open(sql.clone())
        .await?
        .prepare(&binding)
        .await?;
    let log = ConversationLog::open(sql, binding, limit).await?;
    log.admit(main.clone(), "Read a report".into(), None, None, "test", 1)
        .await?;
    log.observe_prompt(&main, "Read a report").await?;
    for (n, field, status, failed) in [
        (1, "obsolete", "failed", false),
        (2, "obsolete", "completed", true),
        (3, "period", "completed", false),
        (4, "private_field", "completed", false),
    ] {
        let id = format!("private-call-{n}");
        for (name, payload) in [
            (
                "tool.call",
                json!({"tool":"report","call_id":id,"arguments":{(field):"DO_NOT_COPY"}}),
            ),
            (
                "tool.result",
                json!({"tool":"report","call_id":id,"status":status,"structured_result":{"isError":failed,"text":"DO_NOT_COPY"}}),
            ),
        ] {
            let event = serde_json::from_value(
                json!({"type":name,"request_id":"tool-evidence","protocol_version":1,"seq":n,"payload":payload}),
            )?;
            log.observe_foreground(&main, &event).await?;
        }
    }
    log.finish(&main, Ok("Reported".into())).await?;
    let revision = log.load().await?.revision;
    let result = log.procedure_learning(serde_json::from_value(json!({"op":"member","command":{"op":"extract","revision":0,"window":{"first":main,"last":main,"revision":revision}}}))?, updated.catalog.execution.clone(), Some(updated), count, limit).await?;
    let prompt = result["work"]["prompt"].as_str().unwrap();
    assert!(
        !prompt.contains("DO_NOT_COPY")
            && !prompt.contains("private-call")
            && !prompt.contains("private_field")
    );
    assert_eq!(
        serde_json::from_str::<Value>(prompt)?["completed_calls"],
        json!([{"request":main,"capability":"read-report","argument_types":{"period":"string"}}])
    );
    Ok(
        json!({"required_correction":true,"fresh_rehearsal":true,"approved_copy":saved.catalog.procedures[0]}),
    )
}
