//! Blocks hung from buses of other shapes and on every side (production/bus_read.lua, bus_taps.lua, block_site.lua): red
//! science on both sides of an eastbound and of a northbound bus, from buses with two free tiles between
//! lines, groups of four, and one bus with both. Each is a world of its own: lines fed by loaders, plates counted from
//! furnaces far to one side, one engineer who builds the block by hand. Measured: the science that reaches the chests, the
//! side it stands on, and every line still carrying to its end.
mod going_up;
mod keep_busy;
mod power;
mod reading;
mod room;
mod short;
mod side;
mod state;
mod taps;
mod wide;
mod wings;
mod wings_life;

use keep_busy::keep_busy;
use reading::{
    a_line_falls, being_built, past_one_block, planned, shapes, starved, too_much, two_buses,
    unnamed,
};
use room::sited;
use side::{advised, beside, side_named, thin};
use wide::{far_side, over_a_load};

use super::block_build::{ITEMS, goal, remember, wait};
use super::util::modj;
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
    match case.dir {
        0 => (j, -i),
        1 => (i, j),
        2 => (-j, i),
        _ => (-i, -j),
    }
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

/// Lua: the pack emptied, and a chest of the engineer's with the raw things of a block and its taps.
const FROM_A_CHEST: &str = "local rec = storage.engineers[storage.who] rec.entity.get_main_inventory().clear() \
    local c = game.surfaces[1].create_entity{name = 'steel-chest', position = {-8.5, 30.5}, force = game.forces.player} \
    for name, n in pairs({['iron-plate'] = 1500, ['copper-plate'] = 800, wood = 80}) do c.insert{name = name, count = n} end \
    rec.built = rec.built or {} rec.built[c.unit_number] = c rcon.print('{}')";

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
    // (The first one as a player starts it: nothing in the pack, what it takes in a chest the engineer is given.)
    let empty = case.name == CASES[0].name;
    modj(server, if empty { FROM_A_CHEST } else { ITEMS }).await?;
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
        !empty || !ended.to_string().contains("nothing here gives me"),
        "{}: all of it can be had: {ended}",
        case.name
    );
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

/// The cases after the buses of `CASES`, `taps.rs` and `state.rs`.
const OTHERS: [&str; 30] = [
    "a wing that stops later",
    "a part made beside it, by robots",
    "a part made beside it, saves before it",
    "a wing stands still",
    "one of two branches dry",
    "a part made beside it",
    "a part made beside it, other sides",
    "a part made beside it, thin",
    "a part made beside it, an older save",
    "what to put on it",
    "a line too thin for one machine",
    "a bus being built",
    "a line that falls",
    "past one block",
    "a side named",
    "a mark beside",
    "a wide bus",
    "a wide bus over a load",
    "more than the lines give",
    "two buses",
    "walled",
    "plant room",
    "shapes",
    "unnamed",
    "a starved line, pointed at",
    "a starved line, no place named",
    "planned",
    "two blocks, room above",
    "two blocks, no room above",
    "keep-busy",
];

/// Every case's name: what `BLOCK_BUS_CASE` takes a part of.
pub(super) fn names() -> Vec<&'static str> {
    CASES
        .iter()
        .map(|c| c.name)
        .chain(taps::NAMES)
        .chain(state::NAMES)
        .chain(OTHERS)
        .collect()
}

pub async fn run() -> R<()> {
    let names = names();
    let only = crate::case::filter_part("BLOCK_BUS_CASE", &names)?;
    with_session(T, async |s: &Session| {
        let at = || StartOptions::port(ports::BLOCK_BUS);
        for case in &CASES {
            if only.take(case.name) {
                println!("{}", case.name);
                s.server(at(), async |server: &Server| built(server, case).await)
                    .await?;
            }
        }
        taps::cases(s, &only).await?;
        state::cases(s, &only).await?;
        for name in OTHERS {
            if only.take(name) {
                println!("{name}");
                if name == "a part made beside it, an older save" {
                    wings::older(s).await?;
                    continue;
                }
                if name == "a part made beside it, saves before it" {
                    wings_life::phases(s).await?;
                    continue;
                }
                if name == "a part made beside it" {
                    wings::built(s).await?;
                    continue;
                }
                if name == "a wide bus over a load" {
                    over_a_load(s).await?;
                    continue;
                }
                s.server(at(), async |server: &Server| match name {
                    "a part made beside it, other sides" => wings::other_sides(server).await,
                    "a part made beside it, thin" => wings::thin(server).await,
                    "a wing that stops later" => wings_life::stops_later(server).await,
                    "a part made beside it, by robots" => wings_life::by_robots(server).await,
                    "a wing stands still" => wings::stands_still(server).await,
                    "one of two branches dry" => wings::one_branch(server).await,
                    "walled" => room::walled(server).await,
                    "plant room" => room::plant_room(server).await,
                    "a bus being built" => being_built(server).await,
                    "two buses" => two_buses(server).await,
                    "a line that falls" => a_line_falls(server).await,
                    "past one block" => past_one_block(server).await,
                    "a side named" => side_named(server).await,
                    "a mark beside" => beside(server).await,
                    "what to put on it" => advised(server).await,
                    "a line too thin for one machine" => thin(server).await,
                    "a wide bus" => far_side(server).await,
                    "more than the lines give" => too_much(server).await,
                    "shapes" => shapes(server).await,
                    "unnamed" => unnamed(server).await,
                    "a starved line, pointed at" => starved(server, true).await,
                    "a starved line, no place named" => starved(server, false).await,
                    "planned" => planned(server).await,
                    "two blocks, room above" => pair(server, false).await,
                    "two blocks, no room above" => pair(server, true).await,
                    _ => keep_busy(server).await,
                })
                .await?;
            }
        }
        println!("Block bus test passed.");
        Ok(())
    })
    .await
}
