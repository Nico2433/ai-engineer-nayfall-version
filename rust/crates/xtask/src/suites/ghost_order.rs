//! A build by hand never stands while there is something to do (job/kind_ghosts.lua): while the next part is being crafted,
//! the parts in the pack are placed; the crafts of every kind whose materials are held are queued at the start; robots' share
//! goes on beside it.
use super::util::{modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::Value;

const T: &str = "ghost-order";

/// Flat ground with nothing on it, the engineer at the middle holding `items`, and a watcher of what is built and queued.
async fn stage(server: &Server, items: &str) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let staged = modl(server, "local ok, err = pcall(function() local s = game.surfaces[1] s.peaceful_mode = true s.request_to_generate_chunks({0, 0}, 4) s.force_generate_chunk_requests() \
        for _, e in pairs(s.find_entities_filtered{area = {{-80, -80}, {80, 80}}}) do if e.type ~= 'character' then e.destroy() end end \
        local t = {} for x = -80, 80 do for y = -80, 80 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
        for i, ore in ipairs({'iron-ore', 'stone'}) do for x = 0, 3 do for y = 0, 3 do s.create_entity{name = ore, position = {-40.5 + x, 20.5 + 8 * i + y}, amount = 500} end end end \
        end) rcon.print(ok and 'ok' or tostring(err))").await?;
    check!(T, staged.trim() == "ok", "the stage: {staged}");
    server
        .game(T)
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    modj(server, &format!("storage.who = mod('util').engineer_order()[1] local e = storage.engineers[storage.who].entity e.clear_items_inside() \
        for name, n in pairs({{{items}}}) do e.insert{{name = name, count = n}} end rcon.print('{{}}')")).await?;
    Ok(())
}

/// Ghosts of `name` in a row at `y` from `x`, `n` of them.
async fn ghosts(server: &Server, name: &str, x: i32, y: i32, n: i32) -> R<()> {
    modj(server, &format!("local s = game.surfaces[1] for k = 0, {n} - 1 do s.create_entity{{name = 'entity-ghost', inner_name = '{name}', \
        position = {{{x} + k % 20 + 0.5, {y} + math.floor(k / 20) + 0.5}}, force = game.forces.player}} end rcon.print('{{}}')")).await?;
    Ok(())
}

/// The ghosts job on everything round the engineer, watched tick by tick until no ghost is left. What the watcher saw.
async fn build(server: &Server) -> R<Value> {
    modj(server, "storage.seen = {first = {}, queued = {}, built = {}} local start = game.tick \
        script.on_nth_tick(1, function() local rec = storage.engineers[storage.who] local e = rec.entity local seen = storage.seen \
            for _, name in ipairs({'iron-chest', 'wooden-chest', 'stone-furnace'}) do \
                local n = game.surfaces[1].count_entities_filtered{name = name} seen.built[name] = n \
                if n > 0 and not seen.first[name] then seen.first[name] = {tick = game.tick - start, iron = game.surfaces[1].count_entities_filtered{name = 'iron-chest'}} end end \
            local q = {} for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do q[o.recipe] = true end \
            for _, o in ipairs(e.crafting_queue_size > 0 and e.crafting_queue or {}) do q[o.recipe] = true end \
            for name in pairs(q) do seen.queued[name] = seen.queued[name] or (game.tick - start) end \
            if not seen.done and game.surfaces[1].count_entities_filtered{type = 'entity-ghost'} == 0 then seen.done = game.tick - start end end) \
        local ok, err = pcall(mod('jobs').start, storage.engineers[storage.who], 'ghosts', {x = 0, y = 0, radius = 64}) \
        rcon.print(helpers.table_to_json({refused = not ok and serpent.line(err) or nil}))").await.and_then(|v| match v["refused"].as_str() {
            Some(why) => Err(format!("the job was refused: {why}").into()),
            None => Ok(()),
        })?;
    modj(server, "game.speed = 10 rcon.print('{}')").await?;
    let got = server
        .until("the ghosts built", 200.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json(storage.seen))").await?;
            Ok((!v["done"].is_null()).then_some(v))
        })
        .await;
    if got.is_err() {
        println!("  stuck: {}", modl(server, "local rec = storage.engineers[storage.who] local e, j = rec.entity, rec.job \
            rcon.print(serpent.line({seen = storage.seen, tick = game.tick, job = j and {j.kind, j.describe, j.index, j.since, j.waiting_since, j.cant, j.making and j.making.kind}, \
                queue = e.crafting_queue_size, list = rec.crafts, pos = e.position, held = e.get_main_inventory().get_contents()}))").await?);
    }
    got
}

fn tick(v: &Value, kind: &str, name: &str) -> i64 {
    v[kind][name]["tick"]
        .as_i64()
        .or(v[kind][name].as_i64())
        .unwrap_or(i64::MAX)
}

/// The first kind takes half a minute to craft, the second is in the pack: the second isn't kept waiting for it.
async fn in_hand_first(server: &Server) -> R<()> {
    stage(server, "['iron-plate'] = 600, ['wooden-chest'] = 5").await?;
    ghosts(server, "iron-chest", 3, 0, 60).await?;
    ghosts(server, "wooden-chest", 3, 8, 5).await?;
    let v = build(server).await?;
    println!("  {v}");
    let before = v["first"]["wooden-chest"]["iron"].as_i64().unwrap_or(99);
    check!(
        T,
        before <= 5,
        "the chests in the pack are placed while the others are crafted: {v}"
    );
    Ok(())
}

/// Two kinds to craft, the materials of both in the pack: both are queued before the first one is placed.
async fn queued_ahead(server: &Server) -> R<()> {
    stage(server, "['iron-plate'] = 340, stone = 90").await?;
    ghosts(server, "iron-chest", 3, 0, 30).await?;
    ghosts(server, "stone-furnace", 3, 8, 8).await?;
    let v = build(server).await?;
    println!("  {v}");
    check!(
        T,
        tick(&v, "queued", "stone-furnace") <= tick(&v, "first", "iron-chest"),
        "the second kind's craft is queued from the start: {v}"
    );
    Ok(())
}

/// Robots have one kind and lack the other: the engineer crafts and places theirs while the robots work.
async fn with_robots(server: &Server) -> R<()> {
    stage(server, "['iron-plate'] = 160").await?;
    modj(server, "local s, f = game.surfaces[1], game.forces.player local function make(name, x, y) return assert(s.create_entity{name = name, position = {x, y}, force = f}, name) end \
        make('electric-energy-interface', -14, 0) make('substation', -11, 0) local port = make('roboport', -6, -6) \
        port.get_inventory(defines.inventory.roboport_robot).insert{name = 'construction-robot', count = 4} \
        make('storage-chest', -9.5, -1.5).insert{name = 'wooden-chest', count = 10} rcon.print('{}')").await?;
    ghosts(server, "wooden-chest", 3, 0, 10).await?;
    ghosts(server, "iron-chest", 3, 8, 10).await?;
    let v = build(server).await?;
    println!("  {v}");
    check!(
        T,
        v["built"]["wooden-chest"].as_i64() == Some(10)
            && v["built"]["iron-chest"].as_i64() == Some(10),
        "both shares built: {v}"
    );
    let left = modl(
        server,
        "local e = storage.engineers[storage.who].entity rcon.print(e.crafting_queue_size)",
    )
    .await?;
    check!(T, left.trim() == "0", "nothing left queued: {left}");
    Ok(())
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let only = std::env::var("GHOST_ORDER_CASE").ok();
        for name in ["in hand first", "queued ahead", "with robots"] {
            if only.as_deref().is_none_or(|o| name.contains(o)) {
                println!("{name}");
                s.server(
                    StartOptions::port(ports::BLOCK_BUS),
                    async |server: &Server| match name {
                        "in hand first" => in_hand_first(server).await,
                        "queued ahead" => queued_ahead(server).await,
                        _ => with_robots(server).await,
                    },
                )
                .await?;
            }
        }
        println!("Ghost order test passed.");
        Ok(())
    })
    .await
}
