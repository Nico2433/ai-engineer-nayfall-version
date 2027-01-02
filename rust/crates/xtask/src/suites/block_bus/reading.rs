//! How a bus is read and which one is meant: shapes a belt walk would follow, no place named, a line that carries nothing,
//! and the same rule in the planner alone.
use super::super::block_build::{ITEMS, goal, remember};
use super::super::block_world::{FIRST_MACHINE, drawing, spec_lua};
use super::super::util::{list, modj};
use super::{APP, CASES, GREEN, RED, T, later, mark, sited, wait, world};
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
        local out = {why = why and mod('words.init').say(why), lines = {}} if b then out.said = R.describe(b) for _, l in ipairs(b.lines) do out.lines[#out.lines + 1] = {from = l.from + b.o.x, to = l.to + b.o.x, row = l.y + b.o.y} end end rcon.print(helpers.table_to_json(out))";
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
pub(super) const CUT: &str = "for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'infinity-chest'}) do local f = c.get_infinity_container_filter(1) \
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
                "{} local block, why if spec then block, why = Sh.plan(spec) else why = unfit end rcon.print(helpers.table_to_json(block or {{why = why and mod('words.init').say(why)}}))",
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

/// A bus being built: lines that start part way, ghosts where it will go on, several belts an item. A third line begins
/// 30 tiles down; asked at its start, its item is said to be further on, and a tap takes the belt that runs where it is.
const BEING_BUILT: &str = r#"local s, f = game.surfaces[1], game.forces.player local R, Site, B = mod('bus_read'), mod('block_site'), mod('block_build')
    for _, e in ipairs(s.find_entities_filtered{area = {{-42, -2}, {60, 40}}}) do if e.type ~= 'character' then e.destroy() end end
    local function row(y, from, item)
      for x = from, 59 do
        local b = s.create_entity{name = 'transport-belt', position = {x + 0.5, y + 0.5}, direction = defines.direction.east, force = f}
        for lane = 1, 2 do b.get_transport_line(lane).insert_at(0.5, {name = item}) end
      end
    end
    row(0, -40, 'iron-plate') row(1, -40, 'copper-plate') row(4, 30, 'coal')
    for x = 0, 20 do s.create_entity{name = 'entity-ghost', inner_name = 'transport-belt', position = {x + 0.5, 30.5}, force = f} end
    local bus = assert(R.read(s, f, {x = 0.5, y = 0.5}))
    local _, ghosts = R.read(s, f, {x = 10.5, y = 30.5})
    local fake = {lines = {{y = 0, from = -40, to = 59, lanes = {left = 'iron-plate'}}, {y = 1, from = 30, to = 59, lanes = {left = 'iron-plate'}}}}
    local block = {branches = {{item = 'iron-plate', x = 3}}}
    -- A fluid wagon standing by a pipe net is nothing on it.
    for x = -30, -20, 2 do s.create_entity{name = 'straight-rail', position = {x + 1, 23}, direction = defines.direction.east, force = f} end
    assert(s.create_entity{name = 'fluid-wagon', position = {-25, 23}, orientation = 0.25, force = f})
    local pipe = s.create_entity{name = 'pipe', position = {-24.5, 20.5}, force = f}
    pipe.insert_fluid{name = 'water', amount = 50}
    local net = mod('pipe_net').read(pipe)
    local many = {totals = {['iron-plate'] = {made = 60, taken = 0, lines = 4, smelted = true}}, left = {['iron-plate'] = 15}}
    local one = {totals = {['iron-plate'] = {made = 15, taken = 0, lines = 1, smelted = true}}, left = {['iron-plate'] = 15}}
    assert(s.create_entity{name = 'construction-robot', position = {10.5, 0.5}, force = f})
    local under = R.world(s, f, bus)(R.tile_of(bus, {x = 10.5, y = 0.5}))
    rcon.print(helpers.table_to_json({lines = #bus.lines, said = R.further_text(bus, {item = 'iron-gear-wheel', lacks = {{name = 'coal'}}}), ghosts = mod('words.init').say(ghosts),
      water = net and net.fluid, under = under and under.kind, before = Site.lines_for(fake, block, 1, 0)[1], past = Site.lines_for(fake, block, 1, 40)[1], beyond = mod('words.init').say(select(2, Site.lines_for(fake, block, 1, 80))),
      many = B.cure(many, 'iron-plate'), one = B.cure(one, 'iron-plate')}))"#;

/// Coal comes off drills, which craft nothing: one that stands with its belt full is what the line can give.
const DRILL: &str = r#"local s, f = game.surfaces[1], game.forces.player
    s.create_entity{name = 'coal', position = {39.5, 2.5}, amount = 1000}
    for x = 30, 59 do local b = s.find_entity('transport-belt', {x + 0.5, 4.5})
      for lane = 1, 2 do for k = 0, 3 do b.get_transport_line(lane).insert_at(0.125 + k / 4, {name = 'coal'}) end end end
    local d = s.create_entity{name = 'burner-mining-drill', position = {40, 3}, direction = defines.direction.south, force = f}
    d.insert{name = 'coal', count = 5}
    storage.test_drill = d rcon.print('{}')"#;

const DUG: &str = r#"local s, f = game.surfaces[1], game.forces.player
    local bus = assert(mod('bus_read').read(s, f, {x = 40.5, y = 4.5}))
    local B = mod('bus_budget') local search = B.start(s, f, bus)
    for _ = 1, 100 do if search.pass == 1 then B.step(search) end end
    search.started, search.metered, search.meter = game.tick - B.TICKS, true, {lines = {}}
    for _ = 1, 100 do if not search.left then B.step(search) end end
    local t = search.total.coal
    rcon.print(helpers.table_to_json({status = storage.test_drill.status == defines.entity_status.waiting_for_space_in_destination,
      made = t.made, left = search.left.coal}))"#;

pub(super) async fn being_built(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    let got = modj(server, BEING_BUILT).await?;
    println!("  {got}");
    let text = |k: &str| got[k].as_str().unwrap_or("").to_string();
    check!(
        T,
        got["lines"] == json!(2) && text("said").contains("30 tiles further east"),
        "what runs further on is said: {got}"
    );
    check!(
        T,
        text("ghosts").contains("only ghost belts"),
        "a ping on ghosts says so: {got}"
    );
    // (A robot passing over a belt doesn't stand on the tile.)
    check!(
        T,
        got["under"] == json!("transport-belt"),
        "a robot over a belt: {got}"
    );
    check!(
        T,
        got["water"] == json!("water"),
        "a fluid wagon by a pipe net: {got}"
    );
    check!(
        T,
        text("beyond").contains("doesn't run that far"),
        "no tap past a line's end: {got}"
    );
    check!(
        T,
        got["before"] == json!(0) && got["past"] == json!(1),
        "the belt that runs where the tap is: {got}"
    );
    check!(
        T,
        text("many").contains("one of the 4") && text("one").contains("smelter block"),
        "the cure is true: {got}"
    );

    modj(server, DRILL).await?;
    // (Its status is set by the ticks that follow.)
    let dug = server
        .until("the drill to stand", 60.0, async || {
            let dug = modj(server, DUG).await?;
            Ok((dug["status"] == json!(true)).then_some(dug))
        })
        .await?;
    println!("  {dug}");
    check!(
        T,
        dug["made"].as_f64().unwrap_or(0.0) > 0.2 && dug["left"].as_f64().unwrap_or(0.0) > 0.2,
        "a drill's coal counts: {dug}"
    );

    modj(server, PAST_A_CHEST).await?;
    later(server, 60).await?;
    let past = modj(server, SAID_PAST).await?;
    println!("  {past}");
    let said = |k: &str| past[k].as_str().unwrap_or("").to_string();
    check!(
        T,
        said("iron").contains("nothing feeds the iron-plate here")
            && said("iron").contains("comes from the steel-chest")
            && said("iron").contains("ping there"),
        "where to point instead: {past}"
    );
    check!(
        T,
        said("copper").contains("nothing feeds the copper-plate here")
            && !said("copper").contains("ping there"),
        "only the first half: {past}"
    );

    // At one machine an inserter still short is said as what would help.
    modj(server, FIRST_MACHINE).await?;
    let lua = format!(
        "{} local block, why if spec then block, why = Sh.plan(spec) else why = unfit end rcon.print(helpers.table_to_json({{why = why and mod('words.init').say(why) or 'built'}}))",
        spec_lua(
            "iron-gear-wheel",
            &["iron-plate"],
            "function(n) return n == 'inserter' end"
        )
    );
    let slow = modj(server, &lua).await?;
    println!("  {slow}");
    check!(
        T,
        slow["why"]
            .as_str()
            .is_some_and(|w| w.starts_with("one machine of it")),
        "an inserter limit is said plainly: {slow}"
    );
    Ok(())
}

/// Two buses, the iron of one fed by 2 furnaces and of the other by 20, and one fed from chests: each budget counts what
/// feeds it. The furnaces stand on a feeder of their own that sideloads into the iron, as a base does it.
const TWO_BUSES: &str = r#"local s, f = game.surfaces[1], game.forces.player
    for _, e in ipairs(s.find_entities_filtered{area = {{-45, -10}, {60, 45}}}) do if e.type ~= 'character' then e.destroy() end end
    local function make(name, x, y, extra) local t = {name = name, position = {x, y}, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), name .. ' ' .. x .. ' ' .. y) end
    local function belt(x, y, dir, item) local b = make('transport-belt', x + 0.5, y + 0.5, {direction = dir})
      for lane = 1, 2 do for k = 0, 3 do b.get_transport_line(lane).insert_at(0.125 + k / 4, {name = item}) end end end
    local east, south, north = defines.direction.east, defines.direction.south, defines.direction.north
    for _, row in ipairs({{0, 3}, {14, 20}, {28, 0}}) do
      local y, furnaces = row[1], row[2]
      for n, item in ipairs({'iron-plate', 'copper-plate'}) do
        if furnaces == 0 then
          local c = make('infinity-chest', -41.5, y + n - 0.5) c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1})
          make('loader-1x1', -40.5, y + n - 0.5, {direction = east, type = 'output'})
        end
        for x = -40, 19 do belt(x, y + n - 1, east, item) end
      end
      if furnaces > 0 then
        for x = -40, 4 do belt(x, y - 5, east, 'iron-plate') end
        for k = y - 5, y - 1 do belt(5, k, south, 'iron-plate') end
      end
      for k = 1, furnaces do
        local x = -39 + 2 * k
        local m = make('stone-furnace', x, y - 7) m.insert{name = 'coal', count = 5}
        -- (The third of the first bus has no ore: full or not, it gives nothing.)
        if not (y == 0 and k == 3) then m.insert{name = 'iron-ore', count = 50} end
        m.get_output_inventory().insert{name = 'iron-plate', count = 100}
        make('burner-inserter', x - 0.5, y - 5.5, {direction = north}).insert{name = 'coal', count = 2}
      end
    end
    rcon.print('{}')"#;

const BUDGETS: &str = r#"local s, f = game.surfaces[1], game.forces.player local B = mod('bus_budget') local out = {}
    for name, y in pairs({few = 0, many = 14, chest = 28}) do
      local bus = assert(mod('bus_read').read(s, f, {x = 0.5, y = y + 0.5}))
      local search = B.start(s, f, bus)
      for _ = 1, 100 do if search.pass == 1 then B.step(search) end end
      search.started, search.metered, search.meter = game.tick - B.TICKS, true, {lines = {}}
      for _ = 1, 100 do if not search.total or not search.left then B.step(search) end end
      local t = search.total['iron-plate']
      out[name] = {made = t.made, unseen = t.unseen or false}
    end
    rcon.print(helpers.table_to_json(out))"#;

pub(super) async fn two_buses(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    modj(server, TWO_BUSES).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 600).await?;
    let got = modj(server, BUDGETS).await?;
    println!("  {got}");
    let made = |k: &str| got[k]["made"].as_f64().unwrap_or(-1.0);
    check!(
        T,
        (made("few") - 0.625).abs() < 0.01,
        "2 furnaces with ore and one without: what the 2 make: {got}"
    );
    check!(
        T,
        (made("many") - 6.25).abs() < 0.01,
        "the bus of 20 has theirs: {got}"
    );
    check!(
        T,
        made("chest") >= 14.9 && got["chest"]["unseen"] == json!(true),
        "a chest can't be seen past: {got}"
    );
    Ok(())
}

/// The iron line's chest taken away: four furnaces on a feeder that sideloads into it are all that feeds it now.
pub(super) const FOUR_FURNACES: &str = r#"local s, f = game.surfaces[1], game.forces.player
    for _, x in ipairs({-41.5, -40.5}) do for _, e in ipairs(s.find_entities_filtered{position = {x, 0.5}}) do e.destroy() end end
    local function make(name, x, y, extra) local t = {name = name, position = {x, y}, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), name .. ' ' .. x .. ' ' .. y) end
    local function belt(x, y, dir) local b = make('transport-belt', x + 0.5, y + 0.5, {direction = dir})
      for lane = 1, 2 do for k = 0, 3 do b.get_transport_line(lane).insert_at(0.125 + k / 4, {name = 'iron-plate'}) end end end
    for x = -39, -26 do belt(x, -5, defines.direction.east) end
    for y = -5, -1 do belt(-25, y, defines.direction.south) end
    for k = 1, 4 do
      local x = -39 + 2 * k
      local m = make('stone-furnace', x, -7) m.insert{name = 'coal', count = 20} m.insert{name = 'iron-ore', count = 50}
      m.get_output_inventory().insert{name = 'iron-plate', count = 100}
      make('burner-inserter', x - 0.5, -5.5, {direction = defines.direction.north}).insert{name = 'coal', count = 5}
    end
    rcon.print('{}')"#;

/// A line that ends into a chest and goes on out of it, a gap between: what has no source on the near side is said to come
/// from the chest, and what doesn't go on isn't.
const PAST_A_CHEST: &str = r#"local s, f = game.surfaces[1], game.forces.player
    for _, e in ipairs(s.find_entities_filtered{area = {{-45, 6}, {60, 18}}}) do if e.type ~= 'character' then e.destroy() end end
    local function make(name, x, y, extra) local t = {name = name, position = {x, y}, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), name .. ' ' .. x .. ' ' .. y) end
    local function belt(x, y, item) local b = make('transport-belt', x + 0.5, y + 0.5, {direction = defines.direction.east})
      for lane = 1, 2 do b.get_transport_line(lane).insert_at(0.5, {name = item}) end end
    for x = -40, -11 do belt(x, 10, 'iron-plate') belt(x, 11, 'copper-plate') end
    make('steel-chest', -5.5, 10.5).insert{name = 'iron-plate', count = 100}
    make('loader-1x1', -4.5, 10.5, {direction = defines.direction.east, type = 'output'})
    for x = -4, 9 do belt(x, 10, 'iron-plate') end
    rcon.print('{}')"#;

const SAID_PAST: &str = r#"local s, f = game.surfaces[1], game.forces.player
    local bus = assert(mod('bus_read').read(s, f, {x = -20.5, y = 10.5}))
    local none = {made = 0, makers = 0}
    local F = mod('bus_feed')
    rcon.print(helpers.table_to_json({iron = F.dead_text(s, bus, {['iron-plate'] = none}, {['iron-plate'] = 1}),
      copper = F.dead_text(s, bus, {['copper-plate'] = none}, {['copper-plate'] = 1})}))"#;

/// Asked for more than a line gives with something to spare: built for what fits, and the figure said.
pub(super) async fn too_much(server: &Server) -> R<()> {
    let case = &CASES[4];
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
    modj(server, FOUR_FURNACES).await?;
    let (x, y) = mark(case);
    let added = goal(
        server,
        json!({"item": case.goal, "x": x, "y": y, "per_minute": 90}),
    )
    .await?;
    remember(server, &added["id"]).await?;
    let at = wait(server, "the block planned", |s| {
        s["phase"] != json!("recipes")
            && s["phase"] != json!("budget")
            && s["phase"] != json!("plan")
            && s["phase"] != json!("shape")
    })
    .await?;
    let got = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({rate = b.block and b.block.rate, said = b.warning, why = b.why}))").await?;
    println!("  {got}");
    let rate = got["rate"].as_f64().unwrap_or(0.0);
    check!(
        T,
        rate > 0.0
            && rate < 1.5
            && got["said"]
                .as_str()
                .is_some_and(|w| w.contains("built for that")
                    && w.contains("1.2/s")
                    && w.contains("1.50/s")),
        "built for what fits, and said: {got} {at}"
    );
    Ok(())
}

/// The iron line fed by eight furnaces alone, each with its ore from a chest of its own.
const EIGHT_FURNACES: &str = r#"local s, f = game.surfaces[1], game.forces.player
    for _, x in ipairs({-41.5, -40.5}) do for _, e in ipairs(s.find_entities_filtered{position = {x, 0.5}}) do e.destroy() end end
    local function make(name, x, y, extra) local t = {name = name, position = {x, y}, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), name .. ' ' .. x .. ' ' .. y) end
    local function belt(x, y, dir) local b = make('transport-belt', x + 0.5, y + 0.5, {direction = dir})
      for lane = 1, 2 do for k = 0, 3 do b.get_transport_line(lane).insert_at(0.125 + k / 4, {name = 'iron-plate'}) end end end
    for x = -39, -16 do belt(x, -5, defines.direction.east) end
    for y = -5, -1 do belt(-15, y, defines.direction.south) end
    storage.ore = {}
    for k = 1, 8 do
      local x = -39 + 2 * k
      local m = make('stone-furnace', x, -7) m.insert{name = 'coal', count = 50}
      m.get_output_inventory().insert{name = 'iron-plate', count = 100}
      make('burner-inserter', x - 0.5, -5.5, {direction = defines.direction.north}).insert{name = 'coal', count = 20}
      make('burner-inserter', x - 0.5, -8.5, {direction = defines.direction.north}).insert{name = 'coal', count = 20}
      local c = make('infinity-chest', x - 0.5, -9.5) c.set_infinity_container_filter(1, {name = 'iron-ore', count = 50, mode = 'at-least', index = 1})
      storage.ore[k] = {chest = c, furnace = m}
    end
    rcon.print('{}')"#;

/// What the engineer has said of a block falling short, and its chest emptied so that it never stands for a full one.
pub(super) const SHORT_SAID: &str = r#"for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}) do c.clear_items_inside() end
    local out = {said = {}} for _, l in ipairs(storage.chat_log[storage.who] or {}) do
      if type(l.text) == 'string' and l.text:find('block on the bus gives', 1, true) then out.said[#out.said + 1] = l.text end end
    out.tick = game.tick rcon.print(helpers.table_to_json(out))"#;

/// A block built while its furnaces run, then half of them lose their ore: said once, naming the line and what is short.
pub(super) async fn a_line_falls(server: &Server) -> R<()> {
    let case = &CASES[4];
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
    modj(server, EIGHT_FURNACES).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the block done", |s| s["phase"] == json!("done")).await?;
    let told = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    println!("  done: {}", told["reason"]);
    let at = modj(server, SHORT_SAID).await?["tick"]
        .as_i64()
        .unwrap_or(0);
    modj(server, "for k = 1, 4 do local o = storage.ore[k] o.chest.destroy() o.furnace.get_inventory(defines.inventory.crafter_input).clear() end rcon.print('{}')").await?;
    let said = server
        .until("it to speak", 600.0, async || {
            let v = modj(server, SHORT_SAID).await?;
            let late = v["tick"].as_i64().unwrap_or(0) - at > 45 * 3600;
            Ok((late || v["said"].as_array().is_some_and(|l| !l.is_empty())).then_some(v))
        })
        .await?;
    let first = said["said"][0].as_str().unwrap_or("");
    println!(
        "  after {} game min: {first}",
        (said["tick"].as_i64().unwrap_or(0) - at) / 3600
    );
    check!(
        T,
        first.contains("iron-plate")
            && !first.contains("copper-plate")
            && first.contains("line at [gps=")
            && first.contains(",0.5,nauvis]"),
        "it says which line falls short: {said}"
    );
    for _ in 0..8 {
        later(server, 7200).await?;
        modj(server, SHORT_SAID).await?;
    }
    let after = modj(server, SHORT_SAID).await?;
    check!(
        T,
        after["said"].as_array().is_some_and(|l| l.len() == 1),
        "said once: {after}"
    );
    Ok(())
}

/// Asked for more than the lines give and more than one block's own belts carry: built for what a block can, both said plainly.
pub(super) async fn past_one_block(server: &Server) -> R<()> {
    let case = &CASES[4];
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
    let (x, y) = mark(case);
    let added = goal(
        server,
        json!({"item": case.goal, "x": x, "y": y, "per_minute": 1200}),
    )
    .await?;
    remember(server, &added["id"]).await?;
    let at = wait(server, "the block planned", |s| {
        !["recipes", "budget", "plan", "shape"]
            .iter()
            .any(|p| s["phase"] == json!(p))
    })
    .await?;
    let got = modj(server, "local b = storage.blocks.list[storage.block] rcon.print(helpers.table_to_json({rate = b and b.block and b.block.rate, said = b and b.warning, why = b and b.why}))").await?;
    println!("  {got} {at}");
    let said = got["said"].as_str().unwrap_or("");
    check!(
        T,
        got["rate"].as_f64().is_some_and(|r| r > 2.0 && r < 20.0)
            && said.contains("built for that")
            && said.contains("one block beside this bus makes")
            && !said.contains(" at ("),
        "built for what one block carries, and said: {got}"
    );

    // The reason said is what stopped the next size up, not the biggest one tried (each size's check stood in for here).
    let next = modj(server, &format!("{} local C = mod('block_check') local top = spec.plan.steps[spec.goal] local per = top.yield * top.per_s spec.upto = 3 * per \
        local search, start, step = Sh.start(spec), C.start, C.step C.start = function() return {{}} end \
        C.step = function(w) w.result = {{rate = search.count == 1 and per or search.count * per * 0.75, limit = {{kind = 'inserter', what = 'the inserter', x = 0, y = 0}}}} return true end \
        local ok, err = pcall(function() for _ = 1, 100000 do if Sh.step(search) then break end end end) C.start, C.step = start, step assert(ok, err) \
        local b = search.block rcon.print(helpers.table_to_json({{rate = b.rate / per, why = mod('words.init').say(b.instead_of.why), want = string.format('%.2f', 1.5 * per)}}))",
        spec_lua(RED, &["iron-plate", "copper-plate"], "function() return true end"))).await?;
    check!(
        T,
        next["rate"].as_f64() == Some(1.0)
            && next["why"]
                .as_str()
                .zip(next["want"].as_str())
                .is_some_and(|(w, x)| w.contains(x)),
        "the next size's reason: {next}"
    );
    Ok(())
}
