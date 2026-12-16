//! The real-game integration suite (former scripts/test-game.ts): drives the mod's tools in a disposable headless world, in one shared
//! world and in the order the TS file runs them, as one suite: the protocol and the model picker, pings and cheats, the goal planner
//! on made-up recipe graphs, fluid line layouts, goals and plans from the real game data, every tool in turn (observe, find, mine,
//! craft, place, take, insert, steps, ghosts, steam power, enemies), then using the base, items keeping their state, and the scripted
//! model through the production agent. `TEST_SPACE_AGE=1` adds the DLC, `PERF_REPORT_ONLY=1` reports the timings without asserting
//! their 95th percentiles and longest ticks.
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::util::{int, space_age};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::Duration;

mod base;
mod fluid;
mod planner;
mod tools;
mod world;

pub async fn run() -> R<()> {
    with_server(
        "game",
        StartOptions {
            space_age: space_age(),
            ..Default::default()
        },
        async |server: &Server| tokio::task::LocalSet::new().run_until(body(server)).await,
    )
    .await
}

/// The shared world of the suite: the server, the one helper app it speaks for, and the poll cursor.
pub struct Ctx<'a> {
    pub server: &'a Server,
    pub game: Game,
    pub after: Cell<i64>,
}

impl Ctx<'_> {
    /// `/sc <code>` (the game's scenario context).
    pub async fn lua(&self, code: &str) -> R<String> {
        self.server.lua(code).await
    }

    /// A tool whose failure is a failure of the test.
    pub async fn tool(&self, name: &str, args: Value) -> R<Value> {
        let r = self.game.tool(name, args).await?;
        if !r.ok {
            return Err(format!("{name} failed: {}", r.error));
        }
        Ok(r.result)
    }

    /// Waits for an event of one of `kinds` (time spent watching the test doesn't count: the game runs slower meanwhile). The cursor
    /// moves past each event looked at up to and including the one returned, as the TS does.
    pub async fn wait_for(&self, kinds: &[&str], timeout_ms: u64) -> R<Value> {
        self.server
            .until_every(
                &kinds.join("/"),
                timeout_ms as f64 / 1000.0,
                Duration::from_millis(250),
                async || {
                    let poll = self.game.poll(self.after.get()).await?;
                    for item in poll["items"].as_array().into_iter().flatten() {
                        self.after.set(self.after.get().max(int(&item["id"])));
                        if kinds.iter().any(|k| item["kind"] == *k) {
                            return Ok(Some(item.clone()));
                        }
                    }
                    Ok(None)
                },
            )
            .await
    }

    pub async fn wait(&self, kinds: &[&str]) -> R<Value> {
        self.wait_for(kinds, 60_000).await
    }

    /// A number printed by `/sc`.
    pub async fn number(&self, code: &str) -> R<f64> {
        Ok(crate::case::number(&self.lua(code).await?))
    }

    /// The mod's Lua (`/sc __ai-engineer__`), text.
    pub async fn modlua(&self, code: &str) -> R<String> {
        self.server.mod_lua(code).await
    }
}

/// Whether another Factorio process runs on this host (so a 95th percentile can't be held to its limit): `PERF_REPORT_ONLY=1` says
/// so for a host where the base tests' 95th percentiles sit just over their limits alone.
pub fn other_factorio_running() -> bool {
    if std::env::var("PERF_REPORT_ONLY").is_ok_and(|v| v == "1") {
        return true;
    }
    let mut n = 0;
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        if let Ok(comm) = std::fs::read_to_string(e.path().join("comm")) {
            if comm.trim() == "factorio" {
                n += 1;
            }
        }
    }
    n > 1
}

/// Timing assertions that survive a loaded machine without going blind: the median (what a real slowdown moves) is asserted against
/// 0.8 of the limit always; the 95th percentile (which another process's load moves by itself) and the longest tick against their
/// limits only while no other Factorio process runs here, else just reported.
pub fn timed(what: &str, p95: f64, median: f64, limit: f64, longest: Option<(f64, f64)>) -> R<()> {
    let check = |ok, said| crate::timing::check("game/timing", what, ok, said);
    check(
        median < 0.8 * limit,
        format!("{what}: median {median:.3} ms is over 0.8 of the {limit} ms limit"),
    )?;
    if other_factorio_running() {
        let extra = longest
            .map(|(l, ll)| format!(", longest {l:.3} against {ll}"))
            .unwrap_or_default();
        println!(
            "  ({what}: p95 {p95:.3} ms against {limit}{extra}: reported only, another Factorio is running)"
        );
        return Ok(());
    }
    check(
        p95 < limit,
        format!("{what}: 95th percentile under {limit} ms ({p95})"),
    )?;
    if let Some((l, ll)) = longest {
        check(l < ll, format!("{what}: none over {ll} ms ({l})"))?;
    }
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    let ctx = Ctx {
        server,
        game: server.game("test-app"),
        after: Cell::new(0),
    };
    // Console commands need confirming once per save.
    ctx.lua("rcon.print(\"ok\")").await?;
    ctx.lua("rcon.print(\"ok\")").await?;
    world::prepare_and_protocol(&ctx).await?;
    planner::run(&ctx).await?;
    tools::run(&ctx).await?;
    base::run(&ctx).await?;
    respawn_in_any_controller(&ctx).await?;
    println!("ALL GAME TESTS PASSED");
    let _ = json!(null);
    Ok(())
}

/// A dead engineer comes back whenever its owner is connected, whatever the owner is in: the map editor (the live game that never respawned
/// it), god, spectator, remote view. A stand-in player (a headless server has none), and the error text for a dead engineer says what's true.
async fn respawn_in_any_controller(c: &Ctx<'_>) -> R<()> {
    let r = crate::suites::util::modj(
        c.server,
        &r#"local E = mod("engineer") local util = mod("util") local s = game.surfaces[1] local out = {}
            local rec = E.create(77, s, game.forces.player, {x = 0, y = 0}, {1, 1, 1}, "Respawn test", 770)
            local function stand_in(controller, connected) return {connected = connected, controller_type = controller, surface = s, force = game.forces.player, color = {1, 1, 1}, index = 77, name = "t"} end
            for _, name in ipairs({"editor", "god", "spectator", "remote", "character", "cutscene"}) do
              rec.entity.destroy() rec.died_on = s.name
              local n_off = E.respawn_dead(function() return stand_in(defines.controllers[name], false) end)
              local still_dead = not rec.entity.valid
              local n = E.respawn_dead(function() return stand_in(defines.controllers[name], true) end)
              out[name] = {offline = n_off, stayed_dead = still_dead, respawned = n, alive = rec.entity.valid}
            end
            local seen = 0 for _, ev in ipairs(storage.events) do if ev.engineer == 770 and ev.kind == "engineer_respawned" then seen = seen + 1 end end
            out.events = seen
            rec.entity.destroy()
            local ok, err = pcall(E.require, 770)
            out.error = type(err) == "table" and err.message or tostring(err)
            storage.engineers[770] = nil util.roster_changed()
            rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    for name in [
        "editor",
        "god",
        "spectator",
        "remote",
        "character",
        "cutscene",
    ] {
        let o = &r[name];
        check!(
            "game/respawn",
            o["offline"] == json!(0)
                && o["stayed_dead"] == json!(true)
                && o["respawned"] == json!(1)
                && o["alive"] == json!(true),
            "{name}: waits while the owner is offline, comes back once online ({r})"
        );
    }
    check_eq!(
        "game/respawn",
        r["events"],
        json!(6),
        "engineer_respawned told each time ({r})"
    );
    // (The test owner has no player here, so this one says when it respawns; the owner-online wording is checked by reading it.)
    check_match!(
        "game/respawn",
        r["error"].as_str().unwrap_or(""),
        "isn't in the world right now",
        "a dead engineer's error: {r}"
    );
    Ok(())
}
