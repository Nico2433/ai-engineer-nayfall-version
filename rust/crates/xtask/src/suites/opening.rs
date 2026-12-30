//! Where Nauvis's fixed opening can't be built (a mod's burner drill takes what Nauvis doesn't give), or the start is behind,
//! keep-busy takes the general route; a hand-craft takes a recipe whose materials can be had, whatever its name; a technology the owner queued is served, not waited for, and on the fixed opening its packs in chests reach the labs; and a lab without power doesn't head a chain.

mod waits;

use super::util::{modl, space_age};
use crate::case;
use crate::check_eq;
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::json;

pub async fn run() -> R<()> {
    with_session("opening", async |s| {
        let mut o = StartOptions::port(ports::TRAVEL);
        o.fixture_mods.push(gold_drill_mod());
        o.space_age = space_age();
        s.server(o, async |server: &Server| cases(server).await)
            .await?;
        waits::run(s).await
    })
    .await
}

/// The burner mining drill takes a plate that nothing on Nauvis gives.
fn gold_drill_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "t111", "version": "0.0.1", "title": "t111", "author": "test", "factorio_version": "2.1"});
    let data = "local i = table.deepcopy(data.raw.item['iron-plate']) i.name = 't111-gold' data:extend{i} \
                data.raw.recipe['burner-mining-drill'].ingredients = {{type = 'item', name = 't111-gold', amount = 1}} \
                for name, takes in pairs({['t111-board'] = 't111-gold', ['t111-casing'] = 't111-board'}) do \
                  local x = table.deepcopy(data.raw.item['iron-plate']) x.name = name data:extend{x, {type = 'recipe', name = name, \
                    ingredients = {{type = 'item', name = takes, amount = 1}}, results = {{type = 'item', name = name, amount = 1}}}} end \
                data:extend{{type = 'recipe', name = 't111-board-iron', ingredients = {{type = 'item', name = 'iron-plate', amount = 1}}, \
                  results = {{type = 'item', name = 't111-board', amount = 1}}}}";
    (
        "t111".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// Flat ground on the engineer's surface with nothing on it, two labs a gap apart with a burner inserter from the first to the
/// second, and a powered pole that reaches only the second.
const LABS: &str = "local rec = storage.engineers[0] local e = rec.entity local s = e.surface \
    s.request_to_generate_chunks({0,0}, 3) s.force_generate_chunk_requests() \
    for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end \
    local t = {} for x = -40, 40 do for y = -40, 40 do t[#t+1] = {name = 'grass-1', position = {x, y}} end end pcall(s.set_tiles, t) \
    e.teleport({0, 8}) local f = e.force rec.built = {} rec.built_index = nil \
    local function put(name, x, y, dir) local v = s.create_entity{name = name, position = {x, y}, force = f, direction = dir} mod('built').add(rec, v) return v end \
    storage.a = put('lab', 0.5, 0.5) storage.b = put('lab', 4.5, 0.5) \
    local i = put('burner-inserter', 2.5, 0.5, defines.direction.west) i.insert{name = 'coal', count = 5} \
    s.create_entity{name = 'small-electric-pole', position = {6.5, 0.5}, force = f} \
    s.create_entity{name = 'electric-energy-interface', position = {9, 1}, force = f} ";

async fn wait_for(server: &Server, what: &str, code: &str) -> R<()> {
    server
        .until(what, 90.0, async || {
            Ok((modl(server, code).await?.trim() == "true").then_some(()))
        })
        .await
}

async fn cases(server: &Server) -> R<()> {
    server.mod_lua("rcon.print(1)").await?;
    server
        .mod_lua("game.surfaces.nauvis.peaceful_mode = true game.speed = 10 rcon.print(1)")
        .await?;
    server
        .game("opening")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;

    // 1. The opening can't be built: the general route, said once.
    modl(server, "mod('bridge_chat').set_busy(0, true) rcon.print(1)").await?;
    wait_for(server, "the general route", "local a = storage.engineers[0].auto rcon.print(tostring(a and a.route == 'general' and a.opening.lacking == 'burner-mining-drill'))").await?;
    let told = modl(server, "local a = storage.engineers[0].auto local n = 0 for _, l in ipairs(a.log) do if l.text:find('usual starting base', 1, true) then n = n + 1 end end rcon.print(n)").await?;
    check!("opening", told.trim() == "1", "said once: {told}");
    println!("general route taken");

    // The board's own recipe takes the gold nothing gives: the other one is chosen, and made before what takes it.
    modl(
        server,
        "mod('bridge_chat').set_busy(0, false) local rec = storage.engineers[0] if rec.job then mod('jobs').cancel(rec) end rcon.print(1)",
    )
    .await?;
    const PLAN: &str = "local rec = storage.engineers[0] local e = rec.entity \
        local raw, crafts = mod('autopilot_helpers').H.plan_crafts(e, {{'t111-casing', 2}}) local o = {} \
        for k, v in pairs(raw) do o[#o+1] = 'raw ' .. k end for _, c in ipairs(crafts) do o[#o+1] = c[1] .. ' x' .. c[2] end ";
    modl(server, "local e = storage.engineers[0].entity e.clear_items_inside() e.insert{name = 'iron-plate', count = 5} rcon.print(1)").await?;
    wait_for(server, "what can be had", "local e = storage.engineers[0].entity local _, _, unknown = mod('autopilot_helpers').H.plan_crafts(e, {{'t111-casing', 2}}) rcon.print(tostring(not unknown))").await?;
    let plan = modl(server, &format!("local e = storage.engineers[0].entity e.clear_items_inside() e.insert{{name = 'iron-plate', count = 5}} \
        {PLAN} for _, c in ipairs(crafts) do mod('crafts').order(rec, {{recipe = c[1], count = c[2], by = 'autopilot', quiet = true}}) end \
        rcon.print(table.concat(o, ', '))")).await?;
    println!("{}", plan.trim());
    check!(
        "opening",
        plan.trim() == "t111-board-iron x2, t111-casing x2",
        "the recipe whose materials can be had: {plan}"
    );
    wait_for(
        server,
        "the casings crafted",
        "rcon.print(tostring(storage.engineers[0].entity.get_item_count('t111-casing') == 2))",
    )
    .await?;
    let held = modl(server, &format!("local e = storage.engineers[0].entity e.clear_items_inside() e.insert{{name = 't111-gold', count = 2}} \
        {PLAN} rcon.print(table.concat(o, ', '))")).await?;
    check!(
        "opening",
        held.trim() == "t111-board x2, t111-casing x2",
        "what is held makes it the own way (the board has two recipes, so the game won't chain it: queued first): {held}"
    );

    // The fixed opening (kept as buildable for this case): packs waiting in a chest go into the labs before anything is built.
    modl(server, &format!("local rec = storage.engineers[0] if rec.job then mod('jobs').cancel(rec) end {LABS} \
        for _, t in pairs(f.technologies) do t.researched = false end f.technologies['automation-science-pack'].researched = true e.force.research_queue = {{'lamp'}} \
        s.create_entity{{name = 'small-electric-pole', position = {{2.5, 2.5}}, force = f}} e.clear_items_inside() \
        put('wooden-chest', -3.5, 3.5).insert{{name = 'automation-science-pack', count = 40}} \
        rec.auto.opening = {{stamp = s.index .. '|' .. mod('milestones').research_rev(f)}} mod('bridge_chat').set_busy(0, true) rcon.print(1)")).await?;
    wait_for(server, "the chest's packs in the labs", "local a = storage.engineers[0].auto local n = 0 for _, l in ipairs({storage.a, storage.b}) do n = n + l.get_inventory(defines.inventory.lab_input).get_item_count('automation-science-pack') end rcon.print(tostring(a.route == 'vanilla' and n > 0))").await?;
    println!("the fixed opening's labs filled from the chest");
    // A technology of two packs researched: the start is behind, whatever the opening could still build.
    modl(
        server,
        "storage.engineers[0].entity.force.research_all_technologies() rcon.print(1)",
    )
    .await?;
    wait_for(server, "the general route past the start", "local a = storage.engineers[0].auto rcon.print(tostring(a.route == 'general' and a.past_opening == true))").await?;
    println!("past the start: the general route");
    // Where the opening's own ore lines stand it isn't left behind (asked in one tick, the lines a stub).
    let kept = modl(server, "local rec = storage.engineers[0] local a = rec.auto local o, p = a.opening, a.ore_plan a.opening, a.past_opening, a.ore_plan = nil, nil, {} \
        mod('autopilot').route(rec) local left = a.past_opening a.opening, a.past_opening, a.ore_plan = o, true, p rcon.print(tostring(left))").await?;
    check!(
        "opening",
        kept.trim() == "nil",
        "with its ore lines up, the opening goes on past the start: {kept}"
    );
    modl(server, "mod('bridge_chat').set_busy(0, false) local a = storage.engineers[0].auto a.opening, a.past_opening = nil, nil rcon.print(1)").await?;

    // 2. and 3. on Nauvis, then on another planet.
    let other = space_age().then_some("vulcanus");
    if other.is_none() {
        case::skip("opening: on another planet", "needs TEST_SPACE_AGE=1");
    }
    for planet in ["nauvis"].into_iter().chain(other) {
        let on = modl(server, &format!("mod('bridge_chat').set_busy(0, false) local rec = storage.engineers[0] if rec.job then mod('jobs').cancel(rec) end \
            local s = game.planets['{planet}'].surface or game.planets['{planet}'].create_surface() rec.entity.teleport({{0, 8}}, s) rcon.print(rec.entity.surface.name)")).await?;
        check_eq!(
            "opening",
            on.trim(),
            planet,
            "the engineer is on the planet of this pass"
        );
        // 3. The head of the chain has no power: one pole connects it.
        modl(server, &format!("{LABS} e.force.research_all_technologies() \
            for _, n in ipairs({{'lamp', 'logistic-science-pack', 'logistics-2', 'toolbelt'}}) do e.force.technologies[n].researched = false end rcon.print(1)")).await?;
        let pole = modl(server, "local rec = storage.engineers[0] e = rec.entity e.clear_items_inside() e.insert{name = 'small-electric-pole', count = 2} \
            e.force.research_queue = {'lamp'} local a = mod('cells').in_lab(rec, mod('autopilot').survey(rec), e.force.technologies.lamp, mod('autopilot_helpers').H, '(test)') \
            storage.job = a rcon.print(a and a.describe or 'nil')").await?;
        println!("{planet}: {}", pole.trim());
        check!(
            "opening",
            pole.contains("giving a lab power"),
            "a pole for the head without power on {planet}: {pole}"
        );
        modl(server, "local rec = storage.engineers[0] mod('jobs').start(rec, storage.job.kind, storage.job.args) rcon.print(1)").await?;
        wait_for(
            server,
            "the head powered",
            "rcon.print(tostring(storage.a.is_connected_to_electric_network()))",
        )
        .await?;

        // 2. Somebody else's research under way: the labs are filled for it, the one asked for waits its turn in the queue.
        let filled = modl(server, "local rec = storage.engineers[0] local e = rec.entity if rec.job then mod('jobs').cancel(rec) end \
            e.insert{name = 'automation-science-pack', count = 20} local f = e.force \
            local a = mod('autopilot_routes').carry_out(rec, mod('autopilot').survey(rec), {kind = 'research', tech = 'toolbelt', key = 't'}) \
            rcon.print(tostring(a and a.describe) .. ' | ' .. tostring(f.current_research.name) .. ' | ' .. #f.research_queue)").await?;
        println!("{planet}: {}", filled.trim());
        check!(
            "opening",
            filled.contains("filling the lab") && filled.contains("| lamp | 1"),
            "the labs are filled for the one under way on {planet}, the queue untouched: {filled}"
        );
        // Under way with a pack nothing here makes: said, and the step left for now.
        let lacking = modl(server, "local rec = storage.engineers[0] local f = rec.entity.force for _, l in ipairs({storage.a, storage.b}) do l.get_inventory(defines.inventory.lab_input).clear() end \
            rec.entity.clear_items_inside() f.research_queue = {} f.technologies['logistic-science-pack'].researched = true f.research_queue = {'logistics-2'} \
            local a, why, give_up, code = mod('autopilot_routes').carry_out(rec, mod('autopilot').survey(rec), {kind = 'research', tech = 'toolbelt', key = 't'}) \
            rcon.print(tostring(a) .. ' | ' .. tostring(give_up and mod('words.init').say(give_up)) .. ' | ' .. tostring(code))").await?;
        println!("{planet}: {}", lacking.trim());
        check!(
            "opening",
            lacking.contains("UNDER_WAY") && lacking.contains("logistics-2"),
            "nothing makes its pack: {lacking}"
        );
    }
    Ok(())
}
