use crate::{Result, fixture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{actions::*, *};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{num::NonZeroUsize, path::Path, sync::Arc};

#[derive(Serialize, Deserialize)]
struct MockProvider {
    receipt: ProviderReceipt,
    message: MessageDraft,
    sends: u64,
}

pub async fn phase(root: &Path, reconcile: bool, max_bytes: NonZeroUsize) -> Result<()> {
    let sql = Arc::new(Sqlite::open(
        &root.join("organization.sqlite"),
        Synchronous::Full,
    )?);
    let actions = ActionStore::open(sql)
        .await?
        .scoped(fixture::scope("demo-user")?);
    let id = ActionId::new("followup-example")?;
    let action = actions.read(&id).await?;
    let authority = AccountAuthority {
        scope: fixture::scope("demo-user")?,
        account: AccountId::new(fixture::ACCOUNT)?,
        connection_revision: Revision::new("fixture-v1")?,
        expires_at_ms: 100,
        send_enabled: true,
    };
    if !reconcile {
        if !matches!(action.state, ActionState::PendingReview) {
            return Err("expected an unexecuted draft".into());
        }
        if actions
            .claim(
                &id,
                action.revision,
                &authority,
                2,
                RequestId::new("unapproved")?,
            )
            .await
            .is_ok()
        {
            return Err("unapproved dispatch admitted".into());
        }
        let mut edited = action.message.clone();
        edited.body = "Hi Example Works team, would Tuesday work for a brief catch-up?".into();
        let edited = actions.revise(&id, action.revision, edited).await?;
        let preview = actions
            .writer_preview(&id, edited.revision, &authority, 3)
            .await?;
        let approved = actions.approve_preview(&preview, &authority, 3, 50).await?;
        let ticket = actions
            .claim(
                &id,
                approved.revision,
                &authority,
                4,
                RequestId::new("synthetic-dispatch-1")?,
            )
            .await?;
        if ticket.preview()? != preview {
            return Err("dispatch preview changed".into());
        }
        let provider = MockProvider {
            receipt: ProviderReceipt {
                attempt: ticket.attempt().clone(),
                provider_id: "synthetic-message-1".into(),
                account: ticket.message().account.clone(),
                payload_digest: ticket.message().digest()?,
                accepted_at_ms: 5,
            },
            message: ticket.message().clone(),
            sends: 1,
        };
        nanocode_executor::fs::write(
            root.join("mock-provider.json"),
            serde_json::to_vec_pretty(&provider)?,
        )
        .await?;
        let unknown = actions
            .finish(
                ticket,
                ProviderOutcome::Unknown(
                    "Synthetic timeout after the mock provider accepted the message".into(),
                ),
            )
            .await?;
        nanocode_executor::fs::write(
            root.join("action-unknown.json"),
            serde_json::to_vec_pretty(&unknown)?,
        )
        .await?;
        println!(
            "Synthetic review edited and approved the exact draft. Mock provider accepted once, then its response was lost. Action is outcome_unknown, not completed."
        );
    } else {
        if !matches!(action.state, ActionState::OutcomeUnknown { .. }) {
            return Err("unknown outcome was not preserved across restart".into());
        }
        if actions
            .claim(
                &id,
                action.revision,
                &authority,
                6,
                RequestId::new("forbidden-retry")?,
            )
            .await
            .is_ok()
        {
            return Err("unknown action could be replayed".into());
        }
        let provider: MockProvider = serde_json::from_slice(
            &nanocode_executor::fs::read(root.join("mock-provider.json")).await?,
        )?;
        if provider.sends != 1 {
            return Err("mock provider dispatched more than once".into());
        }
        let accepted = actions
            .reconcile(
                &id,
                action.revision,
                ProviderOutcome::Accepted(provider.receipt.clone()),
            )
            .await?;
        let verified = actions
            .verify(
                &id,
                accepted.revision,
                Readback {
                    provider_id: provider.receipt.provider_id,
                    message: provider.message,
                    observed_at_ms: 7,
                },
            )
            .await?;
        let events = actions.pending_events(max_bytes).await?;
        if events.len() != verified.revision as usize {
            return Err("action transition/outbox divergence".into());
        }
        let report = json!({"mode":"synthetic-provider-and-review","provider_dispatches":provider.sends,"unknown_survived_restart":true,"blind_retry_denied":true,"exact_edited_payload_verified":true,"pending_outbox_events":events.len(),"continuation_delivered":false,"action":verified});
        nanocode_executor::fs::write(
            root.join("operator-result.json"),
            serde_json::to_vec_pretty(&report)?,
        )
        .await?;
        println!(
            "Restarted, reconciled the mock receipt, and verified the exact edited payload. One synthetic send; no replay. The next phases deliver its durable continuation events.\nJSON receipt: {}",
            root.join("operator-result.json").display()
        );
    }
    Ok(())
}
