//! Shared core of the helper: settings, credentials, single instance, RCON.
pub mod agent;
pub mod anthropic;
pub mod api;
pub mod applog;
pub mod backend;
pub mod catalog;
pub mod cli;
pub mod compaction;
pub mod config;
pub mod connections;
pub mod credentials;
pub mod detect;
pub mod effort;
pub mod failure;
pub mod fsx;
pub mod game;
pub mod handoff;
pub mod http;
pub mod inference;
pub mod instance;
pub mod integration;
#[cfg(any(test, feature = "testing"))]
mod memstore;
pub mod modinstall;
pub mod modsettings;
pub mod openai;
pub mod opencode_model;
pub mod paths;
pub mod profiles;
pub mod prompt;
pub mod rcon;
pub mod rewound;
pub mod room;
pub mod runner;
pub mod secret;
pub mod settings;
pub mod setup;
pub mod stamp;
pub mod store;
pub mod tips;
pub mod tools;
pub mod updater;
pub mod updater_appimage;
pub mod updater_fs;
pub mod updates;
#[cfg(windows)]
mod winacl;
pub mod wire;
pub mod zipwrite;

/// Crate version, shared by both front ends.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
