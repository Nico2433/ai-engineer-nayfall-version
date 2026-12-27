//! How a bus is read and which one is meant: shapes a belt walk would follow, no place named, a line that carries nothing,
//! and the same rule in the planner alone.
use super::super::block_build::{ITEMS, goal};
use super::super::block_world::{drawing, spec_lua};
use super::super::util::{list, modj};
use super::{APP, CASES, GREEN, RED, T, later, mark, sited, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::json;

/// What the reader makes of the shapes a belt walk would follow and a straight reading may not: a splitter across two
/// lines, a line that jogs a tile, a linked-belt pair in a line (a loader as source is every case's).
pub(super) async fn shapes(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    // (Each shape waits a game minute for the lines to fill: a minute of the clock too at speed 1.)
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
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
pub(super) async fn unnamed(server: &Server) -> R<()> {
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
pub(super) async fn starved(server: &Server, named: bool) -> R<()> {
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
        // The model hears it too, as news of a goal that goes on, and goal status says it for as long as it stands.
        let how = goal(server, json!({"action": "status", "id": id})).await?;
        check!(
            T,
            seen["seen"].as_str().unwrap_or("").contains("goal_note")
                && how["not_from_the_bus"]
                    .as_str()
                    .is_some_and(|w| w.contains("copper-plate")),
            "the refusal is the model's to know: {how} {seen}"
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
    // A goal makes it already: a block asked for it that no shape can make is told so, and by which.
    let out = modj(
        server,
        &format!(
            "local r = storage.engineers[storage.who] local G, B = mod('goals'), mod('block_goal') \
             local made = G.add(r, '{item}', nil, 'PLAYER') local hung = B.try(r, '{item}', {{x = {x}, y = {y}}}) \
             B.column(r, hung, 'no shape of block for it') \
             rcon.print(helpers.table_to_json({{made = made.id, hung = hung.id, seen = storage.seen, \
             said = G.describe(hung, false, r).not_from_the_bus, reason = hung.reason, status = hung.status}}))",
            item = case.goal
        ),
    )
    .await?;
    println!("  made already: {out}");
    let told = out.to_string();
    check!(
        T,
        told.contains("makes it already")
            && out["seen"].to_string().contains(&format!(
                "goal_note {}",
                out["hung"].as_str().unwrap_or("?")
            )),
        "told that another goal makes it: {out}"
    );
    modj(server, &format!("local r = storage.engineers[storage.who] mod('goals').cancel(r.id, mod('goals').get(r.id, {})) storage.seen = {{}} rcon.print('{{}}')", out["made"])).await?;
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
pub(super) async fn planned(server: &Server) -> R<()> {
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
