//! The adapter drivers, as a library so that tests can reach them
pub mod bridge;
pub mod chip;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
