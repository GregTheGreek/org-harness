use super::{BYTES, Result};
use nanocode::backend::ToolContext;
use nanocode_durability_core::Sql;
use org_harness::{
    Error, RequestId, SessionBinding, SessionRegistry,
    conversation::{
        ConversationLog, StopReason,
        questions::{Command, Prompt, State},
    },
};
use serde_json::json;
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::Arc,
};

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result {
    let bind = |session: &str, task: &str| {
        serde_json::from_value::<SessionBinding>(json!({
            "session": session, "context":{"scope":{"organization":"questions","principal":"owner","project":"project"},
            "task":task,"read_account":"reader","revision":"v1","preferences":[],"operating_policy":"Input never grants authorization."}
        }))
    };
    let bytes = NonZeroUsize::new(BYTES).unwrap();
    let one = NonZeroU32::new(1).unwrap();
    let source = bind("primary", "primary")?;
    let other = bind("other", "other")?;
    let task = bind("attached", "assignment")?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    for session in [&source, &other, &task] {
        registry.prepare(session).await?;
    }
    let log = ConversationLog::open(sql.clone(), source.clone(), bytes).await?;
    let peer = ConversationLog::open(sql.clone(), other, bytes).await?;
    let attached = ConversationLog::open(sql.clone(), task, bytes).await?;
    let request = RequestId::new("lookup")?;
    let first = ToolContext::new("test", "primary", "call:1", &[], BYTES);
    let second = ToolContext::new("test", "primary", "call:2", &[], BYTES);
    let prompt = Prompt {
        question: "Which depot?".into(),
        choices: vec!["north".into(), "south".into()],
    };
    let ticket = || log.ask_member(&request, first, "warehouse_lookup", prompt.clone(), bytes);
    assert!(ticket().await.is_err());
    log.admit(request.clone(), "lookup".into(), None, None, "instance", 1)
        .await?;
    assert!(
        log.ask_member(
            &request,
            first.with_root_session_id(Some("other")),
            "warehouse_lookup",
            prompt.clone(),
            bytes
        )
        .await
        .is_err()
    );
    assert!(
        attached
            .ask_member(
                &request,
                first.with_session_id("attached"),
                "warehouse_lookup",
                prompt.clone(),
                bytes
            )
            .await
            .is_err()
    );
    assert!(
        log.ask_member(
            &request,
            first,
            "warehouse_lookup",
            prompt.clone(),
            NonZeroUsize::MIN
        )
        .await
        .is_err()
    );
    let a = ticket().await?;
    assert_eq!(a, ticket().await?);
    let mut changed = prompt.clone();
    changed.question = "Approve?".into();
    assert!(matches!(
        log.ask_member(&request, first, "warehouse_lookup", changed, bytes)
            .await,
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        log.ask_member(&request, first, "other_tool", prompt.clone(), bytes)
            .await,
        Err(Error::RequestConflict)
    ));
    let b = log
        .ask_member(
            &request,
            second,
            "check_stock",
            Prompt {
                question: "What quantity?".into(),
                choices: vec![],
            },
            bytes,
        )
        .await?;
    let page = log
        .question_control(Command::Pending { after: None }, one, bytes)
        .await?;
    assert_eq!(page["pending"][0]["id"], page["next"]);
    let next = log
        .question_control(
            Command::Pending {
                after: serde_json::from_value(page["next"].clone())?,
            },
            one,
            bytes,
        )
        .await?;
    assert_eq!(next["next"], json!(null));
    assert_ne!(page["pending"][0]["id"], next["pending"][0]["id"]);
    let answer = |text: &str| Command::Answer {
        id: a.id.clone(),
        answer: text.into(),
    };
    assert!(
        peer.question_control(answer("north"), one, bytes)
            .await
            .is_err()
    );
    assert!(
        log.question_control(answer("approve"), one, bytes)
            .await
            .is_err()
    );
    assert!(
        log.question_control(answer("north"), one, NonZeroUsize::MIN)
            .await
            .is_err()
    );
    assert_eq!(log.tool_question(&a.id).await?, a);
    let answered = log.question_control(answer("north"), one, bytes).await?;
    assert_eq!(
        log.question_control(answer("north"), one, bytes).await?,
        answered
    );
    assert!(
        log.question_control(answer("south"), one, bytes)
            .await
            .is_err()
    );
    assert!(
        log.question_control(Command::Cancel { id: a.id.clone() }, one, bytes)
            .await
            .is_err()
    );
    assert_eq!(
        ticket().await?.state,
        State::Answered {
            answer: "north".into()
        }
    );
    assert!(
        serde_json::from_value::<Command>(
            json!({"op":"answer","id":b.id,"answer":"yes","approval":true})
        )
        .is_err()
    );
    log.recover("another-instance").await?;
    let reopened = ConversationLog::open(sql, source.clone(), bytes).await?;
    assert_eq!(reopened.tool_question(&b.id).await?, b);
    let free = Command::Answer {
        id: b.id.clone(),
        answer: "six".into(),
    };
    reopened.question_control(free, one, bytes).await?;
    let follow = RequestId::new("follow")?;
    reopened
        .admit(
            follow.clone(),
            "next".into(),
            Some(&request),
            Some(&request),
            "another-instance",
            2,
        )
        .await?;
    let c = reopened
        .ask_member(&follow, first, "warehouse_lookup", prompt.clone(), bytes)
        .await?;
    assert_ne!(c.id, a.id);
    let d = reopened
        .ask_member(&follow, second, "other", prompt.clone(), bytes)
        .await?;
    reopened.finish(&follow, Err(StopReason::Cancelled)).await?;
    assert_eq!(reopened.tool_question(&c.id).await?.state, State::Cancelled);
    assert_eq!(reopened.tool_question(&d.id).await?.state, State::Cancelled);
    assert_eq!(
        reopened.tool_question(&b.id).await?.state,
        State::Answered {
            answer: "six".into()
        }
    );
    registry
        .delete(source.context().scope(), source.session())
        .await?;
    assert!(reopened.tool_question(&b.id).await.is_err());
    Ok(())
}
