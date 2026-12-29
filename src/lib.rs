//! The adapter drivers, as a library so that tests can reach them
pub mod bridge;
pub mod chip;
mod pty;

#[cfg(feature = "android")]
boltffi::scaffolding!();
#[cfg(feature = "android")]
mod ffi;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
