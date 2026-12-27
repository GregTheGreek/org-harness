use super::*;
use nanocode_durability_core::{SqlAccess, SqlStatement};
use org_harness::evidence::{
    CompactRecord, Detail, PageResult, SourceCoverage, SourceFailure, SourcePage,
    deferred::{Observation, Request, Status, Step},
};

fn waiting(expected: u64, ticket: &str) -> Step {
    Step::Report {
        expected,
        observation: Observation::Waiting {
            ticket: ticket.into(),
        },
    }
}

fn report(expected: u64, ticket: &str, page: SourcePage<CompactRecord>) -> Step {
    Step::Report {
        expected,
        observation: Observation::Page {
            ticket: ticket.into(),
            page,
        },
    }
}

pub(super) fn verify(
    sql: Arc<dyn Sql + Send + Sync>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>>>> {
    Box::pin(run(sql))
}

async fn run(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    policy.scope = Scope::new(
        OrganizationId::new("deferred")?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "credential".into()).await?;
    let owner = team.authenticate("credential").await?;
    let mut catalog: Catalog = serde_json::from_value(json!({
        "execution":{"provider":"codex","model":"fixture-model"},
        "accounts":[{"id":"source","service":"records","label":"Private source","self_identity":"member","configuration":"v1","health":{"status":"available"}}],
        "capabilities":[{"id":"lookup","account":"source","tool":{"name":"lookup","description":"Read matching records","parameters":{"type":"object"}}}],
        "procedures":[],"selected":[],"writing":null
    }))?;
    call(
        &mut team,
        &owner,
        json!({"op":"catalog_replace","expected":null,"catalog":catalog}),
    )
    .await?;
    let session = SessionId::new("019eef00-4049-74cb-b5eb-6e81b2afdb31")?;
    let mut create =
        json!({"op":"session_review","session":session,"role":"executive","previous":null});
    create["digest"] = call(&mut team, &owner, create.clone()).await?["digest"].clone();
    create["op"] = json!("session_create");
    call(&mut team, &owner, create).await?;
    let request = Request {
        id: RequestId::new("lookup-1")?,
        account: catalog.accounts[0].clone(),
        capability: catalog.capabilities[0].clone(),
        arguments: json!({"term":"private-query"}),
    };
    assert!(
        team.deferred_read(&owner, &session, &request, Step::Claim)
            .await
            .is_err()
    );
    let registry = SessionRegistry::open(sql.clone()).await?;
    let binding = team.foreground_binding(&owner, &session).await?;
    registry.claim_start(&binding).await?;
    let mut wrong = request.clone();
    wrong.account.configuration = Revision::new("changed")?;
    assert!(
        team.deferred_read(&owner, &session, &wrong, Step::Claim)
            .await
            .is_err()
    );
    wrong = request.clone();
    wrong.capability.tool.name = "other".into();
    assert!(
        team.deferred_read(&owner, &session, &wrong, Step::Claim)
            .await
            .is_err()
    );
    let step = |command| team.deferred_read(&owner, &session, &request, command);
    assert!(step(Step::Read).await.is_err());
    assert_eq!(step(Step::Claim).await?.status, Status::Claimed);
    assert_eq!(step(Step::Claim).await?.status, Status::Unconfirmed);
    wrong = request.clone();
    wrong.arguments["term"] = json!("different");
    assert!(
        team.deferred_read(&owner, &session, &wrong, Step::Claim)
            .await
            .is_err()
    );
    for invalid in [" ", " run", "run\n", "a\0b"] {
        assert!(step(waiting(1, invalid)).await.is_err());
    }
    let wait = step(waiting(1, "run")).await?;
    assert_eq!(
        wait.status,
        Status::Waiting {
            ticket: "run".into()
        }
    );
    assert_eq!(step(waiting(1, "run")).await?, wait);
    assert!(step(waiting(1, "other")).await.is_err());
    assert_eq!(step(waiting(2, "run")).await?.revision, 3);
    drop(team);
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "restart".into()).await?;
    let step = |command| team.deferred_read(&owner, &session, &request, command);
    let current = step(Step::Read).await?;
    assert_eq!(current.revision, 3);
    assert_eq!(current.status, wait.status);
    assert!(
        team.deferred_read(&PrincipalId::new("peer")?, &session, &request, Step::Read)
            .await
            .is_err()
    );
    let page = |after: Option<&str>, next: Option<&str>, ids: &[&str]| SourcePage {
        account: request.account.id.clone(),
        binding_revision: request.account.configuration.clone(),
        requested_cursor: after.map(String::from),
        observed_at_ms: 1,
        result: PageResult::Available {
            records: ids
                .iter()
                .map(|id| CompactRecord {
                    id: (*id).into(),
                    summary: "Untrusted evidence".into(),
                    provenance: vec![format!("source/{id}")],
                    omissions: vec![],
                    detail: Detail::Unavailable {
                        reason: "No detail".into(),
                    },
                })
                .collect(),
            next: next.map(String::from),
        },
    };
    let first = page(None, Some("next"), &["one"]);
    let mut wrong_page = first.clone();
    wrong_page.account = AccountId::new("elsewhere")?;
    assert!(step(report(3, "run", wrong_page)).await.is_err());
    assert!(step(report(3, "different", first.clone())).await.is_err());
    let rival = Team::open_hosted(sql.clone(), policy.clone(), "rival".into()).await?;
    assert_eq!(
        rival
            .deferred_read(&owner, &session, &request, Step::Read)
            .await?,
        current
    );
    let partial = step(report(3, "run", first.clone())).await?;
    assert!(
        matches!(&partial.status,Status::Results {coverage:SourceCoverage::Incomplete {next:Some(cursor),records,..},..} if cursor=="next" && records.len()==1)
    );
    assert_eq!(
        rival
            .deferred_read(&owner, &session, &request, report(3, "run", first.clone()))
            .await?,
        partial
    );
    assert!(
        rival
            .deferred_read(
                &owner,
                &session,
                &request,
                report(3, "run", page(None, None, &[]))
            )
            .await
            .is_err()
    );
    assert!(
        step(report(4, "run", page(Some("wrong"), None, &[])))
            .await
            .is_err()
    );
    assert!(
        step(report(4, "run", page(Some("next"), Some("next"), &[])))
            .await
            .is_err()
    );
    assert!(
        step(report(4, "run", page(Some("next"), None, &["one"])))
            .await
            .is_err()
    );
    let complete = step(report(4, "run", page(Some("next"), None, &["two"]))).await?;
    assert!(
        matches!(&complete.status,Status::Results {coverage:SourceCoverage::Complete {records,pages:2,..},..} if records.len()==2)
    );
    assert!(step(report(5, "run", page(None, None, &[]))).await.is_err());
    assert_eq!(step(Step::Claim).await?, complete);
    let mut failure = page(Some("next"), None, &[]);
    failure.result = PageResult::Unavailable {
        kind: SourceFailure::Permission,
        repair: "Check connection".into(),
    };
    for id in ["none", "failed", "rejected"] {
        let mut another = request.clone();
        another.id = RequestId::new(id)?;
        let other = |command| team.deferred_read(&owner, &session, &another, command);
        other(Step::Claim).await?;
        if id == "rejected" {
            let rejected = other(Step::Report {
                expected: 1,
                observation: Observation::Rejected {
                    kind: SourceFailure::Authentication,
                    repair: "Reconnect".into(),
                },
            })
            .await?;
            assert!(matches!(rejected.status, Status::Rejected { .. }));
            assert!(other(waiting(2, id)).await.is_err());
        } else {
            other(waiting(1, id)).await?;
            if id == "none" {
                let empty = other(report(2, id, page(None, None, &[]))).await?;
                assert!(
                    matches!(empty.status,Status::Results {coverage:SourceCoverage::Complete{records,..},..} if records.is_empty())
                );
            } else {
                other(report(2, id, first.clone())).await?;
                let failed = other(report(3, id, failure.clone())).await?;
                assert!(
                    matches!(failed.status,Status::Failed {kind:SourceFailure::Permission,records,..} if records.len()==1)
                );
            }
        }
    }
    catalog.accounts[0].configuration = Revision::new("v2")?;
    call(
        &mut team,
        &owner,
        json!({"op":"catalog_replace","expected":1,"catalog":catalog}),
    )
    .await?;
    assert!(
        team.deferred_read(&owner, &session, &request, Step::Read)
            .await
            .is_err()
    );
    registry.delete(&policy.scope, &session).await?;
    let rows = sql
        .run(
            SqlAccess::Read,
            "deferred.erased",
            &[SqlStatement {
                sql: "SELECT request FROM org_deferred_reads WHERE session_id=$1",
                params: vec![session.as_str()],
            }],
        )
        .await?;
    assert!(rows[0].is_empty());
    Ok(())
}
