//! `goal status` at a place (docs/plans/improve.md, pass 1): what stands there, what it makes and what limits it, on the
//! owner's modpack (Krastorio 2): their red block, fed and starved; a furnace line; drills on a patch. Also what a
//! reading costs a tick (COSTMS) and how long the machines must be watched (SAMPLES). Needs the owner's mods and blueprint;
//! skipped without the blueprint.
use super::util::{Feed, modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

const T: &str = "improve";
const BLUEPRINT: &str = ".local/runs/references/owner-designs/2026-12-22-main-bus/red-science.bp";

const WORLD: &str = "local s = game.surfaces[1] s.peaceful_mode = true local f = game.forces.player f.research_all_technologies() \
    f.inserter_stack_size_bonus = 0 f.bulk_inserter_capacity_bonus = 0 f.belt_stack_size_bonus = 0 \
    s.request_to_generate_chunks({0, 0}, 5) s.force_generate_chunk_requests() \
    local t = {} for x = -70, 70 do for y = -70, 140 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
    for _, e in pairs(s.find_entities_filtered{area = {{-70, -70}, {70, 140}}}) do if e.type ~= 'character' then e.destroy() end end \
    s.create_global_electric_network() assert(s.create_entity{name = 'electric-energy-interface', position = {-60, -60}, force = f}) rcon.print('{}')";

/// Every line that starts or ends inside `storage.area` gets a loader: starts fed with `item_at(belt)`, ends emptied.
const PLUMB: &str = "local s = game.surfaces[1] local D = {[0] = {0, -1}, [4] = {1, 0}, [8] = {0, 1}, [12] = {-1, 0}} storage.feeds = {} local said = {} \
    for _, b in ipairs(s.find_entities_filtered{type = {'transport-belt', 'underground-belt'}, area = storage.area}) do \
      local d, p = D[b.direction], b.position local under = b.type == 'underground-belt' and b.belt_to_ground_type \
      local start = under ~= 'output' and #b.belt_neighbours.inputs == 0 local stop = under ~= 'input' and #b.belt_neighbours.outputs == 0 \
      local function make(t) t.force = 'player' return assert(s.create_entity(t), 'no room for ' .. t.name .. ' by ' .. serpent.line(p)) end \
      local function add(sign, kind) local l = make{name = 'loader-1x1', position = {p.x + sign * d[1], p.y + sign * d[2]}, direction = b.direction, type = kind} \
        local c = make{name = 'infinity-chest', position = {p.x + 2 * sign * d[1], p.y + 2 * sign * d[2]}} return c, l end \
      if start then local item = ITEM if item then local c, l = add(-1, 'output') c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) \
        storage.feeds[item] = {chest = c, loader = l, belt = b} said[#said + 1] = item .. ' at ' .. serpent.line(p) end end \
      if stop then local c = add(1, 'input') c.remove_unfiltered_items = true said[#said + 1] = 'sink after ' .. serpent.line(p) end end \
    rcon.print(helpers.table_to_json(said))";

/// The owner's two bus lines come in at its head (iron into the splitter, copper through the underground under the pack
/// belt); the packs are taken off the end of their belt.
const RED_LINES: &str = "local s = game.surfaces[1] local function make(t) t.force = 'player' return assert(s.create_entity(t), t.name .. ' ' .. serpent.line(t.position)) end \
    storage.feeds = {} local function feed(item, x, y) local c = make{name = 'infinity-chest', position = {x, y}} c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) \
      storage.feeds[item] = {chest = c, loader = make{name = 'loader-1x1', position = {x + 1, y}, direction = 4, type = 'output'}} end \
    feed('iron-plate', -9.5, -14.5) make{name = 'underground-belt', position = {-8.5, -13.5}, direction = 4, type = 'input'} feed('copper-plate', -10.5, -13.5) \
    make{name = 'loader-1x1', position = {-7.5, 18.5}, direction = 8, type = 'input'} make{name = 'infinity-chest', position = {-7.5, 19.5}}.remove_unfiltered_items = true rcon.print('{}')";

async fn run_for(server: &Server, ticks: u64) -> R<()> {
    let from: u64 = modl(server, "rcon.print(game.tick)")
        .await?
        .trim()
        .parse()
        .unwrap_or(0);
    server
        .until("the game to run on", 300.0, async || {
            let now: u64 = modl(server, "rcon.print(game.tick)")
                .await?
                .trim()
                .parse()
                .unwrap_or(0);
            Ok((now >= from + ticks).then_some(()))
        })
        .await
}

/// `goal status` at x, y, asked until it has watched long enough.
async fn reading(server: &Server, feed: &Feed, x: f64, y: f64) -> R<String> {
    modj(server, "storage.readings = nil rcon.print('{}')").await?;
    let lines = server
        .until("the reading", 200.0, async || {
            let r = feed
                .game
                .tool("goal", json!({"action": "status", "x": x, "y": y}))
                .await?;
            check!(T, r.ok, "goal status at {x}, {y}: {}", r.error);
            Ok(r.result["reading"].as_array().map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n  ")
            }))
        })
        .await?;
    Ok(lines)
}

/// The mod's own work for one reading, tick by tick, the watching left out.
async fn measure_cost(server: &Server, label: &str, x: f64, y: f64) -> R<()> {
    let said = modl(server, &format!("local J = mod('group_judge') local _, rec = next(storage.engineers) local w = J.WINDOW J.WINDOW = 0 storage.readings = nil J.ask(rec, {x}, {y}) \
        local out, worst, n = {{''}}, {{}}, 0 local r = storage.readings[rec.id] \
        while not r.done and n < 1000 do n = n + 1 local stage = r.stage local p = helpers.create_profiler() J.tick() p.stop() \
          if n % 8 == 1 then out[#out + 1] = {{''}} end local g = out[#out] if #out < 20 then g[#g + 1] = ';' .. stage .. '=' g[#g + 1] = p end end \
        J.WINDOW = w storage.readings = nil log{{'', '#IMP {label};', out}} rcon.print(n)")).await?;
    let mark = format!(": #IMP {label};");
    let line = server
        .until("the timing line", 10.0, async || {
            Ok(server
                .log()
                .lines()
                .rev()
                .find_map(|l| Some(l[l.rfind(&mark)? + mark.len()..].to_string())))
        })
        .await?;
    let mut worst: Vec<(String, f64)> = vec![];
    for item in line.split(';') {
        let Some((stage, value)) = item.split_once("=Duration: ") else {
            continue;
        };
        let ms: f64 = value
            .trim()
            .trim_end_matches("ms")
            .parse()
            .unwrap_or(f64::NAN);
        match worst.iter_mut().find(|(s, _)| s == stage) {
            Some(w) => w.1 = w.1.max(ms),
            None => worst.push((stage.to_string(), ms)),
        }
    }
    println!(
        "COSTMS {label}: {} steps, worst by stage {worst:?}",
        said.trim()
    );
    Ok(())
}

async fn body(server: &Server, text: &str) -> R<()> {
    let mut feed = Feed::new(server.game("improve-test"));
    server.lua("rcon.print(1)").await?;
    modj(server, WORLD).await?;
    feed.game
        .test_spawn(Some((-50.0, -50.0)), None, None)
        .await?;
    feed.poll().await?;

    // The owner's red block, its two lines fed and its packs taken away.
    modj(server, &format!(
        "local s = game.surfaces[1] local inv = game.create_inventory(1) inv[1].set_stack{{name = 'blueprint'}} inv[1].import_stack('{}') \
         for _, g in ipairs(inv[1].build_blueprint{{surface = s, force = game.forces.player, position = {{0, 0}}, build_mode = defines.build_mode.forced, skip_fog_of_war = true}}) do \
           local p = g.position storage.area = storage.area or {{{{p.x, p.y}}, {{p.x, p.y}}}} local a = storage.area \
           a[1][1], a[1][2], a[2][1], a[2][2] = math.min(a[1][1], p.x), math.min(a[1][2], p.y), math.max(a[2][1], p.x), math.max(a[2][2], p.y) g.revive() end \
         inv.destroy() \
         for _, e in ipairs(s.find_entities_filtered{{type = 'underground-belt', area = storage.area}}) do if e.belt_to_ground_type == 'input' and not e.underground_belt_neighbour then e.destroy() end end \
         rcon.print('{{}}')",
        text.trim()
    )).await?;
    modj(server, RED_LINES).await?;
    let card = modj(server, "local s = game.surfaces[1] local o for _, m in ipairs(s.find_entities_filtered{type = 'assembling-machine', area = storage.area}) do if m.get_recipe().name == 'kr-blank-tech-card' then o = m.position end end rcon.print(helpers.table_to_json(o))").await?;
    let (cx, cy) = (
        card["x"].as_f64().unwrap_or(0.0),
        card["y"].as_f64().unwrap_or(0.0),
    );
    modl(server, "game.speed = 20 rcon.print(1)").await?;
    run_for(server, 60 * 240).await?;
    let red = reading(server, &feed, cx, cy).await?;
    println!("ANSWER red:\n  {red}");
    measure_cost(server, "red", cx, cy).await?;
    if crate::case::selector("DBG").is_some() {
        for window in [1800, 3600, 7200] {
            modl(
                server,
                &format!("mod('group_judge').WINDOW = {window} rcon.print(1)"),
            )
            .await?;
            println!(
                "DBG {window} {}",
                reading(server, &feed, cx, cy).await?.replace('\n', " | ")
            );
        }
    }
    check!(
        T,
        red.contains("kr-blank-tech-card out of its machine")
            && red.contains("0.83/s")
            && red.contains("1.25/s")
            && red.contains("fast-inserter"),
        "the card inserter, and what a fast one gives: {red}"
    );

    // How long the watching has to be.
    for window in [300, 600, 1200, 1800] {
        modl(
            server,
            &format!("mod('group_judge').WINDOW = {window} rcon.print(1)"),
        )
        .await?;
        let mut said = vec![];
        for _ in 0..6 {
            let line = reading(server, &feed, cx, cy).await?;
            let made = line
                .split("making ")
                .nth(1)
                .and_then(|s| s.split("/s").next())
                .unwrap_or("?")
                .to_string();
            let held = if line.contains("Held back by the inserter") {
                ""
            } else {
                " OTHER"
            };
            said.push(format!("{made}{held}"));
            run_for(server, 137).await?;
        }
        println!(
            "SAMPLES window {window} ticks ({} looks): {said:?}",
            window / 30
        );
    }
    modl(server, "mod('group_judge').WINDOW = 1800 rcon.print(1)").await?;

    // Starved: nothing comes on the iron line any more.
    modj(server, "local s = game.surfaces[1] storage.feeds['iron-plate'].loader.destroy() \
        for _, e in ipairs(s.find_entities_filtered{type = {'transport-belt', 'underground-belt', 'splitter'}, area = storage.area}) do for l = 1, e.get_max_transport_line_index() do e.get_transport_line(l).clear() end end rcon.print('{}')").await?;
    run_for(server, 60 * 240).await?;
    let starved = reading(server, &feed, cx, cy).await?;
    println!("ANSWER starved:\n  {starved}");
    check!(
        T,
        starved.contains("Held back from outside: iron-plate comes in at"),
        "the limit is outside: {starved}"
    );

    // A furnace line: an ore belt, twelve furnaces, a plate belt.
    modj(server, "local s = game.surfaces[1] local f = game.forces.player for _, e in pairs(s.find_entities_filtered{area = storage.area}) do if e.type ~= 'character' then e.destroy() end end \
        local function make(t) t.force = f return assert(s.create_entity(t), t.name .. ' ' .. serpent.line(t.position)) end \
        for x = -20, 27 do make{name = 'transport-belt', position = {x + 0.5, 0.5}, direction = 4} make{name = 'transport-belt', position = {x + 0.5, 5.5}, direction = 4} end \
        for k = 0, 11 do local x = -18 + 3 * k local m = make{name = 'stone-furnace', position = {x + 1, 3}} if m.type == 'assembling-machine' then m.set_recipe('iron-plate') end \
          m.get_fuel_inventory().insert{name = 'coal', count = 50} make{name = 'inserter', position = {x + 0.5, 1.5}, direction = 0} make{name = 'inserter', position = {x + 0.5, 4.5}, direction = 0} end \
        for x = -20, 24, 7 do make{name = 'small-electric-pole', position = {x + 0.5, -0.5}} make{name = 'small-electric-pole', position = {x + 0.5, 6.5}} end \
        storage.area = {{-20, 0}, {28, 6}} rcon.print('{}')").await?;
    let plumbed = modj(
        server,
        &PLUMB.replace("ITEM", "p.y < 1 and 'iron-ore' or nil"),
    )
    .await?;
    println!("furnace line: {plumbed}");
    run_for(server, 60 * 90).await?;
    let furnaces = reading(server, &feed, -17.0, 3.0).await?;
    println!("ANSWER furnaces:\n  {furnaces}");
    measure_cost(server, "furnaces", -17.0, 3.0).await?;
    check!(
        T,
        furnaces.contains("iron-plate (12 stone-furnace)")
            && furnaces.contains("Held back by the iron-plate machines")
            && furnaces.contains("steel-furnace"),
        "the furnaces, and steel ones: {furnaces}"
    );

    // Drills on both sides of a belt.
    modj(server, "local s = game.surfaces[1] local f = game.forces.player for _, e in pairs(s.find_entities_filtered{area = {{-70, -10}, {70, 20}}}) do if e.type ~= 'character' then e.destroy() end end \
        local function make(t) t.force = t.force or f return assert(s.create_entity(t), t.name .. ' ' .. serpent.line(t.position)) end \
        for x = -20, 9 do for y = 30, 37 do make{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000, force = 'neutral'} end end \
        for x = -16, 7 do make{name = 'transport-belt', position = {x + 0.5, 33.5}, direction = 4} end \
        for k = 0, 3 do local x = -16 + 5 * k make{name = 'electric-mining-drill', position = {x + 1.5, 31.5}, direction = 8} make{name = 'electric-mining-drill', position = {x + 1.5, 35.5}, direction = 0} end \
        storage.area = {{-16, 33}, {8, 34}} rcon.print('{}')").await?;
    modj(server, &PLUMB.replace("ITEM", "nil")).await?;
    run_for(server, 60 * 60).await?;
    let drills = reading(server, &feed, -14.5, 31.5).await?;
    println!("ANSWER drills:\n  {drills}");
    measure_cost(server, "drills", -14.5, 31.5).await?;
    check!(
        T,
        drills.starts_with("8 drills on iron-ore: mining about ")
            && drills.contains("Held back only by the drills themselves"),
        "the drills: {drills}"
    );

    let r = feed
        .game
        .tool("goal", json!({"action": "status", "x": 60.0, "y": 100.0}))
        .await?;
    check!(T, r.ok, "{}", r.error);
    println!("Improve test passed.");
    Ok(())
}

pub async fn run() -> R<()> {
    let text = std::fs::read_to_string(root().join(BLUEPRINT))
        .or_else(|_| std::fs::read_to_string(root().join("../..").join(BLUEPRINT)));
    let Ok(text) = text else {
        crate::case::skip("improve", "the owner's blueprint isn't here");
        return Ok(());
    };
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::IMPROVE);
        o.mods = [
            "Krastorio2",
            "Krastorio2Assets",
            "Krastorio2MenuSimulations",
            "flib",
        ]
        .map(String::from)
        .to_vec();
        s.server(o, async |server: &Server| body(server, &text).await)
            .await
    })
    .await
}
