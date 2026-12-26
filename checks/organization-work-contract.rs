use super::*;
use nanocode_durability_core::SqlStatement;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = policy.scope.principal().clone();
    let peer = PrincipalId::new("colleague")?;
    policy.scope = Scope::new(
        OrganizationId::new("listing")?,
        owner.clone(),
        ProjectId::new("operations")?,
    );
    policy.memory_page_items = std::num::NonZeroU32::MIN;
    let mut team = Team::open(sql.clone(), policy.clone(), "owner-token".into()).await?;
    let work = json!({"op":"organization_work"});
    assert!(call(&mut team, &peer, work.clone()).await.is_err());
    let add = json!({"op":"team_set","revision":1,"principal":peer,"membership":{"status":"active","project":"design","organization_access":"read","project_access":"write"}});
    call(&mut team, &owner, add).await?;
    let empty = call(&mut team, &peer, work.clone()).await?;
    assert_eq!(
        empty,
        json!({"entries":[],"next":null,"attention":[],"next_before":null})
    );
    let mut preference = json!({"op":"memory_write","id":"tone","request":"personal-tone","at_ms":1,"title":"Style","summary":"Personal","document":"private","kind":"preference"});
    call(&mut team, &owner, preference.clone()).await?;
    assert!(
        call(&mut team, &peer, json!({"op":"memory_read","id":"tone"}))
            .await
            .is_err()
    );
    preference["audience"] = json!("organization");
    assert!(call(&mut team, &owner, preference).await.is_err());
    let mut note = json!({"op":"memory_write","id":"guide","request":"one","at_ms":1,"title":"Handbook","summary":"Brief","document":"Reviewed","kind":"reference"});
    assert!(call(&mut team, &owner, note.clone()).await.is_err());
    note["review"] = json!({"evidence":"Checked source","uncertainty":"May change"});
    assert!(call(&mut team, &peer, note.clone()).await.is_err());
    call(&mut team, &owner, note).await?;
    let shared = call(&mut team, &peer, json!({"op":"memory_read","id":"guide"})).await?;
    assert!(shared.to_string().contains("Handbook"));
    let find = call(
        &mut team,
        &peer,
        json!({"op":"memory_search","query":"Handbook"}),
    )
    .await?;
    assert_eq!(find["entries"][0]["id"], "guide");
    let task = |id: &str| json!({"op":"tasks","command":{"command":"create","id":id,"role":"executive","details":{"title":"Coordinate review","rationale":"PRIVATE_REASON","description":"PRIVATE_PLAN"}}});
    let legacy = call(&mut team, &owner, task("legacy")).await?;
    let key = serde_json::to_string(&policy.scope)?;
    let mut old = legacy.clone();
    old.as_object_mut().unwrap().remove("listing").unwrap();
    let record = old.to_string();
    sql.transaction(
        "fixture.legacy",
        &[SqlStatement {
            sql: "UPDATE org_tasks SET record=$1 WHERE scope=$2 AND id='legacy'",
            params: vec![&record, &key],
        }],
    )
    .await?;
    let cancel = |id: &str| json!({"op":"tasks","command":{"command":"change","id":id,"revision":1,"change":{"command":"cancel","reason":"PRIVATE_REASON"}}});
    call(&mut team, &owner, cancel("legacy")).await?;
    assert_eq!(call(&mut team, &peer, work.clone()).await?, empty);
    call(&mut team, &owner, task("primary")).await?;
    call(&mut team, &peer, task("primary")).await?;
    call(&mut team, &owner, cancel("primary")).await?;
    let first = call(&mut team, &peer, work.clone()).await?;
    assert_eq!(first["entries"][0]["member"], json!(peer));
    assert_eq!(first["entries"][0]["status"], "recorded");
    assert_eq!(first["entries"].as_array().unwrap().len(), 1);
    let next = json!({"op":"organization_work","after":first["next"]});
    let second = call(&mut team, &peer, next.clone()).await?;
    assert_eq!(
        second,
        json!({"entries":[{"member":owner,"task":"primary","title":"Coordinate review","status":"cancelled","revision":2}],"next":null,"attention":[],"next_before":null})
    );
    assert_eq!(call(&mut team, &owner, next.clone()).await?, second);
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"organization_work","principal":owner})
        )
        .await
        .is_err()
    );
    assert!(
        call(
            &mut team,
            &peer,
            json!({"op":"tasks","command":{"command":"read","id":"legacy"}})
        )
        .await
        .is_err()
    );
    let revoke =
        json!({"op":"team_set","revision":2,"principal":peer,"membership":{"status":"revoked"}});
    call(&mut team, &owner, revoke).await?;
    assert!(call(&mut team, &peer, next).await.is_err());
    assert_eq!(call(&mut team, &owner, work).await?, second);
    Ok(())
}
