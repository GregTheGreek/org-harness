use crate::{Result, fixture};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use org_harness::{actions::*, *};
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
        let approved = actions
            .approve(&id, edited.revision, &authority, 3, 50)
            .await?;
        let ticket = actions
            .claim(
                &id,
                approved.revision,
                &authority,
                4,
                RequestId::new("synthetic-dispatch-1")?,
            )
            .await?;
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
        let original: Action = serde_json::from_slice(
            &nanocode_executor::fs::read(root.join("action-prepared.json")).await?,
        )?;
        nanocode_executor::fs::write(root.join("review.html"), render(&original, &verified)?)
            .await?;
        println!(
            "Restarted, reconciled the mock receipt, and verified the exact edited payload. One synthetic send; no replay. The next phases deliver its durable continuation events.\nRead-only preview: {}",
            root.join("review.html").display()
        );
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn render(original: &Action, current: &Action) -> Result<String> {
    Ok(format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Organizational harness · review</title><style>body{{margin:0;background:#f4f3ef;color:#202a25;font:16px system-ui}}main{{max-width:1050px;margin:48px auto;padding:24px}}header{{display:flex;justify-content:space-between;align-items:center}}small,.muted{{color:#617067}}h1{{font-size:38px;letter-spacing:-1px}}.banner{{background:#fff1d0;padding:15px;border-radius:8px}}.grid{{display:grid;grid-template-columns:1fr 1fr;gap:20px;margin:28px 0}}section{{background:white;padding:26px;border:1px solid #dce2dc;border-radius:12px}}.tag{{color:#1d684c;background:#e5f2e9;padding:6px 10px;border-radius:20px;font-size:13px}}pre{{white-space:pre-wrap;word-break:break-word;font:15px/1.6 system-ui}}li{{margin:12px 0}}@media(max-width:650px){{.grid{{grid-template-columns:1fr}}}}</style><main><header><strong>ORG HARNESS</strong><small>Executive → business development</small></header><h1>Remember. Prepare. Review. Verify.</h1><p class="banner">Synthetic model, source, approval, and provider. Real nanocode execution and durable application state. This is a read-only run preview, not a production messaging UI.</p><div class="grid"><section><span class="tag">Memory · revision 2</span><h2>Your correction carried forward</h2><p>Use short, warm messages. Never invent urgency.</p><p class="muted">Selected in a fresh process and task. Personal memory was unavailable to another principal.</p><h3>Selected procedure</h3><p>Prepare a grounded follow-up · v1</p></section><section><span class="tag">Original draft · revision {}</span><h2>Prepared, not sent</h2><pre>{}</pre><p class="muted">Bound account: {} · Destination: {}</p></section></div><section><span class="tag">{} · revision {}</span><h2>Exact reviewed payload</h2><pre>{}</pre><ol><li>The synthetic reviewer edited and approved this payload.</li><li>One mock provider dispatch was claimed durably.</li><li>A lost response left the outcome unknown across process restart.</li><li>Reconciliation and independent mock readback matched the edited payload. No resend occurred.</li></ol><p class="muted">Provider verification is not proof a person read the message or that the business objective succeeded. Live-model quality, real connectors, and cloud hosting are not verified.</p></section><section><h2>Continuation and recall</h2><p>The complete operator demo also restarts after native queue admission, redelivers without duplicate turns, continues the original session, and queries its scoped history.</p><p><a href="continuation-result.json">Continuation evidence</a> · <a href="history-result.json">History evidence</a></p><p class="muted">These links are generated by the later phases. Check their actual reports; this preview alone does not certify they passed.</p></section></main></html>"#,
        original.revision,
        escape(&original.message.body),
        escape(original.message.account.as_str()),
        escape(&serde_json::to_string(&original.message.destination)?),
        current.state.label(),
        current.revision,
        escape(&current.message.body)
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn preview_escapes_untrusted_content() {
        let escaped = super::escape("<script>\"&'");
        assert!(!escaped.contains('<'));
        assert_eq!(escaped, "&lt;script&gt;&quot;&amp;&#39;");
    }
}
