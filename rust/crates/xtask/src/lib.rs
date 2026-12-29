//! The developer-only tools behind `cargo xtask`: the Factorio test harness, eval and repo tools. Depends on engineer-core, never
//! the reverse; release bundles don't contain it.
mod alias;
pub mod case;
pub mod check;
pub mod cleanup;
pub mod commands;
pub mod copies;
pub mod counted;
mod defined;
pub mod diag;
mod disk;
pub mod docs;
pub mod eval;
pub mod fake;
pub mod flows;
pub mod game;
pub mod goal_status;
mod hands;
pub mod harness;
mod kept;
pub mod knot;
pub mod layers;
pub mod limits;
mod lua_fields;
pub mod modapi;
pub mod modzip;
mod names;
pub mod planets;
pub mod prune;
#[cfg(test)]
mod rows_tests;
pub mod server;
pub mod size;
pub mod smoke;
mod smoke_settings;
mod spots;
pub mod standing;
pub mod suite_record;
pub mod suites;
mod text_views;
pub mod timing;
pub mod twice;
pub mod zipread;

/// Every harness function fails with a message (a case label first, when an assertion made it).
pub type R<T = ()> = Result<T, String>;

/// A regex literal, compiled once.
macro_rules! js_regex {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern"));
        &*RE
    }};
}
pub(crate) use js_regex;
