use nanocode_durability_core::Sql;
use org_harness::{
    catalog::{Catalog, CatalogRecord, ExecutionProfile},
    conversation::{ConversationLog, CorrectionStatus},
    procedures::Procedure,
    prompt::{TurnContext, WorkspaceContext},
    *,
};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Fixture {
    catalog: CatalogRecord,
    items: NonZeroU32,
    limit: NonZeroUsize,
}

impl Fixture {
    async fn example(
        &self,
        sql: Arc<dyn Sql + Send + Sync>,
        id: &str,
    ) -> Result<(ConversationLog, Value)> {
        let binding = SessionBinding::new(
            SessionId::new(id)?,
            ContextSnapshot::new(
                self.catalog.scope.clone(),
                TaskId::new(id)?,
                self.catalog.account.clone(),
                Revision::new("v1")?,
                vec![],
                "Review".into(),
            )?
            .with_catalog(&self.catalog, self.limit)?,
        );
        SessionRegistry::open(sql.clone())
            .await?
            .prepare(&binding)
            .await?;
        let store = ConversationLog::open(sql, binding.clone(), self.limit).await?;
        let request = RequestId::new("period-use")?;
        let prompt = format!("/period Report {id}");
        let block = TurnContext::new(
            &binding,
            1,
            1,
            WorkspaceContext::LocalImports {
                revision: 1,
                source_count: 0,
                learning_enabled: false,
                attention_enabled: false,
            },
            vec![],
        )?
        .with_catalog(&binding, Some(&self.catalog))?
        .with_invocation(&binding, &self.catalog, &prompt)?
        .render(self.limit)?;
        store
            .admit(request.clone(), prompt.clone(), None, None, "test", 1)
            .await?;
        store.observe_prompt(&request, &prompt).await?;
        assert!(
            store
                .observe_procedure(&request, std::slice::from_ref(&block), |p, b| p == prompt
                    && b == block)
                .await?
        );
        let fix = RequestId::new("correction-private")?;
        store
            .offer_correction(
                &request,
                fix.clone(),
                "Apply the agreed close timestamp".into(),
                self.items,
                true,
                self.limit.get(),
            )
            .await?;
        store
            .record_correction(&request, &fix, CorrectionStatus::ModelInput)
            .await?;
        store
            .offer_correction(
                &request,
                RequestId::new("unsent")?,
                "Unobserved exception".into(),
                self.items,
                false,
                self.limit.get(),
            )
            .await?;
        store
            .finish(&request, Ok(format!("Closed for {id}")))
            .await?;
        let window =
            json!({"first":request,"last":request,"revision":store.load().await?.revision});
        Ok((store, window))
    }

    async fn run(&self, store: &ConversationLog, step: Value) -> Result<Value> {
        Ok(store
            .procedure_learning(
                serde_json::from_value(step)?,
                self.catalog.catalog.execution.clone(),
                Some(self.catalog.clone()),
                self.items,
                self.limit,
            )
            .await?)
    }

    async fn join(
        &self,
        store: &ConversationLog,
        prior: &ConversationLog,
        step: Value,
    ) -> Result<Value> {
        let plan = self.run(store, step.clone()).await?;
        let read = plan["reads"][0].clone();
        assert!(!read.is_null());
        let case = self
            .run(prior, json!({"op":"evidence","read":read}))
            .await?;
        assert!(!case.to_string().contains("Unobserved exception"));
        self.run(store, json!({"op":"collected","step":step,"cases":[case]}))
            .await
    }
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let id = ProcedureId::new("period")?;
    let fixture = Fixture {
        limit: NonZeroUsize::new(100_000).unwrap(),
        items: NonZeroU32::new(10).unwrap(),
        catalog: CatalogRecord {
            scope: Scope::new(
                OrganizationId::new("refinement")?,
                PrincipalId::new("member")?,
                ProjectId::new("private")?,
            ),
            account: AccountId::new("work")?,
            revision: 5,
            catalog: Catalog {
                execution: ExecutionProfile {
                    provider: "codex".into(),
                    model: "fixture".into(),
                },
                accounts: vec![],
                capabilities: vec![],
                writing: None,
                selected: vec![id.clone()],
                procedures: vec![Procedure {
                    id: id.clone(),
                    revision: Revision::new("old")?,
                    title: "Period".into(),
                    description: "Check totals".into(),
                    required: vec![],
                    instructions: "Inspect the current period".into(),
                }],
            },
        },
    };
    let (prior, old) = fixture.example(sql.clone(), "prior-account").await?;
    let (current, new) = fixture.example(sql, "new-account").await?;
    let run = |step| fixture.join(&current, &prior, step);
    let control = |cmd: Value| run(json!({"op":"member","command":cmd}));
    let start = json!({"op":"refine","revision":0,"id":id,"expected":"old","window":new,"prior":[{"session":"prior-account","window":old}]});
    let first = control(start).await?;
    let prompt = first["work"]["prompt"].as_str().unwrap();
    assert_eq!(
        prompt.matches("Apply the agreed close timestamp").count(),
        2
    );
    assert!(!prompt.contains("Unobserved exception"));
    let finish =
        |revision, answer: String| run(json!({"op":"finish","revision":revision,"answer":answer}));
    let proposal = |evidence: Value| {
        json!({"decision":"revise","why":"Two independent repairs","evidence":evidence,
        "questions":["Which periods?","Which checks?"],"inputs":{"ledger":"Reporting ledger"},"steps":["Use the close timestamp."],
        "output":"Total","checks":["Confirm closure"]}).to_string()
    };
    assert!(
        finish(1, proposal(json!(["example-1", "example-1"])))
            .await
            .is_err()
    );
    let proposed = finish(1, proposal(json!(["example-1", "example-2"]))).await?;
    let copy = proposed["review"]["proposal"]["copy"].clone();
    let edit = |rev, copy: Value| control(json!({"op":"edit","revision":rev,"copy":copy}));
    let mut leak = copy.clone();
    leak["output"] = json!("Log correction-private");
    assert!(edit(2, leak).await.is_err());
    edit(2, copy.clone()).await?;
    let rehearse = |revision, ledger: &str, facts: &str| {
        control(
            json!({"op":"rehearse","revision":revision,"sample":{"inputs":{"ledger":ledger},"facts":facts,"contains":["closed"],"excludes":["draft"]}}),
        )
    };
    let check = |rev| control(json!({"op":"approve","revision":rev,"proof":"bad"}));
    rehearse(3, "North", "North closed at 31").await?;
    let one = finish(4, "North closed at 31".into()).await?;
    assert_eq!(one["review"]["status"], "edited");
    assert!(check(5).await.is_err());
    assert!(rehearse(5, "South", "north   CLOSED at 31").await.is_err());
    rehearse(5, "South", "South closed at 10").await?;
    let failed = finish(6, "draft".into()).await?;
    assert_eq!(failed["failed"], true);
    assert!(check(7).await.is_err());
    let reset = edit(7, copy).await?;
    assert!(reset["review"]["change"]["regression"].is_null());
    rehearse(8, "North", "North closed at 31").await?;
    finish(9, "North closed at 31".into()).await?;
    rehearse(10, "South", "South closed at 10").await?;
    let ready = finish(11, "South closed at 10".into()).await?;
    let proof = &ready["review"]["proof"];
    assert!(proof.is_string());
    let request = RequestId::new("late-change")?;
    prior
        .admit(
            request.clone(),
            "Correction withdrawn".into(),
            Some(&RequestId::new("period-use")?),
            None,
            "test",
            2,
        )
        .await?;
    prior.finish(&request, Ok("Acknowledged".into())).await?;
    assert!(
        control(json!({"op":"approve","revision":12,"proof":proof}))
            .await
            .is_err()
    );
    let saved = fixture
        .run(&current, json!({"op":"member","command":{"op":"read"}}))
        .await?;
    assert_eq!(saved["review"]["status"], "ready");
    assert!(saved["install"].is_null());
    Ok(json!({"frozen_sources":true,"regression_reset":true,"withdrawal_blocks_approval":true}))
}
