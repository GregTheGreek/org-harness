use super::{Operation, Policy};
use crate::Result;
use nanocode_durability_core::{Sql, StoreFuture};
use remorse_runtime::{PrincipalId, Scope, records::RecordStore};
use serde::Serialize;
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

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Connection {
    Connecting,
    Connected,
    Stopped { reason: &'static str },
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HandHealth {
    Unsupported,
    Detached,
    Attachment(Box<AttachmentHealth>),
}

#[derive(Serialize)]
pub struct AttachmentHealth {
    pub id: String,
    pub session: remorse_runtime::SessionId,
    pub account: remorse_runtime::AccountId,
    pub catalog: Option<remorse_runtime::catalog::CatalogPin>,
    pub expires_at_ms: u64,
    pub workbench: remorse_workbench::Limits,
    pub connection: Connection,
}

pub trait Host: Send + Sync {
    fn hand_health(&self, _: &PrincipalId) -> HandHealth {
        HandHealth::Unsupported
    }
    fn recover<'a>(&'a mut self, _: &'a RecordStore, _: &'a Policy) -> FutureResult<'a, ()> {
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
        Box::pin(async { Err("This operation needs a configured native records host".into()) })
    }
}
