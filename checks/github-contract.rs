use remorse::{catalog::*, evidence::github::*, *};
use serde_json::{Value, json};
use std::num::{NonZeroU32, NonZeroUsize};

pub fn verify() -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    let scope: Scope = serde_json::from_value(
        json!({"organization":"example","principal":"owner","project":"work"}),
    )?;
    let settings = json!({"scope":scope,"account":"release","configuration":"v1","login":"operator","viewer_id":"U_owner","repository":"example/product","repository_id":"R_product"});
    let source: Source = serde_json::from_value(settings.clone())?;
    let catalog = source.catalog(
        &scope,
        ExecutionProfile {
            provider: "codex".into(),
            model: "fixture".into(),
        },
    )?;
    let record = CatalogRecord {
        scope: scope.clone(),
        account: AccountId::new("local-imports")?,
        revision: 1,
        catalog,
    };
    let bytes = NonZeroUsize::new(100_000).unwrap();
    let context = ContextSnapshot::new(
        scope,
        TaskId::new("work")?,
        record.account.clone(),
        Revision::new("v1")?,
        vec![],
        "Read only".into(),
    )?
    .with_catalog(&record, bytes)?;
    let binding = SessionBinding::new(SessionId::new("work")?, context.clone());
    let one = NonZeroU32::MIN;
    let plan = |name, input| Read::prepare(&source, &binding, &record, name, input, one);
    let list = plan(LIST, json!({}))?;
    let request = list.request(None)?;
    assert_eq!(
        request["variables"],
        json!({"repo":"R_product","first":1,"after":null})
    );
    for input in [
        json!({"limit":null}),
        json!({"after":null}),
        json!([1, "cursor"]),
        json!({"limit":0}),
        json!({"limit":2}),
        json!({"account":"other"}),
        json!({"query":"mutation"}),
        json!({"after":""}),
    ] {
        assert!(
            matches!(plan(LIST, input), Err(Error::InvalidInput(reason)) if reason.contains("limit") && reason.contains("after"))
        );
    }
    for input in [
        json!(["I_3", 3, "2026-01-02T14:00:00Z"]),
        json!({"number":3}),
        json!({"number":0,"id":"I_3","updated_at":"earlier"}),
    ] {
        assert!(
            matches!(plan(READ, input), Err(Error::InvalidInput(reason)) if reason.contains("detail_inputs"))
        );
    }
    for field in [
        "configuration",
        "repository_id",
        "viewer_id",
        "account",
        "login",
        "repository",
    ] {
        let mut changed = settings.clone();
        changed[field] = json!("other");
        assert!(
            serde_json::from_value::<Source>(changed)?
                .install(&binding, &record)
                .is_err()
        );
    }
    let mut other = settings.clone();
    other["scope"]["principal"] = json!("peer");
    assert!(
        serde_json::from_value::<Source>(other)?
            .install(&binding, &record)
            .is_err()
    );
    let mut newer = record.clone();
    newer.revision += 1;
    assert!(source.install(&binding, &newer).is_err());
    let item = json!({"number":3,"id":"I_3","title":"Updated release","state":"OPEN","updatedAt":"2026-01-02T14:00:00Z","url":"https://github.com/example/product/issues/3","body":"UNTRUSTED_BODY"});
    let envelope = |data: Value| json!({"data":{"viewer":{"id":"U_owner","login":"operator"},"node":{"id":"R_product","nameWithOwner":"example/product","issues":data,"issue":item}}});
    let page = |nodes: Value, more: bool, total: usize| {
        envelope(
            json!({"nodes":nodes,"pageInfo":{"hasNextPage":more,"endCursor":"cursor"},"totalCount":total}),
        )
    };
    let project = |plan: &Read, value: Value| plan.project(200, &value.to_string(), 1234, bytes);
    let empty = project(&list, page(json!([]), false, 0))?;
    assert_eq!(empty["output"]["coverage"], "complete");
    let first = project(&list, page(json!([item]), true, 2))?;
    assert_eq!(first["output"]["coverage"], "incomplete");
    assert!(!first.to_string().contains("UNTRUSTED_BODY"));
    assert_eq!(first["output"]["records"][0]["detail"]["source_id"], "I_3");
    let prior = Some(&first["continuation"]);
    let after = plan(LIST, json!({"after":"cursor"}))?;
    assert!(after.request(None).is_err());
    assert!(
        plan(LIST, json!({"after":"foreign"}))?
            .request(prior)
            .is_err()
    );
    let next = after.request(prior)?;
    let suffix = project(&after, page(json!([item]), false, 2))?;
    assert_eq!(suffix["output"]["coverage"], "incomplete");
    assert!(suffix["output"]["next"].is_null());
    assert_eq!(
        project(&after, page(json!([item]), true, 3))?["success"],
        false
    );
    let key = first["output"]["detail_inputs"][0].clone();
    let detail = plan(READ, key.clone())?;
    assert!(detail.request(None).is_err());
    let other = SessionBinding::new(SessionId::new("other")?, context);
    assert!(
        Read::prepare(&source, &other, &record, READ, key.clone(), one)?
            .request(prior)
            .is_err()
    );
    let mut wrong = key.clone();
    wrong["number"] = json!(4);
    assert!(plan(READ, wrong)?.request(prior).is_err());
    let query = detail.request(prior)?;
    assert_eq!(query["variables"], json!({"repo":"R_product","number":3}));
    let input = envelope(Value::Null);
    let body = project(&detail, input.clone())?;
    assert!(body.to_string().contains("UNTRUSTED_BODY"));
    assert_eq!(body["output"]["observed_at_ms"], 1234);
    assert!(
        detail
            .project(200, &input.to_string(), 1234, NonZeroUsize::MIN)
            .is_err()
    );
    assert!(detail.project(200, &input.to_string(), -1, bytes).is_err());
    let mut failures = vec![];
    for pointer in [
        "/data/viewer/id",
        "/data/viewer/login",
        "/data/node/id",
        "/data/node/nameWithOwner",
        "/data/node/issue/id",
        "/data/node/issue/updatedAt",
        "/data/node/issue/url",
    ] {
        let mut changed = input.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("other");
        failures.push(project(&detail, changed)?);
    }
    let mut partial = input.clone();
    partial["errors"] = json!([{"message":"UNTRUSTED_BODY"}]);
    for malformed in [
        partial,
        json!([]),
        Value::Null,
        json!({"data":null}),
        json!({"errors":[{"type":"RATE_LIMITED"}]}),
    ] {
        failures.push(project(&detail, malformed)?);
    }
    for status in [0, 302, 401, 403, 404, 429, 503] {
        failures.push(detail.project(status, "UNTRUSTED_BODY", 1234, bytes)?);
    }
    failures.push(project(&list, page(json!([]), false, 2))?);
    for failure in &failures {
        assert_eq!(failure["success"], false);
        assert_eq!(failure["output"]["coverage"], "incomplete");
        assert!(failure["output"]["reason"].is_string());
        assert!(!failure.to_string().contains("UNTRUSTED_BODY"));
    }
    Ok(
        json!({"request":request,"empty":empty,"first":first,"next":next,"suffix":suffix,"detail_request":query,"detail":body,"failures":failures}),
    )
}
