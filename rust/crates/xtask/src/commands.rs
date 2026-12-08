//! The static command table: names matching the old `bun run` aliases. A suite not ported yet says so and names the old command;
//! it never reports a pass.
use crate::{R, suites};

pub struct Suite {
    pub name: &'static str,
    /// The Bun command that still runs it.
    pub bun: &'static str,
    /// What it needs beyond the game itself, and its selectors.
    pub needs: &'static str,
}

const fn s(name: &'static str, bun: &'static str, needs: &'static str) -> Suite {
    Suite { name, bun, needs }
}

/// The 27 suites at 0.2.44 (`soak` has no package alias), and `game-agent`, the end-to-end section of `game` ported on its own.
pub const SUITES: &[Suite] = &[
    s(
        "game",
        "bun run test:game",
        "TEST_SPACE_AGE=1 adds Space Age; PERF_REPORT_ONLY",
    ),
    s(
        "game-agent",
        "bun run test:game (only its end-to-end section)",
        "a scripted model through the production agent and runner",
    ),
    s(
        "autopilot",
        "bun run test:autopilot",
        "SPEED, MAX_MINUTES, USE_BASE=1",
    ),
    s("goals", "bun run test:goals", "SPEED, TEST_SPACE_AGE"),
    s("pollution", "bun run test:pollution", "SPEED"),
    s("bus", "bun run test:bus", "SPEED, MAX_MINUTES"),
    s(
        "bus-turned",
        "bun run test:bus-turned",
        "BUS_DIR 0-3, BUS_MIRROR=1, SPEED, MAX_MINUTES",
    ),
    s("smelter", "bun run test:smelter", "SMELTER_FRAMES"),
    s("layout-dir", "bun run test:layout-dir", ""),
    s("grow", "bun run test:grow", ""),
    s("route", "bun run test:route", ""),
    s("stash", "bun run test:stash", ""),
    s("order", "bun run test:order", ""),
    s("corpse", "bun run test:corpse", ""),
    s("tasks", "bun run test:tasks", ""),
    s(
        "migration",
        "bun run test:migration",
        "git (OLD_REF's mod/), MOD=old, KEEP_SAVES, UPDATE_FIXTURES=1 (never a parity step)",
    ),
    s("engineer-ids", "bun run test:engineer-ids", ""),
    s("multi-engineer", "bun run test:multi-engineer", ""),
    s("roster", "bun run test:roster", ""),
    s("models", "bun run test:models", ""),
    s("lines", "bun run test:lines", "SPEED"),
    s("lines-race", "bun run test:lines-race", ""),
    s(
        "startup",
        "bun run test:startup",
        "mods any-planet-start, fulgora-extended-1 in the mods folder (read only)",
    ),
    s(
        "planets",
        "bun run test:planets",
        "planet mods in the mods folder; PLANET=a,b",
    ),
    s(
        "planet-goals",
        "bun run test:planet-goals",
        "planet mods; PLANET, ITEM, MINUTES, SPEED, RATE, IDLE, WALL",
    ),
    s(
        "outposts",
        "bun run test:outposts",
        "CASE=a,b, PLANET=nauvis,fulgora, MINUTES, SPEED, WALL",
    ),
    s(
        "fluid-lines",
        "bun run test:fluid-lines",
        "CASE=a,b, PLANET=nauvis,fulgora, MINUTES, SPEED, WALL, BATCH_LIMIT, FIRST_BUILD, GC_MODE, PLAN_DEBUG, PLAN_REPORT",
    ),
    s(
        "soak",
        "bun scripts/test-soak.ts",
        "SOAK_MINUTES (30), SPEED (30); long",
    ),
];

/// Ported but not yet run against its Bun original (see the parity ledger).
const PENDING_PARITY: &[&str] = &[];

pub fn list() {
    println!("{:<16} {:<22} {}", "suite", "status", "old command; needs");
    for s in SUITES {
        let status = if PENDING_PARITY.contains(&s.name) {
            "ported-pending-parity"
        } else if suites::ported(s.name).is_some() {
            "ported"
        } else {
            "bun only"
        };
        let needs = if s.needs.is_empty() {
            String::new()
        } else {
            format!("; needs {}", s.needs)
        };
        println!("{:<16} {:<22} {}{}", s.name, status, s.bun, needs);
    }
    println!(
        "{:<16} {:<10} bun run eval:planets; ported-pending-parity: cargo xtask eval planets (the Rust app and a running local model; PLANET, SCENARIO, MINUTES, TURNS, QUIET, AIE_APP_BIN)",
        "eval", "ported*"
    );
    println!(
        "\nother: check, check-version, list, test <suite>, diag <base|lines|red|spot> <save> …, smoke-app, eval planets, mod package"
    );
}

/// The "not ported" line, naming the command that still does the job.
pub fn not_ported(bun: &str) -> String {
    format!("not ported yet — use {bun}")
}

pub fn suite_bun(name: &str) -> R<&'static str> {
    SUITES
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.bun)
        .ok_or_else(|| format!("unknown suite {name:?}; `cargo xtask list` names them"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_old_alias_has_a_suite_and_unported_ones_name_their_old_command() {
        assert_eq!(SUITES.len(), 28);
        assert_eq!(
            not_ported(suite_bun("game").unwrap()),
            "not ported yet — use bun run test:game"
        );
        assert_eq!(suite_bun("soak").unwrap(), "bun scripts/test-soak.ts");
        assert!(suite_bun("nope").is_err());
        let mut names: Vec<_> = SUITES.iter().map(|s| s.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), SUITES.len());
    }
}
