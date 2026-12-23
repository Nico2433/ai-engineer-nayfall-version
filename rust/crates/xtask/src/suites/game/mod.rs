//! The real-game integration suite: drives the mod's tools in a disposable headless world, in one shared
//! world and in the order the TS file runs them, as one suite: the protocol and the model picker, pings and cheats, the goal planner
//! on made-up recipe graphs, fluid line layouts, goals and plans from the real game data, every tool in turn (observe, find, mine,
//! craft, place, take, insert, steps, ghosts, steam power, enemies), then using the base, items keeping their state, and the scripted
//! model through the production agent. `TEST_SPACE_AGE=1` adds the DLC, `PERF_REPORT_ONLY=1` reports the timings without asserting
//! their 95th percentiles and longest ticks.
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::util::{int, modj, space_age};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::Duration;

mod base;
mod blueprints;
mod builds;
mod crafting;
mod deconstruct;
mod fluid;
mod planner;
mod robots;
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

    /// The mod's Lua (`/sc __ai-engineer-nayfall__`), text.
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
    blueprints::run(&ctx).await?;
    deconstruct::run(&ctx).await?;
    robots::run(&ctx).await?;
    builds::run(&ctx).await?;
    base::run(&ctx).await?;
    nested_walk_gets_its_path(&ctx).await?;
    respawn_in_any_controller(&ctx).await?;
    stop_while_dead(&ctx).await?;
    owner_presence_and_sources(&ctx).await?;
    corpse_grabbed_under_attack(&ctx).await?;
    engineer_charts_the_map(&ctx).await?;
    ai_message_without_window(&ctx).await?;
    stop_said(&ctx).await?;
    hit_in_a_vehicle(&ctx).await?;
    arguments_fit_the_schema(&ctx).await?;
    an_older_ping(&ctx).await?;
    one_form_of_position(&ctx).await?;
    accents_stay_whole(&ctx).await?;
    tools::started_is_said(&ctx).await?;
    crafting::run(&ctx).await?;
    println!("ALL GAME TESTS PASSED");
    let _ = json!(null);
    Ok(())
}

/// The pathfinder's answer reaches a walk wherever it sits in the job: an insert making its item first walks two jobs down.
async fn nested_walk_gets_its_path(c: &Ctx<'_>) -> R<()> {
    let got = modj(
        c.server,
        concat!(
            "local walk = {request = 991001, target = {x = 1, y = 1}} ",
            "local rec = {job = {current = {making = {current = {gather = {walk = walk}}}}}} ",
            "storage.path_requests[991001] = rec ",
            "mod('jobs').path_finished{id = 991001, path = {{position = {x = 1, y = 1}}}} ",
            "rcon.print(helpers.table_to_json({path = walk.path ~= nil, asked = walk.request ~= nil}))"
        ),
    )
    .await?;
    check_eq!(
        "game/nested-walk",
        got,
        json!({"path": true, "asked": false}),
        "{got}"
    );
    Ok(())
}

/// A dead engineer comes back whenever its owner is connected, whatever the owner is in: the map editor (the live game that never respawned
/// it), god, spectator, remote view. A stand-in player (a headless server has none), and the error text for a dead engineer says what's true.
async fn respawn_in_any_controller(c: &Ctx<'_>) -> R<()> {
    let r = modj(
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
            storage.engineers[770] = nil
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

/// `stop` said while the engineer waits to respawn holds, by the tool and by the chat: the drills-first order, the order held for a
/// refuel, the task it was on and the queue are all let go or paused, and automatic crafting waits.
async fn stop_while_dead(c: &Ctx<'_>) -> R<()> {
    let r = crate::suites::util::modj(
        c.server,
        &r#"local E = mod("engineer") local tools = mod("tools") local chat = mod("bridge_chat") local tasks = mod("tasks") local s = game.surfaces[1] local out = {}
            for _, how in ipairs({"tool", "chat"}) do
              local rec = E.create(78, s, game.forces.player, {x = 6, y = 6}, {1, 1, 1}, "Stop test", 780)
              rec.starter = {order = {kind = "take", args = {item = "iron-plate", count = 1}}}
              rec.held_order = {describe = "an order"}
              storage.tasks = storage.tasks or {}
              storage.tasks[780] = {paused = false, next = 3, list = {{id = 1, title = "was running", tool = "walk_to", args = {x = 1, y = 1}, status = "running"}, {id = 2, title = "next", tool = "walk_to", args = {x = 2, y = 2}, status = "queued"}}}
              rec.entity.die()
              local ok, err = true, nil
              if how == "tool" then ok, err = pcall(tools.run, 780, "stop", {crafting = true})
              else ok, err = pcall(chat.player_says, {index = 78, name = "t", valid = true, connected = true, admin = true, color = {1, 1, 1}, force = game.forces.player, surface = s, position = {x = 0, y = 0}, gui = {screen = {}}, print = function() end}, "stop", 780) end
              local q = storage.tasks[780]
              out[how] = {ok = ok, err = not ok and serpent.line(err) or nil, starter = rec.starter ~= nil, held = rec.held_order ~= nil, paused = q.paused == true, first = q.list[1].status, held_crafts = rec.crafts ~= nil and rec.crafts.held ~= nil}
              storage.tasks[780] = nil storage.engineers[780] = nil
            end
            rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    let held = json!({"ok": true, "starter": false, "held": false, "paused": true, "first": "queued", "held_crafts": true});
    for how in ["tool", "chat"] {
        check_eq!("game/stop-dead", r[how], held, "{how}: {r}");
    }
    Ok(())
}

/// The owner in the map editor (no character) is still here for give and come_to_me; a dead engineer's respawn avoids enemies; pings are told
/// newest first with the current request's marked; the chests the engineer may take from are its own, those in memory and those the owner
/// pinged in this request (the setting off), never the base's others; take and insert say why they fail.
async fn owner_presence_and_sources(c: &Ctx<'_>) -> R<()> {
    let raw = crate::suites::util::modl(
        c.server,
        &r#"local ok, err = pcall(function() local J = mod("jobs") local M = mod("marks") local E = mod("engineer") local memory = mod("memory") local rec = storage.engineers[0] local e = rec.entity local s = e.surface local f = e.force local out = {}
        local function chest(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {x, y}, force = f} if item then c.insert{name = item, count = n} end return c end
        local editor = {connected = true, valid = true, surface = s, position = {x = 5, y = 5}, controller_type = defines.controllers.editor}
        out.present_editor = J.present(rec, editor) == editor
        out.present_offline = J.present(rec, {connected = false, valid = true, surface = s, position = {x = 5, y = 5}}) == nil
        local spawn = f.get_spawn_position(s)
        local worm = s.create_entity{name = "medium-worm-turret", position = {spawn.x + 6, spawn.y + 6}, force = "enemy"}
        local at, why = E.safe_respawn_spot(s, f, spawn)
        out.respawn_moved = why ~= nil and math.sqrt((at.x - worm.position.x) ^ 2 + (at.y - worm.position.y) ^ 2) > 35
        worm.destroy()
        local at2, why2 = E.safe_respawn_spot(s, f, spawn)
        out.respawn_home = why2 == nil and at2.x == spawn.x
        local far = {x = 120, y = 120}
        local pinged = chest(far.x, far.y, "rocket-fuel", 30) local pinged_beside = chest(far.x + 2, far.y, "rocket-fuel", 20)
        local base = chest(far.x + 40, far.y, "rocket-fuel", 50) local given = chest(far.x, far.y + 40, "rocket-fuel", 10)
        local function count() return #J.allowed_chests(rec, "rocket-fuel") end
        out.before = count()
        storage.pings = storage.pings or {}
        storage.pings[0] = storage.pings[0] or {}
        table.insert(storage.pings[0], {by = "Owner", index = 0, force = f.name, x = far.x, y = far.y, surface = s.name, tick = game.tick})
        storage.request_since = storage.request_since or {} storage.request_since[0] = game.tick - 60
        out.pinged = count()
        memory.designate(rec, given, "storage")
        out.with_memory = count()
        storage.request_since[0] = game.tick + 600
        out.old_ping = count()
        storage.pings[0] = {{by = "Owner", index = 0, force = f.name, x = 1, y = 1, surface = s.name, tick = game.tick - 6840}, {by = "Owner", index = 0, force = f.name, x = 2, y = 2, surface = s.name, tick = game.tick}}
        storage.msg_tick = storage.msg_tick or {} storage.msg_tick[0] = game.tick - 3000
        out.annotated = M.annotate(0, 0, "go there")
        f.chart(s, {{641, 641}, {670, 670}})
        s.request_to_generate_chunks({680, 665}, 5) s.force_generate_chunk_requests()
        for _, n in ipairs(s.find_entities_filtered{area = {{520, 520}, {830, 830}}, force = "enemy"}) do n.destroy() end
        s.create_entity{name = "biter-spawner", position = {675, 665}, force = "enemy"}
        local c1 = chest(160, 160, "rocket-fuel", 5) local c2 = chest(170, 170, "rocket-fuel", 5) local c3 = chest(180, 180, "rocket-fuel", 5)
        storage.pings[0] = {} storage.request_points = {}
        out.text_before = count()
        M.annotate(0, 0, "the fuel is in the chest at (160, 160), and in [gps=170,170,nauvis] but not 7,8 plates")
        out.text_after = count()
        for _, x in ipairs({c1, c2, c3}) do x.destroy() end
        for _, x in ipairs({pinged, pinged_beside, base, given}) do x.destroy() end
        storage.pings[0] = {}
        rcon.print(helpers.table_to_json(out)) end) if not ok then rcon.print(tostring(err)) end"#
            .replace('\n', " "),
    )
    .await?;
    let r: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("{e}: {raw}"))?;
    check_eq!(
        "game/presence",
        r["present_editor"],
        json!(true),
        "the owner in the editor is here ({r})"
    );
    check_eq!(
        "game/presence",
        r["present_offline"],
        json!(true),
        "a disconnected owner is not ({r})"
    );
    check_eq!(
        "game/respawn-spot",
        r["respawn_moved"],
        json!(true),
        "enemies at the starting area move the respawn ({r})"
    );
    check_eq!(
        "game/respawn-spot",
        r["respawn_home"],
        json!(true),
        "none: the starting area ({r})"
    );
    check_eq!(
        "game/sources",
        r["before"],
        json!(0),
        "a chest nobody pointed at is not a source ({r})"
    );
    check_eq!(
        "game/sources",
        r["pinged"],
        json!(2),
        "the pinged chest and the one beside it are ({r})"
    );
    check_eq!(
        "game/sources",
        r["with_memory"],
        json!(3),
        "a chest given a role in memory is too ({r})"
    );
    check_eq!(
        "game/sources",
        r["old_ping"],
        json!(1),
        "a ping of an earlier request no longer counts ({r})"
    );
    check!(
        "game/sources",
        r["text_after"].as_i64() == r["text_before"].as_i64().map(|n| n + 2),
        "chests at the coordinates and the [gps] link of the owner's message are sources for that request, the one elsewhere not ({r})"
    );
    check_match!(
        "game/pings",
        r["annotated"].as_str().unwrap_or(""),
        r"^go there \[NEW ping with this message from Owner at \(2,2\), 0s ago(: [^\]]*)?\] \[earlier ping, an old one from Owner at \(1,1\), 114s ago(: [^\]]*)?\]$",
        "newest first, this request's marked: {r}"
    );
    // Eight pings from one player (kept: the last five, each named), and a ping on charted ground with a nest on the uncharted side of it.
    for _ in 0..40 {
        let done = crate::suites::util::modl(c.server, "local f = game.forces.player rcon.print(f.is_chunk_requested_for_charting(game.surfaces[1], {20, 20}))").await?;
        if done.starts_with("true") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let second = modj(
        c.server,
        r#"local M = mod("marks") local f = game.forces.player local s = game.surfaces[1] local out = {}
        storage.pings[0] = {{by = "Owner", index = 0, force = f.name, x = 665, y = 665, surface = s.name, tick = game.tick}}
        out.uncharted_text = M.annotate(0, 0, "x")
        out.nest_charted = f.is_chunk_charted(s, {21, 20}) or f.is_chunk_requested_for_charting(s, {21, 20})
        out.here_charted = f.is_chunk_charted(s, {20, 20}) or f.is_chunk_requested_for_charting(s, {20, 20})
        for _, n in ipairs(s.find_entities_filtered{position = {675, 665}, radius = 3, force = "enemy"}) do n.destroy() end
        storage.pings[0] = {}
        for i = 1, 8 do M.record({index = 0, name = "Owner", force = f, surface = s}, "[gps=" .. (i * 3) .. "," .. (i * 3) .. "] look") end
        out.eight = M.annotate(0, 0, "look")
        rcon.print(helpers.table_to_json(out))"#,
    )
    .await?;
    check!(
        "game/pings",
        second["here_charted"] == json!(true)
            && second["nest_charted"] == json!(false)
            && !second["uncharted_text"]
                .as_str()
                .unwrap_or("")
                .contains("nest"),
        "a nest on uncharted ground is not counted in what a ping on charted ground says ({second})"
    );
    let eight = second["eight"].as_str().unwrap_or("");
    check!(
        "game/pings",
        eight.matches("from Owner at").count() == 5,
        "eight pings from one player: the last five are kept, each named ({eight})"
    );
    Ok(())
}

/// The engineer reaches its corpse with biters coming: everything is taken in one tick, armor and gun put on, and only then the evade
/// reaction (a live run stood beside the corpse until the enemies came). A hit on the way does the same from within reach.
async fn corpse_grabbed_under_attack(c: &Ctx<'_>) -> R<()> {
    let raw = crate::suites::util::modl(
        c.server,
        &r#"local ok, err = pcall(function() local J = mod("jobs") local rec = storage.engineers[0] local e = rec.entity local s = e.surface local out = {}
        e.get_inventory(defines.inventory.character_armor).clear() e.get_inventory(defines.inventory.character_guns).clear()
        local at = {x = e.position.x + 5, y = e.position.y}
        local dead = s.create_entity{name = "character", position = at, force = e.force}
        dead.insert{name = "heavy-armor", count = 1} dead.insert{name = "submachine-gun", count = 1} dead.insert{name = "firearm-magazine", count = 40} dead.insert{name = "iron-plate", count = 200}
        dead.die()
        local corpse = s.find_entities_filtered{type = "character-corpse", position = at, radius = 3}[1]
        rec.corpse = {entity = corpse, position = at, surface = s.name}
        J.start(rec, "recover", {force = true})
        local biter = s.create_entity{name = "small-biter", force = "enemy", position = {x = at.x + 12, y = at.y}}
        local tick = game.tick
        e.damage(2, game.forces.enemy, "physical", biter)
        out.same_tick = game.tick == tick
        out.corpse_left = rec.corpse == nil and not corpse.valid
        out.plates = e.get_item_count("iron-plate")
        out.armor = e.get_inventory(defines.inventory.character_armor)[1].valid_for_read and e.get_inventory(defines.inventory.character_armor)[1].name or "none"
        local gun = e.get_inventory(defines.inventory.character_guns)
        out.gun = gun[1].valid_for_read and gun[1].name or "none"
        out.job = rec.job and rec.job.kind or "none"
        biter.destroy() rec.job = nil
        rcon.print(helpers.table_to_json(out)) end) if not ok then rcon.print(tostring(err)) end"#
            .replace('\n', " "),
    )
    .await?;
    let r: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("{e}: {raw}"))?;
    check!(
        "game/corpse-grab",
        r["same_tick"] == json!(true)
            && r["corpse_left"] == json!(true)
            && r["plates"] == json!(200)
            && r["armor"] == json!("heavy-armor")
            && r["gun"] == json!("submachine-gun"),
        "everything taken and put on in the tick of the first hit ({r})"
    );
    check_eq!(
        "game/corpse-grab",
        r["job"],
        json!("evade"),
        "and only then the evade reaction ({r})"
    );
    Ok(())
}

/// An engineer walking into land nobody charted reveals it as it goes (a script character charts nothing by itself; only radars do):
/// the chunks along its path are charted, with the setting on; with it off, none. (Indestructible meanwhile: the walk goes through
/// nests, and this is about the chart.)
async fn engineer_charts_the_map(c: &Ctx<'_>) -> R<()> {
    let line = |y: i64| {
        format!(
            "local rec = storage.engineers[0] local e = rec.entity local s = e.surface rec.job = nil e.destructible = false e.teleport({{x = 4000.5, y = {y}.5}}) rec.chart = nil rcon.print(1)"
        )
    };
    let charted = |y: i64, x: i64| {
        format!(
            "local s = game.surfaces[1] local f = game.forces.player local p = {{math.floor({x} / 32), math.floor({y} / 32)}} rcon.print(tostring(f.is_chunk_charted(s, p) or f.is_chunk_requested_for_charting(s, p)))"
        )
    };
    c.server.mod_lua(&line(4000)).await?;
    for step in 0..6 {
        c.server
            .mod_lua(&format!("local e = storage.engineers[0].entity e.teleport({{x = {}.5, y = 4000.5}}) rcon.print(1)", 4000 + step * 40))
            .await?;
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
    // (Generated and charted a moment later: waited for.)
    let mut seen = vec![];
    for _ in 0..40 {
        seen.clear();
        for x in [4000, 4080, 4160, 4200] {
            seen.push(c.lua(&charted(4000, x)).await?.trim().to_string());
        }
        if seen.iter().all(|v| v == "true") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    check!(
        "game/chart",
        seen.iter().all(|v| v == "true"),
        "the chunks along the engineer's path 4000..4200 are charted ({seen:?})"
    );
    // The setting off: a new place stays dark.
    c.server
        .mod_lua(
            "settings.global['ai-engineer-chart-around-engineers'] = {value = false} rcon.print(1)",
        )
        .await?;
    c.server
        .mod_lua("local e = storage.engineers[0].entity e.teleport({x = -4000.5, y = -4000.5}) storage.engineers[0].chart = nil rcon.print(1)")
        .await?;
    tokio::time::sleep(Duration::from_millis(4000)).await;
    let off = c.lua(&charted(-4000, -4000)).await?;
    c.server
        .mod_lua("settings.global['ai-engineer-chart-around-engineers'] = {value = true} local e = storage.engineers[0].entity e.teleport({x = 0.5, y = 20.5}) e.destructible = true rcon.print(1)")
        .await?;
    check_eq!(
        "game/chart",
        off.trim(),
        "false",
        "with the setting off nothing is charted"
    );
    Ok(())
}

/// A stop says in its event who stopped and how, and the app's "Stopped." is printed to a guest who stopped and to the owner.
/// (Stand-in players: a headless server has none. The app says it whether or not a turn was running.)
async fn stop_said(c: &Ctx<'_>) -> R<()> {
    let r = crate::suites::util::modj(
        c.server,
        &r#"local E = mod("engineer") local chat = mod("bridge_chat") local ops = mod("bridge_app").ops local s = game.surfaces[1] local out = {}
        local got = {}
        local function person(i, name) got[name] = {} return {index = i, name = name, valid = true, connected = true, admin = false, color = {1, 1, 1}, chat_color = {r = 1, g = 1, b = 1}, force = game.forces.player, surface = s, position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) got[name][#got[name] + 1] = serpent.line(m) end} end
        local owner, guest = person(79, "Owner"), person(78, "Guest")
        E.create(79, s, game.forces.player, {x = 6, y = 6}, {1, 1, 1}, "Said test", 780)
        storage.grants = storage.grants or {} storage.grants[780] = {[78] = true}
        storage.apps["said-app"] = 79
        local real, seq = game, storage.seq
        game = setmetatable({connected_players = {owner, guest}, get_player = function(i) if i == 79 then return owner elseif i == 78 then return guest end return real.get_player(i) end}, {__index = function(_, k) return real[k] end})
        local ok, err = pcall(function()
          chat.player_says(guest, "stop", 780) chat.player_says(guest, "stop", 780, true)
          ops.say({app = "said-app", _engineer = 780, text = "Stopped."})
        end)
        game = real
        out.error = not ok and tostring(err) or "none"
        out.stops = {} for _, e in ipairs(storage.events) do if e.id > seq and e.kind == "stop" then out.stops[#out.stops + 1] = e.data.by .. " " .. e.data.how end end
        for name, lines in pairs(got) do out[name] = 0 for _, l in ipairs(lines) do if l:find("Stopped.", 1, true) then out[name] = out[name] + 1 end end end
        storage.engineers[780].entity.destroy() storage.engineers[780] = nil storage.apps["said-app"] = nil storage.grants[780] = nil
        rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    check_eq!(
        "game/stop-said",
        r,
        json!({"error": "none", "stops": ["Guest chat", "Guest button"], "Owner": 1, "Guest": 1}),
        "{r}"
    );
    Ok(())
}

/// The engineer in an armed vehicle is hit: the event names the place, the attackers near and whether it can shoot back.
async fn hit_in_a_vehicle(c: &Ctx<'_>) -> R<()> {
    let r = modj(
        c.server,
        &r#"local E = mod("engineer") local defense = mod("defense") local s = game.surfaces[1]
        local rec = E.create(79, s, game.forces.player, {x = 300, y = 300}, {1, 1, 1}, "Hit test", 781)
        local car = s.create_entity{name = "car", position = {x = 303, y = 300}, force = game.forces.player}
        car.get_inventory(defines.inventory.car_ammo).insert{name = "firearm-magazine", count = 5}
        car.set_driver(rec.entity)
        local biter = s.create_entity{name = "small-biter", position = {x = 310, y = 300}, force = game.forces.enemy}
        local seq = storage.seq
        defense.ride_hit(car, {cause = biter})
        local out = {} for _, e in ipairs(storage.events) do if e.id > seq and e.kind == "engineer_attacked" then out = e.data end end
        out.at_car = out.position ~= nil and util_distance(out.position, car.position) < 1
        biter.destroy() car.destroy() rec.entity.destroy() storage.engineers[781] = nil
        rcon.print(helpers.table_to_json(out))"#
            .replace("util_distance", "mod(\"util\").distance")
            .replace('\n', " "),
    )
    .await?;
    check!(
        "game/hit-vehicle",
        r["at_car"] == json!(true) && r["attackers"] == json!(1) && r["armed"] == json!(true),
        "{r}"
    );
    Ok(())
}

/// A call's arguments are held to the schema before the handler sees them: numbers to their bounds (said), lengths cut,
/// and what the schema doesn't list dropped, in `steps` and queued tasks too, so no call sets the mod's own flags.
async fn arguments_fit_the_schema(c: &Ctx<'_>) -> R<()> {
    let r = modj(
        c.server,
        &r#"local A = mod("tool_args") local out = {notes = {}}
        out.mine = A.check("mine", {name = "iron-ore", count = 5, targets = 500, home = {x = 9, y = 9}}, nil, out.notes)
        out.wide = A.check("memory", {action = "place", name = "base", radius = 100000}, nil, out.notes)
        out.steps = A.check("steps", {describe = "x", steps = {{action = "place", item = "wooden-chest", x = 1, y = 2, farm_chest = true}}}, nil, out.notes)
        out.queued = A.check("queue", {tool = "give", args = {item = "coal", count = 2.5, made = true}}, nil, out.notes)
        local function refused(name, args) return not pcall(A.check, name, args) end
        out.refused = {refused("take", {x = 1, y = 1, item = "coal", count = 2.5}), refused("craft", {recipe = "iron-gear-wheel", count = 0}),
          refused("blueprint", {pick = 0}), refused("walk_to", {x = 2000000, y = 0})}
        rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    check_eq!(
        "game/args",
        r["mine"],
        json!({"name": "iron-ore", "count": 5}),
        "{r}"
    );
    check_eq!("game/args", r["wide"]["radius"], json!(100), "{r}");
    check_eq!(
        "game/args",
        r["steps"],
        json!({"steps": [{"action": "place", "item": "wooden-chest", "x": 1, "y": 2}]}),
        "{r}"
    );
    check_eq!(
        "game/args",
        r["queued"]["args"],
        json!({"item": "coal", "count": 2}),
        "{r}"
    );
    check_eq!(
        "game/args",
        r["refused"],
        json!([true, true, true, true]),
        "{r}"
    );
    let said = r["notes"].to_string();
    check!(
        "game/args",
        said.contains("radius 100000 is taken as 100") && said.contains("count 2.5 is taken as 2"),
        "{r}"
    );
    let answer = c
        .tool(
            "remind_me",
            json!({"seconds": 2000, "note": "later", "surplus": true}),
        )
        .await?;
    check!(
        "game/args",
        answer["remind_in_seconds"] == json!(600)
            && answer["read_as"]
                .as_str()
                .is_some_and(|s| s.contains("2000 is taken as 600")),
        "{answer}"
    );
    Ok(())
}

/// A ping from before this request: what takes things down says where it was and does nothing (it used to work round the
/// engineer instead); a blueprint goes there.
async fn an_older_ping(c: &Ctx<'_>) -> R<()> {
    let r = modj(
        c.server,
        &r#"local E = mod("engineer") local marks = mod("marks") local tools = mod("tools") local s = game.surfaces[1] local out = {}
        local rec = E.create(0, s, game.forces.player, {x = -300, y = -300}, {1, 1, 1}, "Ping test", 782)
        local chest = s.create_entity{name = "wooden-chest", position = {x = -280, y = -300}, force = game.forces.player}
        marks.record({index = 0, name = "Owner", force = game.forces.player, surface = s}, "[gps=-280,-300," .. s.name .. "]", 782)
        local function points() local p, older = marks.pointed(rec) return {n = #p, older = older} end
        out.now = points()
        storage.request_since = storage.request_since or {} storage.request_since[782] = game.tick
        out.later = points()
        local ok, err = pcall(tools.run, 782, "deconstruct", {})
        out.ok, out.said, out.marked = ok, not ok and (err.message or tostring(err)) or "", chest.to_be_deconstructed()
        chest.destroy() rec.entity.destroy() storage.engineers[782] = nil storage.pings[782] = nil
        rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    check_eq!(
        "game/older-ping",
        r["now"],
        json!({"n": 1, "older": false}),
        "{r}"
    );
    check_eq!(
        "game/older-ping",
        r["later"],
        json!({"n": 1, "older": true}),
        "{r}"
    );
    check!(
        "game/older-ping",
        r["ok"] == json!(false)
            && r["marked"] == json!(false)
            && r["said"]
                .as_str()
                .is_some_and(|s| s.contains("(-280,-300)")),
        "{r}"
    );
    Ok(())
}

/// A position is said one way, the real one (a tile's corner used to be rounded to another place).
async fn one_form_of_position(c: &Ctx<'_>) -> R<()> {
    let r = modj(
        c.server,
        &r#"local G = mod("geometry") local p = {x = -3.5, y = 10.5}
        rcon.print(helpers.table_to_json({G.short_text(p), G.text(p), G.tile_text(p)}))"#
            .replace('\n', " "),
    )
    .await?;
    check_eq!(
        "game/position",
        r,
        json!(["(-3.5,10.5)", "(-3.5,10.5)", "(-3.5,10.5)"]),
        "{r}"
    );
    Ok(())
}

/// The owner writes Spanish: a reminder and a task title longer than their room are cut between letters, never inside one.
async fn accents_stay_whole(c: &Ctx<'_>) -> R<()> {
    let r = modj(
        c.server,
        &r#"local E = mod("engineer") local tools = mod("tools") local s = game.surfaces[1]
        local rec = E.create(0, s, game.forces.player, {x = -300, y = 300}, {1, 1, 1}, "Accent test", 783)
        local long = "x" .. string.rep("ñ", 200)
        tools.run(783, "remind_me", {seconds = 60, note = long})
        tools.run(783, "queue", {tool = "walk_to", args = {x = -290, y = 300}, title = long})
        local out = {note = rec.remind.note, title = storage.tasks[783].list[1].title}
        rec.entity.destroy() storage.engineers[783] = nil storage.tasks[783] = nil
        rcon.print(helpers.table_to_json(out))"#
            .replace('\n', " "),
    )
    .await?;
    for (key, most) in [("note", 200), ("title", 80)] {
        let text = r[key].as_str().unwrap_or_default();
        check!(
            "game/accents",
            text.starts_with('x')
                && text.len() <= most
                && text.len() + 2 > most
                && text.chars().skip(1).all(|c| c == 'ñ'),
            "{key}: {r}"
        );
    }
    Ok(())
}

/// A `/ai <message>` with the chat window closed opens no window (it is the button's and key's job) and is printed in the game chat.
/// (The engineer's reply, ops.say, needs its owner connected: a headless server has no player, so it isn't checked here.)
async fn ai_message_without_window(c: &Ctx<'_>) -> R<()> {
    let raw = crate::suites::util::modl(
        c.server,
        &r#"local ok, err = pcall(function() local B = mod("bridge") local gui = mod("gui") local lines = {} local out = {}
        local p = {index = 0, name = "Owner", valid = true, connected = true, admin = false, color = {1, 1, 1}, force = game.forces.player, surface = game.surfaces[1], position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) lines[#lines + 1] = serpent.line(m, {nocode = true}) end}
        local before = gui.guest_open(p)
        local e = B.player_says(p, "hello there")
        out.error = e and tostring(e) or "none" out.window = next(p.gui.screen) ~= nil out.guest_open = gui.guest_open(p) out.lines = lines
        rcon.print(helpers.table_to_json(out)) end) if not ok then rcon.print(tostring(err)) end"#
            .replace('\n', " "),
    )
    .await?;
    let r: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("{e}: {raw}"))?;
    check!(
        "game/ai-command",
        r["error"] == json!("none") && r["window"] == json!(false),
        "a /ai message opens no window ({r})"
    );
    let said = r["lines"].as_array().is_some_and(|l| {
        l.iter().any(|x| {
            x.as_str().is_some_and(|x| {
                x.contains("ai-engineer-chat.said")
                    && x.contains("\"Owner\"")
                    && x.contains("\"hello there\"")
            })
        })
    });
    check!(
        "game/ai-command",
        said,
        "the message is printed in the game chat ({r})"
    );
    Ok(())
}
