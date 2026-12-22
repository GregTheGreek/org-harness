use super::{Error, digest, semantic};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    time::{Duration, UNIX_EPOCH},
};

fn invalid() -> Error {
    Error::InvalidInput("summary handoff refused: require a fresh version-one error-free dry-run, a pending exact company/chat/day interaction and matching complete-day metadata. This is not writer approval".into())
}
fn check(ok: bool) -> Result<(), Error> {
    if ok { Ok(()) } else { Err(invalid()) }
}
fn id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= 160
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}
fn natural(v: &Value) -> Option<u64> {
    v.as_u64().filter(|v| *v <= 9_007_199_254_740_991)
}
fn date(v: &Value) -> Result<i64, Error> {
    let s = v.as_str().ok_or_else(invalid)?;
    check(s.len() == 10)?;
    timestamp(&json!(format!("{s}T00:00:00.000Z")))
}
fn timestamp(v: &Value) -> Result<i64, Error> {
    let s = v.as_str().ok_or_else(invalid)?;
    check(s.len() == 24 && s.is_ascii())?;
    check(
        [4, 7, 10, 13, 16, 19, 23]
            .into_iter()
            .zip(b"--T::.Z")
            .all(|(i, b)| s.as_bytes()[i] == *b)
            && s.bytes()
                .enumerate()
                .all(|(i, b)| [4, 7, 10, 13, 16, 19, 23].contains(&i) || b.is_ascii_digit()),
    )?;
    let base = format!("{} {}", &s[..10], &s[11..19]);
    let at = nanocode_platform::parse_utc_date_time(&base).ok_or_else(invalid)?;
    check(nanocode_platform::utc_date_time(at) == base)?;
    let millis: u64 = s[20..23].parse().map_err(|_| invalid())?;
    let at = at
        .checked_add(Duration::from_millis(millis))
        .ok_or_else(invalid)?;
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .map_err(|_| invalid())?
            .as_millis(),
    )
    .map_err(|_| invalid())
}
pub fn validate(plan: &Value, now: i64) -> Result<(), Error> {
    check(plan["schemaVersion"] == 1 && plan["mode"] == "dry-run")?;
    let at = timestamp(&plan["generatedAt"])?;
    check(
        at <= now
            && now
                .checked_sub(at)
                .is_some_and(|age| age <= 3 * 60 * 60 * 1000),
    )?;
    check(plan["errors"].as_array().is_some_and(Vec::is_empty))?;
    for key in ["autoWrites", "chats", "asks", "proposals"] {
        check(plan[key].is_array())?;
    }
    let mut chats = BTreeSet::new();
    for chat in plan["chats"].as_array().ok_or_else(invalid)? {
        check(id(&chat["chatId"]) && chats.insert(chat["chatId"].as_str().ok_or_else(invalid)?))?;
        let before = natural(&chat["cursor"]["before"]).ok_or_else(invalid)?;
        check(natural(&chat["cursor"]["after"]).is_some_and(|after| after >= before))?;
    }
    let mut interactions = BTreeSet::new();
    for write in plan["autoWrites"].as_array().ok_or_else(invalid)? {
        check(write["policy"] == "auto")?;
        match write["kind"].as_str() {
            Some("interaction.upsert") => {
                let day = date(&write["date"])?;
                let stamp = timestamp(&write["timestamp"])?;
                let chat = write["chatId"].as_str().ok_or_else(invalid)?;
                let external = write["externalId"].as_str().ok_or_else(invalid)?;
                check(
                    chats.contains(chat)
                        && external
                            == format!("tg:{chat}:{}", write["date"].as_str().ok_or_else(invalid)?)
                        && interactions.insert(external),
                )?;
                check(
                    day < at / 86_400_000 * 86_400_000
                        && stamp >= day
                        && stamp < day + 86_400_000
                        && stamp <= at,
                )?;
                check(matches!(
                    write["direction"].as_str(),
                    Some("Inbound" | "Outbound")
                ))?;
                let inbound = natural(&write["inbound"]).ok_or_else(invalid)?;
                let outbound = natural(&write["outbound"]).ok_or_else(invalid)?;
                check(inbound + outbound > 0 && natural(&write["maxId"]).is_some_and(|v| v > 0))?;
                check(
                    matches!(
                        write["linked"]["object"].as_str(),
                        Some("companies" | "people")
                    ) && id(&write["linked"]["recordId"])
                        && (write["companyId"].is_null() || id(&write["companyId"])),
                )?;
                check(
                    write["participants"]
                        .as_array()
                        .is_some_and(|a| a.iter().all(id)),
                )?;
                if let Some(summary) = write.get("summary") {
                    check(
                        summary
                            .as_str()
                            .is_some_and(|s| s.encode_utf16().count() <= 400),
                    )?;
                }
            }
            Some("identity.approve") => check(id(&write["userId"]) && id(&write["personId"]))?,
            Some("person.company") => check(id(&write["personId"]) && id(&write["companyId"]))?,
            Some("company.telegram_last") => {
                date(&write["date"])?;
                check(
                    id(&write["companyId"])
                        && matches!(write["direction"].as_str(), Some("Inbound" | "Outbound")),
                )?;
            }
            Some("person.telegram_stats") => {
                date(&write["lastInteraction"])?;
                date(&write["firstInteractionIfEmpty"])?;
                check(id(&write["personId"]) && natural(&write["addMessages"]).is_some())?;
            }
            _ => return Err(invalid()),
        }
    }
    Ok(())
}
pub fn fill(
    receipt: &semantic::Receipt,
    mut plan: Value,
    expected_digest: &str,
    now: i64,
) -> Result<Value, Error> {
    receipt.validate()?;
    check(receipt.day.is_some() && digest(&plan)? == expected_digest)?;
    validate(&plan, now)?;
    let observation = &receipt.observation;
    observation.validate(
        &observation.scope,
        &observation.policy,
        &observation.scan.request.context_digest,
        now,
    )?;
    let request = &observation.scan.request;
    let target = observation.policy.target(&request.target)?;
    let day = nanocode_platform::utc_date(
        UNIX_EPOCH
            .checked_add(Duration::from_secs(
                u64::try_from(request.since).map_err(|_| invalid())?,
            ))
            .ok_or_else(invalid)?,
    );
    let external = format!("tg:{}:{day}", target.entity_id);
    let messages = &observation.scan.messages;
    let newest = messages.first().ok_or_else(invalid)?;
    let chat = plan["chats"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .find(|c| c["chatId"] == target.entity_id)
        .ok_or_else(invalid)?;
    check(
        chat["type"] == serde_json::to_value(&target.peer)?
            && chat["folder"] == target.folder
            && chat["target"]["status"] == "associated"
            && chat["target"]["object"] == "companies"
            && chat["target"]["recordId"] == target.company.as_str()
            && natural(&chat["cursor"]["after"]).is_some_and(|id| id >= u64::from(newest.id))
            && natural(&chat["cursor"]["before"])
                .is_some_and(|id| messages.last().is_some_and(|m| id < u64::from(m.id))),
    )?;
    let rows = plan["autoWrites"].as_array_mut().ok_or_else(invalid)?;
    let write = rows
        .iter_mut()
        .find(|w| w["kind"] == "interaction.upsert" && w["externalId"] == external)
        .ok_or_else(invalid)?;
    check(
        write["chatId"] == target.entity_id
            && write["linked"]["object"] == "companies"
            && write["linked"]["recordId"] == target.company.as_str()
            && write["companyId"] == target.company.as_str(),
    )?;
    check(
        write
            .get("summary")
            .is_none_or(|s| s.as_str().is_some_and(|s| s.trim().is_empty())),
    )?;
    check(
        write["maxId"] == newest.id
            && timestamp(&write["timestamp"])?
                == newest.date.checked_mul(1000).ok_or_else(invalid)?
            && natural(&write["inbound"]).ok_or_else(invalid)?
                + natural(&write["outbound"]).ok_or_else(invalid)?
                == messages.len() as u64,
    )?;
    check(receipt.summary.text.encode_utf16().count() <= 400)?;
    write["summary"] = receipt.summary.text.clone().into();
    let pending = rows
        .iter()
        .filter(|w| {
            w["kind"] == "interaction.upsert"
                && w["summary"].as_str().is_none_or(|s| s.trim().is_empty())
        })
        .count();
    validate(&plan, now)?;
    Ok(
        json!({"plan":plan,"input_digest":expected_digest,"output_digest":digest(&plan)?,"external_id":external,"source":format!("semantic:{}",request.id.as_str()),"pending_summaries":pending,"coverage":receipt.coverage(),"approval":"Summary handoff only. Review the entire exact plan and validate it with the existing writer. No CRM writes, cursor updates, authority changes or retries were performed."}),
    )
}
