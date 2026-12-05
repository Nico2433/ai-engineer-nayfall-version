//! The ported suites: plain async functions, one file each, named like the old `scripts/test-<name>.ts`.
use crate::R;
use std::future::Future;
use std::pin::Pin;

pub mod route;
pub mod startup;
pub mod stash;

pub type SuiteFn = fn() -> Pin<Box<dyn Future<Output = R<()>>>>;

/// The runner of a ported suite, if it is ported.
pub fn ported(name: &str) -> Option<SuiteFn> {
    Some(match name {
        "startup" => || Box::pin(startup::run()),
        "route" => || Box::pin(route::run()),
        "stash" => || Box::pin(stash::run()),
        _ => return None,
    })
}
