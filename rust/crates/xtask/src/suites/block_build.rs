//! The whole request on a scripted bus (production/block_build.lua): two touching lines fed by loaders, furnaces that make
//! the plates so the budget has something to count, two other takers on the lines, and one engineer. Green science hung
//! south of the bus: refused when more is asked than the lines have; else built by hand, the engineer killed half way and
//! the world saved and loaded again half way, the taps put in, the other takers never starved and the rate measured.
use super::util::modj;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, private_dir};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

const T: &str = "block-build";

const WORLD: &str = "local s = game.surfaces[1] local f = game.forces.player s.peaceful_mode = true \
    s.request_to_generate_chunks({0, 20}, 5) s.force_generate_chunk_requests() \
    for _, e in pairs(s.find_entities_filtered{area = {{-90, -60}, {90, 110}}}) do if e.type ~= 'character' then e.destroy() end end \
    local t = {} for x = -90, 90 do for y = -60, 110 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
    for _, n in ipairs({'automation', 'electronics', 'logistics', 'logistic-science-pack'}) do if f.technologies[n] then f.technologies[n].researched = true end end \
    local function make(t) t.force = f return assert(s.create_entity(t), 'not placed: ' .. t.name .. ' at ' .. serpent.line(t.position)) end \
    for y, item in pairs({[0] = 'iron-plate', [1] = 'copper-plate'}) do \
      local c = make{name = 'infinity-chest', position = {-41.5, y + 0.5}} c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) \
      make{name = 'loader-1x1', position = {-40.5, y + 0.5}, direction = defines.direction.east, type = 'output'} \
      for x = -40, 59 do make{name = 'transport-belt', position = {x + 0.5, y + 0.5}, direction = defines.direction.east} end \
      storage['last' .. y] = s.find_entity('transport-belt', {59.5, y + 0.5}) \
    end \
    for n, row in pairs({{'iron-ore', 20, -40}, {'copper-ore', 30, -34}}) do for k = 0, row[2] - 1 do \
      local m = make{name = 'stone-furnace', position = {-40 + 2 * k, row[3]}} m.insert{name = 'coal', count = 20} m.insert{name = row[1], count = 50} end end \
    make{name = 'electric-energy-interface', position = {-8, 12}} make{name = 'small-electric-pole', position = {-6.5, 12.5}} \
    make{name = 'electric-energy-interface', position = {-42, -8}} make{name = 'small-electric-pole', position = {-40.5, -7.5}} \
    for _, p in ipairs({{-34.5, -4.5}, {-27.5, -2.5}, {-22.5, -2.5}, {-17.5, -2.5}, {-17.5, -5.5}}) do make{name = 'small-electric-pole', position = p} end \
    storage.takers = {} \
    for _, t in ipairs({{'iron-gear-wheel', -30, 'inserter', -1}, {'copper-cable', -20, 'long-handed-inserter', -1}}) do \
      local reach = t[3] == 'inserter' and 1 or 2 \
      local top = t[4] - reach - 2 \
      local m = make{name = 'assembling-machine-1', position = {t[2] + 0.5, top + 1.5}} m.set_recipe(t[1]) storage.takers[#storage.takers + 1] = m \
      make{name = t[3], position = {t[2] + 0.5, t[4] + 0.5}, direction = defines.direction.south} \
      make{name = 'inserter', position = {t[2] + 0.5, top - 0.5}, direction = defines.direction.south} \
      make{name = 'infinity-chest', position = {t[2] + 0.5, top - 1.5}}.remove_unfiltered_items = true end \
    rcon.print('{}')";

pub(super) const ITEMS: &str = "local e = storage.engineers[storage.who].entity for name, n in pairs({['transport-belt'] = 400, inserter = 90, ['long-handed-inserter'] = 30, \
    ['assembling-machine-1'] = 30, ['small-electric-pole'] = 50, ['wooden-chest'] = 4, splitter = 2, ['underground-belt'] = 2}) do \
    local have = e.get_item_count(name) if have < n then e.insert{name = name, count = n - have} end end rcon.print('{}')";

const STATE: &str = "local b = mod('block_build').get(storage.block) local left = 0 for _, g in ipairs(b.ghosts or {}) do if g.valid then left = left + 1 end end \
    rcon.print(helpers.table_to_json({phase = b.phase, why = b.why, waiting = b.waiting, ghosts = left, all = b.todo and #b.todo, tick = game.tick}))";

/// What the takers have made and what has reached the ends of the lines, with the tick.
const OTHERS: &str = "local out = {tick = game.tick, made = {}, ends = {}} for i, m in ipairs(storage.takers) do out.made[i] = m.products_finished end \
    for y = 0, 1 do local e = storage['last' .. y] out.ends[y + 1] = e.get_transport_line(1).get_item_count() + e.get_transport_line(2).get_item_count() end rcon.print(helpers.table_to_json(out))";

/// Ore and coal into the fixture's furnaces (what they hold lasts under three minutes); `idle` iron ones get no ore.
async fn stoke(server: &Server, idle: usize) -> R<()> {
    modj(server, &format!("local n = 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{{name = 'stone-furnace'}}) do local ore = m.position.y < -38 and 'iron-ore' or 'copper-ore' \
        m.get_output_inventory().clear() local inv = m.get_inventory(defines.inventory.crafter_input) inv.clear() m.get_fuel_inventory().insert{{name = 'coal', count = 20}} \
        if ore == 'iron-ore' and n < {idle} then n = n + 1 else inv.insert{{name = ore, count = 50}} end end rcon.print('{{}}')")).await?;
    Ok(())
}

/// The block of goal `id` of the first engineer, kept as `storage.block`.
pub(super) async fn remember(server: &Server, id: &Value) -> R<()> {
    modj(server, &format!("storage.goal = {id} storage.block = mod('goals').get(storage.who, storage.goal).hung.block rcon.print('{{}}')")).await?;
    Ok(())
}

pub(super) async fn goal(server: &Server, args: Value) -> R<Value> {
    let r = server.game(T).tool("goal", args.clone()).await?;
    check!(T, r.ok, "goal {args}: {}", r.error);
    Ok(r.result)
}

async fn state(server: &Server) -> R<Value> {
    modj(server, STATE).await
}

/// Waits until `done` says so of the block's state; a blocked block ends the wait with why.
pub(super) async fn wait(server: &Server, what: &str, done: impl Fn(&Value) -> bool) -> R<Value> {
    let mut last = String::new();
    server
        .until_every(what, 420.0, Duration::from_millis(500), async || {
            let s = state(server).await?;
            let line = format!("{} {} {}", s["phase"], s["why"], s["waiting"]);
            if line != last {
                println!("  {line} (ghosts {}/{})", s["ghosts"], s["all"]);
                last = line;
            }
            if s["phase"] == json!("blocked") {
                return Err(format!("blocked: {}", s["why"]).into());
            }
            Ok(done(&s).then_some(s))
        })
        .await
}

/// Items a second the two takers make and reach each line's end, over `ticks`.
async fn others(server: &Server, ticks: i64) -> R<Value> {
    let first = modj(server, OTHERS).await?;
    let until = first["tick"].as_i64().unwrap_or(0) + ticks;
    server
        .until("the game to run on", 300.0, async || {
            let t = modj(
                server,
                "rcon.print(helpers.table_to_json({tick = game.tick}))",
            )
            .await?;
            Ok((t["tick"].as_i64().unwrap_or(0) >= until).then_some(()))
        })
        .await?;
    let last = modj(server, OTHERS).await?;
    let seconds =
        (last["tick"].as_f64().unwrap_or(0.0) - first["tick"].as_f64().unwrap_or(0.0)) / 60.0;
    let rate = |v: &Value| v.as_f64().unwrap_or(0.0) / seconds;
    Ok(json!({
        "gears_per_s": (rate(&last["made"][0]) - rate(&first["made"][0])),
        "cable_crafts_per_s": (rate(&last["made"][1]) - rate(&first["made"][1])),
        "iron_at_end": last["ends"][0],
        "copper_at_end": last["ends"][1],
    }))
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let save = private_dir(&[".local"])?.join("block-build-half.zip");
        let mut o = StartOptions::port(ports::BLOCK_BUILD);
        let before = std::cell::RefCell::new(Value::Null);
        s.server(o.clone(), async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            modj(server, WORLD).await?;
            server.game(T).test_spawn(Some((-4.0, 24.0)), None, None).await?;
            modj(server, "storage.who = mod('util').engineer_order()[1] rcon.print('{}')").await?;
            modj(server, ITEMS).await?;
            modj(server, "game.speed = 10 rcon.print('{}')").await?;
            *before.borrow_mut() = others(server, 3600).await?;
            println!("the other takers, before: {}", before.borrow());

            // With the force's production off and no ping, the bus isn't tapped.
            modj(server, "settings.global['ai-engineer-use-force-production'] = {value = false} rcon.print('{}')").await?;
            let off = server.game(T).tool("goal", json!({"item": "logistic-science-pack", "x": 0, "y": 3})).await?;
            println!("with force production off: {}", off.error);
            check!(T, !off.ok && off.error.contains("use-force-production"), "refused with the setting off: {} {}", off.result, off.error);
            modj(server, "settings.global['ai-engineer-use-force-production'] = {value = true} rcon.print('{}')").await?;

            // More than the lines have, half the iron smelters starved: blocked, saying what they really give.
            stoke(server, 10).await?;
            let much = goal(server, json!({"item": "logistic-science-pack", "x": 0, "y": 3, "per_minute": 60})).await?;
            remember(server, &much["id"]).await?;
            let refused = server
                .until("the refusal", 180.0, async || {
                    let s = state(server).await?;
                    Ok((s["phase"] == json!("blocked") || s["phase"] == json!("done")).then_some(s))
                })
                .await?;
            let told = goal(server, json!({"action": "status", "id": much["id"]})).await?;
            println!("asked 60/min: {}", told["reason"]);
            let why = told["reason"].as_str().unwrap_or("");
            // (Ten of twenty iron smelters starved: about 3.1/s is made, not 6.25.)
            let made = why.split("left on a line (").last().and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.0);
            check!(T, refused["phase"] == json!("blocked") && told["status"] == json!("BLOCKED") && why.starts_with("RATE_LIMIT"), "too much is refused: {told}");
            check!(T, (2.8..3.8).contains(&made), "starved smelters count for what they give: {made} {told}");
            goal(server, json!({"action": "cancel", "id": much["id"]})).await?;

            stoke(server, 0).await?;
            let added = goal(server, json!({"item": "logistic-science-pack", "x": 0, "y": 3})).await?;
            println!("added: {added}");
            remember(server, &added["id"]).await?;
            let again = goal(server, json!({"item": "logistic-science-pack", "x": 0, "y": 3})).await?;
            check!(T, again["id"] == added["id"] && again["already_planned"] == json!(true), "asked twice, one goal: {again}");
            // Paused: nothing moves; resumed: it goes on.
            goal(server, json!({"action": "pause", "id": added["id"]})).await?;
            let held = state(server).await?;
            tokio::time::sleep(Duration::from_secs(3)).await;
            let still = state(server).await?;
            check!(T, held["phase"] == still["phase"] && held["ghosts"] == still["ghosts"], "paused: {held} then {still}");
            goal(server, json!({"action": "resume", "id": added["id"]})).await?;
            let planned = wait(server, "the site", |s| !s["all"].is_null()).await?;
            let info = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({rate = b.block.rate, w = b.block.w, h = b.block.h, left = b.left, totals = b.totals, bill = b.bill, to_craft = b.to_craft, side = b.site.side, lines = b.site.lines}))").await?;
            println!("planned: {info}");
            // (20 and 30 stone furnaces. The gear and cable machines could ask for 2 and 1 a second; the slow inserters give the
            // gear machine 0.8, and that is what counts.)
            let of = |what: &str, item: &str| info[what][item].as_f64().unwrap_or(0.0);
            let total = |item: &str, key: &str| info["totals"][item][key].as_f64().unwrap_or(0.0);
            check!(T, (5.6..6.7).contains(&total("iron-plate", "made")), "iron made, measured: {info}");
            check!(T, (total("iron-plate", "asked") - 2.0).abs() < 0.01, "iron asked for: {info}");
            check!(T, (0.6..1.2).contains(&total("iron-plate", "taken")), "iron really taken: {info}");
            for item in ["iron-plate", "copper-plate"] {
                check!(T, (of("left", item) - (total(item, "made") - total(item, "taken"))).abs() < 0.01, "{item} left: {info}");
            }
            check_eq!(T, info["side"], json!(1), "south of the bus: {info}");
            let all = planned["all"].as_i64().unwrap_or(0);
            println!("warning: {}", modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({warning = b.warning}))").await?);


            // Killed half way: the block waits, and a new body goes on.
            wait(server, "a quarter built", |s| s["phase"] == json!("build") && s["ghosts"].as_i64().unwrap_or(all) < all * 3 / 4).await?;
            modj(server, "storage.engineers[storage.who].entity.die() rcon.print('{}')").await?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            let dead = state(server).await?;
            check_eq!(T, dead["phase"], json!("build"), "the block waits for its engineer: {dead}");
            let id = modj(server, "rcon.print(helpers.table_to_json({id = storage.who}))").await?["id"].as_i64();
            server.game(T).test_spawn(Some((-4.0, 24.0)), None, id).await?;
            modj(server, ITEMS).await?;
            println!("  killed with {} ghosts left, back again", dead["ghosts"]);

            wait(server, "half built", |s| s["ghosts"].as_i64().unwrap_or(all) < all / 2).await?;
            server.keep_save(&save).await?;
            println!("  saved half way");
            Ok(())
        })
        .await?;

        o.save = Some(save.clone());
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            modj(server, "game.speed = 10 rcon.print('{}')").await?;
            println!("  loaded: {}", state(server).await?);
            let during = others(server, 1800).await?;
            println!("the other takers, while it is built: {during}");
            wait(server, "the taps", |s| s["phase"] == json!("measure") || s["phase"] == json!("done")).await?;
            // The tapped lines, then the block settles.
            let taps = modj(server, "local s = game.surfaces[1] rcon.print(helpers.table_to_json({splitters = s.count_entities_filtered{type = 'splitter'}, undergrounds = s.count_entities_filtered{type = 'underground-belt'}, ghosts = s.count_entities_filtered{type = 'entity-ghost'}}))").await?;
            println!("on the map: {taps}");
            check_eq!(T, taps["splitters"], json!(2), "both lines tapped: {taps}");
            check_eq!(T, taps["ghosts"], json!(0), "nothing left as a ghost: {taps}");
            modj(server, "game.speed = 30 rcon.print('{}')").await?;
            others(server, 14400).await?;
            let chest = "local n = 0 for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}) do for _, x in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do n = n + x.count end end rcon.print(helpers.table_to_json({n = n, tick = game.tick}))";
            let a = modj(server, chest).await?;
            let after = others(server, 14400).await?;
            let b = modj(server, chest).await?;
            println!("the other takers, after: {after}");
            let rate = (b["n"].as_f64().unwrap_or(0.0) - a["n"].as_f64().unwrap_or(0.0)) * 60.0
                / (b["tick"].as_f64().unwrap_or(0.0) - a["tick"].as_f64().unwrap_or(0.0));
            let planned = modj(server, "rcon.print(helpers.table_to_json({rate = mod('block_build').get(storage.block).block.rate}))").await?["rate"].as_f64().unwrap_or(0.0);
            println!("built: {rate:.3}/s of {planned:.3}/s planned");
            if rate < planned * 0.95 {
                let why = modj(server, "local names = {} for n, v in pairs(defines.entity_status) do names[v] = n end local out = {} \
                    for _, x in ipairs(game.surfaces[1].find_entities_filtered{area = {{-1, 2}, {40, 75}}}) do \
                      local k = x.name .. ' ' .. tostring(x.status and names[x.status]) if x.type == 'assembling-machine' then k = k .. ' ' .. tostring(x.get_recipe() and x.get_recipe().name) end \
                      out[k] = (out[k] or 0) + 1 end rcon.print(helpers.table_to_json(out))").await?;
                println!("  in the block: {why}");
            }
            check!(T, rate >= planned * 0.95, "built {rate:.3}/s of {planned:.3} planned");
            let was = before.borrow().clone();
            for key in ["gears_per_s", "cable_crafts_per_s"] {
                // (Against nothing made before, "not starved" would say nothing.)
                check!(T, was[key].as_f64().unwrap_or(0.0) > 0.0, "{key} ran before: {was}");
                for (when, got) in [("while it was built", &during), ("after", &after)] {
                    check!(
                        T,
                        got[key].as_f64().unwrap_or(0.0) >= was[key].as_f64().unwrap_or(0.0) * 0.95,
                        "{key} dropped {when}: {got} from {was}"
                    );
                }
            }
            let told = goal(server, json!({"action": "status", "id": modj(server, "rcon.print(helpers.table_to_json({id = storage.goal}))").await?["id"]})).await?;
            println!("told: {}", told);
            check!(T, told["status"] == json!("COMPLETE") && told["verified"].is_string(), "the goal completes, verified: {told}");

            // A second engineer on the same bus, with more smelters by then: its block takes other ground.
            modj(server, "local s = game.surfaces[1] for k = 0, 39 do local m = s.create_entity{name = 'stone-furnace', position = {-40 + 2 * k, -46}, force = game.forces.player} m.insert{name = 'coal', count = 20} m.insert{name = 'iron-ore', count = 50} end rcon.print('{}')").await?;
            stoke(server, 0).await?;
            server.game(T).test_engineer(0, 7, Some("Second"), Some((20.0, 24.0))).await?;
            modj(server, "local rec = storage.engineers[7] local g = mod('block_goal').try(rec, 'logistic-science-pack', {x = 0, y = 3}) storage.other = g.id rcon.print('{}')").await?;
            let other = server
                .until("the second engineer's site", 300.0, async || {
                    let v = modj(server, "local g = mod('goals').get(7, storage.other) local a = mod('block_build').get(g.hung.block) local b = mod('block_build').get(storage.block) \
                        rcon.print(helpers.table_to_json({status = g.status, reason = g.reason, a = a.site and g.hung.boxes[1], b = mod('goals').get(storage.who, storage.goal).hung.boxes[1], left = a.left, mine = a.site and a.site.x0, theirs = b.site.x0}))").await?;
                    Ok((!v["a"].is_null() || v["status"] == json!("BLOCKED")).then_some(v))
                })
                .await?;
            println!("the second engineer: {other}");
            check!(T, other["status"] != json!("BLOCKED"), "there is room for a second block: {other}");
            {
                let edge = |v: &Value, k: &str, c: &str| v[k][c].as_f64().unwrap_or(0.0);
                let apart = edge(&other["a"], "left_top", "x") >= edge(&other["b"], "right_bottom", "x")
                    || edge(&other["a"], "right_bottom", "x") <= edge(&other["b"], "left_top", "x")
                    || edge(&other["a"], "left_top", "y") >= edge(&other["b"], "right_bottom", "y")
                    || edge(&other["a"], "right_bottom", "y") <= edge(&other["b"], "left_top", "y");
                check!(T, apart, "two blocks on one bus don't overlap: {other}");
                let between = (edge(&other["a"], "left_top", "x") - edge(&other["b"], "right_bottom", "x")).max(edge(&other["b"], "left_top", "x") - edge(&other["a"], "right_bottom", "x"));
                check!(T, between >= 2.0, "two free tiles between neighbours: {between} {other}");
            }
            modj(server, "local g = mod('goals').get(7, storage.other) g.status = 'CANCELLED' mod('goals').touch(g, 7) mod('block_build').cancel(g) rcon.print('{}')").await?;

            // Cancelled: the taps come out and the lines are whole again.
            goal(server, json!({"action": "cancel", "id": told["id"]})).await?;
            wait(server, "the taps out", |s| s["phase"] == json!("cancelled")).await?;
            let whole = modj(server, "local s = game.surfaces[1] local n = {} for y = 0, 1 do n[y + 1] = s.count_entities_filtered{type = 'transport-belt', area = {{-40, y + 0.2}, {60, y + 0.8}}} end \
                rcon.print(helpers.table_to_json({splitters = s.count_entities_filtered{type = 'splitter'}, undergrounds = s.count_entities_filtered{type = 'underground-belt'}, rows = n}))").await?;
            println!("after cancel: {whole}");
            check!(T, whole["splitters"] == json!(0) && whole["undergrounds"] == json!(0) && whole["rows"] == json!([100, 100]), "the lines are whole again: {whole}");
            // Asked again, and the iron line cut upstream once it is tapped: done all the same, saying what is short and what to add.
            stoke(server, 0).await?;
            let short = goal(server, json!({"item": "logistic-science-pack", "x": 0, "y": 3})).await?;
            remember(server, &short["id"]).await?;
            wait(server, "the second block's taps", |s| s["phase"] == json!("measure")).await?;
            stoke(server, 0).await?;
            modj(server, "local b = mod('block_build').get(storage.block) local x = b.site.taps.branches[1].splitter for _, l in ipairs(b.bus.lines) do if l.lanes.left == 'iron-plate' then \
                for _, e in ipairs(game.surfaces[1].find_entities_filtered{type = 'transport-belt', position = mod('bus_read').center(b.bus, x - 3, l.y)}) do e.destroy() end end end game.speed = 20 rcon.print('{}')").await?;
            let ended = server
                .until("the short block's goal", 400.0, async || {
                    let v = goal(server, json!({"action": "status", "id": short["id"]})).await?;
                    Ok((v["status"] != json!("ACTIVE")).then_some(v))
                })
                .await?;
            println!("short: {}", ended["reason"]);
            check!(T, ended["status"] == json!("COMPLETE") && ended["reason"].as_str().is_some_and(|w| w.contains("iron-plate gives") && !w.contains("copper-plate gives") && w.contains("to spare, the block needs") && w.contains("smelter block fills it")), "a short block says what to add: {ended}");
            check!(T, after["iron_at_end"].as_f64().unwrap_or(0.0) > 0.0, "iron still gets past: {after}");
            println!("Block build test passed.");
            Ok(())
        })
        .await
    })
    .await
}
