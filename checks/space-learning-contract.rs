use super::*;
use remorse::{
    records::{Command, RecordStore, LearningState},
    memory::MemoryStore,
};

pub async fn verify(
    sql: Arc<dyn Sql + Send + Sync>,
    team: &mut Team,
    directory: &OrganizationStore,
    owner: &PrincipalId,
    peer: &PrincipalId,
) -> Result<()> {
    let space = SpaceId::new("shared-work")?;
    let op = |command: Value| json!({"op":"space_learning","space":space,"command":command});
    let queue = op(json!({"op":"read"}));
    let sent = call(team,owner,json!({"op":"space_send","space":space,"request":"post","text":"# Status\nThe release is on hold.\n# Timing\nAwait review."})).await?;
    let propose = op(json!({"op":"propose","revision":0,"seq":sent["seq"],"request":"post"}));
    assert!(call(team, peer, propose.clone()).await.is_err());
    assert_eq!(
        call(team, owner, propose).await?,
        json!({"revision":1,"duplicate":false})
    );
    let pending = call(team, owner, queue.clone()).await?;
    assert_eq!(pending["candidates"].as_object().unwrap().len(), 2);
    let mut org = directory.load().await?;
    org.set_space_member(
        owner,
        &space,
        peer.clone(),
        Some(organization::SpaceRole::Contributor),
    )?;
    let org = directory.save(&org).await?;
    let scope = Scope::space(org.organization.clone(), &space);
    let records = RecordStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("shared-source")?,
        Policy::local()?.workspace_bytes,
    )
    .await?;
    let mut state = records.load().await?;
    let id = state
        .candidates
        .values()
        .find(|c| c.title == "Status")
        .unwrap()
        .id
        .clone();
    let second = state
        .candidates
        .values()
        .find(|c| c.title == "Timing")
        .unwrap()
        .id
        .clone();
    let accept = Command::AcceptSharedLearning {
        id: id.clone(),
        title: "Decision".into(),
        summary: "Pending".into(),
        document: "The release remains on hold.".into(),
        audience: records::SharedAudience::Project,
        evidence: "Shared decision".into(),
        uncertainty: "No release date yet".into(),
    };
    state.apply_as(accept, owner, 10)?;
    let state = records.save(&state).await?;
    let LearningState::Writing { mutation } = &state.candidates[&id].state else {
        panic!()
    };
    let memory = MemoryStore::open(sql)
        .await?
        .scoped(org.space_reviewer(&scope, owner)?);
    let receipt = memory.commit(mutation).await?;
    let reconcile = op(json!({"op":"reconcile","revision":state.revision,"id":id}));
    assert!(call(team, peer, reconcile.clone()).await.is_err());
    assert!(
        call(team, owner, op(json!({"op":"saved","id":id})))
            .await
            .is_err()
    );
    let mut archived = directory.load().await?;
    archived.archive_space(owner, &space, true)?;
    let mut archived = directory.save(&archived).await?;
    assert!(call(team, owner, reconcile.clone()).await.is_err());
    archived.archive_space(owner, &space, false)?;
    directory.save(&archived).await?;
    let recorded = call(team, owner, reconcile.clone()).await?;
    assert!(call(team, owner, reconcile).await.is_err());
    let read = op(json!({"op":"saved","id":id}));
    let saved = call(team, peer, read.clone()).await?;
    assert_eq!(saved["receipt"], serde_json::to_value(&receipt)?);
    assert_eq!(saved["note"]["provenance"]["principal"], owner.as_str());
    let dismiss = op(
        json!({"op":"review","revision":recorded["revision"],"decision":{"op":"dismiss_learning","id":second,"reason":"Temporary status"}}),
    );
    call(team, peer, dismiss.clone()).await?;
    assert!(call(team, owner, dismiss).await.is_err());
    assert_eq!(
        call(team, owner, queue.clone()).await?["candidates"][&second]["state"]["status"],
        "dismissed"
    );
    memory
        .commit(&memory::MemoryMutation {
            space: receipt.space,
            id: receipt.id,
            request: RequestId::new("withdraw")?,
            expected: Some(receipt.revision),
            at_ms: 11,
            replacement: memory::NoteState::Forgotten,
        })
        .await?;
    assert!(call(team, owner, read).await.is_err());
    let mut org = directory.load().await?;
    org.set_space_member(
        owner,
        &space,
        peer.clone(),
        Some(organization::SpaceRole::Viewer),
    )?;
    directory.save(&org).await?;
    assert!(call(team, peer, queue).await.is_err());
    Ok(())
}
