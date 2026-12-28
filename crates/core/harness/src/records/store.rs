pub mod clock;
use super::*;
use crate::{AccountId, Scope};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use std::{num::NonZeroUsize, sync::Arc};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_scope_records (scope TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL)";
const READ: &str = "SELECT record FROM org_scope_records WHERE scope = $1";
const SAVE: &str = "WITH args(scope,base,revision,record) AS (VALUES ($1,$2,$3,$4)) INSERT INTO org_scope_records (scope,revision,record) SELECT scope,revision,record FROM args WHERE (base = '0' AND NOT EXISTS (SELECT 1 FROM org_scope_records d WHERE d.scope = args.scope)) OR EXISTS (SELECT 1 FROM org_scope_records d WHERE d.scope = args.scope AND d.revision = args.base) ON CONFLICT(scope) DO UPDATE SET revision = excluded.revision, record = excluded.record WHERE org_scope_records.revision = (SELECT base FROM args) RETURNING revision";

#[derive(Clone)]
pub struct RecordStore {
    sql: Arc<dyn Sql + Send + Sync>,
    scope: Scope,
    account: AccountId,
    max_bytes: NonZeroUsize,
}

impl RecordStore {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        scope: Scope,
        account: AccountId,
        max_bytes: NonZeroUsize,
    ) -> Result<Self, Error> {
        crate::migration::apply(sql.as_ref()).await?;
        sql.run(
            SqlAccess::Schema,
            "records.schema",
            &[
                SqlStatement {
                    sql: SCHEMA,
                    params: vec![],
                },
                SqlStatement {
                    sql: clock::SCHEMA,
                    params: vec![],
                },
            ],
        )
        .await?;
        Ok(Self {
            sql,
            scope,
            account,
            max_bytes,
        })
    }
    pub async fn question_evidence(
        &self,
        org: &crate::organization::Organization,
        binding: &crate::SessionBinding,
        request: &crate::RequestId,
        excerpt: &str,
    ) -> Result<Option<(String, i64, crate::RequestId)>, Error> {
        let tasks =
            crate::tasks::ScopedTasks::open(self.sql.clone(), self.scope.clone(), self.max_bytes)
                .await?;
        let event = tasks.latest_event(binding).await?.ok_or(Error::NotFound)?;
        if crate::tasks::task_event_turn(&self.scope, &event)?.0 != *request {
            return Err(Error::AccessDenied);
        }
        let task = tasks.check_event(binding, &event).await?;
        let Some((by, text, at, revision)) = task.question_evidence(&event, excerpt) else {
            return Ok(None);
        };
        if self.scope.is_member() {
            if by != self.scope.principal() {
                return Err(Error::AccessDenied);
            }
        } else {
            org.space_contributor(&self.scope, by)
                .map_err(|_| Error::AccessDenied)?;
        }
        let source = crate::RequestId::new(format!("task-context-{revision}"))?;
        Ok(Some((text.to_owned(), at, source)))
    }

    pub async fn space_thread_learning(
        &self,
        org: &crate::organization::Organization,
        binding: &crate::SessionBinding,
        request: &crate::RequestId,
    ) -> Result<(String, i64, ScopedMemory), Error> {
        let tasks =
            crate::tasks::ScopedTasks::open(self.sql.clone(), self.scope.clone(), self.max_bytes)
                .await?;
        let event = tasks.latest_event(binding).await?.ok_or(Error::NotFound)?;
        let turn = crate::spaces::SpaceTurns::open(self.sql.clone())
            .await?
            .authorize(org, binding)
            .await?
            .ok_or(Error::AccessDenied)?;
        if &turn.request != request
            || crate::tasks::task_event_turn(&self.scope, &event)?.0 != *request
        {
            return Err(Error::AccessDenied);
        }
        let task = tasks.check_event(binding, &event).await?;
        let (text, at) = task.member_input(&event).ok_or(Error::AccessDenied)?;
        let memory = MemoryStore::open(self.sql.clone())
            .await?
            .scoped(MemoryAccess::shared(self.scope.clone()).with_project(Access::Write));
        Ok((text.to_owned(), at, memory))
    }

    pub async fn space_learning(
        &self,
        org: &crate::organization::Organization,
        binding: &crate::SessionBinding,
        request: &crate::RequestId,
    ) -> Result<(crate::spaces::SpaceMessage, ScopedMemory), Error> {
        use crate::spaces::{SpaceMessages, SpaceTurns};
        if binding.context().scope() != &self.scope
            || binding.context().read_account() != &self.account
        {
            return Err(Error::AccessDenied);
        }
        let turn = SpaceTurns::open(self.sql.clone())
            .await?
            .authorize(org, binding)
            .await?
            .filter(|turn| &turn.request == request)
            .ok_or(Error::AccessDenied)?;
        let post = SpaceMessages::open(self.sql.clone())
            .await?
            .posted(org, &self.scope, request, &turn.sender)
            .await?;
        if post.sender != turn.sender {
            return Err(Error::AccessDenied);
        }
        let memory = MemoryStore::open(self.sql.clone())
            .await?
            .scoped(MemoryAccess::shared(self.scope.clone()).with_project(Access::Write));
        Ok((post, memory))
    }

    pub async fn load(&self) -> Result<ScopeRecords, Error> {
        let scope = serde_json::to_string(&self.scope)?;
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "records.read",
                &[SqlStatement {
                    sql: READ,
                    params: vec![&scope],
                }],
            )
            .await?;
        let Some(row) = rows.first().ok_or(Error::InvalidRecord)?.first() else {
            return Ok(ScopeRecords::new(self.scope.clone(), self.account.clone()));
        };
        let encoded = row
            .first()
            .and_then(Option::as_deref)
            .ok_or(Error::InvalidRecord)?;
        let state: ScopeRecords = serde_json::from_str(encoded)?;
        if !valid_format(&state) || state.scope != self.scope || state.account != self.account {
            return Err(Error::InvalidRecord);
        }
        Ok(state)
    }
    pub async fn save(&self, state: &ScopeRecords) -> Result<ScopeRecords, Error> {
        if state.scope != self.scope || state.account != self.account || !valid_format(state) {
            return Err(Error::AccessDenied);
        }
        let mut updated = state.clone();
        updated.revision = increment(state.revision)?;
        let encoded = serde_json::to_string(&updated)?;
        let required = if updated.pending_captures() == 0 {
            encoded.len()
        } else {
            let mut processed = updated.clone();
            processed.process_pending(i64::MAX)?;
            processed.revision = u64::MAX;
            serde_json::to_vec(&processed)?.len().max(encoded.len())
        };
        if required > self.max_bytes.get() {
            return Err(Error::BudgetExceeded {
                required,
                allowed: self.max_bytes.get(),
            });
        }
        let scope = serde_json::to_string(&self.scope)?;
        let base = state.revision.to_string();
        let revision = updated.revision.to_string();
        let rows = self
            .sql
            .run(
                SqlAccess::Write,
                "records.save",
                &[SqlStatement {
                    sql: SAVE,
                    params: vec![&scope, &base, &revision, &encoded],
                }],
            )
            .await?;
        if rows.first().is_none_or(Vec::is_empty) {
            return Err(Error::RevisionConflict);
        }
        Ok(updated)
    }
}

fn valid_format(state: &ScopeRecords) -> bool {
    if state.format < 5 && !state.captures.is_empty() {
        return false;
    }
    if state.format < 4
        && (!state.history.is_empty()
            || state.sources.values().any(|source| {
                matches!(source.origin, Some(SourceOrigin::HistoricalUserTurn { .. }))
            }))
    {
        return false;
    }
    match state.format {
        1 => {
            state.reviews.is_empty()
                && state.sources.values().all(|source| source.origin.is_none())
                && state.candidates.values().all(|candidate| {
                    candidate.inference.is_none()
                        && candidate.target.is_none()
                        && match &candidate.state {
                            LearningState::Writing { mutation } => {
                                mutation.space == crate::memory::MemoryScope::personal(&state.scope)
                            }
                            LearningState::Saved { receipt } => {
                                receipt.space == crate::memory::MemoryScope::personal(&state.scope)
                            }
                            _ => true,
                        }
                })
        }
        2 => {
            state.reviews.is_empty()
                && state.sources.values().all(|source| source.origin.is_none())
                && state
                    .candidates
                    .values()
                    .all(|candidate| candidate.target.is_none())
        }
        3..=5 => true,
        _ => false,
    }
}
