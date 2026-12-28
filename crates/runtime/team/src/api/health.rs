use super::host::HandHealth;
use remorse_runtime::{
    AccountId, Error, Revision, SessionBinding,
    catalog::{CatalogPin, CatalogRecord, Health},
};
use serde_json::{Value, json};
use std::num::NonZeroUsize;

pub(super) fn report(
    record: Option<&CatalogRecord>,
    hand: HandHealth,
    max_bytes: NonZeroUsize,
) -> Result<Value, Error> {
    let catalog = match record {
        None => json!({"status":"unconfigured"}),
        Some(record) => {
            let pin = record.pin()?;
            let accounts = record
                .catalog
                .accounts
                .iter()
                .map(|account| {
                    let status = match account.health {
                        Health::Available => "available",
                        Health::Unavailable { .. } => "unavailable",
                    };
                    json!({"id":account.id,"configuration":account.configuration,"status":status})
                })
                .collect::<Vec<_>>();
            let capabilities = record
                .catalog
                .capabilities
                .iter()
                .map(|capability| json!({"id":capability.id,"account":capability.account}))
                .collect::<Vec<_>>();
            json!({"status":"recorded","pin":pin,"accounts":accounts,"capabilities":capabilities,"available":record.catalog.available()})
        }
    };
    bounded(json!({"catalog":catalog,"hand":hand}), max_bytes)
}

pub(super) fn recovery(
    record: &CatalogRecord,
    pin: &CatalogPin,
    id: &AccountId,
    configuration: &Revision,
    binding: Option<&SessionBinding>,
    max_bytes: NonZeroUsize,
) -> Result<Value, Error> {
    if &record.pin()? != pin {
        return Err(Error::RevisionConflict);
    }
    let account = record
        .catalog
        .accounts
        .iter()
        .find(|a| &a.id == id)
        .ok_or(Error::NotFound)?;
    if &account.configuration != configuration {
        return Err(Error::RevisionConflict);
    }
    let drift = binding.is_some_and(|b| b.context().catalog() != Some(pin));
    let session = if let Some(binding) = binding {
        binding.authorize(&record.scope)?;
        if binding.context().read_account() != &record.account {
            return Err(Error::BindingConflict);
        }
        if !drift {
            record.authorize(binding)?;
        }
        Some(json!({"id":binding.session(),"catalog_drift":drift}))
    } else {
        None
    };
    let next = match account.health {
        Health::Unavailable { .. } => "repair_connector",
        Health::Available if drift => "review_replacement",
        Health::Available => "verify_installation",
    };
    let affected = record
        .catalog
        .capabilities
        .iter()
        .filter(|cap| &cap.account == id)
        .map(|cap| &cap.id)
        .collect::<Vec<_>>();
    bounded(
        json!({
            "pin":pin, "account":id, "configuration":configuration, "session":session,
            "recorded_available":account.health == Health::Available, "capabilities":affected,
            "next":next, "live_verified":false,
        }),
        max_bytes,
    )
}

fn bounded(value: Value, max_bytes: NonZeroUsize) -> Result<Value, Error> {
    let required = serde_json::to_vec(&value)?.len();
    if required > max_bytes.get() {
        return Err(Error::BudgetExceeded {
            required,
            allowed: max_bytes.get(),
        });
    }
    Ok(value)
}
