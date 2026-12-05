//! The ported suites: plain async functions, one file each, named like the old `scripts/test-<name>.ts`.
use crate::R;
use std::future::Future;
use std::pin::Pin;

pub mod engineer_ids;
pub mod game_agent;
pub mod migration;
pub mod models;
pub mod multi_engineer;
pub mod roster;
pub mod route;
pub mod startup;
pub mod stash;
pub mod tasks;
pub mod util;

pub type SuiteFn = fn() -> Pin<Box<dyn Future<Output = R<()>>>>;

/// The runner of a ported suite, if it is ported.
pub fn ported(name: &str) -> Option<SuiteFn> {
    Some(match name {
        "startup" => || Box::pin(startup::run()),
        "engineer-ids" => || Box::pin(engineer_ids::run()),
        "game-agent" => || Box::pin(game_agent::run()),
        "migration" => || Box::pin(migration::run()),
        "models" => || Box::pin(models::run()),
        "multi-engineer" => || Box::pin(multi_engineer::run()),
        "roster" => || Box::pin(roster::run()),
        "route" => || Box::pin(route::run()),
        "stash" => || Box::pin(stash::run()),
        "tasks" => || Box::pin(tasks::run()),
        _ => return None,
    })
}
