use remorse_runtime::{
    Error,
    evidence::{self, media},
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    future::Future,
    task::{Context, Poll, Waker},
};

fn evaluate(input: Value) -> Result<Value, Error> {
    if input["op"] == "review" {
        use remorse_runtime::memory::review::{Finish, Progress};
        let mut state = Progress::default();
        let mut results = Vec::new();
        for step in input["steps"].as_array().ok_or(Error::InvalidRecord)? {
            let calls = step["calls"].as_u64().unwrap_or(0);
            let failures = step["failures"].as_u64().unwrap_or(0);
            let result = match step["op"].as_str() {
                Some("read") => state.read().map(|_| json!(true)),
                Some("finish") => state
                    .finish(
                        serde_json::from_value::<Finish>(step["result"].clone())?,
                        calls,
                        failures,
                    )
                    .map(|_| json!(true)),
                Some("outcome") => state.outcome(calls, failures).map(|n| json!(n)),
                _ => return Err(Error::InvalidRecord),
            };
            results.push(match result {
                Ok(value) => json!({"value":value}),
                Err(error) => json!({"error":error.to_string()}),
            });
        }
        return Ok(json!(results));
    }
    let policy: media::Policy = serde_json::from_value(input["policy"].clone())?;
    policy.validate()?;
    let attachment = media::Attachment::read(&input["attachment"], &policy)?;
    if input["op"] == "attachment" {
        let content = evidence::attachment_input(
            input["backend"].as_str().ok_or(Error::InvalidRecord)?,
            &policy, &attachment, input["prompt"].as_str().ok_or(Error::InvalidRecord)?,
            policy.total_bytes,
        )?;
        return Ok(serde_json::to_value(content)?);
    }
    let calls = Cell::new(0);
    let checks = Cell::new(0);
    let mut future = Box::pin(evidence::extract(
        &attachment,
        &policy,
        || async {
            checks.set(checks.get() + 1);
            if input["deny"].as_u64() == Some(checks.get()) {
                return Err(Error::AccessDenied);
            }
            Ok(())
        },
        || async {
            calls.set(calls.get() + 1);
            if input["fail"] == true {
                return Err(Error::InvalidInput("PRIVATE_ERROR_CONTENT".into()));
            }
            Ok(input["output"].as_str().ok_or(Error::InvalidRecord)?.into())
        },
    ));
    let Poll::Ready(result) = future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        return Err(Error::InvalidRecord);
    };
    Ok(match result {
        Ok(text) => json!({"text":text,"calls":calls.get(),"checks":checks.get()}),
        Err(error) => {
            json!({"withheld":error.to_string(),"calls":calls.get(),"checks":checks.get()})
        }
    })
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
