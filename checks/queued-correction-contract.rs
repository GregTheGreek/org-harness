use super::{BYTES, Result};
use nanocode_durability_core::Sql;
use org_harness::{
    Error, RequestId, SessionBinding, SessionRegistry,
    conversation::{ConversationLog, CorrectionInput, CorrectionStatus, QueueCommand, QueueReply},
};
use serde_json::json;
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result {
    let bytes = NonZeroUsize::new(BYTES).unwrap();
    let limit = NonZeroU32::new(4).unwrap();
    let binding: SessionBinding = serde_json::from_value(json!({
        "session":"corrections",
        "context":{
            "scope":{"organization":"org","principal":"member","project":"private"},
            "task":"corrections","read_account":"work","revision":"v1","preferences":[],
            "operating_policy":"Explicit approvals only"
        }
    }))?;
    SessionRegistry::open(sql.clone())
        .await?
        .prepare(&binding)
        .await?;
    let log = ConversationLog::open(sql, binding, bytes).await?;
    let parent = RequestId::new("running")?;
    let first = RequestId::new("first")?;
    let second = RequestId::new("second")?;
    let image = RequestId::new("with-attachment")?;
    log.admit(parent.clone(), "Review".into(), None, None, "host", 1)
        .await?;
    log.observe_prompt(&parent, "Review").await?;
    let enqueue = |revision, request, text: &str| QueueCommand::SendNext {
        revision,
        request,
        prompt: text.into(),
        after: parent.clone(),
    };
    let queue = |command| log.queue(command, limit, bytes);
    let queued = |request, revision, allowed| {
        log.offer_correction_input(
            &parent,
            request,
            CorrectionInput::Queued { revision },
            limit,
            true,
            allowed,
        )
    };
    queue(enqueue(0, first.clone(), "Keep internal.")).await?;
    let prompt = "  Use the corrected dates 12–15 May.  ";
    queue(enqueue(1, second.clone(), prompt)).await?;
    let QueueReply::List(before) = log
        .queue_with_images(
            enqueue(2, image.clone(), "Look at this."),
            limit,
            bytes,
            vec!["a".repeat(64)],
        )
        .await?
    else {
        unreachable!()
    };
    assert!(matches!(
        queued(second.clone(), 2, BYTES).await,
        Err(Error::RevisionConflict)
    ));
    assert!(matches!(
        queued(image.clone(), 3, BYTES).await,
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        queued(second.clone(), 3, 1).await,
        Err(Error::BudgetExceeded { .. })
    ));
    let QueueReply::List(unchanged) = queue(QueueCommand::List {}).await? else {
        unreachable!()
    };
    assert_eq!(before, unchanged);
    assert!(log.load().await?.turns[0].corrections.is_empty());
    let correction = queued(second.clone(), 3, BYTES).await?;
    assert_eq!(correction.prompt, prompt);
    assert_eq!(correction.status, CorrectionStatus::Uncertain);
    assert!(correction.matches(&CorrectionInput::Queued { revision: 3 }));
    assert!(!correction.matches(&CorrectionInput::Text(prompt.into())));
    assert!(matches!(
        queued(first.clone(), 4, BYTES).await,
        Err(Error::RevisionConflict)
    ));
    let Some(QueueCommand::Promote {
        revision, request, ..
    }) = log.next_input(&parent).await?
    else {
        unreachable!()
    };
    assert_eq!((revision, request), (4, first));
    let recovered = log.recover("replacement").await?;
    assert_eq!(recovered.turns[0].corrections, [correction]);
    let QueueReply::List(remaining) = queue(QueueCommand::List {}).await? else {
        unreachable!()
    };
    assert_eq!(remaining["revision"], 4);
    assert_eq!(
        remaining["items"],
        json!([before["items"][0], before["items"][2]])
    );
    assert!(
        log.admit(
            second,
            prompt.into(),
            Some(&parent),
            Some(&parent),
            "replacement",
            2
        )
        .await
        .is_err()
    );
    Ok(())
}
