use super::*;
use org_harness::conversation::{Correction, CorrectionInput, CorrectionStatus};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Steer {
        after: RequestId,
        request: RequestId,
        prompt: String,
    },
    PromoteNow {
        after: RequestId,
        request: RequestId,
        revision: u64,
    },
}

fn receipt(after: &RequestId, correction: &Correction) -> Value {
    json!({"after":after,"request":correction.request,"status":correction.status})
}

pub(super) async fn offer(
    state: &State,
    log: &ConversationLog,
    limits: Limits,
    process: &str,
    input: Input,
    ready: bool,
) -> Result<Value, Error> {
    let (after, request, source) = match input {
        Input::Steer {
            after,
            request,
            prompt,
        } => (after, request, CorrectionInput::Text(prompt)),
        Input::PromoteNow {
            after,
            request,
            revision,
        } => (after, request, CorrectionInput::Queued { revision }),
    };
    for turn in log.load().await?.turns {
        if let Some(correction) = turn.correction(&request) {
            if turn.request != after || !correction.matches(&source) {
                return Err(Error::RequestConflict);
            }
            return Ok(json!({"receipt":receipt(&after,correction)}));
        }
    }
    let run = active(state, log, process, &after, true).await?;
    if run.event.is_some() {
        return Err(Error::AccessDenied);
    }
    let available = ready
        && run.native_started
        && run.refusal.is_none()
        && run.route.resolved()
        && run.requests < run.requests_limit - run.route.cost();
    let correction = log
        .offer_correction_input(
            &after,
            request,
            source,
            limits.page_items,
            available,
            run.request_bytes as usize,
        )
        .await?;
    let mut result = json!({"receipt":receipt(&after,&correction)});
    if available {
        result["input"] = Value::String(correction.input());
    }
    Ok(result)
}

pub(super) async fn settle(
    log: &ConversationLog,
    after: RequestId,
    request: RequestId,
    accepted: bool,
) -> Result<Value, Error> {
    let status = if accepted {
        CorrectionStatus::Accepted
    } else {
        CorrectionStatus::Retained
    };
    let correction = log.record_correction(&after, &request, status).await?;
    Ok(receipt(&after, &correction))
}

pub(super) async fn observe(
    state: &State,
    log: &ConversationLog,
    process: &str,
    request: &RequestId,
    status: u16,
    body: &Value,
) -> Result<Value, Error> {
    let run = active(state, log, process, request, true).await?;
    if run.event.is_some() || run.requests == 0 {
        return Err(Error::AccessDenied);
    }
    let conversation = log.load().await?;
    let turn = conversation.turns.last().ok_or(Error::NotFound)?;
    if let Some(correction) = turn.corrections.last()
        && matches!(
            correction.status,
            CorrectionStatus::Accepted | CorrectionStatus::Uncertain
        )
        && org_harness::tasks::confirms_task_input(
            state.selection.provider.name(),
            status,
            body,
            &correction.input(),
        )
    {
        log.record_correction(request, &correction.request, CorrectionStatus::ModelInput)
            .await?;
        return Ok(json!({"recorded":true}));
    }
    Ok(json!({"recorded":false}))
}
