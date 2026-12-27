use super::*;
use org_harness::conversation::{ConversationLog, CorrectionStatus};
use std::num::NonZeroU32;

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let scope = Scope::new(
        OrganizationId::new("branch")?,
        PrincipalId::new("parent")?,
        ProjectId::new("private")?,
    );
    let owner = scope.principal();
    let mut policy = Policy::local()?;
    policy.scope = scope.clone();
    let limit = policy.workspace_bytes;
    let mut team = Team::open(sql.clone(), policy, "test".into()).await?;
    let session = "019eef00-4049-74cb-b5eb-6e81b2afda09";
    let destination = "019eef00-4049-74cb-b5eb-6e81b2afda08";
    let mut create =
        json!({"op":"session_review","session":session,"role":"executive","previous":null});
    create["digest"] = call(&mut team, owner, create.clone()).await?["digest"].clone();
    create["op"] = json!("session_create");
    call(&mut team, owner, create).await?;
    let binding = team
        .foreground_binding(owner, &SessionId::new(session)?)
        .await?;
    let log = ConversationLog::open(sql.clone(), binding, limit).await?;
    let first = RequestId::new("first")?;
    let second = RequestId::new("second")?;
    let correction = RequestId::new("steer")?;
    log.admit(first.clone(), "choice".into(), None, None, "host", 1)
        .await?;
    log.offer_correction(
        &first,
        correction.clone(),
        "earlier".into(),
        NonZeroU32::new(1).unwrap(),
        true,
        limit.get(),
    )
    .await?;
    log.record_correction(&first, &correction, CorrectionStatus::ModelInput)
        .await?;
    log.finish_foreground(&first, Ok("answer".into())).await?;
    let mut op = json!({"op":"conversation_branch","session":session,"command":{"destination":destination,"request":"first","revision":log.load().await?.revision}});
    let preview = call(&mut team, owner, op.clone()).await?;
    assert_eq!(
        preview["branch"]["transcript"],
        json!([{"role":"user","content":"choice"},{"role":"user","content":"earlier"},{"role":"assistant","content":"answer"}])
    );
    op["command"]["digest"] = preview["digest"].clone();
    log.admit(
        second.clone(),
        "later".into(),
        Some(&first),
        None,
        "host",
        2,
    )
    .await?;
    op["command"]["revision"] = json!(log.load().await?.revision);
    assert!(call(&mut team, owner, op.clone()).await.is_err());
    log.finish_foreground(&second, Ok("newer".into())).await?;
    op["command"]["revision"] = json!(log.load().await?.revision);
    assert!(call(&mut team, owner, op.clone()).await.is_err());
    op["command"]["digest"] = Value::Null;
    let new = call(&mut team, owner, op.clone()).await?;
    assert_eq!(new["branch"]["transcript"], preview["branch"]["transcript"]);
    assert_ne!(new["digest"], preview["digest"]);
    op["command"]["digest"] = new["digest"].clone();
    let made = call(&mut team, owner, op.clone()).await?;
    assert_eq!(call(&mut team, owner, op).await?, made);
    let child = team
        .foreground_binding(owner, &SessionId::new(destination)?)
        .await?;
    assert!(child.context().attachments().is_empty());
    assert!(!serde_json::to_string(&child)?.contains("earlier"));
    assert_eq!(child.branch().unwrap().read(&*sql, &child).await?.len(), 3);
    assert!(
        ConversationLog::open(sql, child, limit)
            .await?
            .load()
            .await?
            .turns
            .is_empty()
    );
    Ok(())
}
