//! The suites: plain async functions, one file each, named like the former `scripts/test-<name>.ts`.
use crate::R;
use std::future::Future;
use std::pin::Pin;

pub mod audit;
pub mod autopilot;
pub mod base_labs;
pub mod belts;
pub mod block_build;
pub mod block_bus;
pub mod block_check;
pub mod block_facts;
pub mod block_green;
pub mod block_owner;
pub mod block_world;
pub mod building;
pub mod bus;
pub mod bus_ask;
pub mod bus_proof;
pub mod bus_tap;
pub mod bus_turned;
pub mod cold;
pub mod combat_dump;
pub mod corpse;
pub mod defense;
pub mod engineer_ids;
pub mod far_stock;
pub mod feed;
pub mod fluid_lines;
pub mod game;
pub mod game_agent;
pub mod gear;
pub mod ghost_order;
pub mod goals;
pub mod goals_rates;
pub mod grow;
pub mod imports;
pub mod improve;
pub mod join;
pub mod keep_fed;
pub mod layout_dir;
pub mod lines;
pub mod lines_race;
pub mod long_run;
pub mod memory;
pub mod migration;
pub mod migration_recent;
pub mod models;
pub mod multi_engineer;
pub mod obtain;
pub mod opening;
pub mod order;
pub mod outposts;
pub mod parts_column;
pub mod plan_all;
pub mod planet_goals;
pub mod planets;
pub mod players;
pub mod pollution;
pub mod ports;
pub mod reload;
pub mod roster;
pub mod roster_follow;
pub mod route;
pub mod route_bench;
pub mod search;
pub mod selectors;
pub mod slow_ticks;
pub mod smelter;
pub mod soak;
pub mod spider_clear;
pub mod spider_group;
pub mod spider_mods;
pub mod startup;
pub mod stash;
pub mod target_score;
pub mod tasks;
pub mod travel;
pub mod travel_flight;
pub mod travel_lignumis;
pub mod turret_ammo;
pub mod two_planets;
pub mod util;
pub mod vehicle_seat;
pub mod wear_ends;
pub mod where_is_it;

pub type SuiteFn = fn() -> Pin<Box<dyn Future<Output = R<()>>>>;

macro_rules! registry {
    ($($cli:literal => $module:ident),* $(,)?) => {
        /// The suites' names.
        pub const NAMES: &[&str] = &[$($cli),*];

        /// The runner of a suite: one line per suite below, `"cli-name" => module`.
        pub fn ported(name: &str) -> Option<SuiteFn> {
            match name {
                // (Judged here: a suite that returns `Ok` having tried nothing didn't pass. The commit is read before the run.)
                $($cli => Some(|| Box::pin(async {
                    let at = crate::suite_record::commit();
                    crate::case::conclude($cli, &at, $module::run().await)
                })),)*
                _ => None,
            }
        }
    };
}
registry! {
    "startup" => startup,
    "cold" => cold,
    "engineer-ids" => engineer_ids,
    "game" => game,
    "block-facts" => block_facts,
    "block-build" => block_build,
    "block-bus" => block_bus,
    "ghost-order" => ghost_order,
    "block-check" => block_check,
    "block-green" => block_green,
    "improve" => improve,
    "block-owner" => block_owner,
    "building" => building,
    "bus-tap" => bus_tap,
    "game-agent" => game_agent,
    "corpse" => corpse,
    "defense" => defense,
    "belts" => belts,
    "lines" => lines,
    "order" => order,
    "planets" => planets,
    "outposts" => outposts,
    "smelter" => smelter,
    "grow" => grow,
    "layout-dir" => layout_dir,
    "goals" => goals,
    "pollution" => pollution,
    "plan-all" => plan_all,
    "planet-goals" => planet_goals,
    "lines-race" => lines_race,
    "bus-turned" => bus_turned,
    "long-run" => long_run,
    "soak" => soak,
    "bus-proof" => bus_proof,
    "bus-ask" => bus_ask,
    "bus" => bus,
    "combat-dump" => combat_dump,
    "fluid-lines" => fluid_lines,
    "audit" => audit,
    "autopilot" => autopilot,
    "base-labs" => base_labs,
    "far-stock" => far_stock,
    "where-is-it" => where_is_it,
    "obtain" => obtain,
    "feed" => feed,
    "gear" => gear,
    "imports" => imports,
    "migration" => migration,
    "models" => models,
    "multi-engineer" => multi_engineer,
    "opening" => opening,
    "parts-column" => parts_column,
    "players" => players,
    "roster" => roster,
    "route" => route,
    "stash" => stash,
    "reload" => reload,
    "join" => join,
    "keep-fed" => keep_fed,
    "memory" => memory,
    "search" => search,
    "tasks" => tasks,
    "turret-ammo" => turret_ammo,
    "travel-flight" => travel_flight,
    "travel" => travel,
    "two-planets" => two_planets,
    "spider-group" => spider_group,
    "spider-clear" => spider_clear,
    "spider-mods" => spider_mods,
    "route-bench" => route_bench,
    "target-score" => target_score,
    "vehicle-seat" => vehicle_seat,
    "wear-ends" => wear_ends,
}
