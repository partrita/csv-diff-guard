//! csv-diff-guard — catch silent data corruption between two pipeline outputs, pure Rust.

pub mod checks;
pub mod cli;
pub mod config;
pub mod csv;
pub mod json;
pub mod loader;
pub mod patterns;
pub mod pyfmt;
pub mod render;

/// Crate version (kept in sync with `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
