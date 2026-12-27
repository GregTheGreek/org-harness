//! Synthetic writer for the hosted handoff check. No network or connected account.
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::{actions::*, *};
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (session, reviewed): (SessionId, WriterPreview) =
        serde_json::from_reader(std::io::stdin())?;
    assert_eq!(reviewed.scope.organization().as_str(), "org");
    assert_eq!(reviewed.scope.principal().as_str(), "owner");
    assert_eq!(reviewed.id.as_str(), "brief-send");
    assert_eq!(
        reviewed.message.destination,
        Destination::NewMessage {
            recipient: "review@example.test".into()
        }
    );
    assert_eq!(reviewed.message.account.as_str(), "local-imports");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../output/writer")
        .join(nanocode::platform::uuid_v4().to_string());
    std::fs::create_dir_all(&dir)?;
    let sql = Arc::new(Sqlite::open(
        &dir.join("approval.sqlite"),
        Synchronous::Full,
    )?);
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let store = ActionStore::open(sql).await?.scoped(reviewed.scope.clone());
            let id = &reviewed.id;
            let task = TaskId::new(session.as_str())?;
            store
                .prepare(id.clone(), session, task, reviewed.message.clone())
                .await?;
            let authority = AccountAuthority {
                scope: reviewed.scope.clone(),
                account: reviewed.message.account.clone(),
                connection_revision: Revision::new("fixture")?,
                expires_at_ms: 100,
                send_enabled: true,
            };
            let attempt = RequestId::new("approved-delivery")?;
            assert!(
                store
                    .claim(id, 1, &authority, 1, attempt.clone())
                    .await
                    .is_err()
            );
            assert!(
                store
                    .approve_preview(&reviewed, &authority, 1, 50)
                    .await
                    .is_err()
            );
            let preview = store
                .writer_preview(id, reviewed.revision, &authority, 2)
                .await?;
            assert_eq!(preview.message, reviewed.message);
            assert_eq!(preview.payload_digest, reviewed.payload_digest);
            let approval = store.approve_preview(&preview, &authority, 3, 50).await?;
            let ticket = store
                .claim(id, approval.revision, &authority, 4, attempt.clone())
                .await?;
            assert_eq!(ticket.preview()?, preview);
            let receipt = ProviderReceipt {
                attempt: attempt.clone(),
                provider_id: "accepted-brief-send".into(),
                account: preview.message.account.clone(),
                payload_digest: preview.payload_digest,
                accepted_at_ms: 5,
            };
            let accepted = store
                .finish(ticket, ProviderOutcome::Accepted(receipt))
                .await?;
            assert!(
                store
                    .claim(id, approval.revision, &authority, 6, attempt)
                    .await
                    .is_err()
            );
            println!("{}", serde_json::to_string(&accepted)?);
            Ok(())
        })
}
