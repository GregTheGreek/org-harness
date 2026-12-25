#[path = "catalog-contract.rs"]
mod contract;
#[path = "desk-contract.rs"]
mod desk_contract;

async fn verify(
    sql: std::sync::Arc<dyn nanocode_durability_core::Sql + Send + Sync>,
) -> Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>> {
    let mut result = contract::verify(sql.clone()).await?;
    result["headless_controls"] = desk_contract::verify(sql).await?;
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
    struct Platform;
    impl Host for Platform {
        fn spawn_local(&self, _: LocalFuture<'static, ()>) {
            panic!("check cannot spawn")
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
        nanocode::platform::install(Rc::new(Platform)).expect("platform");
        let future = super::verify(Arc::new(HostSql));
        let Poll::Ready(result) = std::pin::pin!(future)
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("check suspended")
        };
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
