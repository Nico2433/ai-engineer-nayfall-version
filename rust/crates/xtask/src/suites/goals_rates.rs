//! What a craft, a machine and a drill give, asked where the player sees it (`ONLY=goals-rates`), on the natural map with powered
//! machines: chance products, productivity, and what `products_finished` counts.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run_if(wanted: bool) -> R<()> {
    if wanted {
        run().await?;
    }
    Ok(())
}

async fn run() -> R<()> {
    with_server("goals-rates", StartOptions::port(ports::GOALS), body).await
}

/// A powered centrifuge on uranium processing, and two assemblers with four productivity modules (gears; cables, two a craft).
const MACHINES: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s, f = e.surface, e.force e.teleport({0, 0}) \
    local function put(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f} end \
    local power = put('electric-energy-interface', -3, 0) power.power_production = 1e8 / 60 power.electric_buffer_size = 1e8 \
    put('substation', 4, 4) \
    f.recipes['uranium-processing'].enabled = true local c = put('centrifuge', 8.5, 0.5) c.set_recipe('uranium-processing') c.insert{name = 'uranium-ore', count = 500} \
    storage.rates_rig = {} \
    for i, r in ipairs({{'iron-gear-wheel', 'iron-plate'}, {'copper-cable', 'copper-plate'}}) do \
      f.recipes[r[1]].enabled = true \
      local a = put('assembling-machine-3', 0.5 + 4 * i, 8.5) a.set_recipe(r[1]) \
      for _ = 1, 4 do a.get_module_inventory().insert{name = 'productivity-module-3', count = 1} end \
      a.insert{name = r[2], count = 100} storage.rates_rig[i] = a end \
    rcon.print(1)";

async fn body(server: &Server) -> R<()> {
    let game = server.game("rates-test");
    server.lua("rcon.print('ok')").await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.mod_lua(MACHINES).await?;
    server.lua("game.speed = 10 rcon.print(1)").await?;
    tokio::time::sleep(Duration::from_secs(6)).await;

    // What `products_finished` counts, with a productivity bonus: items made against crafts paid for.
    let counted = server
        .mod_lua_json(
            "local out = {} for i, a in ipairs(storage.rates_rig) do local r = a.get_recipe() \
             out[i] = {finished = a.products_finished, bonus = a.productivity_bonus, \
               made = a.get_output_inventory().get_item_count(r.products[1].name), each = r.products[1].amount, \
               used = 100 - a.get_inventory(defines.inventory.crafter_input).get_item_count(r.ingredients[1].name), \
               takes = r.ingredients[1].amount} end rcon.print(helpers.table_to_json(out))",
        )
        .await?;
    println!("  products_finished: {counted}");

    // (Emptied, so it's at work when asked.)
    server
        .mod_lua("game.speed = 1 for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'centrifuge'}) do \
            c.get_output_inventory().clear() c.insert{name = 'uranium-ore', count = 50} end rcon.print(1)")
        .await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let found: Value = game
        .tool("find", json!({"name": "uranium-235"}))
        .await?
        .result;
    let made = found["made"][0].as_str().unwrap_or_default().to_string();
    // 1 in 143 crafts (0.007) of one a 12 s craft, at the centrifuge's speed 1: 0.00058 a second, not 0.083.
    check!(
        "goals-rates/chance",
        made.contains(", 0.000583/s"),
        "find's rate of a chance product: {found}"
    );

    // With +30% mining productivity: a burner drill digs 0.325 ore a second, so 120 a minute takes 7 of them, not 8, and a
    // pumpjack on a well at its normal amount gives 13 a second, not 10.
    server
        .lua("game.forces.player.mining_drill_productivity_bonus = 0.3 rcon.print(1)")
        .await?;
    let planned = game
        .tool("plan", json!({"goal": "iron-ore", "per_minute": 120}))
        .await?
        .result
        .to_string();
    check!(
        "goals-rates/drills",
        planned.contains("7 burner-mining-drill"),
        "drills planned for 120 iron ore a minute: {planned}"
    );
    let well = server
        .mod_lua(
            "local _, rec = next(storage.engineers) local s = rec.entity.surface \
             local r = s.create_entity{name = 'crude-oil', position = {20.5, 20.5}, amount = prototypes.entity['crude-oil'].normal_resource_amount} \
             rcon.print(string.format('%.2f', mod('fluid_line').well_rate('pumpjack', r, rec.entity.force)))",
        )
        .await?;
    check!(
        "goals-rates/well",
        well.trim() == "13.00",
        "a pumpjack's units a second: {well}"
    );

    // A standing machine's `productivity_bonus` leaves the recipe's research out, though its crafts get it: 20 crafts with four
    // modules (+40%) and +50% researched give 38 gears.
    server
        .mod_lua("local f = game.forces.player f.recipes['iron-gear-wheel'].productivity_bonus = 0.5 f.recipes['assembling-machine-1'].enabled = true \
             local b = game.surfaces[1].create_entity{name = 'assembling-machine-3', position = {0.5, 4.5}, force = f} b.set_recipe('iron-gear-wheel') \
             for _ = 1, 4 do b.get_module_inventory().insert{name = 'productivity-module-3', count = 1} end \
             b.insert{name = 'iron-plate', count = 40} storage.rates_b = b game.speed = 10 rcon.print(1)")
        .await?;
    // (Until it has worked through its plates: a loaded machine runs slower than the sleep allows for.)
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let busy = server
            .mod_lua("rcon.print(tostring(storage.rates_b.is_crafting()))")
            .await?;
        if busy.trim() == "false" {
            break;
        }
    }
    let bonus = server
        .mod_lua(
            "game.speed = 1 local b = storage.rates_b \
             rcon.print(b.products_finished .. ' gears, entity ' .. string.format('%.2f', b.productivity_bonus) .. ', all in ' \
               .. string.format('%.2f', mod('rates').standing_bonus(b, b.get_recipe())))",
        )
        .await?;
    check!(
        "goals-rates/standing-bonus",
        bonus.trim() == "38 gears, entity 0.40, all in 0.90",
        "modules and research on a standing assembler: {bonus}"
    );
    let planned = game
        .tool("plan", json!({"goal": "iron-ore", "per_minute": 120}))
        .await?
        .result
        .to_string();
    check!(
        "goals-rates/drills",
        planned.contains("7 burner-mining-drill"),
        "drills planned for 120 iron ore a minute: {planned}"
    );
    let well = server
        .mod_lua(
            "local _, rec = next(storage.engineers) local s = rec.entity.surface \
             local r = s.create_entity{name = 'crude-oil', position = {20.5, 20.5}, amount = prototypes.entity['crude-oil'].normal_resource_amount} \
             rcon.print(string.format('%.2f', mod('fluid_line').well_rate('pumpjack', r, rec.entity.force)))",
        )
        .await?;
    check!(
        "goals-rates/well",
        well.trim() == "13.00",
        "a pumpjack's units a second: {well}"
    );

    // With the research 600 gears a minute take 400 crafts, not 600: 7 assemblers of speed 0.5 (60 crafts a minute each), not 10.
    let planned = game
        .tool(
            "plan",
            json!({"goal": "iron-gear-wheel", "per_minute": 600}),
        )
        .await?
        .result
        .to_string();
    check!(
        "goals-rates/plan-machines",
        planned.contains("7 assembling-machine-1"),
        "assemblers planned for 600 gears a minute: {planned}"
    );
    let goal = server
        .mod_lua(
            "local G = mod('goals') local rec = storage.engineers[0] local p = G.resolve(G.game_graph(rec.entity.force, rec.entity.surface, rec.entity.position), 'iron-gear-wheel', 600, {supplied = {['iron-plate'] = true}}) \
             local e = p.recipes[#p.recipes] rcon.print(e.count .. ' ' .. e.machine .. ', ' .. string.format('%.0f', e.crafts) .. ' crafts, plates ' .. string.format('%.0f', p.raw[1].rate))",
        )
        .await?;
    check!(
        "goals-rates/goal-machines",
        goal.trim() == "7 assembling-machine-1, 400 crafts, plates 800",
        "a goal's sizing: {goal}"
    );

    // With +50% lab productivity a pack goes half as far again: the path to automation-2 takes 118 red packs, not 175.
    server
        .mod_lua("game.forces.player.laboratory_productivity_bonus = 0.5 rcon.print(1)")
        .await?;
    let packs = game
        .tool("plan", json!({"goal": "automation-2", "per_minute": 10}))
        .await?
        .result
        .to_string();
    check!(
        "goals-rates/packs",
        packs.contains("automation-science-pack: 118 needed"),
        "packs on the way with lab productivity: {packs}"
    );

    // A technology behind a disabled one can't be researched: the plan says it isn't open yet and names none to research.
    server
        .mod_lua("game.forces.player.technologies['electronics'].enabled = false rcon.print(1)")
        .await?;
    let locked = game
        .tool(
            "plan",
            json!({"goal": "assembling-machine-2", "per_minute": 10}),
        )
        .await?;
    let said = format!("{} {}", locked.result, locked.error);
    check!(
        "goals-rates/tech-disabled",
        said.contains("behind electronics, which isn't open yet") && !said.contains("automation-2"),
        "a plan behind a disabled technology: {said}"
    );

    // What is in hand is a source until it is used up: far from every patch, holding ore, a lab can still be crafted to unlock a
    // technology (it was given up as "can't be had here now").
    let held = server
        .mod_lua(
            "local rec = storage.engineers[0] local e = rec.entity for _, n in ipairs({'iron-ore', 'copper-ore', 'stone', 'coal', 'wood'}) do e.insert{name = n, count = 50} end \
             rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} local home = rec.auto.home rec.auto.home = {x = 200000, y = 200000} \
             local asked local h = {smelt_recipe = function() return nil end, search_center = function() return {x = 200000, y = 200000} end, \
               get_items = function() asked = true return nil, 'getting', true end, craft = function() asked = true end, gathers = mod('autopilot').H.gathers} \
             local t = e.force.technologies['automation-science-pack'] t.researched = false for _, r in ipairs({'lab', 'electronic-circuit', 'copper-cable', 'transport-belt', 'iron-gear-wheel'}) do e.force.recipes[r].enabled = true end \
             local _, why, code = mod('unlock').advance(rec, {}, t, h) rec.auto.home = home rcon.print(tostring(code) .. ' ' .. tostring(asked) .. ' ' .. tostring(why and mod('words.init').say(why)))",
        )
        .await?;
    check!(
        "goals-rates/held-is-a-source",
        held.trim().starts_with("nil true"),
        "a craft whose raw is only in hand: {held}"
    );
    let own = server
        .mod_lua(
            "local rec = storage.engineers[0] local e = rec.entity e.clear_items_inside() rec.held_stock = nil \
             local m = e.surface.create_entity{name = 'wooden-chest', position = {0.5, 20.5}, force = e.force} mod('built').add(rec, m) m.insert{name = 'uranium-ore', count = 1} \
             local held = mod('outside').holdings(rec) rcon.print(tostring(held('uranium-ore')) .. ' ' .. tostring(held('uranium-235')))",
        )
        .await?;
    check!(
        "goals-rates/held-in-own-chest",
        own.trim() == "true false",
        "ore in a chest of its own: {own}"
    );
    // The kept answer is dropped when the engineer puts something into a machine of its own: walked while there was no ore
    // anywhere, then the ore mined and put into its furnace.
    let later = server
        .mod_lua(
            "local rec = storage.engineers[0] local e = rec.entity e.clear_items_inside() rec.held_stock = nil \
             for _, n in ipairs({'copper-ore', 'stone', 'coal', 'wood'}) do e.insert{name = n, count = 50} end \
             rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} local home = rec.auto.home rec.auto.home = {x = 200000, y = 200000} \
             local h = {smelt_recipe = function() return nil end, search_center = function() return {x = 200000, y = 200000} end, \
               get_items = function() return nil, 'getting', true end, craft = function() end, gathers = mod('autopilot').H.gathers} \
             local t = e.force.technologies['automation-science-pack'] \
             local _, _, before = mod('unlock').advance(rec, {}, t, h) \
             local f = e.surface.create_entity{name = 'stone-furnace', position = {4, 22}, force = e.force} mod('built').add(rec, f) \
             e.insert{name = 'iron-ore', count = 50} mod('util').move_items(e.get_main_inventory(), f.get_inventory(defines.inventory.crafter_input), 'iron-ore') \
             local _, _, after = mod('unlock').advance(rec, {}, t, h) rec.auto.home = home rcon.print(tostring(before) .. ' ' .. tostring(after))",
        )
        .await?;
    check!(
        "goals-rates/held-after-a-put",
        later.trim() == "NO_INGREDIENT nil",
        "ore put into its furnace after the walk: {later}"
    );
    plans_over_ticks(server).await?;
    // Keep-busy's science goal sized for one lab, then four are there before anything of it is built: one line at the whole
    // rate, not a second small one beside it. Once it is built, what more is needed is a line of its own.
    let sized = server
        .mod_lua(
            "local A, G = mod('autopilot'), mod('goals') local rec = storage.engineers[0] local e = rec.entity local f = e.force \
             for _, g in ipairs(G.list(rec.id)) do G.cancel(rec.id, g) end rec.auto = {fails = {}, skip = {}, skipped = {}} \
             f.research_all_technologies() local t = f.technologies['logistic-science-pack'] \
             local labs = {} for i = 1, 6 do labs[i] = e.surface.create_entity{name = 'lab', position = {-40 + 4 * i, 30}, force = f} end \
             local function w(n) local out = {labs = {}} for i = 1, n do out.labs[i] = labs[i] end return out end \
             local pack = 'automation-science-pack' local base = G.add(rec, pack, A.autonomous_rate(rec, w(1), t, pack), 'AUTONOMOUS') \
             local function said() local out = {} for _, g in ipairs(G.list(rec.id)) do if g.item == pack and g.status ~= 'CANCELLED' then out[#out + 1] = g.rate end end return table.concat(out, '+') end \
             local function reconcile(n) for _ = 1, 2 do A.reconcile_science(rec, w(n), t) local job = G.plan_wanted(rec) \
               while job do G.plan_step(rec, job) job = G.plan_wanted(rec) end end end \
             local first = said() reconcile(4) local unbuilt = said() \
             for _, g in ipairs(G.list(rec.id)) do if g.item == pack and g.status ~= 'CANCELLED' then g.block = {cells = {}} end end \
             reconcile(6) local built = said() \
             for _, g in ipairs(G.list(rec.id)) do g.block = nil G.cancel(rec.id, g) end for _, l in ipairs(labs) do l.destroy() end \
             rcon.print(first .. ' | ' .. unbuilt .. ' | ' .. built)",
        )
        .await?;
    check!(
        "goals-rates/science-one-line",
        sized.trim() == "42 | 168 | 168+84",
        "keep-busy's red science a minute, goal by goal: {sized}"
    );
    Ok(())
}

/// Goals' plans looked for over ticks (goals_planning): two engineers' at once take turns, nothing the game can take away is kept, what is
/// researched meanwhile begins them again, and the goal is the one a plan made in one go gives. A blocked goal cancelled while it is planned
/// again stays cancelled. A plan is used once, and what changes during a pass over the goals begins another.
async fn plans_over_ticks(server: &Server) -> R<()> {
    let out = server
        .mod_lua_json(
            "local G, A = mod('goals'), mod('autopilot') local rec = storage.engineers[0] local f, out = rec.entity.force, {} \
             for _, g in ipairs(G.list(rec.id)) do G.cancel(rec.id, g) end storage.goal_plans = nil \
             local item = 'chemical-science-pack' \
             local function told(g) return serpent.line({g.status, g.trace, g.tasks, g.reason}, {sortkeys = true, comment = false}):gsub(g.id, 'g') end \
             local g = G.add(rec, item, 30, 'AUTONOMOUS') local once = told(g) G.cancel(rec.id, g) \
             local other = {id = 77, owner = 77, entity = rec.entity, name = 'Other'} storage.engineers[77] = other storage.engineer_order = nil \
             G.planned(rec, item, 30) G.planned(other, 'utility-science-pack', 30) \
             local clock, took, most = 0, {}, 0 \
             local function plain(t, seen) for k, v in pairs(t) do if type(v) == 'userdata' or type(v) == 'function' then return false end \
               if type(v) == 'table' and not seen[v] then seen[v] = true if not plain(v, seen) then return false end end end return true end \
             out.plain = true \
             while clock < 20000 do clock = clock + 1 \
               for _, r in ipairs({rec, other}) do local job = G.plan_wanted(r) if job then G.plan_step(r, job) \
                 if clock % 7 == 0 then out.plain = out.plain and plain(storage.goal_plans, {}) end \
                 if job.done and not took[r.id] then took[r.id] = clock end end end \
               if took[rec.id] and took[77] then break end end \
             out.took, out.other = took[rec.id], took[77] \
             local h = G.add(rec, item, 30, 'AUTONOMOUS') out.same = told(h) == once G.cancel(rec.id, h) \
             out.once = not G.planned(rec, item, 30) storage.goal_plans = nil \
             local yes, turns = {}, nil for c = 1, 10 * out.took do local rate = c % 2 == 0 and 30 or 50 if G.planned(rec, item, rate) then yes[rate] = true end \
               local job = G.plan_wanted(rec) if job then G.plan_step(rec, job) end if yes[30] and yes[50] then turns = c break end end \
             out.turns, out.turns_in = turns ~= nil and turns <= 3 * out.took, turns \
             storage.goal_plans = nil G.planned(rec, item, 30) local j = G.plan_wanted(rec) while j do G.plan_step(rec, j) j = G.plan_wanted(rec) end \
             local k = G.add(rec, item, 80, 'AUTONOMOUS') out.other_rate = #((storage.goal_plans or {})[rec.id] or {}) == 0 G.cancel(rec.id, k) storage.goal_plans = nil \
             storage.engineers[77] = nil storage.engineer_order = nil \
             G.planned(rec, 'production-science-pack', 30) G.plan_step(rec, G.plan_wanted(rec)) \
             mod('kept').changed('research') out.begun_again = G.plan_wanted(rec) == nil \
             local b = G.add(rec, 'steam-engine', 30, 'PLAYER') G.block(rec, b, 'NO_SOURCE', 'for the test') \
             local book = storage.goals[rec.id] book.replan_at, book.replan_cursor = 0, nil storage.goal_plans = nil \
             G.replan_tick(rec, mod('autopilot').H.gathers) out.waits = b.status == 'BLOCKED' and G.plan_wanted(rec) ~= nil G.cancel(rec.id, b) \
             G.replan_now(rec, book) out.dropped = G.plan_wanted(rec) == nil G.replan_tick(rec, mod('autopilot').H.gathers) out.again = book.replan_cursor == nil and book.replan_at == 0 G.planned(rec, 'steam-engine', 30) \
             local job = G.plan_wanted(rec) while job do G.plan_step(rec, job) job = G.plan_wanted(rec) end \
             for _ = 1, 3 do book.replan_at = 0 G.replan_tick(rec, mod('autopilot').H.gathers) end out.cancelled = b.status == 'CANCELLED' \
             storage.goal_plans = nil rcon.print(helpers.table_to_json(out))",
        )
        .await?;
    println!("  plans over ticks: {out}");
    for what in [
        "plain",
        "same",
        "once",
        "turns",
        "other_rate",
        "begun_again",
        "waits",
        "dropped",
        "again",
        "cancelled",
    ] {
        check!(
            "goals-rates/plans-over-ticks",
            out[what] == json!(true),
            "{what}: {out}"
        );
    }
    check!(
        "goals-rates/plans-over-ticks",
        out["took"].as_u64().is_some_and(|n| n > 3) && out["other"].is_u64(),
        "each engineer's plan comes, over ticks: {out}"
    );
    Ok(())
}
