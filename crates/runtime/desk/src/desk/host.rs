use super::{Operation, Policy};
use crate::Result;
use nanocode_durability_core::{Sql, StoreFuture};
use org_harness_runtime::{PrincipalId, Scope, desk::DeskStore};
use serde_json::Value;
use std::sync::Arc;

pub type FutureResult<'a, T> = StoreFuture<'a, Result<T>>;

pub struct Context {
    pub sql: Arc<dyn Sql + Send + Sync>,
    pub policy: Policy,
    pub principal: PrincipalId,
    pub scope: Scope,
}

pub struct Snapshot {
    pub hand_host: Value,
    pub hand: Value,
}

pub trait Host: Send + Sync {
    fn recover<'a>(&'a mut self, _: &'a DeskStore, _: &'a Policy) -> FutureResult<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn handle(&mut self, context: Context, operation: Operation) -> FutureResult<'_, Value>;
    fn revoke<'a>(&'a mut self, _: &'a PrincipalId) -> FutureResult<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn snapshot(&self, _: &PrincipalId) -> Snapshot {
        Snapshot {
            hand_host: Value::Null,
            hand: Value::Null,
        }
    }
}

pub struct Unavailable;
impl Host for Unavailable {
    fn handle(&mut self, _: Context, _: Operation) -> FutureResult<'_, Value> {
        Box::pin(async { Err("This operation needs a configured native desk host".into()) })
    }
}
