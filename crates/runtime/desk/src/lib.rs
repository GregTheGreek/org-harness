pub mod alarm;
pub mod desk;
pub mod roles;
pub mod task;
pub mod workflows;

pub use desk::{Operation, Policy, Team};

pub type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;
