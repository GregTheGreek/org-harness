#[path = "catalog-contract.rs"]
mod contract;
#[path = "team-contract.rs"]
mod team_contract;
#[path = "github-contract.rs"]
mod github_contract;
#[path = "procedure-contract.rs"]
mod procedure_contract;
#[path = "reuse-contract.rs"]
mod reuse_contract;
#[path = "refinement-contract.rs"]
mod refinement_contract;

async fn verify(
    sql: std::sync::Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
) -> Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>> {
    let mut result = Box::pin(contract::verify(sql.clone())).await?;
    result["procedure_learning"] = Box::pin(procedure_contract::verify(sql.clone())).await?;
    result["procedure_reuse"] = Box::pin(reuse_contract::verify(sql.clone())).await?;
    result["procedure_refinement"] = Box::pin(refinement_contract::verify(sql.clone())).await?;
    result["headless_controls"] = Box::pin(team_contract::verify(sql)).await?;
    result["github_issues"] = github_contract::verify()?;
    Ok(result)
}

#[cfg(not(target_family = "wasm"))]
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let path = std::env::args().nth(1).ok_or("database path required")?;
            let sql = std::sync::Arc::new(nanocode_store_sqlite::Sqlite::open(
                std::path::Path::new(&path),
                nanocode_store_sqlite::Synchronous::Full,
            )?);
            let result = verify(sql.clone()).await?;
            sql.close().await?;
            println!("{}", serde_json::to_string(&result)?);
            Ok(())
        })
}

#[cfg(target_family = "wasm")]
mod wasm {
    use nanocode::platform::{Host, LocalFuture};
    use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
    use std::{
        cell::RefCell,
        future::Future,
        rc::Rc,
        sync::Arc,
        task::{Context, Poll, Waker},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    #[link(wasm_import_module = "catalog")]
    unsafe extern "C" {
        fn sql_call(pointer: *const u8, length: usize) -> usize;
        fn sql_read(pointer: *mut u8, length: usize);
        fn clock() -> f64;
        fn random(pointer: *mut u8, length: usize);
    }
    type Work = LocalFuture<'static, ()>;
    #[derive(Default)]
    struct Platform(RefCell<Vec<Work>>);
    #[derive(Default)]
    struct Ready(std::sync::atomic::AtomicBool);
    impl std::task::Wake for Ready {
        fn wake(self: Arc<Self>) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    impl Platform {
        fn run<T>(&self, future: impl Future<Output = T>) -> T {
            let ready = Arc::new(Ready::default());
            let waker = Waker::from(ready.clone());
            let mut cx = Context::from_waker(&waker);
            let mut main = std::pin::pin!(future);
            loop {
                if let Poll::Ready(result) = main.as_mut().poll(&mut cx) {
                    return result;
                }
                let mut writers = self.0.take();
                writers.retain_mut(|task| task.as_mut().poll(&mut cx).is_pending());
                let mut queue = self.0.borrow_mut();
                let spawned = !queue.is_empty();
                queue.extend(writers);
                assert!(
                    ready.0.swap(false, std::sync::atomic::Ordering::SeqCst) || spawned,
                    "check suspended without a wake"
                );
            }
        }
    }
    impl Host for Platform {
        fn spawn_local(&self, future: Work) {
            self.0.borrow_mut().push(future);
        }
        fn sleep(&self, _: Duration) -> LocalFuture<'static, ()> {
            panic!("check cannot suspend")
        }
        fn monotonic_time(&self) -> Duration {
            Duration::from_millis(0)
        }
        fn system_time(&self) -> SystemTime {
            UNIX_EPOCH + Duration::from_millis(unsafe { clock() } as u64)
        }
        fn fill_random(&self, bytes: &mut [u8]) -> std::io::Result<()> {
            unsafe { random(bytes.as_mut_ptr(), bytes.len()) };
            Ok(())
        }
    }
    struct HostSql;
    impl Sql for HostSql {
        fn call_bound(&self) -> Option<Duration> {
            None
        }
        fn transaction<'a>(
            &'a self,
            _: &'static str,
            statements: &'a [SqlStatement<'a>],
        ) -> StoreFuture<'a, Result<Vec<Vec<SqlRow>>, StoreError>> {
            Box::pin(async move {
                let input = serde_json::to_vec(statements)
                    .map_err(|e| StoreError::Backend(e.to_string()))?;
                let length = unsafe { sql_call(input.as_ptr(), input.len()) };
                let mut output = vec![0; length];
                unsafe { sql_read(output.as_mut_ptr(), length) };
                let value: serde_json::Value = serde_json::from_slice(&output)
                    .map_err(|e| StoreError::Backend(e.to_string()))?;
                if let Some(error) = value["error"].as_str() {
                    return Err(StoreError::Backend(error.into()));
                }
                serde_json::from_value(value["ok"].clone())
                    .map_err(|e| StoreError::Backend(e.to_string()))
            })
        }
    }
    thread_local! {static OUTPUT:RefCell<Vec<u8>>=const {RefCell::new(Vec::new())};}
    #[unsafe(no_mangle)]
    pub extern "C" fn execute() -> *const u8 {
        let host = Rc::new(Platform::default());
        nanocode::platform::install(host.clone()).expect("platform");
        let result = host.run(super::verify(Arc::new(HostSql)));

        OUTPUT.with_borrow_mut(|bytes| {
            *bytes = serde_json::to_vec(&result.expect("catalog contract")).unwrap();
            bytes.as_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn length() -> usize {
        OUTPUT.with_borrow(Vec::len)
    }
}
