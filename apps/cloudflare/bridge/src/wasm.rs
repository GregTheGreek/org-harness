use crate::Limits;
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_platform::{Host, LocalFuture};
use remorse::Error;
use serde::{Deserialize, de::DeserializeOwned};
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
struct Request<C> {
    limits: Limits,
    command: C,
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

fn dispatch<C: DeserializeOwned, F: Future<Output = Result<serde_json::Value, Error>>>(
    execute: impl FnOnce(Arc<dyn Sql + Send + Sync>, Limits, C) -> F,
) {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<Request<C>>(bytes));
    respond(
        request
            .map_err(Error::from)
            .and_then(|request| poll(execute(Arc::new(HostSql), request.limits, request.command))),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn execute() {
    dispatch(crate::execute);
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Github {
    Request {
        read: Box<remorse::evidence::github::Read>,
        previous: Option<serde_json::Value>,
    },
    Project {
        read: Box<remorse::evidence::github::Read>,
        status: u16,
        body: String,
    },
}
#[unsafe(no_mangle)]
pub extern "C" fn github_execute() {
    dispatch(|_, limits, cmd: Github| async move {
        match cmd {
            Github::Request { read, previous } => read.request(previous.as_ref()),
            Github::Project { read, status, body } => read.project(
                status,
                &body,
                i64::try_from(nanocode_platform::unix_millis())
                    .map_err(|_| Error::InvalidRecord)?,
                limits.result_bytes,
            ),
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn history_execute() {
    dispatch(crate::history::execute);
}

#[unsafe(no_mangle)]
pub extern "C" fn hand_execute() {
    dispatch(crate::hand::execute);
}

#[unsafe(no_mangle)]
pub extern "C" fn chat_execute() {
    dispatch(crate::chat::execute);
}

#[unsafe(no_mangle)]
pub extern "C" fn team_execute() {
    dispatch(|sql, _, command| crate::team::execute(sql, command));
}

#[unsafe(no_mangle)]
pub extern "C" fn alarm_execute() {
    dispatch(|sql, _, command| async move {
        let alarm =
            remorse_team::alarm::execute(sql, nanocode_platform::unix_millis(), command).await?;
        Ok(serde_json::to_value(alarm)?)
    });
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
struct ReviewRequest {
    limits: Limits,
    provider: String,
    command: remorse::memory::hosted::Command,
}

#[unsafe(no_mangle)]
pub extern "C" fn review_execute() {
    let request = INPUT.with_borrow(|bytes| serde_json::from_slice::<ReviewRequest>(bytes));
    let result = request.map_err(Error::from).and_then(|request| {
        use remorse::memory::hosted::{Command, Control};
        if let Command::Control {
            command: Control::Consolidate { sources, .. },
            ..
        } = &request.command
            && sources.len() > request.limits.page_items.get() as usize
        {
            return Err(Error::InvalidInput(
                "review sources exceed host page policy".into(),
            ));
        }
        let projection = remorse::history_projection(&request.provider)?;
        poll(remorse::memory::hosted::execute(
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
