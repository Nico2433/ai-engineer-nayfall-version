//! A block while it goes up: cancelled with the engineer away, parts lost and taken, an order in the middle, a save loaded,
//! another block beside it or after it.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::util::modj;
use super::state::stage;
use super::{CASES, RED, T, later, mark};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

async fn ask(server: &Server, item: &str, along: f64) -> R<Value> {
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": item, "x": x + along, "y": y})).await?;
    remember(server, &added["id"]).await?;
    Ok(added["id"].clone())
}

/// Lua: how much of the block stands, and how many of its ghosts wait.
pub(super) const UP: &str = "local b = mod('block_build').get(storage.block) local n = 0 for _, t in ipairs(b.todo or {}) do if t.recipe and game.surfaces[1].find_entity(t.name, t.position) then n = n + 1 end end \
    rcon.print(helpers.table_to_json({phase = b.phase, machines = n, ghosts = #game.surfaces[1].find_entities_filtered{type = 'entity-ghost'}}))";

/// Some of the block's machines stand and the rest is still to be built.
pub(super) async fn half(server: &Server) -> R<()> {
    server
        .until("some machines up", 400.0, async || {
            let v = modj(server, UP).await?;
            Ok(
                (v["phase"] == json!("build") && v["machines"].as_i64().unwrap_or(0) >= 3)
                    .then_some(()),
            )
        })
        .await
}

/// Its taps in: the whole block.
pub(super) async fn whole(server: &Server) -> R<()> {
    wait(server, "the block whole", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    Ok(())
}

/// Lua: the block's planned parts that don't stand, and the units two goals both have.
const COUNT: &str = "local b = mod('block_build').get(storage.block) local missing = 0 for _, t in ipairs(b.todo) do if not game.surfaces[1].find_entity(t.name, t.position) then missing = missing + 1 end end \
    local twice = 0 for _, refs in pairs(storage.parts.units) do local n = 0 for _, r in ipairs(refs) do if r.goal.status ~= 'CANCELLED' then n = n + 1 end end if n > 1 then twice = twice + 1 end end \
    rcon.print(helpers.table_to_json({missing = missing, twice = twice}))";

pub(super) async fn complete(server: &Server) -> R<()> {
    let got = modj(server, COUNT).await?;
    check!(
        T,
        got["missing"] == json!(0) && got["twice"] == json!(0),
        "parts missing or counted twice: {got}"
    );
    Ok(())
}

const AWAY: &str = "local a = game.surfaces.away or game.create_surface('away') a.request_to_generate_chunks({0, 0}, 1) a.force_generate_chunk_requests() \
    storage.engineers[storage.who].entity.teleport({0, 0}, a) rcon.print('{}')";

/// Cancelled with the engineer on another surface: the ghosts go at once, and nothing more of the block goes up.
async fn cancelled_away(server: &Server, id: &Value) -> R<()> {
    modj(server, AWAY).await?;
    goal(server, json!({"action": "cancel", "id": id})).await?;
    let at = modj(server, UP).await?;
    check!(
        T,
        at["ghosts"] == json!(0),
        "ghosts left at the cancel: {at}"
    );
    later(server, 600).await?;
    let left = modj(server, UP).await?;
    check!(
        T,
        left["ghosts"] == json!(0) && left["machines"] == at["machines"],
        "built after the cancel: {at} then {left}"
    );
    Ok(())
}

pub(super) async fn cancel_building(server: &Server) -> R<()> {
    stage(server).await?;
    let id = ask(server, CASES[0].goal, 0.0).await?;
    half(server).await?;
    cancelled_away(server, &id).await
}

pub(super) async fn cancel_mending(server: &Server) -> R<()> {
    stage(server).await?;
    let id = ask(server, CASES[0].goal, 0.0).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    // (With no machine to put back, its ghost waits.)
    modj(server, "local b = mod('block_build').get(storage.block) local e = storage.engineers[storage.who].entity e.get_main_inventory().remove{name = 'assembling-machine-1', count = 1000} \
        for _, t in ipairs(b.todo) do if t.recipe then game.surfaces[1].find_entity(t.name, t.position).die() break end end rcon.print('{}')").await?;
    server
        .until("the ghost of the destroyed one", 200.0, async || {
            let v = modj(server, UP).await?;
            Ok((v["ghosts"].as_i64().unwrap_or(0) > 0).then_some(()))
        })
        .await?;
    cancelled_away(server, &id).await
}

/// Cancelled during a mend: the block's own ghosts go, the ghost a player laid on a lost part's spot stays.
pub(super) async fn cancel_theirs(server: &Server) -> R<()> {
    stage(server).await?;
    let id = ask(server, CASES[0].goal, 0.0).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    modj(server, "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] \
        game.forces.player.recipes['assembling-machine-1'].enabled = false storage.engineers[storage.who].entity.remove_item{name = 'assembling-machine-1', count = 1000} \
        for _, c in pairs(s.find_entities_filtered{type = {'container', 'logistic-container'}}) do c.remove_item{name = 'assembling-machine-1', count = 1000} end \
        local n = 0 for _, t in ipairs(b.todo) do if t.recipe and n < 3 then n = n + 1 local m = s.find_entity(t.name, t.position) local name, at, dir, force = m.name, m.position, m.direction, m.force m.die() \
        if n == 1 then for _, g in pairs(s.find_entities_filtered{type = 'entity-ghost', position = at}) do g.destroy() end \
        storage.mine = s.create_entity{name = 'entity-ghost', inner_name = name, position = at, direction = dir, force = force} end end end rcon.print('{}')").await?;
    // (Past the mend's look, which finds the player's ghost on one of the spots. No machine can be had meanwhile, neither held
    // nor crafted: with one the mend builds that ghost, as it should, and there is no ghost left for the cancel to spare.)
    later(server, 1500).await?;
    let seen = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({theirs = b.theirs and b.theirs[storage.mine.unit_number] or false}))").await?;
    check!(
        T,
        seen == json!({"theirs": true}),
        "the mend saw the player's ghost: {seen}"
    );
    goal(server, json!({"action": "cancel", "id": id})).await?;
    let got = modj(server, "game.forces.player.recipes['assembling-machine-1'].enabled = true rcon.print(helpers.table_to_json({mine = storage.mine.valid, ghosts = #game.surfaces[1].find_entities_filtered{type = 'entity-ghost'}}))").await?;
    check!(
        T,
        got == json!({"mine": true, "ghosts": 1}),
        "after the cancel: {got}"
    );
    Ok(())
}

/// A machine destroyed while the block goes up is built again; an arm a player takes out stays out.
pub(super) async fn losses(server: &Server) -> R<()> {
    stage(server).await?;
    ask(server, CASES[0].goal, 0.0).await?;
    half(server).await?;
    later(server, 30).await?;
    modj(server, "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] local arm, m \
        for _, t in ipairs(b.todo) do local x = s.find_entity(t.name, t.position) if x and t.recipe then m = m or t elseif x and x.type == 'inserter' then arm = arm or t end end \
        storage.killed, storage.taken = m, arm s.find_entity(m.name, m.position).die() \
        local x = s.find_entity(arm.name, arm.position) mod('parts').taken(x.unit_number) x.destroy() rcon.print('{}')").await?;
    whole(server).await?;
    let got = modj(server, "local s = game.surfaces[1] rcon.print(helpers.table_to_json({killed = s.find_entity(storage.killed.name, storage.killed.position) ~= nil, \
        taken = s.find_entity(storage.taken.name, storage.taken.position) ~= nil}))").await?;
    check!(
        T,
        got == json!({"killed": true, "taken": false}),
        "after the losses: {got}"
    );
    Ok(())
}

pub(super) async fn ordered(server: &Server) -> R<()> {
    stage(server).await?;
    ask(server, CASES[0].goal, 0.0).await?;
    half(server).await?;
    // (Slowly while it walks: the block takes the engineer back the moment it arrives, and a fast game is past that between
    // two looks.)
    let speed = modj(
        server,
        "local v = game.speed game.speed = 1 rcon.print(helpers.table_to_json({speed = v}))",
    )
    .await?["speed"]
        .as_f64()
        .ok_or("no game speed")?;
    modj(server, "mod('jobs').start(storage.engineers[storage.who], 'walk', {x = -40, y = 40}) rcon.print('{}')").await?;
    server
        .until("the order done", 300.0, async || {
            let v = modj(server, "local e = storage.engineers[storage.who].entity rcon.print(helpers.table_to_json({d = mod('util').distance(e.position, {x = -40, y = 40})}))").await?;
            Ok((v["d"].as_f64().unwrap_or(99.0) < 5.0).then_some(()))
        })
        .await?;
    modj(server, &format!("game.speed = {speed} rcon.print('{{}}')")).await?;
    whole(server).await?;
    complete(server).await
}

pub(super) async fn reload(s: &Session) -> R<()> {
    let save = std::env::temp_dir().join(format!("aie-block-half-{}.zip", std::process::id()));
    let to = save.clone();
    s.server(
        StartOptions::port(ports::BLOCK_BUS),
        async |server: &Server| {
            stage(server).await?;
            ask(server, CASES[0].goal, 0.0).await?;
            half(server).await?;
            server.keep_save(&to).await
        },
    )
    .await?;
    let options = StartOptions {
        save: Some(save.clone()),
        ..StartOptions::port(ports::BLOCK_BUS)
    };
    s.server(options, async |server: &Server| {
        modj(server, "game.speed = 30 rcon.print('{}')").await?;
        whole(server).await?;
        complete(server).await
    })
    .await?;
    std::fs::remove_file(&save).map_err(|e| format!("{}: {e}", save.display()))
}

/// Two blocks of the bus under construction at once.
pub(super) async fn beside(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local e = storage.engineers[storage.who].entity for name, n in pairs({['transport-belt'] = 800, inserter = 180, ['long-handed-inserter'] = 60, ['assembling-machine-1'] = 60, ['small-electric-pole'] = 100, ['wooden-chest'] = 8, splitter = 6, ['underground-belt'] = 8}) do e.insert{name = name, count = n} end rcon.print('{}')").await?;
    // (Both at a low rate: the two plate lines feed them.)
    let (x, y) = mark(&CASES[0]);
    let slow = async |item: &str, along: f64| {
        let added = goal(
            server,
            json!({"item": item, "per_minute": 24, "x": x + along, "y": y}),
        )
        .await?;
        remember(server, &added["id"]).await
    };
    slow(CASES[0].goal, 0.0).await?;
    let first = modj(
        server,
        "rcon.print(helpers.table_to_json({block = storage.block}))",
    )
    .await?["block"]
        .clone();
    // (The second is asked for once some of the first stands: its power comes past it.)
    half(server).await?;
    slow(RED, 30.0).await?;
    whole(server).await?;
    complete(server).await?;
    modj(
        server,
        &format!("storage.block = {first} rcon.print('{{}}')"),
    )
    .await?;
    whole(server).await?;
    complete(server).await
}

/// A half-built block cancelled and the same asked for again.
pub(super) async fn taken_over(server: &Server) -> R<()> {
    stage(server).await?;
    let id = ask(server, CASES[0].goal, 0.0).await?;
    half(server).await?;
    goal(server, json!({"action": "cancel", "id": id})).await?;
    modj(server, ITEMS).await?;
    ask(server, CASES[0].goal, 0.0).await?;
    whole(server).await?;
    complete(server).await
}
