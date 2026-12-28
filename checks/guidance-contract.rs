use super::*;
use remorse::memory::*;

fn review() -> SharedReview {
    SharedReview {
        evidence: "Checked the operating procedure".into(),
        uncertainty: "Recheck the account before use".into(),
    }
}

fn decision(offer: &Value, request: &str) -> Value {
    let review = review();
    json!({"op":"guidance_approve","approval":offer["approval"],"request":request,"at_ms":42,
        "review":{"evidence":review.evidence,"uncertainty":review.uncertainty}})
}

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    let writer = PrincipalId::new("writer")?;
    let project = ProjectId::new("project")?;
    policy.scope = Scope::new(
        OrganizationId::new("guidance")?,
        owner.clone(),
        project.clone(),
    );
    let space = MemoryScope::organization(&policy.scope);
    let memory = MemoryStore::open(sql.clone()).await?;
    let access = MemoryAccess::personal(policy.scope.clone()).with_organization(Access::Write);
    let scoped = memory.scoped(access);
    let mut earlier = Guidance {
        pack: MemoryId::new("executive")?,
        id: MemoryId::new("prepare-followup")?,
        title: "Earlier procedure".into(),
        summary: "Before the revision".into(),
        document: "Check the current destination.".into(),
    };
    let GuidancePreview::Offer { approval, .. } = scoped.preview_guidance(&earlier, None).await?
    else {
        panic!("missing install offer")
    };
    assert_eq!(approval.change, GuidanceChange::Install {});
    assert!(scoped.inspect(&space, &earlier.id).await.is_err());
    let install = RequestId::new("opt-in")?;
    let mut changed_build = earlier.clone();
    changed_build.document.push_str(" Check for duplicates.");
    assert!(
        scoped
            .approve_guidance(&changed_build, &approval, install.clone(), 1, review())
            .await
            .is_err()
    );
    let other = Scope::new(
        OrganizationId::new("other")?,
        owner.clone(),
        project.clone(),
    );
    let other = memory.scoped(MemoryAccess::personal(other).with_organization(Access::Write));
    assert!(
        other
            .approve_guidance(&earlier, &approval, install.clone(), 1, review())
            .await
            .is_err()
    );
    assert!(
        memory
            .scoped(MemoryAccess::personal(policy.scope.clone()).with_organization(Access::Read))
            .preview_guidance(&earlier, None)
            .await
            .is_err()
    );
    scoped
        .approve_guidance(&earlier, &approval, install, 1, review())
        .await?;
    assert!(matches!(
        scoped.preview_guidance(&earlier, None).await?,
        GuidancePreview::Unchanged {}
    ));
    earlier.pack = MemoryId::new("other-pack")?;
    assert!(matches!(
        scoped.preview_guidance(&earlier, None).await?,
        GuidancePreview::Independent {}
    ));

    let mut team = Team::open(sql.clone(), policy.clone(), "owner-token".into()).await?;
    team.handle(
        &owner,
        Operation::TeamSet {
            revision: 1,
            principal: writer.clone(),
            membership: Membership::Active {
                project,
                project_access: Access::Read,
                organization_access: Access::Write,
            },
        },
    )
    .await?;
    let preview = json!({"op":"guidance_preview","id":earlier.id});
    let read = json!({"op":"memory_read","audience":"organization","id":earlier.id});
    let old = call(&mut team, &owner, preview.clone()).await?;
    assert_eq!(
        old["approval"]["change"],
        json!({"action":"upgrade","revision":1})
    );
    assert_eq!(
        old["current"],
        call(&mut team, &writer, read.clone()).await?
    );
    assert!(
        old["proposed"]["document"]
            .as_str()
            .unwrap()
            .contains("independent readback")
    );
    let stale = decision(&old, "stale");
    assert!(call(&mut team, &writer, preview.clone()).await.is_err());
    assert!(call(&mut team, &writer, stale.clone()).await.is_err());
    let mut changed = stale.clone();
    changed["approval"]["digest"] = json!(approval.digest);
    assert!(call(&mut team, &owner, changed).await.is_err());
    let mut blank = stale.clone();
    blank["review"]["uncertainty"] = json!(" ");
    assert!(call(&mut team, &owner, blank).await.is_err());
    let mut edit = json!({"op":"memory_write","audience":"organization","id":earlier.id,"expected":1,
        "title":earlier.title,"kind":"procedure","summary":earlier.summary,"document":"Our own procedure",
        "request":"human-edit","at_ms":21,"review":stale["review"]});
    call(&mut team, &writer, edit.clone()).await?;
    assert!(call(&mut team, &owner, stale.clone()).await.is_err());
    assert_eq!(
        call(&mut team, &owner, preview.clone()).await?,
        json!({"status":"edited"})
    );
    assert_eq!(
        call(&mut team, &owner, read.clone()).await?["state"]["note"]["document"],
        edit["document"]
    );
    edit["document"] = json!(earlier.document);
    edit["request"] = json!("changed-review");
    edit["expected"] = json!(2);
    edit["review"]["evidence"] = json!("Local amendment");
    call(&mut team, &writer, edit.clone()).await?;
    assert_eq!(
        call(&mut team, &owner, preview.clone()).await?["status"],
        "edited"
    );
    edit["request"] = json!("revert");
    edit["expected"] = json!(3);
    edit["review"] = stale["review"].clone();
    call(&mut team, &writer, edit.clone()).await?;
    let upgrade = call(&mut team, &owner, preview.clone()).await?;
    assert_eq!(
        upgrade["approval"]["change"],
        json!({"action":"upgrade","revision":4})
    );
    assert!(call(&mut team, &owner, stale).await.is_err());
    let accept = decision(&upgrade, "upgrade");
    let receipt = call(&mut team, &owner, accept.clone()).await?;
    assert_eq!(receipt["revision"], 5);
    drop(team);
    let mut team = Team::open(sql.clone(), policy.clone(), "next-token".into()).await?;
    assert_eq!(call(&mut team, &owner, accept.clone()).await?, receipt);
    let mut collision = accept.clone();
    collision["review"]["evidence"] = json!("different");
    assert!(call(&mut team, &owner, collision).await.is_err());
    assert_eq!(
        call(&mut team, &owner, preview.clone()).await?,
        json!({"status":"unchanged"})
    );
    let stored = call(&mut team, &writer, read.clone()).await?;
    assert_eq!(
        stored["state"]["note"]["document"],
        upgrade["proposed"]["document"]
    );
    assert_eq!(stored["state"]["note"]["provenance"]["principal"], "owner");
    let search = json!({"op":"memory_search","audience":"organization","query":"follow-up"});
    let index = call(&mut team, &writer, search.clone()).await?;
    assert_eq!(index["entries"][0]["revision"], 5);
    assert!(!index.to_string().contains("independent readback"));
    let forget = json!({"op":"memory_forget","audience":"organization","id":earlier.id,"expected":5,"request":"remove","at_ms":45});
    call(&mut team, &writer, forget.clone()).await?;
    drop(team);
    let mut team = Team::open(sql.clone(), policy, "last-token".into()).await?;
    assert_eq!(
        call(&mut team, &owner, preview.clone()).await?,
        json!({"status":"withdrawn","revision":6})
    );
    assert!(call(&mut team, &owner, accept).await.is_err());
    assert_eq!(call(&mut team, &owner, search).await?["entries"], json!([]));
    let mut restore = preview.clone();
    restore["restore"] = json!(5);
    assert!(call(&mut team, &owner, restore.clone()).await.is_err());
    restore["restore"] = json!(6);
    let offer = call(&mut team, &owner, restore).await?;
    assert_eq!(
        offer["approval"]["change"],
        json!({"action":"restore","revision":6})
    );
    assert_eq!(
        call(&mut team, &writer, read).await?["state"],
        json!({"state":"forgotten"})
    );
    let restored = call(&mut team, &owner, decision(&offer, "restore")).await?;
    call(&mut team, &writer, forget).await?;
    assert_eq!(
        call(&mut team, &owner, preview.clone()).await?["status"],
        "unchanged"
    );

    let mut separate = Policy::local()?;
    separate.scope = other.access().scope().clone();
    let mut team = Team::open(sql, separate, "independent".into()).await?;
    let initial = call(&mut team, &owner, preview.clone()).await?;
    edit["expected"] = Value::Null;
    for field in ["title", "summary", "document"] {
        edit[field] = initial["proposed"][field].clone();
    }
    call(&mut team, &owner, edit).await?;
    assert!(
        call(&mut team, &owner, decision(&initial, "late-install"))
            .await
            .is_err()
    );
    assert_eq!(
        call(&mut team, &owner, preview).await?,
        json!({"status":"independent"})
    );
    Ok(json!({"upgrade":receipt,"restore":restored,"index":index,"preview":upgrade["approval"]}))
}
