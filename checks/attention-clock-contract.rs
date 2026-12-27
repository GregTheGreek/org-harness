use super::*;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let (mut f, policy, _, _) = fixture(sql.clone(), "attention-clock").await?;
    let friday = 1_709_931_480_000_i64;
    let friday_close = 1_709_931_600_000_i64;
    let monday_open = 1_710_154_800_000_i64;
    let monday = 1_710_158_400_000_i64;
    let monday_close = 1_710_187_200_000_i64;
    let zone = "America/New_York";
    let schedule =
        json!({"revision":1,"zone":zone,"cron":"0 7,16 * * 1-5","gap":"skip","fold":"earlier"});
    let cmd = json!({"op":"control","control":{"op":"enable","revision":0,"pin":f.pin,
        "policy":{"attempts":4,"pages":1,"schedule":schedule,"timeout_ms":5000,"page_items":1,"request_bytes":4200}}});
    assert!(f.run(friday, cmd.clone()).await.is_err());
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"member_clock","command":{"op":"confirm","revision":0,"zone":zone}}),
    )
    .await?;
    for change in [
        json!({"interval_ms":5000}),
        json!({"interval_ms":null}),
        json!({"schedule":null}),
        json!({"schedule":{"revision":1,"zone":zone,"cron":"0 25 * * *","gap":"skip","fold":"earlier"}}),
    ] {
        let mut bad = cmd.clone();
        bad["control"]["policy"]
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        assert!(f.run(friday, bad).await.is_err());
    }
    let mut missing = cmd.clone();
    missing["control"]["policy"]
        .as_object_mut()
        .unwrap()
        .remove("schedule");
    assert!(f.run(friday, missing).await.is_err());
    assert_eq!(f.run(friday, cmd).await?["alarm_ms"], friday);
    let poll = json!({"op":"poll"});
    let first = f.run(friday, poll.clone()).await?;
    assert_eq!(
        first["current"]["timing"],
        json!({"earliest_due_ms":friday,"scheduled_ms":null})
    );
    let quiet = f
        .run(friday + 1, page(&first["work"], vec![], 0, None))
        .await?;
    assert_eq!(quiet["last"]["outcome"], "quiet");
    assert_eq!(quiet["alarm_ms"], friday_close);
    assert_eq!(quiet["last_completed_ms"], friday + 1);
    f.team = Team::open_hosted(sql, policy, "initial".into()).await?;
    f.team.automatic_tasks(Some(f.owner.clone()));
    assert!(f.run(friday_close - 1, poll.clone()).await?["work"].is_null());
    let late = f.run(monday, poll.clone()).await?;
    assert_eq!(
        late["current"]["timing"],
        json!({"earliest_due_ms":friday_close,"scheduled_ms":monday_open})
    );
    assert_eq!(late["last_completed_ms"], friday + 1);
    assert_eq!(late["attempts"], 2);
    assert!(f.run(monday, poll.clone()).await?["work"].is_null());
    let quiet = f
        .run(monday + 1, page(&late["work"], vec![], 0, None))
        .await?;
    assert_eq!(
        quiet["last"]["occurrence"]["timing"],
        late["current"]["timing"]
    );
    assert_eq!(quiet["alarm_ms"], monday_close);
    assert_eq!(quiet["last_completed_ms"], monday + 1);
    let pending = f.run(monday_close, poll.clone()).await?;
    call(
        &mut f.team,
        &f.owner,
        json!({"op":"member_clock","command":{"op":"clear","revision":1}}),
    )
    .await?;
    assert!(
        f.run(monday_close + 1, page(&pending["work"], vec![], 0, None))
            .await
            .is_err()
    );
    let expired = f.run(monday_close + 5000, poll).await?;
    assert_eq!(expired["status"], "incomplete");
    assert_eq!(expired["last_completed_ms"], monday + 1);
    assert_eq!(expired["requests"], 0);
    Ok(())
}
