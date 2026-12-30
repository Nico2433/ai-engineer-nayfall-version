//! Mining outposts: the `mine_patch` tool on scripted patches, each
//! case on its own fresh server (`PLANET=nauvis,fulgora`, `CASE=a,b` picks). Per case: the fixture (iron within 230 of home
//! removed, a patch made by script), the tool call, the engineer running at `SPEED` until the goal completes or blocks, then checks
//! on what was built and what the chest received over a game minute. Also times the planner call by call (stepped, the longest
//! under 6 ms). Items for the parts are given to the engineer (crafting them is test:planet-goals' business).
use super::util::{cut, env_num, list, num, text, tpl};
use crate::case::{ensure, filter, number, ran, select};
use crate::game::ToolResult;
use crate::harness::{Session, with_session};
use crate::planets::{self, World, start_planet};
use crate::server::{Server, StartOptions, exclusive_dir};
use crate::suites::ports;
use crate::timing;
use crate::{R, check, check_eq, check_match};
use engineer_core::wire::stringify;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};

mod layout;
mod mined;
mod output;
mod ownership;
mod support;
mod waits;

use layout::*;
use mined::*;
use output::*;
use ownership::*;
use support::*;
use waits::*;
/// The cases in the TS order, with their planet.
pub(super) const CASES: [(&str, &str); 29] = [
    ("diagonal", "nauvis"),
    ("half", "nauvis"),
    ("electric", "nauvis"),
    ("bigpoles", "nauvis"),
    ("blockers", "nauvis"),
    ("claims", "nauvis"),
    ("two", "nauvis"),
    ("replaced", "nauvis"),
    ("output", "nauvis"),
    ("leak", "nauvis"),
    ("far", "nauvis"),
    ("fallback", "nauvis"),
    ("budget", "nauvis"),
    ("turnqueue", "nauvis"),
    ("waits", "nauvis"),
    ("foreignchest", "nauvis"),
    ("conflict", "nauvis"),
    ("reserve", "nauvis"),
    ("owner", "nauvis"),
    ("mined", "nauvis"),
    ("mined-verifying", "nauvis"),
    ("mined-again", "nauvis"),
    ("mined-electric", "nauvis"),
    ("mined-paused", "nauvis"),
    ("mined-away", "nauvis"),
    ("covered", "nauvis"),
    ("taken-weak", "nauvis"),
    ("taken-two", "nauvis"),
    ("scrap", "fulgora"),
];
const PORT: u16 = ports::OUTPOSTS;
/// The second server of `turnqueue`, which loads the first one's save.
const RELOAD_PORT: u16 = ports::OUTPOSTS_2;
fn speed() -> f64 {
    env_num("SPEED", 20.0)
}
pub async fn run() -> R<()> {
    let planets = filter("PLANET", &["nauvis", "fulgora"])?;
    let only = select("CASE", &CASES.map(|c| c.0))?;
    with_session("outposts", async |session: &Session| {
        let mut rows: Vec<String> = vec![];
        let mut failed: Vec<String> = vec![];
        for (name, planet) in CASES {
            if !planets.picks(planet) || !only.picks(name) {
                continue;
            }
            ran(name);
            println!("\n=== {planet}: {name} ===");
            let started = Instant::now();
            let result = if name == "turnqueue" {
                Box::pin(turnqueue(session)).await
            } else {
                timing::retrying(async || Box::pin(one(session, name, planet)).await).await
            };
            match result {
                Ok(said) => {
                    println!("  passed: {said}");
                    rows.push(format!(
                        "| {name} | {planet} | ok | {} |",
                        said.replace('|', "/")
                    ));
                }
                Err(e) => {
                    failed.push(e.clone());
                    eprintln!("  FAILED: {e}");
                    rows.push(format!(
                        "| {name} | {planet} | FAIL | {} |",
                        cut(&e.replace('|', "/"), 200)
                    ));
                }
            }
            println!("  ({:.0} s)", started.elapsed().as_secs_f64());
        }
        println!("\n| case | planet | result | what |\n|---|---|---|---|");
        for r in &rows {
            println!("{r}");
        }
        if !failed.is_empty() {
            let slow = timing::all_limits(&failed);
            return Err(format!("{} outpost case(s) failed{slow}", failed.len()));
        }
        Ok(())
    })
    .await
}
/// One case on its own fresh world: what it says it saw.
async fn one(session: &Session, name: &str, planet: &str) -> R<String> {
    let mut said = String::new();
    session
        .server(planets::options(planet, PORT)?, async |server: &Server| {
            let world = start_planet(server, planet, None).await?;
            let w = &world;
            said = match name {
                "diagonal" => Box::pin(diagonal(w)).await,
                "half" => Box::pin(half(w)).await,
                "electric" => Box::pin(electric(w)).await,
                "bigpoles" => Box::pin(bigpoles(w)).await,
                "blockers" => Box::pin(blockers(w)).await,
                "claims" => Box::pin(claims(w)).await,
                "two" => Box::pin(two(w)).await,
                "replaced" => Box::pin(replaced(w)).await,
                "output" => Box::pin(output(w)).await,
                "leak" => Box::pin(leak(w)).await,
                "far" => Box::pin(far(w)).await,
                "fallback" => Box::pin(fallback(w)).await,
                "budget" => Box::pin(budget(w)).await,
                "waits" => Box::pin(waits(w)).await,
                "foreignchest" => Box::pin(foreignchest(w)).await,
                "conflict" => Box::pin(conflict(w)).await,
                "reserve" => Box::pin(reserve(w)).await,
                "owner" => Box::pin(owner(w)).await,
                "mined" => Box::pin(mined(w)).await,
                "taken-weak" => Box::pin(taken(w, true)).await,
                "taken-two" => Box::pin(taken(w, false)).await,
                "mined-verifying" => Box::pin(mined_verifying(w)).await,
                "mined-again" => Box::pin(mined_again(w)).await,
                "mined-electric" => Box::pin(mined_electric(w)).await,
                "mined-paused" => Box::pin(mined_paused(w)).await,
                "mined-away" => Box::pin(mined_away(w)).await,
                "covered" => Box::pin(covered(w)).await,
                "scrap" => Box::pin(scrap(w)).await,
                other => Err(format!("no outposts case {other}")),
            }?;
            Ok(())
        })
        .await?;
    Ok(said)
}
// Helpers.
// The cases.
