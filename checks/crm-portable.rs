use org_harness_crm::{self as crm, attio};
use org_harness_runtime::Error;
use serde_json::{Value, json};
fn evaluate(input: Value) -> Result<Value, Error> {
    match input["op"].as_str() {
        Some("media") => {
            let policy: crm::day::media::Policy = serde_json::from_value(input["policy"].clone())?;
            policy.backend(input["backend"].as_str().ok_or(Error::InvalidRecord)?)?;
            if let Some(raw) = input["output"].as_str() {
                crm::day::media::extraction(raw, &policy)?;
            }
            if !input["attachment"].is_null() {
                let attachment = crm::day::media::Attachment::read(&input["attachment"], &policy)?;
                attachment.data_url(&policy)?;
            }
            if !input["request"].is_null() {
                let request: crm::day::media::Request =
                    serde_json::from_value(input["request"].clone())?;
                request.validate(&policy, input["now"].as_i64().ok_or(Error::InvalidRecord)?)?;
            }
            Ok(json!(true))
        }
        Some("day_content") => {
            let scan: crm::collection::Scan = serde_json::from_value(input["scan"].clone())?;
            let media: Option<crm::day::media::Policy> =
                serde_json::from_value(input["media"].clone())?;
            let evidence = crm::day::content::Evidence::read_with_media(
                &scan,
                &input["response"],
                media.as_ref(),
            )?;
            let proof = crm::day::Proof {
                pages: vec![],
                confirmation: vec![],
                content: Some(evidence.records.clone()),
                extraction: media,
            };
            let conversation = proof.conversation(&scan)?;
            let summary = match input["output"].as_str() {
                Some(raw) => Some(crm::semantic::Summary::parse(
                    raw,
                    &serde_json::from_value(input["policy"].clone())?,
                    &conversation,
                    &evidence.bodies,
                )?),
                None => None,
            };
            Ok(
                json!({"content":evidence.records,"body_ids":evidence.bodies.iter().map(|b|b.id).collect::<Vec<_>>(),"summary":summary}),
            )
        }
        Some("day_scan") => {
            let policy: crm::collection::Policy = serde_json::from_value(input["policy"].clone())?;
            let mut scan = crm::collection::Scan::new(
                serde_json::from_value(input["request"].clone())?,
                input["now"].as_i64().ok_or(Error::InvalidRecord)?,
            )?;
            let mut pages = Vec::new();
            for response in input["pages"].as_array().ok_or(Error::InvalidRecord)? {
                let page = crm::day::Page::read(response)?;
                page.apply(&mut scan, &policy)?;
                pages.push(page);
            }
            Ok(json!({"scan":scan,"pages":pages}))
        }
        Some("fill_plan") => crm::plan::fill(
            &serde_json::from_value(input["receipt"].clone())?,
            input["plan"].clone(),
            input["digest"].as_str().ok_or(Error::InvalidRecord)?,
            input["now"].as_i64().ok_or(Error::InvalidRecord)?,
        ),

        Some("semantic_receipt") => {
            serde_json::from_value::<crm::semantic::Receipt>(input["receipt"].clone())?.source()
        }
        Some("semantic") => {
            let policy: crm::semantic::Policy = serde_json::from_value(input["policy"].clone())?;
            let scan: crm::collection::Scan = serde_json::from_value(input["scan"].clone())?;
            let bodies = input["bodies"]
                .as_array()
                .ok_or(Error::InvalidRecord)?
                .iter()
                .map(|b| {
                    Ok(crm::semantic::Body {
                        id: u32::try_from(b["id"].as_u64().ok_or(Error::InvalidRecord)?)
                            .map_err(|_| Error::InvalidRecord)?,
                        text: b["text"].as_str().ok_or(Error::InvalidRecord)?.into(),
                        fragments: vec![],
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            Ok(json!(crm::semantic::Summary::parse(
                input["output"].as_str().ok_or(Error::InvalidRecord)?,
                &policy,
                &scan,
                &bodies
            )?))
        }
        Some("source_policy") => {
            let policy: crm::collection::Policy = serde_json::from_value(input["policy"].clone())?;
            policy.validate()?;
            Ok(json!(true))
        }
        Some("source_scan") => {
            let policy: crm::collection::Policy = serde_json::from_value(input["policy"].clone())?;
            let mut scan = crm::collection::Scan::new(
                serde_json::from_value(input["request"].clone())?,
                input["now"].as_i64().ok_or(Error::InvalidRecord)?,
            )?;
            let mut args = Vec::new();
            for page in input["pages"].as_array().ok_or(Error::InvalidRecord)? {
                args.push(scan.args(&policy)?);
                scan.page(&policy, page.clone())?;
            }
            Ok(json!({"scan":scan,"args":args}))
        }
        Some("source_folder") => {
            let target: crm::collection::Target = serde_json::from_value(input["target"].clone())?;
            target.in_folder(&input["response"])?;
            Ok(json!(true))
        }
        Some("source_receipt") => {
            let receipt: crm::collection::Receipt =
                serde_json::from_value(input["receipt"].clone())?;
            receipt.validate(
                &serde_json::from_value(input["scope"].clone())?,
                &serde_json::from_value(input["policy"].clone())?,
                input["digest"].as_str().ok_or(Error::InvalidRecord)?,
                input["now"].as_i64().ok_or(Error::InvalidRecord)?,
            )?;
            receipt.source()
        }
        Some("digest") => Ok(json!(crm::digest(&input["value"])?)),
        Some("review") => Ok(json!(
            serde_json::from_value::<crm::Run>(input["run"].clone())?.review_digest()?
        )),
        Some("prepare") => Ok(json!(crm::Run::prepare(
            serde_json::from_value(input["scope"].clone())?,
            serde_json::from_value(input["policy"].clone())?,
            serde_json::from_value(input["proposal"].clone())?,
            input["context"].clone(),
            serde_json::from_value(input["observation"].clone())?,
            input["now"].as_i64().ok_or(Error::InvalidRecord)?
        )?)),
        Some("claim") => {
            let mut run: crm::Run = serde_json::from_value(input["run"].clone())?;
            run.claim(
                &serde_json::from_value(input["actor"].clone())?,
                input["digest"].as_str().ok_or(Error::InvalidRecord)?,
                input["now"].as_i64().ok_or(Error::InvalidRecord)?,
            )?;
            Ok(json!({"run":run,"request":attio::write_request(&run)}))
        }
        Some("verify") => {
            let mut run: crm::Run = serde_json::from_value(input["run"].clone())?;
            run.verify(
                &serde_json::from_value(input["observation"].clone())?,
                input["now"].as_i64().ok_or(Error::InvalidRecord)?,
            )?;
            Ok(json!(run))
        }
        Some("schema") => {
            attio::schema(
                &serde_json::from_value(input["policy"].clone())?,
                &input["response"],
            )?;
            Ok(json!(true))
        }
        Some("entry") => Ok(json!(attio::entry(
            &serde_json::from_value(input["policy"].clone())?,
            &serde_json::from_value(input["company"].clone())?,
            &serde_json::from_value(input["object"].clone())?,
            "Example",
            &input["data"],
            1
        )?)),
        _ => Err(Error::InvalidInput("unknown portable check".into())),
    }
}
fn answer(bytes: &[u8]) -> Vec<u8> {
    let result = serde_json::from_slice(bytes)
        .map_err(Error::from)
        .and_then(evaluate);
    serde_json::to_vec(&match result {
        Ok(value) => json!({"value":value}),
        Err(error) => json!({"error":error.to_string()}),
    })
    .unwrap()
}
#[cfg(not(target_family = "wasm"))]
fn main() {
    use std::io::{Read, Write};
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).unwrap();
    std::io::stdout().write_all(&answer(&input)).unwrap();
}
#[cfg(target_family = "wasm")]
thread_local! {static INPUT:std::cell::RefCell<Vec<u8>>=const{std::cell::RefCell::new(Vec::new())};static OUTPUT:std::cell::RefCell<Vec<u8>>=const{std::cell::RefCell::new(Vec::new())};}
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn input(length: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|v| {
        v.resize(length, 0);
        v.as_mut_ptr()
    })
}
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn execute() -> *const u8 {
    let output = INPUT.with_borrow(|v| answer(v));
    OUTPUT.with_borrow_mut(|v| {
        *v = output;
        v.as_ptr()
    })
}
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn length() -> usize {
    OUTPUT.with_borrow(Vec::len)
}
