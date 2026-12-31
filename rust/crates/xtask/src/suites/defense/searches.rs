//! What combat asks of the map and the chests: a chest nobody may be sent to takes no gear, a ghost stops no rocket, and a plan that
//! reads a quality is one the fetch can carry out.
use super::*;

/// `rec`, `e`, `s`, an empty pack on flat ground at (0, 0), nothing of ours or the enemy's about, and `chest(x, y, {item, count, quality})`.
const PRELUDE: &str = "local rec = storage.engineers[0] local e = rec.entity local s = e.surface mod('jobs').cancel(rec) \
for _, x in pairs(s.find_entities_filtered{force = {e.force, 'enemy'}}) do if x.valid and x.type ~= 'character' then x.destroy() end end \
e.clear_items_inside() e.teleport({0, 0}) rec.memory = nil storage.pings = {} storage.request_points = {} storage.find_index = nil \
local function chest(x, y, ...) local c = s.create_entity{name = 'steel-chest', position = {x, y}, force = e.force} \
  for _, stack in ipairs({...}) do c.insert{name = stack[1], count = stack[2], quality = stack[3]} end return c end ";

async fn ask(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{PRELUDE} {code}")).await
}

pub(super) async fn searches(server: &Server, feed: &mut Feed) -> R<()> {
    feed.poll().await?;
    brief_tells_trees_by_a_tower(server).await?;
    stow_asks_may_name(server).await?;
    better_names_what_take_moves(server).await?;
    better_names_nobody_elses(server).await?;
    ghost_stops_no_rocket(server).await?;
    fetch_takes_the_quality(server, feed).await?;
    modl(server, "local rec = storage.engineers[0] mod('jobs').cancel(rec) rec.memory = nil rec.entity.clear_items_inside() rcon.print(1)").await?;
    Ok(())
}

/// A tower's crop is left out of the brief; a tree and a rock standing in its area are no crop.
async fn brief_tells_trees_by_a_tower(server: &Server) -> R<()> {
    // (The map has trees of its own: what the brief tells with the tree and the rock there, without the tower and with it.)
    let got = ask(server, "local function told() local out = {} for _, n in ipairs(mod('world_facts').nature(s, {x = 40, y = 40})) do \
          if n.name == 'tree-01' or n.name == 'huge-rock' then out[n.name] = n.n end end return out end \
        local tree = s.create_entity{name = 'tree-01', position = {45.5, 40.5}} local rock = s.create_entity{name = 'huge-rock', position = {35.5, 40.5}} \
        local bare = told() local tower = s.create_entity{name = 'agricultural-tower', position = {40.5, 40.5}, force = e.force} \
        local by = told() tower.destroy() tree.destroy() rock.destroy() rcon.print(helpers.table_to_json({bare = bare, by = by}))").await?;
    check_eq!(
        "defense/searches-brief",
        got["by"],
        got["bare"],
        "a tree and a rock inside a tower's area are told of: {got}"
    );
    println!("searches brief: trees and rocks by a tower are told of");
    Ok(())
}

/// With no chest named or pointed at, spare gear goes into none, however near: it asks for a kit chest.
async fn stow_asks_may_name(server: &Server) -> R<()> {
    let got = ask(server, "local plain = chest(8.5, 0.5) e.insert{name = 'battery-equipment', count = 1} \
        local ok, why = pcall(mod('kit').stow, rec, {items = {{item = 'battery-equipment', count = 1}}}) \
        local held = e.get_item_count('battery-equipment') local there = plain.get_item_count('battery-equipment') \
        e.clear_items_inside() plain.destroy() rcon.print(helpers.table_to_json({ok = ok, why = serpent.line(why), held = held, there = there}))").await?;
    check!(
        "defense/searches-stow",
        got["ok"] == json!(false)
            && got["why"].as_str().is_some_and(|w| w.contains("kit chest"))
            && got["held"] == json!(1)
            && got["there"] == json!(0),
        "{got}"
    );
    println!("searches stow: no chest named, none taken; a kit chest is asked for");
    Ok(())
}

/// `arm` names a chest to take better gear from only for what a plain `take` gets out of it: not for another quality.
async fn better_names_what_take_moves(server: &Server) -> R<()> {
    let got = ask(server, "local a = chest(3.5, 0.5, {'modular-armor', 1, 'uncommon'}) \
        local odd = table.concat(mod('defense_shared').better(rec, {}) or {}, '; ') \
        local b = chest(8.5, 0.5, {'modular-armor', 1}) storage.find_index = nil \
        local plain = table.concat(mod('defense_shared').better(rec, {}) or {}, '; ') a.destroy() b.destroy() \
        rcon.print(helpers.table_to_json({odd = odd, plain = plain}))").await?;
    check!(
        "defense/searches-better",
        !got["odd"].as_str().unwrap_or("?").contains("modular-armor"),
        "an uncommon armor alone isn't named to be taken: {got}"
    );
    check_match!(
        "defense/searches-better",
        got["plain"].as_str().unwrap_or("?"),
        r"modular-armor x1 in the steel-chest at \(8.5, 0.5\)",
        "{got}"
    );
    println!("searches better: names only what take moves");
    Ok(())
}

/// The better armor in another engineer's chest, or in one a goal reserves, is not named; the same armor in a chest of nobody's is.
async fn better_names_nobody_elses(server: &Server) -> R<()> {
    for (whose, theirs) in [
        (
            "another engineer",
            "local two = mod('engineer').create(2, s, e.force, {x = -20, y = 0}, {1, 0, 0}, 'Two') two.built = {[c.unit_number] = c} \
             local function done() two.entity.destroy() storage.engineers[two.id] = nil storage.engineer_order = nil end",
        ),
        (
            "a goal",
            "storage.goals = storage.goals or {} local had = storage.goals[99] \
             storage.goals[99] = {list = {{status = 'ACTIVE', surface = s.name, block = {area = {left_top = {x = 2, y = -1}, right_bottom = {x = 5, y = 2}}}}}} \
             local function done() storage.goals[99] = had end",
        ),
    ] {
        let got = ask(server, &format!("local c = chest(3.5, 0.5, {{'modular-armor', 1}}) {theirs} \
            local function told() storage.find_index = nil if storage.base_supply then storage.base_supply.res = nil end \
              return table.concat(mod('defense_shared').better(rec, {{}}) or {{}}, '; ') end \
            local alone = told() local b = chest(8.5, 0.5, {{'modular-armor', 1}}) local beside = told() done() c.destroy() b.destroy() \
            rcon.print(helpers.table_to_json({{alone = alone, beside = beside}}))")).await?;
        check!(
            "defense/searches-better",
            !got["alone"]
                .as_str()
                .unwrap_or("?")
                .contains("modular-armor"),
            "the armor in the chest of {whose} isn't named: {got}"
        );
        check_match!(
            "defense/searches-better",
            got["beside"].as_str().unwrap_or("?"),
            r"modular-armor x1 in the steel-chest at \(8.5, 0.5\)",
            "beside the chest of {whose}, the free one is: {got}"
        );
    }
    println!("searches better: nobody else's chest is named");
    Ok(())
}

/// A ghost of ours inside the blast is nothing to hit.
async fn ghost_stops_no_rocket(server: &Server) -> R<()> {
    let got = ask(server, &format!("{ATOMIC} local c = chest(6.5, 6.5, {{'atomic-bomb', 1}}) mod('memory').designate(rec, c, 'kit') \
        s.create_entity{{name = 'entity-ghost', inner_name = 'stone-wall', position = {{92, 10}}, force = e.force}} \
        local plan, why = mod('clear_estimate').choose(rec, {{}}, nests) c.destroy() \
        rcon.print(helpers.table_to_json({{method = plan and plan.method or 'none', why = why}}))")).await?;
    check_eq!(
        "defense/searches-ghost",
        got["method"],
        json!("atomic"),
        "{got}"
    );
    println!("searches ghost: a ghost refuses no rocket");
    Ok(())
}

/// The launcher in hand and two nests 90 tiles off.
const ATOMIC: &str = "e.get_inventory(defines.inventory.character_guns)[1].set_stack{name = 'rocket-launcher'} \
local nests = {} for _, p in ipairs({{90, 0}, {96, 6}}) do nests[#nests + 1] = s.create_entity{name = 'biter-spawner', position = p, force = 'enemy'} end ";

/// What a plan finds in a chest at another quality, the fetch takes: the atomic rocket is fired, the car gets its fuel.
async fn fetch_takes_the_quality(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/searches-rocket";
    server.lua("game.speed=5 rcon.print(1)").await?;
    ask(server, &format!("{ATOMIC} local c = chest(6.5, 6.5, {{'atomic-bomb', 1, 'uncommon'}}) mod('memory').designate(rec, c, 'kit') rcon.print(1)")).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 93, "y": 3})).await?;
    check!(case, started.ok, "it starts: {}", started.error);
    feed.until(server, "the atomic clear", 300.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    check!(
        case,
        result["atomic"]["used"] == json!(true),
        "the uncommon rocket was fetched and fired: {result} {:?}",
        feed.of("job_failed").last()
    );
    println!("searches rocket: an uncommon one is fetched and fired");

    let case = "defense/searches-fuel";
    ask(server, "local c = chest(6.5, 6.5, {'coal', 20}, {'solid-fuel', 7, 'uncommon'}) mod('memory').designate(rec, c, 'storage') \
        storage.search_car = s.create_entity{name = 'car', position = {-6, 0}, force = e.force} rcon.print(1)").await?;
    let done = feed.count("job_done");
    let drive = feed.game.tool("drive", json!({"x": -30, "y": 0})).await?;
    check!(case, drive.ok, "the chest's fuel is found: {}", drive.error);
    feed.until(server, "the drive", 120.0, |f| f.count("job_done") > done)
        .await?;
    let fuel = modj(server, "local c = storage.search_car local burner = c.burner local got = {} \
        for _, st in ipairs(c.get_fuel_inventory().get_contents()) do got[#got + 1] = st.name .. '/' .. st.quality end \
        local now = burner.currently_burning if now then got[#got + 1] = now.name.name .. '/' .. now.quality.name end \
        c.destroy() storage.search_car = nil rcon.print(helpers.table_to_json(got))").await?;
    check!(
        case,
        fuel.to_string().contains("solid-fuel/uncommon"),
        "the better fuel, at the quality the chest holds it: {fuel}"
    );
    println!("searches fuel: fetched at the quality held");
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}
