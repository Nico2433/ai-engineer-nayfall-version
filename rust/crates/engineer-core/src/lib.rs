//! Shared core of the helper (milestone 1: only OS spikes live here).
pub mod spikes;

/// Crate version, shared by both front ends.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
