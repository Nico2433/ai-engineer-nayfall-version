//! Blocks hung from buses of other shapes and on every side (production/bus_read.lua, bus_taps.lua, block_site.lua): red
//! science on both sides of an eastbound and of a northbound bus, from buses with two free tiles between
//! lines, groups of four, and one bus with both. Each is a world of its own: lines fed by loaders, plates counted from
//! furnaces far to one side, one engineer who builds the block by hand. Measured: the science that reaches the chests, the
//! side it stands on, and every line still carrying to its end.
use super::block_build::{ITEMS, goal, remember, wait};
use super::block_world::{drawing, spec_lua};
use super::util::{list, modj};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

const T: &str = "block-bus";
/// The app name block_build.rs's `goal` calls as: the engineer must be paired with it.
const APP: &str = "block-build";

pub(super) struct Case {
    name: &'static str,
    goal: &'static str,
    /// Where the bus runs: 0 north, 1 east.
    dir: u8,
    /// The side of it the mark is on: 1 right of the flow, -1 left.
    side: i64,
    /// (row across the flow, item) of each line.
    lines: &'static [(i64, &'static str)],
}

pub(super) const PLATES: &[(i64, &str)] = &[(0, "iron-plate"), (1, "copper-plate")];
const GREEN: &str = "logistic-science-pack";
pub(super) const RED: &str = "automation-science-pack";

const fn side_of(name: &'static str, dir: u8, side: i64) -> Case {
    Case {
        name,
        goal: GREEN,
        dir,
        side,
        lines: PLATES,
    }
}

pub(super) const CASES: [Case; 9] = [
    side_of("green south of an eastbound bus", 1, 1),
    side_of("green north of an eastbound bus", 1, -1),
    side_of("green east of a northbound bus", 0, 1),
    side_of("green west of a northbound bus", 0, -1),
    Case {
        name: "vanilla red, two touching lines",
        goal: RED,
        dir: 1,
        side: 1,
        lines: PLATES,
    },
    Case {
        name: "vanilla red, two free tiles between lines",
        goal: RED,
        dir: 1,
        side: 1,
        lines: &[(0, "copper-plate"), (3, "iron-plate")],
    },
    Case {
        name: "green, two free tiles between lines",
        goal: GREEN,
        dir: 1,
        side: 1,
        lines: &[(0, "iron-plate"), (3, "copper-plate"), (6, "steel-plate")],
    },
    Case {
        name: "green, two groups of four, both plates inner lines",
        goal: GREEN,
        dir: 1,
        side: 1,
        lines: &[
            (0, "steel-plate"),
            (1, "iron-plate"),
            (2, "stone-brick"),
            (3, "plastic-bar"),
            (6, "iron-stick"),
            (7, "copper-plate"),
            (8, "coal"),
            (9, "stone"),
        ],
    },
    Case {
        name: "green, a group of four, a single line and a touching pair",
        goal: GREEN,
        dir: 1,
        side: 1,
        lines: &[
            (0, "steel-plate"),
            (1, "stone-brick"),
            (2, "iron-plate"),
            (3, "plastic-bar"),
            (6, "coal"),
            (9, "copper-plate"),
            (10, "stone"),
        ],
    },
];

/// Lua: `W(i, j)` is the map point (i along the flow, j across it) of the case's bus.
fn frame_lua(case: &Case) -> String {
    format!(
        "local frame = mod('frame') local m = frame.make({}) local function W(i, j) return frame.at(m, {{x = 0, y = 0}}, i, j) end ",
        case.dir
    )
}

/// The mark: three tiles beyond the outer line on the case's side.
fn mark(case: &Case) -> (f64, f64) {
    let row = if case.side == 1 {
        case.lines[case.lines.len() - 1].0 + 3
    } else {
        case.lines[0].0 - 3
    };
    spot(case, 0.5, row as f64 + 0.5)
}

/// `frame_lua`'s `W`, here.
fn spot(case: &Case, i: f64, j: f64) -> (f64, f64) {
    if case.dir == 1 { (i, j) } else { (j, -i) }
}

pub(super) fn world(case: &Case) -> String {
    let lines: Vec<String> = case
        .lines
        .iter()
        .map(|(y, item)| format!("{{{y}, '{item}'}}"))
        .collect();
    format!(
        "{frame}local s = game.surfaces[1] local f = game.forces.player s.peaceful_mode = true \
        s.request_to_generate_chunks({{0, 0}}, 5) s.force_generate_chunk_requests() \
        for _, e in pairs(s.find_entities_filtered{{area = {{{{-100, -100}}, {{100, 100}}}}}}) do if e.type ~= 'character' then e.destroy() end end \
        local t = {{}} for x = -100, 100 do for y = -100, 100 do t[#t + 1] = {{name = 'grass-1', position = {{x, y}}}} end end s.set_tiles(t) \
        for _, n in ipairs({{'steam-power', 'automation', 'electronics', 'logistics', 'automation-science-pack', 'logistic-science-pack'}}) do if f.technologies[n] then f.technologies[n].researched = true end end \
        local function make(name, i, j, extra) local t = {{name = name, position = W(i, j), force = f}} for k, v in pairs(extra or {{}}) do t[k] = v end \
          return assert(s.create_entity(t), 'not placed: ' .. name .. ' at ' .. serpent.line(t.position)) end \
        storage.lines = {{{lines}}} \
        for _, l in ipairs(storage.lines) do local y = l[1] + 0.5 \
          local c = make('infinity-chest', -41.5, y) c.set_infinity_container_filter(1, {{name = l[2], count = 100, mode = 'at-least', index = 1}}) \
          make('loader-1x1', -40.5, y, {{direction = {dir} * 4, type = 'output'}}) \
          for x = -40, 59 do make('transport-belt', x + 0.5, y, {{direction = {dir} * 4}}) end \
        end \
        for _, row in pairs({{{{'iron-ore', -76}}, {{'copper-ore', -70}}}}) do for k = 0, 39 do \
          local m = make('stone-furnace', -39 + 2 * k, row[2]) m.insert{{name = 'coal', count = 20}} m.insert{{name = row[1], count = 50}} end end \
        make('electric-energy-interface', -12, {power}) make('small-electric-pole', -10.5, {power} + 0.5) \
        settings.global['ai-engineer-use-force-production'] = {{value = true}} rcon.print('{{}}')",
        frame = frame_lua(case),
        dir = case.dir,
        power = 16 * case.side,
        lines = lines.join(", ")
    )
}

/// The science in the block's chests and the tick.
fn packs(case: &Case) -> String {
    format!(
        "local n = 0 for _, c in ipairs(game.surfaces[1].find_entities_filtered{{name = 'wooden-chest'}}) do n = n + c.get_item_count('{}') end rcon.print(helpers.table_to_json({{n = n, tick = game.tick}}))",
        case.goal
    )
}

/// Each line's items on its last tile, by what it carries.
fn ends(case: &Case) -> String {
    format!(
        "{}local out = {{}} for _, l in ipairs(storage.lines) do local p = W(59.5, l[1] + 0.5) local e = game.surfaces[1].find_entity('transport-belt', p) local n = 0 \
        if e then for k = 1, 2 do n = n + e.get_transport_line(k).get_item_count(l[2]) end end out[#out + 1] = {{item = l[2], n = n}} end rcon.print(helpers.table_to_json(out))",
        frame_lua(case)
    )
}

async fn later(server: &Server, ticks: i64) -> R<()> {
    let tick = "rcon.print(helpers.table_to_json({tick = game.tick}))";
    let until = modj(server, tick).await?["tick"].as_i64().unwrap_or(0) + ticks;
    server
        .until("the game to run on", 300.0, async || {
            let now = modj(server, tick).await?["tick"].as_i64().unwrap_or(0);
            Ok((now >= until).then_some(()))
        })
        .await
}

async fn built(server: &Server, case: &Case) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some(spot(case, -4.0, 24.0 * case.side as f64)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    // (The plates have to reach the mark before the bus says what it carries.)
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    let short = |s: &Value| {
        s["waiting"]
            .as_str()
            .is_some_and(|w| w.starts_with("the taps need"))
    };
    let at = wait(server, "the block measured", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done") || short(s)
    })
    .await?;
    // Taps past other lines take more underground belts than it has: it waits for them, however long, and goes on with them.
    if short(&at) {
        later(server, 3600).await?;
        modj(server, "storage.engineers[storage.who].entity.insert{name = 'underground-belt', count = 40} rcon.print('{}')").await?;
        wait(server, "the taps in", |s| {
            s["phase"] == json!("measure") || s["phase"] == json!("done")
        })
        .await?;
    }
    let ended = server
        .until("the goal to end", 400.0, async || {
            let v = goal(server, json!({"action": "status", "id": added["id"]})).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await?;
    println!("  told: {}", ended["reason"]);
    check!(
        T,
        ended["status"] == json!("COMPLETE"),
        "{}: {ended}",
        case.name
    );
    let of = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    let block = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({rate = b.block.rate, side = b.site.side}))").await?;
    check!(
        T,
        block["side"].as_i64() == Some(case.side),
        "{}: on the marked side: {block}",
        case.name
    );
    let planned = of(&block, "rate");
    let a = modj(server, &packs(case)).await?;
    later(server, 7200).await?;
    let b = modj(server, &packs(case)).await?;
    let rate = (of(&b, "n") - of(&a, "n")) * 60.0 / (of(&b, "tick") - of(&a, "tick"));
    println!("  built: {rate:.3}/s of {planned:.3}/s planned");
    check!(
        T,
        planned > 0.0 && rate >= planned * 0.95,
        "{}: {rate:.3}/s of {planned:.3}",
        case.name
    );
    let got = modj(server, &ends(case)).await?;
    check!(
        T,
        got.as_array()
            .is_some_and(|l| l.len() == case.lines.len()
                && l.iter().all(|x| x["n"].as_i64().unwrap_or(0) > 0)),
        "{}: every line still carries to its end: {got}",
        case.name
    );
    Ok(())
}

/// The block stands and the pack holds nothing its taps are made of: it goes and gets them (here from its own chest), and says so.
async fn bare(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "local rec = storage.engineers[storage.who] local s = game.surfaces[1] \
        for _, n in ipairs{'splitter', 'underground-belt'} do rec.entity.remove_item{name = n, count = 100} end \
        local c = s.create_entity{name = 'wooden-chest', position = {-8.5, 40.5}, force = game.forces.player} \
        c.insert{name = 'electronic-circuit', count = 60} c.insert{name = 'iron-plate', count = 200} \
        rec.built = rec.built or {} rec.built[c.unit_number] = c rcon.print('{}')").await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    let at = wait(server, "the taps' parts asked for", |s| {
        s["waiting"]
            .as_str()
            .is_some_and(|w| w.contains("splitter"))
            || s["phase"] == json!("measure")
    })
    .await?;
    let said = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    println!("  waiting: {}, said: {said}", at["waiting"]);
    check!(
        T,
        said.to_string().contains("to connect it to the bus"),
        "the goal says what it is getting: {said}"
    );
    wait(server, "the taps in", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    Ok(())
}

/// Waits for the site search of goal `id` to end: the block's state and the goal's.
async fn sited(server: &Server, id: &Value) -> R<Value> {
    remember(server, id).await?;
    server
        .until("the site, or the refusal", 300.0, async || {
            let v = modj(server, "local b = mod('block_build').get(storage.block) local g = mod('goals').get(storage.who, storage.goal) \
                rcon.print(helpers.table_to_json({side = b.site and b.site.side, status = g.status, reason = g.reason}))").await?;
            Ok((!v["side"].is_null() || v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await
}

/// South of the bus walled off: a mark there is refused saying there is room north; a mark on the bus goes north.
async fn walled(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    modj(server, "for x = -60, 90 do game.surfaces[1].create_entity{name = 'stone-wall', position = {x + 0.5, 12.5}, force = game.forces.player} end rcon.print('{}')").await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, -24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let told = sited(server, &added["id"]).await?;
    println!("  marked south: {}", told["reason"]);
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("BLOCKED")
            && why.contains("south of the bus (the side you marked)")
            && why.contains("There is room north of the bus"),
        "the marked side is kept: {told}"
    );
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    let added = goal(server, json!({"item": case.goal, "x": 0.5, "y": 0.5})).await?;
    let got = sited(server, &added["id"]).await?;
    println!("  marked on the bus: {got}");
    check!(
        T,
        got["side"] == json!(-1),
        "with no side asked, the side with room: {got}"
    );
    Ok(())
}

/// The only free ground beside the bus on the marked side is the room the engineer's own steam plant grows into: no block
/// goes there, and it says where there is room.
async fn plant_room(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, -24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    // (All of the south side, as far as the search goes.)
    modj(server, "local s = mod('autopilot_core').state(storage.engineers[storage.who]) \
        s.plant = {surface = 'nauvis', room = {left_top = {x = -90, y = 4}, right_bottom = {x = 99, y = 60}}} rcon.print('{}')").await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let told = sited(server, &added["id"]).await?;
    println!("  marked on the plant's room: {told}");
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("BLOCKED")
            && why.contains("ground another plan or goal holds")
            && why.contains("There is room north of the bus"),
        "the plant's room is kept: {told}"
    );
    // The bus taken for one the engineer planned itself (the ground it holds reaches from 4 tiles above its first line
    // to 37 below): the block hangs beside it all the same.
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    modj(server, "local s = mod('autopilot_core').state(storage.engineers[storage.who]) s.plant = nil \
        s.ore_plan = {surface = 'nauvis', frame = {m = mod('frame').make(1), x0 = -30, y0 = 0, X = 20}} rcon.print('{}')").await?;
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let got = sited(server, &added["id"]).await?;
    println!("  beside its own planned bus: {got}");
    check!(
        T,
        got["side"] == json!(1),
        "its own bus's ground isn't kept from the block: {got}"
    );
    Ok(())
}

/// What the reader makes of the shapes a belt walk would follow and a straight reading may not: a splitter across two
/// lines, a line that jogs a tile, a linked-belt pair in a line (a loader as source is every case's).
async fn shapes(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    let read = "local s = game.surfaces[1] local f = game.forces.player local R = mod('bus_read') local b, why = R.read(s, f, {x = 0.5, y = 0.5}) \
        local out = {why = why, lines = {}} if b then out.said = R.describe(b) for _, l in ipairs(b.lines) do out.lines[#out.lines + 1] = {from = l.from + b.o.x, to = l.to + b.o.x, row = l.y + b.o.y} end end rcon.print(helpers.table_to_json(out))";
    let build = "local s = game.surfaces[1] local f = game.forces.player local function make(name, x, y, dir) return assert(s.create_entity{name = name, position = {x, y}, direction = dir or defines.direction.east, force = f}, name) end \
        local function take(x, y) for _, e in ipairs(s.find_entities_filtered{type = 'transport-belt', position = {x, y}}) do e.destroy() end end \
        local y0, y1 = 0.5, 1.5 ";
    for (what, lua) in [
        ("plain", ""),
        (
            "a splitter balancing two lines of one item",
            "for _, c in ipairs(s.find_entities_filtered{name = 'infinity-chest'}) do c.set_infinity_container_filter(1, {name = 'iron-plate', count = 100, mode = 'at-least', index = 1}) c.get_inventory(defines.inventory.chest).clear() end for _, e in ipairs(s.find_entities_filtered{type = 'transport-belt'}) do for k = 1, 2 do e.get_transport_line(k).clear() end end take(10.5, y0) take(10.5, y1) make('splitter', 10.5, 1)",
        ),
        (
            "a line that jogs a tile",
            "for x = 20, 59 do take(x + 0.5, 1.5) make('transport-belt', x + 0.5, 2.5) end take(19.5, 1.5) make('transport-belt', 19.5, 1.5, defines.direction.south) make('transport-belt', 19.5, 2.5)",
        ),
        (
            "a linked pair in a line",
            "for x = 10, 14 do take(x + 0.5, y0) end local a, z = make('linked-belt', 10.5, y0), make('linked-belt', 14.5, y0) a.linked_belt_type = 'input' z.linked_belt_type = 'output' a.connect_linked_belts(z)",
        ),
    ] {
        modj(server, "for _, e in ipairs(game.surfaces[1].find_entities_filtered{area = {{-42, -2}, {60, 8}}}) do if e.type ~= 'character' then e.destroy() end end rcon.print('{}')").await?;
        // Two touching lines of plates.
        modj(server, "local s = game.surfaces[1] local f = game.forces.player for y, item in pairs({[0] = 'iron-plate', [1] = 'copper-plate'}) do \
            local c = s.create_entity{name = 'infinity-chest', position = {-41.5, y + 0.5}, force = f} c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) \
            s.create_entity{name = 'loader-1x1', position = {-40.5, y + 0.5}, direction = defines.direction.east, type = 'output', force = f} \
            for x = -40, 59 do s.create_entity{name = 'transport-belt', position = {x + 0.5, y + 0.5}, direction = defines.direction.east, force = f} end end rcon.print('{}')").await?;
        modj(server, &format!("{build}{lua} rcon.print('{{}}')")).await?;
        later(server, 3600).await?;
        let got = modj(server, read).await?;
        println!("  {what}: {got}");
        // (Where each line is read to: a jog and a linked pair end it, as the plan says.)
        let ends: Vec<i64> = got["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["to"].as_i64())
            .collect();
        let want: &[i64] = match what {
            "a line that jogs a tile" => &[59, 18],
            "a linked pair in a line" => &[9, 59],
            _ => &[59, 59],
        };
        check!(T, ends == want, "{what}: {got}");
    }
    Ok(())
}

/// No place named: the only bus near home is used and said; with two it asks which, naming them; with none, the usual way.
async fn unnamed(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let ask = json!({"item": case.goal});
    let added = goal(server, ask.clone()).await?;
    let got = sited(server, &added["id"]).await?;
    let trace = modj(
        server,
        "rcon.print(helpers.table_to_json(mod('goals').get(storage.who, storage.goal).trace))",
    )
    .await?;
    println!("  one bus: {got} {trace}");
    check!(
        T,
        !got["side"].is_null() && trace.to_string().contains("the only main bus near home"),
        "the one bus is used, and said: {got} {trace}"
    );
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    // A second bus, north of home.
    modj(server, "local s = game.surfaces[1] local f = game.forces.player for y, item in pairs({[-40] = 'iron-plate', [-39] = 'copper-plate'}) do \
        local c = s.create_entity{name = 'infinity-chest', position = {-41.5, y + 0.5}, force = f} c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) \
        s.create_entity{name = 'loader-1x1', position = {-40.5, y + 0.5}, direction = defines.direction.east, type = 'output', force = f} \
        for x = -40, 59 do s.create_entity{name = 'transport-belt', position = {x + 0.5, y + 0.5}, direction = defines.direction.east, force = f} end end rcon.print('{}')").await?;
    later(server, 3600).await?;
    let added = goal(server, ask.clone()).await?;
    let got = sited(server, &added["id"]).await?;
    println!("  two buses: {}", got["reason"]);
    let why = got["reason"].as_str().unwrap_or("");
    check!(
        T,
        got["status"] == json!("BLOCKED")
            && why.contains("2 main buses")
            && why.contains(",-40)")
            && why.contains(",0)"),
        "with two it asks which: {got}"
    );
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    // No bus: the belts left are one alone.
    modj(server, "for _, e in ipairs(game.surfaces[1].find_entities_filtered{type = 'transport-belt'}) do local y = math.floor(e.position.y) if y ~= 0 then e.destroy() end end rcon.print('{}')").await?;
    let added = goal(server, ask).await?;
    println!(
        "  no bus: {} {}",
        added["not_from_the_bus"], added["status"]
    );
    let told = added["not_from_the_bus"].as_str().unwrap_or("").to_string()
        + &modj(server, &format!("local g = mod('goals').get(storage.who, {}) rcon.print(helpers.table_to_json(g.trace))", added["id"])).await?.to_string();
    let told = if told.contains("no main bus") {
        told
    } else {
        later(server, 600).await?;
        goal(server, json!({"action": "status", "id": added["id"]}))
            .await?
            .to_string()
    };
    check!(
        T,
        told.contains("no main bus") || told.contains("not hung"),
        "with none it says so: {told}"
    );
    Ok(())
}

/// The copper line's feed cut and its belts emptied, or set going again.
const CUT: &str = "for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'infinity-chest'}) do local f = c.get_infinity_container_filter(1) \
    if f and f.name == 'copper-plate' then storage.feed = c c.set_infinity_container_filter(1, nil) c.get_inventory(defines.inventory.chest).clear() end end \
    for _, b in ipairs(game.surfaces[1].find_entities_filtered{area = {{-41, 1}, {60, 2}}, type = {'transport-belt', 'loader-1x1'}}) do for i = 1, b.get_max_transport_line_index() do b.get_transport_line(i).clear() end end \
    local u = mod('util') local emit = u.emit storage.seen = {} u.emit = function(id, kind, data) storage.seen[#storage.seen + 1] = kind .. ' ' .. tostring(data and data.goal) return emit(id, kind, data) end rcon.print('{}')";

/// A bus with its copper line empty, so that nobody can tell it is the copper one.
async fn starved(server: &Server, named: bool) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, CUT).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let events = "rcon.print(helpers.table_to_json({seen = table.concat(storage.seen, ', '), machines = game.surfaces[1].count_entities_filtered{type = 'assembling-machine'}, ghosts = game.surfaces[1].count_entities_filtered{type = 'entity-ghost'}}))";
    if !named {
        let added = goal(server, json!({"item": case.goal})).await?;
        let id = added["id"].clone();
        let v = server
            .until("the usual way", 200.0, async || {
                let v = modj(server, &format!("local g = mod('goals').get(storage.who, {id}) rcon.print(helpers.table_to_json({{hung = g.hung ~= nil, status = g.status, trace = table.concat(g.trace, '; ')}}))")).await?;
                Ok((v["hung"] != json!(true)).then_some(v))
            })
            .await?;
        let seen = modj(server, events).await?;
        println!("  no place named: {} {}", v["status"], v["trace"]);
        check!(
            T,
            v["status"] == json!("ACTIVE")
                && !seen["seen"].as_str().unwrap_or("").contains("goal_blocked"),
            "built the usual way, not said to be blocked: {v} {seen}"
        );
        check!(
            T,
            v["trace"]
                .to_string()
                .contains("takes copper-plate (for copper-cable)"),
            "it names the plate, not the ore: {v}"
        );
        let again = goal(server, json!({"item": case.goal})).await?;
        check!(
            T,
            again["already_planned"] == json!(true)
                && again["from_the_bus"]
                    .as_str()
                    .is_some_and(|w| w.contains("ping it")),
            "asked again with no place: the bus is mentioned: {again}"
        );
        return Ok(());
    }
    let (x, y) = mark(case);
    let ask = json!({"item": case.goal, "x": x, "y": y});
    for again in [ask, json!({"item": case.goal})] {
        let added = goal(server, again).await?;
        let told = sited(server, &added["id"]).await?;
        let why = told["reason"].as_str().unwrap_or("").to_string();
        println!("  pointed: {why}");
        check!(
            T,
            told["status"] == json!("BLOCKED")
                && why.starts_with("NOT_ON_BUS: ")
                && why.contains("takes copper-plate (for copper-cable)")
                && why.contains("The line at y=1.5 has nothing on it"),
            "blocked, saying what is missing: {told}"
        );
        let seen = modj(server, events).await?;
        check!(
            T,
            seen["machines"] == json!(0)
                && seen["ghosts"] == json!(0)
                && seen["seen"].as_str().unwrap_or("").contains("goal_blocked"),
            "nothing built, and reported: {seen}"
        );
    }
    modj(server, "storage.feed.set_infinity_container_filter(1, {name = 'copper-plate', count = 100, mode = 'at-least', index = 1}) rcon.print('{}')").await?;
    later(server, 3600).await?;
    let id = modj(
        server,
        "rcon.print(helpers.table_to_json({id = storage.goal}))",
    )
    .await?["id"]
        .clone();
    goal(server, json!({"action": "resume", "id": id})).await?;
    let ended = server
        .until("the goal to end", 500.0, async || {
            let v = goal(server, json!({"action": "status", "id": id})).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await?;
    println!("  the copper back, resumed: {}", ended["reason"]);
    check!(
        T,
        ended["status"] == json!("COMPLETE"),
        "resumed and built: {ended}"
    );
    Ok(())
}

/// The same rule in the planner alone: what takes items straight off the bus, with and without a head.
async fn planned(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    let can = "function(n) return n == 'inserter' or n == 'long-handed-inserter' or n == 'fast-inserter' end";
    for (what, bus) in [
        (RED, &["iron-plate", "copper-plate"][..]),
        ("iron-gear-wheel", &["iron-plate"][..]),
        ("copper-cable", &["copper-plate"][..]),
        ("pipe", &["iron-plate"][..]),
        (GREEN, &["iron-plate", "copper-plate"][..]),
    ] {
        let block = modj(
            server,
            &format!(
                "{} local block, why if spec then block, why = Sh.plan(spec) else why = unfit end rcon.print(helpers.table_to_json(block or {{why = why}}))",
                spec_lua(what, bus, can)
            ),
        )
        .await?;
        if !block["why"].is_null() {
            println!(
                "{}",
                modj(
                    server,
                    "rcon.print(helpers.table_to_json(storage.dbg or {}))"
                )
                .await?
            );
        }
        check!(
            T,
            block["why"].is_null(),
            "{what} can't be planned: {}",
            block["why"]
        );
        // (The bill of inserters, by kind: the cheapest that carries each edge.)
        let mut kinds = std::collections::BTreeMap::new();
        for e in list(&block["entities"]) {
            if let Some(n) = e["fact"]["name"].as_str() {
                *kinds.entry(n.to_string()).or_insert(0) += 1;
            }
        }
        println!("  inserters of {what}: {kinds:?}");
        println!(
            "  {what}: {} a second, {} by {}\n{}",
            block["rate"],
            block["w"],
            block["h"],
            drawing(&block)
        );
    }
    Ok(())
}

/// The chests' count of one science, and the tick.
async fn count(server: &Server, item: &str) -> R<Value> {
    modj(server, &format!("local n = 0 for _, c in ipairs(game.surfaces[1].find_entities_filtered{{name = 'wooden-chest'}}) do n = n + c.get_item_count('{item}') end rcon.print(helpers.table_to_json({{n = n, tick = game.tick}}))")).await
}

/// Its rate over two game minutes.
async fn per_second(server: &Server, item: &str) -> R<f64> {
    let a = count(server, item).await?;
    later(server, 7200).await?;
    let b = count(server, item).await?;
    let of = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    Ok((of(&b, "n") - of(&a, "n")) * 60.0 / (of(&b, "tick") - of(&a, "tick")))
}

async fn ended(server: &Server, id: &Value) -> R<Value> {
    server
        .until("the goal to end", 400.0, async || {
            let v = goal(server, json!({"action": "status", "id": id})).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await
}

/// Two blocks on one bus, asked for at one mark: the second is tapped upstream of the first and takes nothing from it. With
/// no room upstream it goes downstream, and when the lines then carry too little for both, its goal says the first starves.
async fn pair(server: &Server, near_start: bool) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    // (A second source further along, for a block past the first.)
    modj(server, "local s = game.surfaces[1] s.create_entity{name = 'electric-energy-interface', position = {8, 16}, force = game.forces.player} s.create_entity{name = 'small-electric-pole', position = {6.5, 16.5}, force = game.forces.player} rcon.print('{}')").await?;
    // (By the bus's start there is no room for a block above the first.)
    let x = if near_start { -38.5 } else { 20.5 };
    let tapped = "local b = mod('block_build').get(storage.block) local t = {} for _, v in ipairs(b.site.taps.branches) do t[#t + 1] = mod('bus_read').center(b.bus, v.splitter, v.y).x end rcon.print(helpers.table_to_json(t))";
    let mut xs = vec![];
    let mut ids = vec![];
    for item in [RED, GREEN] {
        // (Ore lasts under three minutes: the furnaces are what the budget counts.)
        modj(server, "for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace'}) do m.get_output_inventory().clear() local inv = m.get_inventory(defines.inventory.crafter_input) inv.clear() m.get_fuel_inventory().insert{name = 'coal', count = 20} inv.insert{name = m.position.y < -73 and 'iron-ore' or 'copper-ore', count = 50} end rcon.print('{}')").await?;
        let added = goal(server, json!({"item": item, "x": x, "y": 4.5})).await?;
        remember(server, &added["id"]).await?;
        modj(server, ITEMS).await?;
        wait(server, "the block measured", |s| {
            s["phase"] == json!("measure")
        })
        .await?;
        xs.push(modj(server, tapped).await?);
        if near_start && item == GREEN {
            // The iron line now brings what one basic inserter does.
            modj(server, "local s = game.surfaces[1] for _, e in ipairs(s.find_entities_filtered{name = 'loader-1x1', position = {-40.5, 0.5}}) do e.destroy() end \
                local i = s.create_entity{name = 'inserter', position = {-40.5, 0.5}, direction = defines.direction.west, force = game.forces.player} assert(i) \
                s.create_entity{name = 'electric-energy-interface', position = {-42, 3}, force = game.forces.player} s.create_entity{name = 'small-electric-pole', position = {-40.5, 1.5 + 1}, force = game.forces.player} rcon.print('{}')").await?;
        }
        ids.push(added["id"].clone());
        let told = ended(server, &added["id"]).await?;
        println!("  {item}: {}", told["reason"]);
        check!(T, told["status"] == json!("COMPLETE"), "{item}: {told}");
        ids.push(told["reason"].clone());
    }
    println!("  taps at x {} then {}", xs[0], xs[1]);
    let first = |v: &Value| v[0].as_f64().unwrap_or(0.0);
    let said = ids[3].as_str().unwrap_or("");
    if near_start {
        check!(
            T,
            first(&xs[1]) > first(&xs[0]),
            "no room upstream: downstream: {xs:?}"
        );
        check!(
            T,
            said.contains("automation-science-pack block tapped further up the line"),
            "it says the first starves: {said}"
        );
    } else {
        check!(
            T,
            first(&xs[1]) < first(&xs[0]),
            "upstream of the first: {xs:?}"
        );
        check!(
            T,
            !said.contains("further up the line"),
            "nothing starves: {said}"
        );
        let red = per_second(server, RED).await?;
        println!("  red with both running: {red:.3}/s");
        check!(T, red >= 0.95, "the first block keeps its rate: {red}");
    }
    Ok(())
}

/// What a keep-busy rule reads: keep-busy's goals in the ledger, and what stands behind the rules.
const LEDGER: &str = "local out = {} for _, g in ipairs(mod('goals').list(storage.who)) do out[#out + 1] = {id = g.id, item = g.item, status = g.status, origin = g.origin, \
    hung = g.hung and true or false, superseded = g.superseded, reason = g.reason} end rcon.print(helpers.table_to_json(out))";

/// `block_goal.auto` for `item` with a stall of `stall` ticks: the id of the goal it hung, "wait", or "usual".
async fn auto(server: &Server, item: &str, stall: i64) -> R<String> {
    super::util::modl(server, &format!("local got = mod('block_goal').auto(storage.engineers[storage.who], '{item}', 60, {stall}) rcon.print(type(got) == 'table' and got.id or got or 'usual')")).await.map(|s| s.trim().to_string())
}

fn of<'a>(ledger: &'a Value, id: &str) -> &'a Value {
    ledger
        .as_array()
        .and_then(|l| l.iter().find(|g| g["id"] == json!(id)))
        .unwrap_or(&Value::Null)
}

/// Keep-busy's rules for hanging its own goals, on a bus with a second one nearer home that carries iron only.
async fn keep_busy(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    // (North of both buses: the iron-only one is then the nearer.)
    server
        .game(APP)
        .test_spawn(Some((-4.0, -30.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "local s, f = game.surfaces[1], game.forces.player for _, y in ipairs({-15.5, -14.5}) do \
        local c = s.create_entity{name = 'infinity-chest', position = {-21.5, y}, force = f} c.set_infinity_container_filter(1, {name = 'iron-plate', count = 100, mode = 'at-least', index = 1}) \
        s.create_entity{name = 'loader-1x1', position = {-20.5, y}, direction = defines.direction.east, type = 'output', force = f} \
        for x = -20, 19 do s.create_entity{name = 'transport-belt', position = {x + 0.5, y}, direction = defines.direction.east, force = f} end end rcon.print('{}')").await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    // What keep-busy feeds by hand (red and green), and a goal of the owner's.
    modj(server, "local rec = storage.engineers[storage.who] storage.hand = {} for _, x in ipairs({{'automation-science-pack', 'AUTONOMOUS'}, {'logistic-science-pack', 'AUTONOMOUS'}, {'copper-cable', 'PLAYER'}}) do \
        local g = mod('goals').add_custom(rec, {kind = 'automate', item = x[1], rate = 60, origin = x[2], surface = 'nauvis', force = 'player', key = 'test:' .. x[1], status = 'ACTIVE', trace = {}, created = game.tick, samples = {}, units = {}, made = 0, block = {placed = true}, tasks = {{kind = 'VERIFY', target = x[1], rate = 60}}}) \
        storage.hand[#storage.hand + 1] = g.id end rcon.print('{}')").await?;
    let ids = modj(server, "rcon.print(helpers.table_to_json(storage.hand))").await?;
    let hand = |n: usize| ids[n].as_str().unwrap_or("").to_string();

    check!(
        T,
        auto(server, "copper-cable", 18000).await? == "usual",
        "the owner's goal for it: not hung"
    );
    // (Gone again: with a goal of the owner's standing, the autopilot would set to work on it.)
    modj(server, "local g = mod('goals').get(storage.who, storage.hand[3]) g.status = 'CANCELLED' rcon.print('{}')").await?;
    // Not carried by any bus: refused, remembered until the bus or the research changes.
    modj(
        server,
        "game.forces.player.recipes['grenade'].enabled = true rcon.print('{}')",
    )
    .await?;
    let refused = auto(server, "grenade", 18000).await?;
    check!(
        T,
        refused != "usual" && refused != "wait",
        "tried: {refused}"
    );
    server
        .until("the refusal", 120.0, async || {
            Ok(
                (of(&modj(server, LEDGER).await?, &refused)["status"] == json!("CANCELLED"))
                    .then_some(()),
            )
        })
        .await?;
    println!(
        "  refused: {}",
        of(&modj(server, LEDGER).await?, &refused)["reason"]
    );
    check!(
        T,
        auto(server, "grenade", 18000).await? == "usual",
        "not asked again"
    );
    modj(server, "game.forces.player.technologies['logistics'].researched = false mod('milestones').research_changed(game.forces.player) rcon.print('{}')").await?;
    let again = auto(server, "grenade", 18000).await?;
    check!(
        T,
        again != "usual" && again != "wait",
        "asked again after research: {again}"
    );
    server
        .until("the second refusal", 120.0, async || {
            Ok(
                (of(&modj(server, LEDGER).await?, &again)["status"] == json!("CANCELLED"))
                    .then_some(()),
            )
        })
        .await?;
    modj(
        server,
        "game.forces.player.technologies['logistics'].researched = true rcon.print('{}')",
    )
    .await?;
    let said = super::util::modl(server, "local n = 0 for _, l in ipairs(storage.engineers[storage.who].auto.log or {}) do if l.text:find(\"grenade isn't hung\", 1, true) then n = n + 1 end end rcon.print(n)").await?;
    if said.trim() != "1" {
        println!("{}", super::util::modl(server, "local out = {} for _, l in ipairs(storage.engineers[storage.who].auto.log or {}) do out[#out + 1] = l.text end rcon.print(table.concat(out, '\\n'))").await?);
    }
    check!(
        T,
        said.trim() == "1",
        "a refusal answered the same is said once: {said}"
    );

    // Its own hand-fed red: a block is hung beside it, and nothing else while that one is built.
    let hung = modj(server, "local rec = storage.engineers[storage.who] local g = mod('block_goal').offer(rec, 18000) storage.block = g and g.hung.block rcon.print(helpers.table_to_json({id = g and g.id, item = g and g.item, origin = g and g.origin}))").await?;
    check!(
        T,
        hung["item"] == json!(RED) && hung["origin"] == json!("AUTONOMOUS"),
        "{hung}"
    );
    let hung = hung["id"].as_str().unwrap_or("").to_string();
    check!(
        T,
        auto(server, GREEN, 18000).await? == "wait",
        "one at a time"
    );
    check!(
        T,
        auto(server, GREEN, 0).await? == "usual",
        "a stalled block holds nothing up"
    );
    check!(
        T,
        of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!("ACTIVE"),
        "still fed while the block goes up"
    );
    modj(server, ITEMS).await?;
    server
        .until("the block to be measured", 600.0, async || {
            let v = modj(server, LEDGER).await?;
            let got = of(&v, &hung)["status"].clone();
            check!(
                T,
                got != json!("CANCELLED") && got != json!("BLOCKED"),
                "{}",
                of(&v, &hung)
            );
            Ok((got == json!("COMPLETE")).then_some(()))
        })
        .await?;
    let v = modj(server, LEDGER).await?;
    println!("  hung: {}", of(&v, &hung)["reason"]);
    let trace = super::util::modl(server, &format!("for _, g in ipairs(mod('goals').list(storage.who)) do if g.id == '{hung}' then rcon.print(table.concat(g.trace, '; ')) end end")).await?;
    check!(
        T,
        trace.matches("trying the main bus").count() == 2,
        "the nearest bus has no copper: the next one: {trace}"
    );
    check!(
        T,
        of(&v, &hand(0))["status"] == json!("PAUSED")
            && of(&v, &hand(0))["superseded"] == json!(hung),
        "red is fed by hand no more: {v}"
    );
    check!(
        T,
        of(&v, &hand(1))["status"] == json!("ACTIVE"),
        "the others go on: {v}"
    );
    // A full chest isn't a block run dry.
    modj(server, "local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo) do if t.name == 'wooden-chest' then storage.chest = game.surfaces[1].find_entity(t.name, t.position) end end \
        local inv = storage.chest.get_inventory(defines.inventory.chest) inv.set_bar(2) inv.insert{name = 'automation-science-pack', count = 200} rcon.print('{}')").await?;
    later(server, 54000).await?;
    check!(
        T,
        of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!("PAUSED"),
        "stopped by a full chest: still stands in"
    );
    modj(server, "local inv = storage.chest.get_inventory(defines.inventory.chest) inv.clear() inv.set_bar(11) rcon.print('{}')").await?;
    // The copper line runs dry: the hand-fed goal comes back, and goes again when the line does. (Keep-busy is on as far as
    // the goals go.)
    modj(server, "storage.keep_busy = storage.keep_busy or {} storage.keep_busy[storage.who] = true storage.engineers[storage.who].starter = nil rcon.print('{}')").await?;
    modj(server, "for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'infinity-chest'}) do local f = c.get_infinity_container_filter(1) \
        if f and f.name == 'copper-plate' then storage.feed = c c.set_infinity_container_filter(1, nil) c.get_inventory(defines.inventory.chest).clear() end end \
        storage.keep_busy[storage.who] = nil rcon.print('{}')").await?;
    let turned = async |status: &str| {
        server
            .until("the hand-fed goal to turn", 600.0, async || {
                Ok(
                    (of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!(status))
                        .then_some(()),
                )
            })
            .await
    };
    // (Keep-busy on when the block gives the item back, so that the goal runs; then off, so that nothing else moves.)
    modj(
        server,
        "storage.keep_busy[storage.who] = true rcon.print('{}')",
    )
    .await?;
    turned("ACTIVE").await?;
    println!("  run dry: {}", super::util::modl(server, "rcon.print(tostring(mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id).hung.short))").await?.trim());
    modj(server, "storage.feed.set_infinity_container_filter(1, {name = 'copper-plate', count = 100, mode = 'at-least', index = 1}) rcon.print('{}')").await?;
    turned("PAUSED").await?;
    modj(
        server,
        "storage.keep_busy[storage.who] = nil rcon.print('{}')",
    )
    .await?;
    // The labs get the block's packs from its chest: its machines stopped, so the chest can only empty.
    later(server, 3600).await?;
    let in_chest = "rcon.print(helpers.table_to_json({n = storage.chest.get_item_count('automation-science-pack')}))";
    modj(server, "for _, t in ipairs(mod('block_build').get(storage.block).todo) do if t.recipe then game.surfaces[1].find_entity(t.name, t.position).disabled_by_script = true end end \
        local s, f = game.surfaces[1], game.forces.player s.create_entity{name = 'electric-energy-interface', position = {8, -34}, force = f} \
        s.create_entity{name = 'small-electric-pole', position = {5.5, -34.5}, force = f} storage.lab = s.create_entity{name = 'lab', position = {3.5, -34.5}, force = f} \
        mod('built').add(storage.engineers[storage.who], storage.lab) f.add_research('gun-turret') rcon.print('{}')").await?;
    later(server, 3600).await?;
    let before = modj(server, in_chest).await?["n"].as_i64().unwrap_or(0);
    check!(T, before >= 10, "packs in the block's chest: {before}");
    modj(server, "mod('bridge_chat').set_busy(storage.who, true) storage.engineers[storage.who].auto.past_opening = true rcon.print('{}')").await?;
    server
        .until("the research", 600.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json({done = game.forces.player.technologies['gun-turret'].researched}))").await?;
            Ok((v["done"] == json!(true)).then_some(()))
        })
        .await?;
    let after = modj(server, in_chest).await?["n"].as_i64().unwrap_or(0);
    println!("  research done from the block's chest: {before} packs in it, {after} left");
    check!(
        T,
        before - after >= 10,
        "the labs got them from the chest: {before} -> {after}"
    );
    check!(
        T,
        !server.log().contains("raised an unexpected error"),
        "an error was swallowed: see the log"
    );
    // Cancelled with keep-busy on: what it stood in for is fed again.
    modj(server, "for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung and g.status == 'COMPLETE' then mod('block_build').cancel(g) end end rcon.print('{}')").await?;
    check!(
        T,
        of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!("ACTIVE"),
        "the block cancelled: fed again"
    );
    Ok(())
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let only = std::env::var("BLOCK_BUS_CASE").ok();
        for case in CASES
            .iter()
            .filter(|c| only.as_deref().is_none_or(|o| c.name.contains(o)))
        {
            println!("{}", case.name);
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| built(server, case).await,
            )
            .await?;
        }
        if only.as_deref().is_none_or(|o| "bare taps".contains(o)) {
            println!("nothing in hand for the taps");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| bare(server).await,
            )
            .await?;
        }
        if only.as_deref().is_none_or(|o| "walled".contains(o)) {
            println!("south walled off");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| walled(server).await,
            )
            .await?;
        }
        if only.as_deref().is_none_or(|o| "plant room".contains(o)) {
            println!("the engineer's own plant room");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| plant_room(server).await,
            )
            .await?;
        }
        if only.as_deref().is_none_or(|o| "shapes".contains(o)) {
            println!("what the reader makes of other shapes");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| shapes(server).await,
            )
            .await?;
        }
        if only.as_deref().is_none_or(|o| "unnamed".contains(o)) {
            println!("no place named");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| unnamed(server).await,
            )
            .await?;
        }
        for (name, named) in [
            ("a starved line, pointed at", true),
            ("a starved line, no place named", false),
        ] {
            if only.as_deref().is_none_or(|o| name.contains(o)) {
                println!("{name}");
                s.server(
                    StartOptions::port(ports::BLOCK_BUS),
                    async |server: &Server| starved(server, named).await,
                )
                .await?;
            }
        }
        if only.as_deref().is_none_or(|o| "planned".contains(o)) {
            println!("off the bus, in the planner");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| planned(server).await,
            )
            .await?;
        }
        for (name, near_start) in [
            ("two blocks, room above", false),
            ("two blocks, no room above", true),
        ] {
            if only.as_deref().is_none_or(|o| name.contains(o)) {
                println!("{name}");
                s.server(
                    StartOptions::port(ports::BLOCK_BUS),
                    async |server: &Server| pair(server, near_start).await,
                )
                .await?;
            }
        }
        if only.as_deref().is_none_or(|o| "keep-busy".contains(o)) {
            println!("keep-busy");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| keep_busy(server).await,
            )
            .await?;
        }
        println!("Block bus test passed.");
        Ok(())
    })
    .await
}
