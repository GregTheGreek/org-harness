use crate::{Command, Limits};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_platform::{Host, LocalFuture};
use org_harness::Error;
use serde::Deserialize;
use serde_json::json;
use std::{
    cell::RefCell,
    future::Future,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[link(wasm_import_module = "organization")]
unsafe extern "C" {
    fn sql_call(pointer: *const u8, length: usize) -> usize;
    fn sql_read(pointer: *mut u8, length: usize);
    fn clock(monotonic: u32) -> f64;
    fn random(pointer: *mut u8, length: usize);
}

struct Platform;

impl Host for Platform {
    fn spawn_local(&self, _future: LocalFuture<'static, ()>) {
        panic!("organization commands cannot spawn background work");
    }
    fn sleep(&self, _duration: Duration) -> LocalFuture<'static, ()> {
        panic!("organization commands cannot suspend");
    }
    fn monotonic_time(&self) -> Duration {
        Duration::from_secs_f64(unsafe { clock(1) } / 1000.0)
    }
    fn system_time(&self) -> SystemTime {
        let millis = unsafe { clock(0) };
        assert!((0.0..u64::MAX as f64).contains(&millis) && millis.fract() == 0.0);
        UNIX_EPOCH + Duration::from_millis(millis as u64)
    }
    fn fill_random(&self, bytes: &mut [u8]) -> std::io::Result<()> {
        unsafe { random(bytes.as_mut_ptr(), bytes.len()) };
        Ok(())
    }
}

struct HostSql;

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum SqlReply {
    Ok { rows: Vec<Vec<SqlRow>> },
    Error { message: String },
}

impl Sql for HostSql {
    fn call_bound(&self) -> Option<Duration> {
        None
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            let bytes = serde_json::to_vec(&json!({"operation":operation,"statements":statements}))
                .map_err(|error| StoreError::Backend(error.to_string()))?;
            let length = unsafe { sql_call(bytes.as_ptr(), bytes.len()) };
            let mut output = vec![0u8; length];
            unsafe { sql_read(output.as_mut_ptr(), length) };
            match serde_json::from_slice(&output)
                .map_err(|error| StoreError::Backend(error.to_string()))?
            {
                SqlReply::Ok { rows } => Ok(rows),
                SqlReply::Error { message } => Err(StoreError::Backend(message)),
            }
        })
    }
}

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    limits: Limits,
    command: Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn initialize() {
    nanocode_platform::install(Rc::new(Platform)).expect("install organization platform");
}

#[unsafe(no_mangle)]
pub extern "C" fn input(length: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|bytes| {
        bytes.resize(length, 0);
        bytes.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<Request>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        poll(crate::execute(
            Arc::new(HostSql),
            request.limits,
            request.command,
        ))
    });
    respond(result);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryRequest {
    limits: Limits,
    command: crate::history::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn history_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<HistoryRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        poll(crate::history::execute(
            Arc::new(HostSql),
            request.limits,
            request.command,
        ))
    });
    respond(result);
}

fn poll(
    future: impl Future<Output = Result<serde_json::Value, Error>>,
) -> Result<serde_json::Value, Error> {
    match std::pin::pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => Err(Error::InvalidInput(
            "organization command unexpectedly suspended; outcome is uncertain".into(),
        )),
    }
}

fn respond(result: Result<serde_json::Value, Error>) {
    let output = match result {
        Ok(value) => json!({"status":"ok","value":value}),
        Err(error) => json!({"status":"error","message":error.to_string()}),
    };
    OUTPUT.with_borrow_mut(|bytes| {
        *bytes = serde_json::to_vec(&output).expect("encode organization response")
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|bytes| bytes.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_length() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandRequest {
    limits: Limits,
    command: crate::hand::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn hand_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<HandRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        poll(crate::hand::execute(
            Arc::new(HostSql),
            request.limits,
            request.command,
        ))
    });
    respond(result);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeskRequest {
    #[allow(dead_code)]
    limits: Limits,
    command: crate::desk::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn desk_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<DeskRequest>(bytes));
    let result = request
        .map_err(Error::from)
        .and_then(|request| poll(crate::desk::execute(Arc::new(HostSql), request.command)));
    respond(result);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatRequest {
    limits: Limits,
    command: crate::chat::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn chat_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<ChatRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        poll(crate::chat::execute(
            Arc::new(HostSql),
            request.limits,
            request.command,
        ))
    });
    respond(result);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlarmRequest {
    #[serde(rename = "limits")]
    _limits: Limits,
    command: org_harness_desk::alarm::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn alarm_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<AlarmRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        poll(async {
            let alarm = org_harness_desk::alarm::execute(
                Arc::new(HostSql),
                nanocode_platform::unix_millis(),
                request.command,
            )
            .await?;
            Ok(serde_json::to_value(alarm)?)
        })
    });
    respond(result);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRequest {
    limits: Limits,
    provider: String,
    command: org_harness::memory::hosted::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn review_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<ReviewRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        let projection = org_harness::history_projection(&request.provider)?;
        poll(org_harness::memory::hosted::execute(
            Arc::new(HostSql),
            request.limits.state_bytes,
            request.limits.result_bytes,
            &request.provider,
            &*projection,
            request.command,
        ))
    });
    respond(result);
}
