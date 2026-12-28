use super::{super::backend::SpaceLearning, *};
use remorse_runtime::{
    memory::{MemoryLimits, MemoryScope, MemoryStore},
    records::{LearningState, RecordStore, automatic},
    spaces::SpaceMember,
};
use std::num::NonZeroU32;

pub(super) async fn settle_pending(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    org: &Organization,
    principal: &PrincipalId,
    scope: &Scope,
) -> Result<RecordStore> {
    let access = org.space_reviewer(scope, principal).map_err(refused)?;
    let account = &org.space_of(scope).ok_or(Error::InvalidRecord)?.1.account;
    let records = RecordStore::open(
        sql.clone(),
        scope.clone(),
        account.clone(),
        policy.state_bytes.min(policy.request_bytes),
    )
    .await?;
    let memory = MemoryStore::open(sql.clone()).await?.scoped(access);
    let posts = SpaceMessages::open(sql).await?;
    automatic::settle_pending(
        &records,
        &memory,
        Some((org, principal, &posts)),
        policy.request_bytes,
    )
    .await?;
    Ok(records)
}

pub async fn learning(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    directory: &OrganizationStore,
    principal: &PrincipalId,
    space: SpaceId,
    command: SpaceLearning,
) -> Result<Value> {
    let org = directory.load().await?;
    let scope = Scope::space(org.organization.clone(), &space);
    org.space_member(&scope, principal).map_err(refused)?;
    let records = || settle_pending(sql.clone(), policy, &org, principal, &scope);
    let member = SpaceMember::new(directory.clone(), scope.clone(), principal.clone());
    let result = match command {
        SpaceLearning::Note { id } => {
            let access = org.authorize_scope(&scope).map_err(refused)?;
            let record = MemoryStore::open(sql)
                .await?
                .scoped(access)
                .read(&MemoryScope::local(&scope), &id)
                .await
                .map_err(refused)?;
            serde_json::to_value(record)?
        }
        SpaceLearning::Notes { after } => {
            let access = org.authorize_scope(&scope).map_err(refused)?;
            let page = MemoryStore::open(sql)
                .await?
                .scoped(access)
                .search(
                    &MemoryScope::local(&scope),
                    "",
                    after.as_ref(),
                    MemoryLimits {
                        page_items: policy.memory_page_items,
                        result_bytes: policy.request_bytes,
                    },
                )
                .await
                .map_err(refused)?;
            serde_json::to_value(page)?
        }
        SpaceLearning::Read {} => {
            let state = records().await?.load().await?;
            json!({"revision":state.revision,"candidates":state.candidates})
        }
        SpaceLearning::Propose {
            revision,
            seq,
            request,
        } => {
            let records = records().await?;
            let mut state = records.load().await?;
            if state.revision != revision {
                return Err(Error::RevisionConflict.into());
            }
            let page = SpaceMessages::open(sql)
                .await?
                .page(
                    &org,
                    &scope,
                    principal,
                    seq.get() - 1,
                    NonZeroU32::MIN,
                    policy.request_bytes,
                )
                .await?;
            let message = page.messages.first().ok_or(Error::NotFound)?;
            if message.seq != seq.get() || message.request != request {
                return Err(Error::RequestConflict.into());
            }
            let changed = state.propose_space_message(message)?;
            if changed {
                directory
                    .load()
                    .await?
                    .space_contributor(&scope, principal)
                    .map_err(refused)?;
                state = records.save(&state).await?;
            }
            json!({"revision":state.revision,"duplicate":!changed})
        }
        SpaceLearning::Review { revision, decision } => {
            let records = records().await?;
            let memory = MemoryStore::open(sql).await?;
            let state = member
                .review_learning(&records, &memory, revision, *decision, super::super::now()?)
                .await
                .map_err(refused)?;
            json!({"revision":state.revision})
        }
        SpaceLearning::Reconcile { revision, id } => {
            let records = records().await?;
            let memory = MemoryStore::open(sql).await?;
            let state = member
                .finish_learning(&records, &memory, revision, &id)
                .await
                .map_err(refused)?;
            json!({"revision":state.revision})
        }
        SpaceLearning::Saved { id } => {
            let state = records().await?.load().await?;
            let candidate = state.candidates.get(&id).ok_or(Error::NotFound)?;
            let LearningState::Saved { receipt } = &candidate.state else {
                return Err(Error::RevisionConflict.into());
            };
            let saved = MemoryStore::open(sql)
                .await?
                .scoped(org.space_reviewer(&scope, principal).map_err(refused)?)
                .read(&receipt.space, &receipt.id)
                .await
                .map_err(refused)?;
            if saved.revision != receipt.revision {
                return Err(Error::RevisionConflict.into());
            }
            json!({"receipt":receipt,"note":saved.note()?})
        }
    };
    let current = directory.load().await?;
    current.space_member(&scope, principal).map_err(refused)?;
    if current.revision != org.revision {
        return Err(Error::RevisionConflict.into());
    }
    bounded(&result, policy)?;
    Ok(result)
}
