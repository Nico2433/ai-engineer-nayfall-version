//! The static command table: the suites, and what each needs. Names match the former harness's script aliases.
use crate::R;

pub struct Suite {
    pub name: &'static str,
    /// What it needs beyond the game itself, and its selectors.
    pub needs: &'static str,
}

const fn s(name: &'static str, needs: &'static str) -> Suite {
    Suite { name, needs }
}

/// Every suite of `suites::NAMES` (a test keeps the two the same).
pub const SUITES: &[Suite] = &[
    s(
        "game",
        "CASE=a,b (any alone), TEST_SPACE_AGE=1 adds Space Age; PERF_REPORT_ONLY; UPDATE_FIXTURES=1 writes the tool catalog's snapshot",
    ),
    s(
        "game-agent",
        "a scripted model through the production agent and runner",
    ),
    s("autopilot", "SPEED, MAX_MINUTES, USE_BASE=1"),
    s("goals", "SPEED, TEST_SPACE_AGE"),
    s("pollution", "SPEED"),
    s("bus", "SPEED, MAX_MINUTES"),
    s(
        "bus-turned",
        "BUS_DIR 0-3, BUS_MIRROR=1, SPEED, MAX_MINUTES",
    ),
    s("smelter", "SMELTER_FRAMES"),
    s("layout-dir", ""),
    s("grow", ""),
    s("route", ""),
    s("stash", ""),
    s("base-labs", ""),
    s("keep-fed", ""),
    s("far-stock", ""),
    s("where-is-it", ""),
    s("obtain", ""),
    s("feed", ""),
    s(
        "building",
        "ONLY=a,b; TEST_SPACE_AGE=1 adds quality, coldpaste and coldmany",
    ),
    s("gear", ""),
    s("imports", ""),
    s(
        "audit",
        "ONLY=a,b; TEST_SPACE_AGE=1 for its Space Age cases",
    ),
    s("memory", ""),
    s("order", ""),
    s(
        "reload",
        "git (RELOAD_REF, default main: its mod/ makes the save the working tree loads and runs 5,000 ticks)",
    ),
    s(
        "join",
        "POINTS, TICKS; TEST_SPACE_AGE=1; JOIN_BUS=1; a real save by hand: JOIN_SAVE + JOIN_MODS",
    ),
    s("corpse", ""),
    s(
        "defense",
        "CASE=a,b (vehicle and later ones need fortify); vehammo, perf, perfchart, keepwait, kitetrace only by CASE",
    ),
    s(
        "tasks",
        "CASE=chain (a queued task and its order, however it ends), inside (what is refused alone, inside steps and queue), …",
    ),
    s("search", ""),
    s(
        "migration",
        "git (OLD_REF's mod/), CASE=gone (a removed mod; GONE=place,craft,...), MOD=old, KEEP_SAVES, UPDATE_FIXTURES=1 (never a parity step)",
    ),
    s("engineer-ids", ""),
    s("multi-engineer", ""),
    s(
        "roster",
        "CASE=gone (nothing kept of an engineer, a player, a surface or a team that is gone)",
    ),
    s("players", ""),
    s("models", ""),
    s("lines", "SPEED"),
    s("belts", ""),
    s("lines-race", ""),
    s(
        "startup",
        "mods any-planet-start, fulgora-extended-1 in the mods folder (read only)",
    ),
    s("planets", "planet mods in the mods folder; PLANET=a,b"),
    s(
        "cold",
        "frozen planets (Aquilo, Paracelsin, Frozeta): site.stays_warm against the engine's entity.frozen; PLANET=a,b, SECONDS, COST=1",
    ),
    s(
        "planet-goals",
        "planet mods; PLANET, ITEM, MINUTES, SPEED, RATE, IDLE, WALL",
    ),
    s(
        "outposts",
        "CASE=a,b, PLANET=nauvis,fulgora, MINUTES, SPEED, WALL",
    ),
    s(
        "fluid-lines",
        "CASE=a,b, PLANET=nauvis,fulgora, MINUTES, SPEED, WALL, BATCH_LIMIT, FIRST_BUILD, GC_MODE, PLAN_DEBUG, PLAN_REPORT",
    ),
    s("bus-tap", "Space Age"),
    s("block-facts", "Space Age"),
    s("block-green", ""),
    s("block-build", ""),
    s("block-bus", ""),
    s("parts-column", ""),
    s("ghost-order", "GHOST_ORDER_CASE"),
    s("block-owner", "OWNER_SAVE, OWNER_MODS"),
    s("block-check", "the owner's Krastorio 2 mods"),
    s("improve", "the owner's Krastorio 2 mods"),
    s("travel", "Space Age"),
    s("plan-all", "FACTORIO_MODS=<folder>, PLANET"),
    s("two-planets", "ONLY=a,b"),
    s("vehicle-seat", ""),
    s("wear-ends", "CASE=a,b; Space Age"),
    s("spider-group", ""),
    s("spider-clear", ""),
    s(
        "spider-mods",
        "FACTORIO_MODS with SpidertronPatrols, Big-Monsters, mferrari_lib",
    ),
    s("route-bench", "ROUTE_WHO=aai"),
    s("target-score", "BENCH=1"),
    s("travel-flight", "Space Age; a ship that really flies"),
    s(
        "turret-ammo",
        "a test mod whose firearm magazine is not the turret's ammo",
    ),
    s(
        "opening",
        "a test mod whose burner drill takes what Nauvis lacks",
    ),
    s(
        "long-run",
        "RUN_OUT, RUN_HOURS (3), ENGINEERS, MAP_SEED, TEST_SPACE_AGE, RUN_RECORD",
    ),
    s("soak", "SOAK_MINUTES (30), SPEED (30); long"),
    s(
        "bus-proof",
        "OWNER_SAVE, OWNER_MODS, PROOF_MINUTES (60), PROOF_AS_IS, PROOF_WRAP, PROOF_LUA, PROOF_MOD, PROOF_KEEP, PROOF_OFF",
    ),
    s(
        "bus-ask",
        "OWNER_SAVE, OWNER_MODS, ASK_ITEM, ASK_AT (\"x,y\" or none), ASK_KEEP, ASK_NOASK, ASK_MINUTES (30)",
    ),
    s(
        "combat-dump",
        "FACTORIO_MODS with the combat mods; writes docs/research/combat-mods.json",
    ),
];

pub fn list() {
    println!("{:<16} needs", "suite");
    for s in SUITES {
        println!("{:<16} {}", s.name, s.needs);
        for (var, names) in crate::suites::selectors::selectors(s.name) {
            for line in wrapped(&format!("{var}:"), &names) {
                println!("{:<18}{line}", "");
            }
        }
    }
    println!(
        "{:<16} the Rust app and a running local model; PLANET, SCENARIO, MINUTES, TURNS, QUIET, AIE_APP_BIN, MODEL, CONTEXT",
        "eval planets"
    );
    println!("\nplain variables, by the file under rust/crates/xtask/src that reads them:");
    let src = crate::server::root().join("rust/crates/xtask/src");
    for (file, names) in crate::suites::selectors::variables(&src) {
        for line in wrapped(&format!("{file}:"), &names) {
            println!("  {line}");
        }
    }
    println!(
        "\nother: check, check-version, list, test <suite>, diag <base|lines|red|spot|joblog|supply> <save> …, smoke-app, eval planets, mod package"
    );
}

/// `head` and the names after it, in lines of a readable length.
fn wrapped(head: &str, names: &[String]) -> Vec<String> {
    let mut out = vec![head.to_string()];
    for name in names {
        // (A name with spaces in it is read as one.)
        let name = if name.contains(' ') {
            format!("\"{name}\"")
        } else {
            name.clone()
        };
        let last = out.len() - 1;
        if out[last].len() + name.len() >= 110 {
            out.push(format!("  {name}"));
        } else {
            out[last] = format!("{} {name}", out[last]);
        }
    }
    out
}

pub fn unknown(name: &str) -> R<()> {
    Err(format!(
        "unknown suite {name:?}; `cargo xtask list` names them"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_suite_that_runs_is_listed_once_and_every_listed_one_runs() {
        let mut listed: Vec<_> = SUITES.iter().map(|s| s.name).collect();
        let mut run = crate::suites::NAMES.to_vec();
        listed.sort();
        run.sort();
        assert_eq!(listed, run);
    }
}
