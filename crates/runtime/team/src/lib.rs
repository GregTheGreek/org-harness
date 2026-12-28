pub mod alarm;
pub mod api;
pub mod roles;
pub mod task;
pub mod workflows;

pub use api::{Operation, Policy, Team};

pub type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;
