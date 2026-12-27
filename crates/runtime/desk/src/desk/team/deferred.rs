use super::*;
use nanocode_durability_core::{SqlAccess, SqlStatement};
use org_harness_runtime::{
    catalog::{Catalog, Health},
    evidence::{
        CompactRecord, PageResult, SourceCoverage, SourceFailure, SourcePage, SourceReader,
        deferred::{Observation, Receipt, Request, Status, Step},
        validate_compact_page,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const SAVE: &str = "INSERT INTO org_deferred_reads(session_id,request,revision,record)
    SELECT $1,$2,$3,$4 WHERE EXISTS (SELECT 1 FROM org_harness_sessions WHERE session_id=$1)
    AND EXISTS (SELECT 1 FROM org_catalog WHERE scope=$5 AND account=$6 AND revision=$7)
    AND EXISTS (SELECT 1 FROM org_directory WHERE scope=$8 AND revision=$9)
    AND ($10='0' OR EXISTS (SELECT 1 FROM org_deferred_reads WHERE session_id=$1 AND request=$2 AND revision=$10))
    ON CONFLICT(session_id,request) DO UPDATE SET revision=excluded.revision,record=excluded.record
    WHERE org_deferred_reads.revision=$10 RETURNING revision";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    request: String,
    revision: u64,
    last_report: Option<String>,
    phase: Phase,
}

#[derive(Serialize, Deserialize)]
enum Phase {
    Unconfirmed,
    Rejected {
        kind: SourceFailure,
        repair: String,
    },
    Accepted {
        ticket: String,
        pages: Vec<SourcePage<CompactRecord>>,
    },
}

impl Phase {
    fn report(&mut self, observation: Observation) -> Result<()> {
        match (self, observation) {
            (phase @ Self::Unconfirmed, Observation::Rejected { kind, repair })
                if !repair.trim().is_empty() =>
            {
                *phase = Self::Rejected { kind, repair };
            }
            (phase @ Self::Unconfirmed, Observation::Waiting { ticket })
                if !ticket.is_empty()
                    && ticket.trim() == ticket
                    && !ticket.contains(char::is_control) =>
            {
                *phase = Self::Accepted {
                    ticket,
                    pages: vec![],
                };
            }
            (Self::Accepted { ticket, pages }, Observation::Waiting { ticket: id })
                if *ticket == id && pages.is_empty() => {}
            (Self::Accepted { ticket, pages }, Observation::Page { ticket: id, page })
                if *ticket == id && page.observed_at_ms <= super::super::now()? =>
            {
                pages.push(page);
            }
            _ => return Err(Error::RevisionConflict.into()),
        }
        Ok(())
    }

    fn status(&self, request: &Request, catalog: &Catalog) -> Result<Status> {
        let (ticket, pages) = match self {
            Self::Unconfirmed => return Ok(Status::Unconfirmed),
            Self::Rejected { kind, repair } => {
                return Ok(Status::Rejected {
                    kind: kind.clone(),
                    repair: repair.clone(),
                });
            }
            Self::Accepted { ticket, pages } => (ticket.clone(), pages),
        };
        let Some(last) = pages.last() else {
            return Ok(Status::Waiting { ticket });
        };
        let mut reader = SourceReader::new(
            request.account.id.clone(),
            request.account.configuration.clone(),
        );
        let mut ids = BTreeSet::new();
        let mut observed = 0;
        for page in pages {
            validate_compact_page(catalog, page)?;
            if page.observed_at_ms < observed
                || matches!(&page.result, PageResult::Available { records, .. } if records.iter().any(|r| !ids.insert(&r.id)))
            {
                return Err(Error::InvalidRecord.into());
            }
            observed = page.observed_at_ms;
            reader.accept(page.clone())?;
        }
        match (&last.result, reader.coverage()) {
            (
                PageResult::Unavailable { kind, repair },
                SourceCoverage::Incomplete { records, .. },
            ) => Ok(Status::Failed {
                ticket,
                kind: kind.clone(),
                repair: repair.clone(),
                records,
            }),
            (PageResult::Available { .. }, coverage) => Ok(Status::Results { ticket, coverage }),
            _ => Err(Error::InvalidRecord.into()),
        }
    }
}

impl Team {
    pub async fn deferred_read(
        &self,
        principal: &PrincipalId,
        session: &SessionId,
        request: &Request,
        step: Step,
    ) -> Result<Receipt> {
        let binding = self.foreground_binding(principal, session).await?;
        let scope = binding.context().scope();
        let org = self.directory.load().await?;
        let registry = SessionRegistry::open(self.sql.clone()).await?;
        if org.access(principal)?.scope() != scope
            || registry.start_state(scope, session).await? != Some(SessionStart::Claimed)
        {
            return Err(Error::AccessDenied.into());
        }
        let store = self.catalog_for(&binding).await?;
        let source = store.check(&binding).await?.ok_or(Error::AccessDenied)?;
        if request.account.health != Health::Available
            || request.capability.account != request.account.id
            || !source.catalog.accounts.contains(&request.account)
            || !source.catalog.capabilities.contains(&request.capability)
            || !request.arguments.is_object()
        {
            return Err(Error::AccessDenied.into());
        }
        let bound = |required: usize, allowed: usize| -> Result<()> {
            if required > allowed {
                return Err(Error::BudgetExceeded { required, allowed }.into());
            }
            Ok(())
        };
        bound(
            serde_json::to_vec(request)?.len(),
            self.policy.request_bytes.get(),
        )?;
        let digest = source::digest(&(binding.context_digest()?, session, request))?;
        let key = request.id.as_str();
        let rows = self
            .sql
            .run(
                SqlAccess::Read,
                "deferred.read",
                &[SqlStatement {
                    sql: "SELECT record FROM org_deferred_reads WHERE session_id=$1 AND request=$2",
                    params: vec![session.as_str(), key],
                }],
            )
            .await?;
        let limit = self.policy.workspace_bytes.get();
        let mut record = match rows.first().ok_or(Error::InvalidRecord)?.as_slice() {
            [] if matches!(step, Step::Claim) => Record {
                request: digest,
                revision: 0,
                last_report: None,
                phase: Phase::Unconfirmed,
            },
            [] => return Err(Error::NotFound.into()),
            [row] => {
                let text = row
                    .first()
                    .and_then(Option::as_deref)
                    .ok_or(Error::InvalidRecord)?;
                bound(text.len(), limit)?;
                let stored: Record = serde_json::from_str(text)?;
                if stored.request != digest || stored.revision == 0 {
                    return Err(Error::RequestConflict.into());
                }
                stored
            }
            _ => return Err(Error::InvalidRecord.into()),
        };
        let prior = record.revision;
        let mut save = prior == 0;
        if let Step::Report {
            expected,
            observation,
        } = step
        {
            let report = source::digest(&(expected, &observation))?;
            if expected == prior {
                record.phase.report(observation)?;
                record.last_report = Some(report);
                save = true;
            } else if record.last_report.as_ref() != Some(&report) {
                return Err(Error::RevisionConflict.into());
            }
        }
        let status = if prior == 0 {
            Status::Claimed
        } else {
            record.phase.status(request, &source.catalog)?
        };
        if save {
            record.revision = prior.checked_add(1).ok_or(Error::InvalidRecord)?;
            let text = serde_json::to_string(&record)?;
            bound(text.len(), limit)?;
            let rows = self
                .sql
                .transaction(
                    "deferred.save",
                    &[SqlStatement {
                        sql: SAVE,
                        params: vec![
                            session.as_str(),
                            key,
                            &record.revision.to_string(),
                            &text,
                            &serde_json::to_string(scope)?,
                            source.account.as_str(),
                            &source.revision.to_string(),
                            org.organization.as_str(),
                            &org.revision.to_string(),
                            &prior.to_string(),
                        ],
                    }],
                )
                .await?;
            if rows.first().is_none_or(|r| r.len() != 1) {
                return Err(Error::RevisionConflict.into());
            }
        }
        store.check(&binding).await?;
        if self.foreground_binding(principal, session).await? != binding {
            return Err(Error::AccessDenied.into());
        }
        Ok(Receipt {
            revision: record.revision,
            status,
        })
    }
}
