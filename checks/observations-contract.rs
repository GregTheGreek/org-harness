use super::*;
use org_harness::evidence::{
    PageResult, SourcePage, SourceReader, ThreadMatch, ThreadRoster, observed_shape,
};

pub(super) async fn verify(brain: &Brain, tools: &[FunctionTool]) -> Result {
    let account = Account {
        id: AccountId::new("roster")?,
        configuration: Revision::new("rev1")?,
        label: "Roster".into(),
        service: "directory".into(),
        self_identity: "me".into(),
        health: Health::Available,
    };
    let roster = |id: &str, members: &[&str]| ThreadRoster {
        thread: id.into(),
        members: members.iter().map(|s| s.to_string()).collect(),
    };
    let page = |records, cursor: Option<&str>, next: Option<&str>| SourcePage {
        account: account.id.clone(),
        binding_revision: account.configuration.clone(),
        requested_cursor: cursor.map(str::to_owned),
        observed_at_ms: 1,
        result: PageResult::Available {
            records,
            next: next.map(str::to_owned),
        },
    };
    let mut reader = SourceReader::new(account.id.clone(), account.configuration.clone());
    let pair = ["b".into(), "a".into(), "a".into()];
    let first = roster("one", &["me", "a", "b"]);
    reader.accept(page(vec![first.clone()], None, Some("next")))?;
    assert!(reader.find_thread(&account, &pair).is_err());
    reader.accept(page(
        vec![first.clone(), roster("two", &["a", "b", "c"])],
        Some("next"),
        None,
    ))?;
    assert_eq!(
        reader.find_thread(&account, &pair)?,
        ThreadMatch::Unique {
            thread: "one".into()
        }
    );
    assert_eq!(
        reader.find_thread(&account, &["A".into(), "b".into()])?,
        ThreadMatch::Missing
    );
    assert!(reader.find_thread(&account, &["me".into()]).is_err());
    let mut changed = account.clone();
    changed.configuration = Revision::new("rebound")?;
    assert!(reader.find_thread(&changed, &pair).is_err());
    for (id, members) in [
        ("three", vec!["b", "a"]),
        ("one", vec!["c"]),
        ("other", vec![""]),
    ] {
        let mut other = SourceReader::new(account.id.clone(), account.configuration.clone());
        other.accept(page(vec![first.clone(), roster(id, &members)], None, None))?;
        let result = other.find_thread(&account, &pair);
        if id == "three" {
            assert_eq!(
                result?,
                ThreadMatch::Ambiguous {
                    threads: vec!["one".into(), "three".into()]
                }
            );
        } else {
            assert!(result.is_err());
        }
    }

    let sample = json!({"rows":[{"x.y":"PRIVATE_CELL"},{"x.y":null,"amount":1}],"empty":[]});
    let shape = observed_shape(&sample, NonZeroU32::new(12).unwrap());
    assert_eq!(shape["truncated"], false);
    assert_eq!(shape["candidate_collections"][0]["items"], 0);
    assert_eq!(shape["candidate_collections"][1]["items"], 2);
    assert_eq!(
        shape["scalar_paths"][1],
        json!({"path":["rows",null,"x.y"],"types":["null","string"]})
    );
    assert!(!shape.to_string().contains("PRIVATE_CELL"));
    let inspect = |input| call(tools, "org_inspect_shape", input, "legacy", "legacy");
    for (tool, input) in [
        ("org_inspect_shape", json!({"sample":{"value":{}}})),
        ("org_captures_recent", json!({})),
        ("artifacts_list", json!({})),
    ] {
        assert!(
            call(tools, tool, input, "legacy", "foreign-root")
                .await
                .is_err()
        );
    }
    let compact = inspect(json!({"sample":{"value":sample}})).await?;
    assert_eq!(compact["truncated"], true);
    assert_eq!(compact["stats"]["paths"], 1);
    assert!(
        inspect(json!({"tool":"external","arguments":{}}))
            .await
            .is_err()
    );
    assert!(
        inspect(json!({"artifact":{"id":"data","revision":1},"sample":{"value":{}}}))
            .await
            .is_err()
    );
    let save = |expected, value: Value| {
        call(
            tools,
            "artifacts_write",
            json!({"id":"data","expected":expected,"document":{"title":"Data","summary":"A sample","kind":"json","evidence":"Selected sample","uncertainty":"Incomplete","body":value.to_string()}}),
            "legacy",
            "legacy",
        )
    };
    save(Value::Null, sample).await?;
    save(json!(1), json!([])).await?;
    let read = |revision| inspect(json!({"artifact":{"id":"data","revision":revision}}));
    let original = read(1).await?;
    assert_eq!(original["artifact"]["revision"], 1);
    assert_eq!(original["truncated"], true);
    assert!(!original.to_string().contains("PRIVATE_CELL"));
    assert_eq!(read(2).await?["truncated"], false);
    assert!(read(3).await.is_err());
    assert!(read(0).await.is_err());
    assert_eq!(
        brain
            .artifacts()
            .read(&ArtifactId::new("data")?, None)
            .await?
            .info
            .revision,
        2
    );
    Ok(())
}
