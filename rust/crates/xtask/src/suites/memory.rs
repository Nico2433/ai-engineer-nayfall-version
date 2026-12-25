//! Real-game test of the engineer's memory (mod/scripts/crew/memory.lua, replace.lua): designated chests, named places, orders and notes,
//! its vehicles (`memory/vehicles.rs`), keep-fed orders (`memory/fed.rs`), the upkeep that drops or flags what's gone, and all of it through a save and a load.
mod fed;
mod groups;
mod replace_one;
mod unbuilt;
mod vehicles;

use crate::R;
use crate::game::Game;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{check, check_eq};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::time::Duration;

const PRELUDE: &str = "local M, G = mod('memory'), mod('goals') local rec = storage.engineers[0] local s = game.surfaces[1]";

const FLAT: &str = concat!(
    r#"local s=game.surfaces[1] s.peaceful_mode=true s.request_to_generate_chunks({0,0},4) s.force_generate_chunk_requests() "#,
    r#"for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do if e.type~="character" then e.destroy() end end "#,
    r#"local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) rcon.print("ok")"#,
);

async fn lua(server: &Server, code: &str) -> R<String> {
    server
        .mod_lua(&format!("{} {PRELUDE} {code}", super::util::PRELUDE))
        .await
}

async fn json_of(server: &Server, expr: &str) -> R<Value> {
    let text = lua(
        server,
        &format!("rcon.print(helpers.table_to_json({expr}))"),
    )
    .await?;
    serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))
}

async fn block(server: &Server) -> R<String> {
    lua(server, "rcon.print(M.text(rec) or '')").await
}

async fn memory(app: &Game, args: Value) -> R<Value> {
    let r = app.tool("memory", args.clone()).await?;
    check!("memory/tool", r.ok, "memory {args}: {}", r.error);
    Ok(r.result)
}

/// Waits (up to 40 s) until the Lua expression is true.
async fn until(server: &Server, what: &str, expr: &str) -> R<()> {
    for _ in 0..200 {
        if lua(
            server,
            &format!("rcon.print(tostring(({expr}) and true or false))"),
        )
        .await?
        .trim()
            == "true"
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(format!(
        "memory: waited for {what}; the block is:\n{}",
        block(server).await?
    ))
}

pub async fn run() -> R<()> {
    with_session("memory", async |s: &Session| {
        let save = root().join(".local").join("memory-save.zip");
        std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
        let saved: RefCell<String> = RefCell::new(String::new());
        s.server(
            StartOptions::port(ports::MEMORY),
            async |server: &Server| {
                *saved.borrow_mut() = first(server).await?;
                server.keep_save(&save).await
            },
        )
        .await?;
        let mut again = StartOptions::port(ports::MEMORY_2);
        again.save = Some(save.clone());
        let text = saved.borrow().clone();
        let result = s
            .server(again, async |server: &Server| second(server, &text).await)
            .await;
        let _ = std::fs::remove_file(&save);
        result?;
        println!("MEMORY TEST PASSED");
        Ok(())
    })
    .await
}

async fn first(server: &Server) -> R<String> {
    let app = server.game("test-app");
    server.lua("rcon.print(1)").await?;
    server.lua(FLAT).await?;
    app.test_spawn(Some((0.0, 0.0)), None, None).await?;
    lua(server, concat!(
        "for _, c in ipairs({{'wooden-chest', 10, 0.5}, {'steel-chest', 14, -4.5}, {'wooden-chest', 18, 0.5}}) do s.create_entity{name = c[1], position = {c[2] + 0.5, c[3]}, force = rec.entity.force} end ",
        "rec.entity.insert{name = 'iron-ore', count = 120} rcon.print('ok')",
    ))
    .await?;

    // Chests by role.
    let out = memory(
        &app,
        json!({"action": "chest", "x": 10, "y": 0, "role": "storage"}),
    )
    .await?;
    check!(
        "memory/chest",
        out["spare_you_carry"][0]["item"] == "iron-ore",
        "the storage result says what's spare: {out}"
    );
    memory(
        &app,
        json!({"action": "chest", "x": 14, "y": -4, "role": "build"}),
    )
    .await?;
    memory(
        &app,
        json!({"action": "chest", "x": 18, "y": 0, "role": "kit"}),
    )
    .await?;
    let none = app
        .tool(
            "memory",
            json!({"action": "chest", "x": 40, "y": 40, "role": "ammo"}),
        )
        .await?;
    check!("memory/chest", !none.ok, "no chest there is refused");
    check_eq!(
        "memory/api",
        json_of(server, "{storage = M.chest(rec, 'storage').position.x, build = M.chest(rec, 'build').name, kit = M.chest(rec, 'kit').position.x, ammo = M.chest(rec, 'ammo') ~= nil}").await?,
        json!({"storage": 10.5, "build": "steel-chest", "kit": 18.5, "ammo": false}),
        "memory.chest finds each role"
    );

    groups::group_and_area(server, &app).await?;
    several_chests(server, &app).await?;

    // Places, orders, notes.
    memory(
        &app,
        json!({"action": "place", "name": "main base", "x": 30, "y": 5}),
    )
    .await?;
    let walk = app
        .tool("walk_to", json!({"place": "the Main Base"}))
        .await?;
    check!(
        "memory/place",
        walk.ok,
        "walk_to takes a place: {}",
        walk.error
    );
    check_eq!(
        "memory/place",
        json_of(server, "rec.job.target or {x = rec.job.x}").await?["x"],
        json!(30),
        "to the place"
    );
    app.tool("stop", json!({})).await?;
    let unknown = app.tool("walk_to", json!({"place": "moon"})).await?;
    check!(
        "memory/place",
        !unknown.ok && unknown.error.contains("main base"),
        "an unknown place names the known ones: {}",
        unknown.error
    );
    memory(
        &app,
        json!({"action": "order", "text": "keep 50 repair packs"}),
    )
    .await?;
    let text = block(server).await?;
    for part in [
        "keep 50 repair packs",
        "storage chest: (10.5,0.5)",
        "kit chest: (18.5,0.5)",
        "places: main base",
    ] {
        check!(
            "memory/block",
            text.contains(part),
            "the block has {part}: {text}"
        );
    }
    let got = memory(&app, json!({"action": "get", "name": "build"})).await?;
    check_eq!(
        "memory/get",
        got["chest"],
        json!("steel-chest"),
        "get by role: {got}"
    );

    // Building and crafting take from the build chest.
    lua(
        server,
        "M.chest(rec, 'build').insert{name = 'iron-gear-wheel', count = 9} rcon.print('ok')",
    )
    .await?;
    let take = json_of(server, "(mod('autopilot').H.get_items(rec, mod('autopilot').survey(rec), {{'iron-gear-wheel', 5}}, 't'))").await?;
    check!(
        "memory/build",
        take["args"]["steps"][0]["x"] == json!(14.5),
        "gears come from the build chest: {take}"
    );

    // Keep-busy stashes into the storage chest before making one of its own.
    // (What it holds then: the 400 and whatever it had already.)
    let held = lua(server, concat!(
        "local inv = rec.entity.get_main_inventory() rec.entity.insert{name = 'iron-ore', count = 400} ",
        "while inv.count_empty_stacks() > 3 do rec.entity.insert{name = 'iron-gear-wheel', count = 100} end rcon.print(rec.entity.get_item_count('iron-ore'))",
    ))
    .await?;
    let held: i64 = (held.trim().parse()).map_err(|e| format!("not a count ({e}): {held}"))?;
    server.lua("game.speed=10").await?;
    app.test_keep_busy(true).await?;
    until(
        server,
        "the ore to be stashed",
        "rec.entity.get_item_count('iron-ore') == 0",
    )
    .await?;
    app.test_keep_busy(false).await?;
    app.tool("stop", json!({})).await?;
    let stashed = json_of(server, "{n = M.chest(rec, 'storage').get_item_count('iron-ore'), own = s.count_entities_filtered{name = 'iron-chest'}}").await?;
    check!(
        "memory/stash",
        stashed["n"].as_i64().unwrap_or(0) >= held && stashed["own"] == json!(0),
        "the designated chest took all {held} ore: no chest of its own: {stashed}"
    );
    lua(
        server,
        "rec.entity.remove_item{name = 'iron-gear-wheel', count = 100000} rcon.print('ok')",
    )
    .await?;

    // A place follows the goal it stands at, is relinked to a newer one, and is only flagged when there is none.
    lua(server, concat!(
        "local function make(x) return G.add_custom(rec, {kind = 'automate', item = 'iron-plate', status = 'PAUSED', surface = 'nauvis', origin = 'PLAYER', tasks = {}, ",
        "outpost = {boxes = {{left_top = {x = x, y = 38}, right_bottom = {x = x + 6, y = 42}}}}}) end storage.memory_goal = make(-40).id rcon.print('ok')",
    ))
    .await?;
    memory(
        &app,
        json!({"action": "place", "name": "iron production", "x": -36, "y": 36}),
    )
    .await?;
    lua(server, "G.get(0, storage.memory_goal).outpost.boxes = {{left_top = {x = 20, y = 38}, right_bottom = {x = 26, y = 42}}} M.check(rec) rcon.print('ok')").await?;
    let moved = memory(&app, json!({"action": "get", "name": "iron production"})).await?;
    check_eq!(
        "memory/follow",
        moved["position"],
        json!({"x": 24, "y": 36}),
        "the place follows the line rebuilt elsewhere: {moved}"
    );
    lua(
        server,
        "G.get(0, storage.memory_goal).status = 'CANCELLED' M.check(rec) rcon.print('ok')",
    )
    .await?;
    let text = block(server).await?;
    check!(
        "memory/flag",
        text.contains("iron production (gone: ask your owner)"),
        "flagged, kept: {text}"
    );
    // (The goal nearest a place needn't be what its owner named: while something of ours stands there, it is a place yet.)
    for (what, code) in [
        (
            "with a drill of ours there",
            "storage.memory_drill = s.create_entity{name = 'burner-mining-drill', position = {24, 36}, force = rec.entity.force}",
        ),
        ("with the drill gone", "storage.memory_drill.destroy()"),
    ] {
        lua(server, &format!("{code} M.check(rec) rcon.print('ok')")).await?;
        let now = memory(&app, json!({"action": "get", "name": "iron production"})).await?;
        check!(
            "memory/flag",
            now["invalid"].is_null() == what.starts_with("with a drill"),
            "{what}: {now}"
        );
    }
    lua(server, concat!(
        "G.add_custom(rec, {kind = 'automate', item = 'iron-plate', status = 'PAUSED', surface = 'nauvis', origin = 'PLAYER', tasks = {}, ",
        "outpost = {boxes = {{left_top = {x = 50, y = 38}, right_bottom = {x = 56, y = 42}}}}}) M.check(rec) rcon.print('ok')",
    ))
    .await?;
    let again = memory(&app, json!({"action": "get", "name": "iron production"})).await?;
    check!(
        "memory/flag",
        again["position"]["x"] == json!(54) && again["invalid"].is_null(),
        "found again with the new goal: {again}"
    );
    lua(
        server,
        "for _, g in ipairs(G.list(0)) do g.status = 'CANCELLED' end rcon.print('ok')",
    )
    .await?;

    // Notes are capped, replaced by newer ones about the same spot and expire; orders stay.
    for i in 1..=11 {
        memory(
            &app,
            json!({"action": "note", "text": format!("fact number {i}")}),
        )
        .await?;
    }
    memory(
        &app,
        json!({"action": "note", "text": "nest at (300,-120) seen"}),
    )
    .await?;
    memory(
        &app,
        json!({"action": "note", "text": "nest at (300,-120) cleared"}),
    )
    .await?;
    let list = memory(&app, json!({"action": "list"})).await?;
    let notes: Vec<&str> = list["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["text"].as_str())
        .collect();
    check!(
        "memory/cap",
        notes.len() == 8 && !notes.contains(&"fact number 1") && notes.contains(&"fact number 11"),
        "the oldest facts go: {notes:?}"
    );
    check!(
        "memory/replace",
        !notes.contains(&"nest at (300,-120) seen")
            && notes.contains(&"nest at (300,-120) cleared"),
        "{notes:?}"
    );
    check_eq!(
        "memory/cap",
        list["orders"][0]["text"],
        json!("keep 50 repair packs"),
        "the order stays"
    );
    lua(server, "for _, e in ipairs(rec.memory.entries) do if e.kind == 'note' then e.tick = game.tick - M.NOTE_TTL - 1 end e.tick = e.kind == 'order' and 0 or e.tick end M.check(rec) rcon.print('ok')").await?;
    let list = memory(&app, json!({"action": "list"})).await?;
    check!(
        "memory/expire",
        list["notes"].as_array().is_none_or(|n| n.is_empty())
            && list["orders"][0]["id"].is_number(),
        "notes expire, orders don't: {list}"
    );
    for i in 1..=8 {
        memory(&app, json!({"action": "note", "text": format!("{i} {}", "a long fact about the factory ".repeat(5))})).await?;
    }
    let text = block(server).await?;
    check!(
        "memory/size",
        text.len() <= 1100 && text.contains("left out") && text.contains("keep 50 repair packs"),
        "capped: {} {text}",
        text.len()
    );
    lua(server, "for i = #rec.memory.entries, 1, -1 do if rec.memory.entries[i].kind == 'note' then table.remove(rec.memory.entries, i) end end rcon.print('ok')").await?;

    // A destroyed chest is dropped with a note.
    lua(server, "M.chest(rec, 'kit').destroy() rcon.print('ok')").await?;
    until(server, "the kit chest to be forgotten", "M.chest(rec, 'kit') == nil and (M.text(rec) or ''):find('kit chest at (18.5,0.5) is gone', 1, true)").await?;

    // Vehicles: remembered by name, shown short, detailed on demand, driven by name to a place.
    lua(server, "s.create_entity{name = 'car', position = {0, 20}, force = rec.entity.force} rcon.print('ok')").await?;
    memory(
        &app,
        json!({"action": "vehicle", "x": 0, "y": 20, "name": "my car"}),
    )
    .await?;
    let text = block(server).await?;
    check!(
        "memory/vehicle",
        text.contains("my car: car (no fuel)") && !text.contains("health"),
        "one short line: {text}"
    );
    let got = memory(&app, json!({"action": "get", "name": "my car"})).await?;
    check!(
        "memory/vehicle",
        got["health"].as_str().is_some_and(|h| h.contains('/')),
        "details on demand: {got}"
    );
    lua(
        server,
        "rec.entity.insert{name = 'coal', count = 60} rcon.print('ok')",
    )
    .await?;
    let drive = app
        .tool("drive", json!({"vehicle": "the car", "place": "main base"}))
        .await?;
    check!(
        "memory/drive",
        drive.ok,
        "drive by the owner's name to a place: {}",
        drive.error
    );
    check_eq!(
        "memory/drive",
        json_of(server, "{rec.job.vehicle.position.y, rec.job.target.x}").await?,
        json!([20, 30]),
        "the remembered car, to the place"
    );
    app.tool("stop", json!({})).await?;
    lua(server, "local e = rec.entity if e.vehicle then e.vehicle.set_driver(nil) end s.create_entity{name = 'spidertron', position = {-20, 20}, force = e.force} rcon.print('ok')").await?;
    memory(
        &app,
        json!({"action": "vehicle", "x": -20, "y": 20, "name": "spider"}),
    )
    .await?;
    // A player has no remote before its technology, so neither has the engineer.
    let early = app
        .tool("drive", json!({"vehicle": "spider", "place": "main base"}))
        .await?;
    check!(
        "memory/drive",
        !early.ok
            && early
                .error
                .contains("remote free once spidertron is researched"),
        "no remote before its research: {} {}",
        early.result,
        early.error
    );
    lua(
        server,
        "rec.entity.force.technologies.spidertron.researched = true rcon.print('ok')",
    )
    .await?;
    let sent = app
        .tool("drive", json!({"vehicle": "spider", "place": "main base"}))
        .await?;
    check!(
        "memory/drive",
        sent.ok
            && sent.result["started"]
                .as_str()
                .is_some_and(|t| t.contains("spidertron") && t.contains("by remote")),
        "a spidertron is sent without riding (a remote job since 0.2.78): {} {}",
        sent.result,
        sent.error
    );
    until(
        server,
        "the spidertron's autopilot to be set",
        "M.vehicle(rec, 'spider').entity.autopilot_destination ~= nil",
    )
    .await?;
    check_eq!(
        "memory/drive",
        json_of(server, "(function() local v = M.vehicle(rec, 'spider').entity return {x = v.autopilot_destination.x, riding = rec.entity.vehicle ~= nil} end)()").await?,
        json!({"x": 30, "riding": false}),
        "its autopilot has the place"
    );

    // Without an order a destroyed vehicle is only dropped; with one a new one is built, fuelled and remembered.
    lua(
        server,
        "M.vehicle(rec, 'spider').entity.destroy() rcon.print('ok')",
    )
    .await?;
    until(
        server,
        "the spidertron to be forgotten",
        "M.vehicle(rec, 'spider') == nil and M.replacing(rec) == nil",
    )
    .await?;
    vehicles::by_name(server, &app).await?;
    fed::alone(server, &app).await?;
    memory(&app, json!({"action": "order", "text": "if your car breaks, make a new one", "name": "my car", "replace": "same"})).await?;
    lua(
        server,
        "storage.ai_turn = {} M.vehicle(rec, 'my car').entity.die() rcon.print('ok')",
    )
    .await?;
    until(
        server,
        "the order to say what's missing",
        "M.replacing(rec) and M.replacing(rec).pending.missing",
    )
    .await?;
    let text = block(server).await?;
    check!(
        "memory/replace-missing",
        text.contains("replacing my car"),
        "the order stays pending: {text}"
    );
    // A stop holds it, the car at hand: nothing starts and the order stays; it goes on when the hold is lifted.
    lua(server, "rec.keep_held = true storage.ai_turn = {} rec.entity.insert{name = 'car', count = 1} rec.entity.insert{name = 'coal', count = 40} M.replacing(rec).pending.retry = nil storage.held_from = game.tick rcon.print('ok')").await?;
    until(
        server,
        "some looks to pass",
        "game.tick > storage.held_from + 600",
    )
    .await?;
    check_eq!(
        "memory/replace-held",
        json_of(
            server,
            "{M.replacing(rec) ~= nil, rec.job == nil, rec.entity.get_item_count('car')}"
        )
        .await?,
        json!([true, true, 1]),
        "stopped: the order waits"
    );
    lua(server, "rec.keep_held = nil rcon.print('ok')").await?;
    until(
        server,
        "the new car",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil",
    )
    .await?;
    check_eq!(
        "memory/replace",
        json_of(server, "(function() local v = M.vehicle(rec, 'my car').entity return {name = v.name, fuelled = not v.get_fuel_inventory().is_empty()} end)()").await?,
        json!({"name": "car", "fuelled": true}),
        "a new car, fuelled, under the old name"
    );
    until(server, "the job to end", "rec.job == nil").await?;
    unbuilt::run(server, &app).await?;
    replace_one::run(server, &app).await?;
    until(server, "the job to end", "rec.job == nil").await?;
    memory(&app, json!({"action": "forget", "name": "main base"})).await?;
    memory(
        &app,
        json!({"action": "place", "name": "home base", "x": 0, "y": 0}),
    )
    .await?;
    block(server).await
}

/// Several chests per role: added beside the others, named or not, all used; `instead` replaces; forgotten by name, position or (when alone)
/// role; the one place that chooses where an item goes (holders first, a full chest passes on, none left says so once) and which chests
/// to visit (fewest stops); the cached text of an old save is rendered again.
async fn several_chests(server: &Server, app: &Game) -> R<()> {
    let case = "memory/several";
    lua(server, "for _, c in ipairs({{22, 8.5}, {26, 0.5}, {30, 8.5}}) do s.create_entity{name = 'wooden-chest', position = {c[1] + 0.5, c[2]}, force = rec.entity.force} end rec.entity.teleport({0, 0}) rcon.print('ok')").await?;
    let first = memory(
        app,
        json!({"action": "chest", "x": 22, "y": 8, "role": "kit", "name": "spare"}),
    )
    .await?;
    let second = memory(
        app,
        json!({"action": "chest", "x": 26, "y": 0, "role": "kit", "name": "far"}),
    )
    .await?;
    check_eq!(
        case,
        first["name"],
        json!("spare"),
        "the name is kept: {first}"
    );
    check!(
        case,
        second["same_role"]
            .as_str()
            .is_some_and(|t| t.starts_with("3 kit chests")),
        "the result says several are used: {second}"
    );
    check_eq!(
        case,
        json_of(
            server,
            "{n = #M.chests(rec, 'kit'), first = M.chest(rec, 'kit').position.x}"
        )
        .await?,
        json!({"n": 3, "first": 18.5}),
        "the new ones are added: the first stays"
    );
    let text = block(server).await?;
    check!(
        case,
        text.contains("kit chests: (18.5,0.5), (22.5,8.5) 'spare', (26.5,0.5) 'far'"),
        "the block lists them on one line: {text}"
    );
    let got = memory(app, json!({"action": "get", "name": "spare"})).await?;
    check_eq!(
        case,
        got["position"],
        json!({"x": 22.5, "y": 8.5}),
        "get by name: {got}"
    );
    let all = memory(app, json!({"action": "get", "name": "kit"})).await?;
    check_eq!(
        case,
        all["chests"].as_array().map(Vec::len),
        Some(3),
        "get by role lists all: {all}"
    );
    let dup = app
        .tool(
            "memory",
            json!({"action": "chest", "x": 30, "y": 8, "role": "kit", "name": "Far"}),
        )
        .await?;
    check!(
        case,
        !dup.ok && dup.error.contains("already called"),
        "a name is used once: {}",
        dup.error
    );

    // Where an item goes: a chest holding it, else room; a full one passes it on; what no chest takes is left.
    let plan = |items: &str| {
        format!(
            "local kit = M.chests(rec, 'kit') local items = {items} local placed, left = M.store_plan(rec, {{kit}}, items) local out = {{}} for _, p in ipairs(placed) do out[#out + 1] = {{x = p.chest.position.x, n = p.count}} end local l = 0 for _, i in ipairs(left) do l = l + i.count end rcon.print(helpers.table_to_json({{placed = out, left = l}}))"
        )
    };
    lua(server, "for _, c in ipairs(M.chests(rec, 'kit')) do c.clear_items_inside() end M.chests(rec, 'kit')[2].insert{name = 'firearm-magazine', count = 2} rcon.print('ok')").await?;
    let r: Value = serde_json::from_str(
        lua(server, &plan("{{item = 'firearm-magazine', count = 10}}"))
            .await?
            .trim(),
    )
    .map_err(|e| e.to_string())?;
    check_eq!(
        case,
        r["placed"],
        json!([{"x": 22.5, "n": 10}]),
        "to the chest that already holds it, not the nearest: {r}"
    );
    lua(
        server,
        "M.chests(rec, 'kit')[2].insert{name = 'firearm-magazine', count = 1598} rcon.print('ok')",
    )
    .await?;
    let r: Value = serde_json::from_str(
        lua(server, &plan("{{item = 'firearm-magazine', count = 10}}"))
            .await?
            .trim(),
    )
    .map_err(|e| e.to_string())?;
    check_eq!(
        case,
        r["placed"],
        json!([{"x": 18.5, "n": 10}]),
        "the one holding it is full: the next with room, nearest first: {r}"
    );
    let r: Value = serde_json::from_str(
        lua(server, &plan("{{item = 'firearm-magazine', count = 3000}}"))
            .await?
            .trim(),
    )
    .map_err(|e| e.to_string())?;
    check_eq!(
        case,
        r["placed"],
        json!([{"x": 18.5, "n": 1600}, {"x": 26.5, "n": 1400}]),
        "split over the chests that have room: {r}"
    );
    let r: Value = serde_json::from_str(
        lua(server, &plan("{{item = 'firearm-magazine', count = 4000}}"))
            .await?
            .trim(),
    )
    .map_err(|e| e.to_string())?;
    check_eq!(
        case,
        r["left"],
        json!(800),
        "what no chest takes is reported: {r}"
    );
    check_eq!(case, json_of(server, "{first = M.full_said(rec, true, 'all full') or 'none', again = M.full_said(rec, true, 'all full') or 'none', reset = M.full_said(rec, false) or 'none', after = M.full_said(rec, true, 'all full') or 'none'}").await?,
        json!({"first": "all full", "again": "none", "reset": "none", "after": "all full"}), "full is said once until something fits again");
    lua(server, "M.full_said(rec, false) rcon.print('ok')").await?;

    // Which chests to visit for what is wanted: the one with the most kinds first, the nearest among equals.
    lua(server, concat!(
        "local k = M.chests(rec, 'kit') for _, c in ipairs(k) do c.clear_items_inside() end ",
        "k[1].insert{name = 'grenade', count = 5} k[2].insert{name = 'submachine-gun', count = 1} ",
        "k[3].insert{name = 'grenade', count = 5} k[3].insert{name = 'piercing-rounds-magazine', count = 5} rcon.print('ok')"))
    .await?;
    check_eq!(case, json_of(server, "(function() local o = {} for _, c in ipairs(M.take_order(rec, M.chests(rec, 'kit'), {grenade = 5, ['piercing-rounds-magazine'] = 5, ['submachine-gun'] = 1})) do o[#o + 1] = c.position.x end return o end)()").await?,
        json!([26.5, 22.5]), "two stops, not three: the far chest with two kinds, then the one with the gun");
    lua(
        server,
        "for _, c in ipairs(M.chests(rec, 'kit')) do c.clear_items_inside() end rcon.print('ok')",
    )
    .await?;

    // Forgetting one: by position, by name; a role alone is ambiguous with several.
    let amb = app
        .tool("memory", json!({"action": "forget", "name": "kit"}))
        .await?;
    check!(
        case,
        !amb.ok && amb.error.contains("You have 3 kit chests"),
        "a role with several is not guessed: {}",
        amb.error
    );
    memory(app, json!({"action": "forget", "x": 22, "y": 8})).await?;
    memory(app, json!({"action": "forget", "name": "far"})).await?;
    check_eq!(
        case,
        json_of(
            server,
            "{n = #M.chests(rec, 'kit'), x = M.chest(rec, 'kit').position.x}"
        )
        .await?,
        json!({"n": 1, "x": 18.5}),
        "forgotten by position and by name"
    );
    memory(
        app,
        json!({"action": "chest", "x": 30, "y": 8, "role": "ammo"}),
    )
    .await?;
    memory(app, json!({"action": "forget", "name": "ammo"})).await?;
    check_eq!(
        case,
        json_of(server, "{ammo = M.chest(rec, 'ammo') ~= nil}").await?,
        json!({"ammo": false}),
        "alone, a role is enough"
    );

    // "Instead": only when said.
    memory(
        app,
        json!({"action": "chest", "x": 22, "y": 8, "role": "kit", "instead": true}),
    )
    .await?;
    check_eq!(
        case,
        json_of(
            server,
            "{n = #M.chests(rec, 'kit'), x = M.chest(rec, 'kit').position.x}"
        )
        .await?,
        json!({"n": 1, "x": 22.5}),
        "instead replaced the others"
    );
    memory(
        app,
        json!({"action": "chest", "x": 22, "y": 8, "role": "kit", "name": "solo", "instead": true}),
    )
    .await?;
    // (The replaced chest's own name may go to the new one.)
    memory(
        app,
        json!({"action": "chest", "x": 18, "y": 0, "role": "kit", "name": "solo", "instead": true}),
    )
    .await?;
    check_eq!(
        case,
        json_of(
            server,
            "{n = #M.chests(rec, 'kit'), x = M.chest(rec, 'kit').position.x}"
        )
        .await?,
        json!({"n": 1, "x": 18.5}),
        "instead with the old name"
    );

    // An old save's cached text (one line a chest) is rendered again on load.
    lua(
        server,
        "rec.memory.text = '- chest kit: at (18.5,0.5)' M.migrate() rcon.print('ok')",
    )
    .await?;
    let text = block(server).await?;
    check!(
        case,
        text.contains("kit chest: (18.5,0.5)") && !text.contains("chest kit: at"),
        "migrated: {text}"
    );
    lua(server, "for _, x in ipairs({22, 26, 30}) do for _, c in ipairs(s.find_entities_filtered{position = {x + 0.5, 4.5}, radius = 4.5, name = 'wooden-chest'}) do c.destroy() end end rcon.print('ok')").await?;
    Ok(())
}

async fn second(server: &Server, saved: &str) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let text = block(server).await?;
    check_eq!("memory/save", text, saved, "the same memory after a load");
    check_eq!(
        "memory/save",
        json_of(
            server,
            "{chest = M.chest(rec, 'storage').name, car = M.vehicle(rec, 'my car').entity.name}"
        )
        .await?,
        json!({"chest": "wooden-chest", "car": "tank"}),
        "the references still point at them"
    );
    lua(server, "M.chest(rec, 'storage').destroy() rcon.print('ok')").await?;
    until(
        server,
        "the chest destroyed after a load to be dropped",
        "M.chest(rec, 'storage') == nil",
    )
    .await?;
    Ok(())
}
