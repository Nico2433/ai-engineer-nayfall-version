//! Shared core of the helper: settings, credentials, single instance, RCON.
pub mod agent;
pub mod api;
pub mod config;
pub mod credentials;
pub mod detect;
pub mod game;
pub mod instance;
pub mod js;
pub mod profiles;
pub mod prompt;
pub mod rcon;
pub mod runner;
pub mod tips;
pub mod tools;
pub mod setup;
pub mod spikes;
pub mod store;

/// Crate version, shared by both front ends.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
