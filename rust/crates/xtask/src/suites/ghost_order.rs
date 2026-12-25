//! A build by hand (job/kind_ghosts.lua): parts held or in a given chest are used where there is nothing to mine, what
//! can't be made is told by what is short, and robots' share goes on beside the engineer's.
use super::util::{modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::Value;

const T: &str = "ghost-order";

/// Flat ground with nothing on it, the engineer at the middle holding `items`, and a watcher of what is built and queued.
async fn stage(server: &Server, items: &str) -> R<()> {
    ground(server, items, true).await
}

/// `stage`, with or without ore patches to mine.
async fn ground(server: &Server, items: &str, ore: bool) -> R<()> {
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
    if !ore {
        modj(server, "for _, e in pairs(game.surfaces[1].find_entities_filtered{type = 'resource'}) do e.destroy() end rcon.print('{}')").await?;
    }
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
            Some(why) => Err(format!("the job was refused: {why}")),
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

/// The job's end, however it ends: how many iron chests stand, and what it said it skipped.
async fn ended(server: &Server) -> R<Value> {
    modj(server, "local u = mod('util') local emit = u.emit storage.result = nil u.emit = function(id, kind, data) if kind == 'job_done' or kind == 'job_failed' then storage.result = data end return emit(id, kind, data) end \
        local ok, err = pcall(mod('jobs').start, storage.engineers[storage.who], 'ghosts', {x = 0, y = 0, radius = 64}) rcon.print(helpers.table_to_json({refused = not ok and serpent.line(err) or nil}))").await?;
    modj(server, "game.speed = 10 rcon.print('{}')").await?;
    server
        .until("the job to end", 100.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json({done = storage.result ~= nil, said = serpent.line(storage.result), chests = game.surfaces[1].count_entities_filtered{name = 'iron-chest'}}))").await?;
            Ok((v["done"] == serde_json::json!(true)).then_some(v))
        })
        .await
}

/// Too few plates for the blueprint and no ore anywhere: what they make is built, and the rest is told by what is short.
async fn short(server: &Server) -> R<()> {
    ground(server, "['iron-plate'] = 100", false).await?;
    ghosts(server, "iron-chest", 3, 0, 20).await?;
    let v = ended(server).await?;
    println!("  {v}");
    let built = v["chests"].as_i64().unwrap_or(0);
    let said = v["said"].as_str().unwrap_or("");
    check!(
        T,
        // (One reason for all that are left: the shortfall of the whole, not one line a ghost.)
        (7..20).contains(&built) && said.matches("more iron-plate").count() == 1,
        "what can be made is built, the rest told by what is short: {v}"
    );
    Ok(())
}

/// The plates are in a chest the owner gave it, not in the pack: they are fetched and the chests built.
async fn given(server: &Server) -> R<()> {
    ground(server, "['iron-plate'] = 40", false).await?;
    modj(server, "local c = game.surfaces[1].create_entity{name = 'wooden-chest', position = {-6.5, 0.5}, force = game.forces.player} c.insert{name = 'iron-plate', count = 100} \
        mod('memory').designate(storage.engineers[storage.who], c, 'storage') rcon.print('{}')").await?;
    ghosts(server, "iron-chest", 3, 0, 10).await?;
    let v = ended(server).await?;
    println!("  {v}");
    check!(
        T,
        v["chests"].as_i64() == Some(10),
        "the given chest's plates are used: {v}"
    );
    Ok(())
}

/// What `GHOST_ORDER_CASE` takes a part of.
pub(super) const NAMES: [&str; 3] = ["with robots", "plates short", "plates given"];

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let only = crate::case::filter_part("GHOST_ORDER_CASE", &NAMES)?;
        for name in NAMES {
            if only.picks(name) {
                println!("{name}");
                s.server(
                    StartOptions::port(ports::BLOCK_BUS),
                    async |server: &Server| match name {
                        "plates short" => short(server).await,
                        "plates given" => given(server).await,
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
