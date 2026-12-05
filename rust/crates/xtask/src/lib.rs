//! The developer-only tools behind `cargo xtask`: the Factorio test harness, eval and repo tools. Depends on engineer-core, never
//! the reverse; release bundles don't contain it. See docs/plans/harness-rust.md and its ledger.
pub mod case;
pub mod check;
pub mod cleanup;
pub mod commands;
pub mod diag;
pub mod fake;
pub mod game;
pub mod harness;
pub mod limits;
pub mod modzip;
pub mod planets;
pub mod server;
pub mod suites;
pub mod zipread;

/// Every harness function fails with a message (a case label first, when an assertion made it).
pub type R<T = ()> = Result<T, String>;
