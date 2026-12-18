//! The suites: plain async functions, one file each, named like the former `scripts/test-<name>.ts`.
use crate::R;
use std::future::Future;
use std::pin::Pin;

pub mod autopilot;
pub mod bus;
pub mod bus_turned;
pub mod combat_dump;
pub mod corpse;
pub mod defense;
pub mod engineer_ids;
pub mod fluid_lines;
pub mod game;
pub mod game_agent;
pub mod goals;
pub mod grow;
pub mod layout_dir;
pub mod lines;
pub mod lines_race;
pub mod memory;
pub mod migration;
pub mod models;
pub mod multi_engineer;
pub mod order;
pub mod outposts;
pub mod planet_goals;
pub mod planets;
pub mod pollution;
pub mod ports;
pub mod reload;
pub mod roster;
pub mod route;
pub mod smelter;
pub mod soak;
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
        "game" => || Box::pin(game::run()),
        "game-agent" => || Box::pin(game_agent::run()),
        "corpse" => || Box::pin(corpse::run()),
        "defense" => || Box::pin(defense::run()),
        "lines" => || Box::pin(lines::run()),
        "order" => || Box::pin(order::run()),
        "planets" => || Box::pin(planets::run()),
        "outposts" => || Box::pin(outposts::run()),
        "smelter" => || Box::pin(smelter::run()),
        "grow" => || Box::pin(grow::run()),
        "layout-dir" => || Box::pin(layout_dir::run()),
        "goals" => || Box::pin(goals::run()),
        "pollution" => || Box::pin(pollution::run()),
        "planet-goals" => || Box::pin(planet_goals::run()),
        "lines-race" => || Box::pin(lines_race::run()),
        "bus-turned" => || Box::pin(bus_turned::run()),
        "soak" => || Box::pin(soak::run()),
        "bus" => || Box::pin(bus::run()),
        "combat-dump" => || Box::pin(combat_dump::run()),
        "fluid-lines" => || Box::pin(fluid_lines::run()),
        "autopilot" => || Box::pin(autopilot::run()),
        "migration" => || Box::pin(migration::run()),
        "models" => || Box::pin(models::run()),
        "multi-engineer" => || Box::pin(multi_engineer::run()),
        "roster" => || Box::pin(roster::run()),
        "route" => || Box::pin(route::run()),
        "stash" => || Box::pin(stash::run()),
        "reload" => || Box::pin(reload::run()),
        "memory" => || Box::pin(memory::run()),
        "tasks" => || Box::pin(tasks::run()),
        _ => return None,
    })
}
