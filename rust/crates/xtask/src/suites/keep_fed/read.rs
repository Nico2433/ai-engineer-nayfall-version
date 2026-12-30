//! Scenes that play what was only read in the code (`.local/clean-030/feed-build-0-1.md`, step 0). They print what came out,
//! tab-separated after `read`, and fail only when a scene can't be made; the step that mends a fault makes its case assert.
use super::{T, WINDOW};
use crate::server::Server;
use crate::suites::util::{int, modj, modl, tick, wait_ticks};
use crate::{R, check};
use serde_json::{Value, json};

/// A burner lab, which no prototype of the game or the owner's mods has for sure.
pub(super) fn burner_lab() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-burner-lab","version":"0.0.1","title":"burner lab fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local lab = table.deepcopy(data.raw.lab.lab)
lab.name = "aie-burner-lab"
lab.energy_source = {type = "burner", fuel_categories = {"chemical"}, effectivity = 1, fuel_inventory_size = 1}
data:extend{lab}
"#;
    (
        "aie-burner-lab".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

pub(super) const PRELUDE: &str = "local s, rec = game.surfaces[1], storage.engineers[0] local e, f = rec.entity, rec.entity.force \
    local function own(name, x, y) local m = assert(s.create_entity{name = name, position = {x, y}, force = f}, name) \
      mod('core.built').add(rec, m) rec.built = rec.built or {} rec.built[m.unit_number] = m return m end ";

/// Nothing left of the cases before: no machines, no goals, no orders' jobs, an empty pack.
pub(super) const WIPE: &str = "mod('jobs').cancel(rec) rec.held_order = nil e.teleport({0, 0}) e.clear_items_inside() \
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end \
    rec.built, rec.own_view, storage.goals, storage.sources_seen = {}, nil, {}, nil \
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true} rcon.print(1)";

/// Three gear assemblers of one goal, the plates carried.
const SKIP_SET: &str = "for _, n in ipairs({'automation'}) do f.technologies[n].researched = true end \
    storage.m = {} for i, x in ipairs({0.5, 4.5, 8.5}) do storage.m[i] = own('assembling-machine-1', x, 0.5) storage.m[i].set_recipe('iron-gear-wheel') end \
    s.create_entity{name = 'electric-energy-interface', position = {4, 5}, force = f} s.create_entity{name = 'substation', position = {4, 3}, force = f} \
    local kit = {inserter = 'inserter', pole = 'small-electric-pole', chest = 'wooden-chest', long = 'long-handed-inserter'} \
    local goal = {id = 'g1', kind = 'automate', item = 'iron-gear-wheel', recipe = 'iron-gear-wheel', rate = 30, surface = s.name, origin = 'PLAYER', \
      status = 'ACTIVE', made = 0, units = {}, samples = {}, trace = {}, kit = kit, \
      tasks = {{id = 't1', kind = 'BUILD', status = 'COMPLETE', target = 'iron-gear-wheel', item = 'iron-gear-wheel', rate = 30, count = 3, machine = 'assembling-machine-1'}, \
        {id = 't2', kind = 'VERIFY', status = 'PENDING', target = 'iron-gear-wheel', rate = 30, recipe = 'iron-gear-wheel'}}, block = {placed = true, kit = kit, m = {1, 0, 0, 1}, \
      cells = {{x = 0.5, y = 0.5}, {x = 4.5, y = 0.5}, {x = 8.5, y = 0.5}}, machines = {'assembling-machine-1', 'assembling-machine-1', 'assembling-machine-1'}, \
      recipes = {'iron-gear-wheel', 'iron-gear-wheel', 'iron-gear-wheel'}, outputs = {}, poles = {{x = 0.5, y = 2.5}, {x = 4.5, y = 2.5}, {x = 8.5, y = 2.5}}}} \
    for _, p in ipairs(goal.block.poles) do own('small-electric-pole', p.x, p.y) end \
    storage.goals = {[0] = {next = 2, list = {goal}}} e.insert{name = 'iron-plate', count = 300} rcon.print(1)";

/// The goal asked as keep-busy asks it and its job started with keep-busy's note of it; then the first machine is given another
/// recipe, as a player would while the engineer walks.
const SKIP_TRIP: &str = "local goals = mod('goals') local goal = goals.get(0, 'g1') mod('jobs').cancel(rec) e.teleport({-8, 0}) e.clear_items_inside() e.insert{name = 'iron-plate', count = 300} \
    for _, m in ipairs(storage.m) do m.set_recipe('iron-gear-wheel') m.get_inventory(defines.inventory.crafter_input).clear() end \
    local a, why = mod('cells').decide(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H) \
    local plan = {} for _, st in ipairs(a and a.args.steps or {}) do plan[#plan + 1] = st.action .. ' ' .. tostring(st.item) .. ' x' .. tostring(st.count) .. ' at ' .. st.x end \
    if a then local info = a.info or {} info.what = a.describe mod('jobs').start(rec, a.kind, a.args, info) storage.m[1].set_recipe('copper-cable') end \
    rcon.print(helpers.table_to_json{plan = plan, why = why and mod('words.init').say(why), status = goal.status})";
const SKIP_AFTER: &str = "local goal = mod('goals').get(0, 'g1') local o = {plates = {}, status = goal.status, reason = goal.reason and tostring(goal.reason.text or goal.reason), \
    waiting = goal.waiting and tostring(goal.waiting), checked = goal.parts_checked, tick = game.tick, fails = rec.auto.fails['goal:g1'], busy = rec.job ~= nil} \
    for i, m in ipairs(storage.m) do o.plates[i] = m.get_inventory(defines.inventory.crafter_input).get_item_count('iron-plate') + m.get_output_inventory().get_item_count('iron-gear-wheel') * 2 + m.products_finished * 2 end \
    local said = {} for _, l in ipairs(rec.auto.log or {}) do said[#said + 1] = l.text end o.said = said \
    rcon.print(helpers.table_to_json(o))";

/// The other two hold plates: only the one that rests is short.
const SKIP_WAITS: &str = "local goal = mod('goals').get(0, 'g1') mod('jobs').cancel(rec) storage.m[1].set_recipe('iron-gear-wheel') \
    for i = 2, 3 do storage.m[i].get_inventory(defines.inventory.crafter_input).insert{name = 'iron-plate', count = 60} end \
    mod('cells').decide(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H) \
    local told = 0 for _, l in ipairs(rec.auto.log or {}) do if l.text:find('into the machine at', 1, true) then told = told + 1 end end \
    rcon.print(helpers.table_to_json{status = goal.status, waiting = goal.waiting and mod('words.init').say(goal.waiting.text), told = told})";

/// A lab far off with no pack, the packs held, spitters about it: all in one tick, so nothing moves. The plan is read, not started.
const SAFE: &str = "f.technologies['logistic-science-pack'].researched = false local tech = f.technologies['logistic-science-pack'] \
    f.research_queue = {} f.add_research(tech) e.insert{name = 'automation-science-pack', count = 50} \
    local lab = own('lab', 45.5, 0.5) s.create_entity{name = 'substation', position = {45, 4}, force = f} \
    s.create_entity{name = 'electric-energy-interface', position = {48, 4}, force = f} local foes = {} \
    for i = 0, 39 do local p = s.find_non_colliding_position('behemoth-spitter', {30 + i % 8 * 2, -8 + math.floor(i / 8) * 4}, 10, 0.5) \
      foes[#foes + 1] = s.create_entity{name = 'behemoth-spitter', position = p, force = 'enemy'} end \
    local asked = mod('knowledge.calm').may(e, lab.position, 'work') local level, v = asked.code or 'safe', asked.v rec.auto.left_for_death = nil local from = #(rec.auto.log or {}) \
    local w = {labs = {lab}, burner_labs = {}, count = {}, red_labs = {}} \
    local ok, a, why = pcall(mod('cells').in_lab, rec, w, tech, mod('autopilot_helpers').H) \
    local plan = {} for _, st in ipairs(ok and a and a.args.steps or {}) do plan[#plan + 1] = st.action .. ' ' .. tostring(st.item) .. ' x' .. tostring(st.count) .. ' at ' .. st.x end \
    local ok2, a2 = pcall(mod('cells').in_lab, rec, w, tech, mod('autopilot_helpers').H) \
    local told = 0 for i, l in ipairs(rec.auto.log or {}) do if i > from and l.text:find('sure death', 1, true) then told = told + 1 end end \
    local clock = helpers.create_profiler() for i = 1, 100 do mod('knowledge.calm').may(e, lab.position, 'work') end clock.stop() \
    for _, x in ipairs(foes) do x.destroy() end rcon.print({'', 'calm.may 100 times with 40 foes: ', clock}) \
    rcon.print(helpers.table_to_json{level = level, units = v and v.units, damage = v and math.floor(v.damage), pool = v and math.floor(v.pool), plan = plan, why = why and mod('words.init').say(why), err = not ok and tostring(a) or nil, powered = lab.is_connected_to_electric_network(), told = told})";

/// The lab near and safe, its packs only in a chest the walk to is sure death, none carried. All in one tick: nothing moves.
const FAR: &str = "f.technologies['logistic-science-pack'].researched = false local tech = f.technologies['logistic-science-pack'] \
    f.research_queue = {} f.add_research(tech) local lab = own('lab', -20.5, 0.5) local chest = own('wooden-chest', 45.5, 0.5) \
    chest.insert{name = 'automation-science-pack', count = 50} local foes = {} \
    s.create_entity{name = 'substation', position = {-20, 4}, force = f} s.create_entity{name = 'electric-energy-interface', position = {-23, 4}, force = f} \
    for i = 0, 39 do local p = s.find_non_colliding_position('behemoth-spitter', {30 + i % 8 * 2, -8 + math.floor(i / 8) * 4}, 10, 0.5) \
      foes[#foes + 1] = s.create_entity{name = 'behemoth-spitter', position = p, force = 'enemy'} end \
    local C = mod('knowledge.calm') local way, to = C.may(e, chest.position, 'work').code or 'safe', C.may(e, lab.position, 'work').code or 'safe' \
    local from = #(rec.auto.log or {}) rec.auto.left_for_death = nil \
    local function steps(a) local t = {} for _, st in ipairs(a and a.args.steps or {}) do t[#t + 1] = st.action .. ' ' .. tostring(st.item) end return t end \
    local w = {labs = {lab}, burner_labs = {}, count = {}, red_labs = {}} \
    local a, why = mod('cells').in_lab(rec, w, tech, mod('autopilot_helpers').H) mod('cells').in_lab(rec, w, tech, mod('autopilot_helpers').H) \
    local told = 0 for i, l in ipairs(rec.auto.log or {}) do if i > from and l.text:find('sure death', 1, true) then told = told + 1 end end \
    local memory = mod('memory') local order for _, o in ipairs(memory.keeping(rec)) do order = o end \
    rec.keep_at, rec.own_view, storage.sources_seen = nil, nil, nil local k = mod('autopilot_keep').action(rec) \
    local o = {way = way, to = to, lab = steps(a), why = why and mod('words.init').say(why), told = told, keep = steps(k), note = order and order.keep.missing} \
    for _, x in ipairs(foes) do x.destroy() end rcon.print(helpers.table_to_json(o))";

/// With the three machines a fourth cell of the goal's that makes their plates: an empty furnace (no ore anywhere: no insert can make any).
const NONE_SET: &str = "local b = storage.goals[0].list[1].block storage.m[4] = own('stone-furnace', -5, -5) \
    b.cells[4], b.machines[4], b.recipes[4] = {x = -5.5, y = -5.5}, 'stone-furnace', 'iron-plate' \
    b.poles[4] = {x = -5.5, y = -3.5} own('small-electric-pole', -5.5, -3.5) e.clear_items_inside() rcon.print(1)";
const NONE_WHOLE: &str = "local ok, err = pcall(mod('goals').parts_left, rec, mod('goals').get(0, 'g1')) rcon.print(ok and 'whole' or tostring(err))";
/// The trip is planned to take the furnace's plates, and they are gone when the engineer gets there: no insert gets any.
const NONE_TRIP: &str = "local goals = mod('goals') local goal = goals.get(0, 'g1') mod('jobs').cancel(rec) e.teleport({-8, 0}) e.clear_items_inside() \
    for i = 1, 3 do storage.m[i].get_inventory(defines.inventory.crafter_input).clear() end \
    local out = storage.m[4].get_output_inventory() out.clear() out.insert{name = 'iron-plate', count = 100} \
    local a, why = mod('cells').decide(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H) \
    local plan = {} for _, st in ipairs(a and a.args.steps or {}) do plan[#plan + 1] = st.action end \
    if a then local info = a.info or {} info.what = a.describe mod('jobs').start(rec, a.kind, a.args, info) end out.clear() \
    rcon.print(helpers.table_to_json{plan = plan, why = why and mod('words.init').say(why), status = goal.status})";

/// Two burner drills on coal that drop into each other, coal carried.
const LOOP_SET: &str = "for x = -11, -6 do for y = 4, 7 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
    storage.m = {own('burner-mining-drill', -9, 5), own('burner-mining-drill', -7, 5)} \
    storage.m[1].direction = defines.direction.east storage.m[2].direction = defines.direction.west e.insert{name = 'coal', count = 500} \
    rcon.print(tostring(storage.m[1].drop_target == storage.m[2]) .. ' ' .. tostring(storage.m[2].drop_target == storage.m[1]))";
const LOOP_LOOK: &str = "rcon.print(helpers.table_to_json{pack = e.get_item_count('coal'), a = storage.m[1].get_fuel_inventory().get_item_count('coal'), \
    b = storage.m[2].get_fuel_inventory().get_item_count('coal')})";

/// A player's: two drills that fuel each other, with plenty, and an empty furnace. No coal in the pack, the force's production not to be taken from.
const SPARE_SET: &str = "for x = -11, -6 do for y = 4, 7 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
    local function put(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f} end \
    storage.m = {put('burner-mining-drill', -9, 5), put('burner-mining-drill', -7, 5), put('stone-furnace', -8, 0)} \
    storage.m[1].direction = defines.direction.east storage.m[2].direction = defines.direction.west \
    for i = 1, 2 do storage.m[i].get_fuel_inventory().insert{name = 'coal', count = 40} end rcon.print(1)";
const SPARE_LOOK: &str = "local o = {} for i, m in ipairs(storage.m) do o[i] = m.get_fuel_inventory().get_item_count('coal') end rcon.print(helpers.table_to_json(o))";

/// The ore under the second drill of a pair is used up, both are out.
const DRY_SET: &str = "for x = -11, -9 do for y = 4, 7 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
    storage.m = {own('burner-mining-drill', -9, 5), own('burner-mining-drill', -7, 5)} \
    storage.m[1].direction = defines.direction.east storage.m[2].direction = defines.direction.west e.insert{name = 'coal', count = 200} rcon.print(1)";

const LABFUEL_SET: &str = "f.technologies['logistic-science-pack'].researched = false f.research_queue = {} f.add_research('logistic-science-pack') \
    storage.m = {own('aie-burner-lab', -8.5, 0.5)} e.insert{name = 'coal', count = 100} e.insert{name = 'automation-science-pack', count = 100} rcon.print(1)";
const LABFUEL_LOOK: &str = "local lab = storage.m[1] rcon.print(helpers.table_to_json{packs = lab.get_inventory(defines.inventory.lab_input).get_item_count('automation-science-pack'), \
    fuel = lab.get_fuel_inventory().get_item_count('coal'), burning = lab.burner.remaining_burning_fuel > 0, coal = e.get_item_count('coal')})";

/// Twelve empty labs, a research of six packs (the first by name), each pack carried.
const LABS_SET: &str = "local names = {} for n, t in pairs(f.technologies) do if t.enabled and #t.research_unit_ingredients == 6 and not t.prototype.research_trigger then names[#names + 1] = n end end \
    table.sort(names) local tech = assert(f.technologies[names[1]], 'no research of six packs') \
    local function known(t) for _, p in pairs(t.prerequisites) do if not p.researched then known(p) p.researched = true end end end known(tech) \
    f.research_queue = {} assert(f.add_research(tech), 'not queued') \
    for i = 0, 11 do own('lab', -14.5 + i % 6 * 4, -10.5 + math.floor(i / 6) * 5) end \
    for _, i in ipairs(tech.research_unit_ingredients) do e.insert{name = i.name, count = 200} assert(e.get_item_count(i.name) >= 200, i.name) end rcon.print(tech.name)";
/// The order's next action, asked in one tick: the labs its inserts go to.
const LABS_PLAN: &str = "mod('jobs').cancel(rec) e.teleport({0, 0}) rec.keep_at = nil local a = mod('autopilot_keep').action(rec) \
    local labs, inserts, packs = {}, 0, {} for _, st in ipairs(a and a.args.steps or {}) do if st.action == 'insert' then inserts = inserts + 1 \
      labs[st.x .. ',' .. st.y] = true packs[st.item] = true end end \
    rcon.print(helpers.table_to_json{inserts = inserts, labs = table_size(labs), packs = table_size(packs), what = a and a.describe})";

async fn scene(server: &Server, code: &str) -> R<String> {
    modl(server, &format!("{PRELUDE}{WIPE}")).await?;
    modl(server, &format!("{PRELUDE}{code}")).await
}

async fn order(server: &Server, keep: &str, x: f64, y: f64, radius: u32) -> R<Value> {
    let r = server
        .game("keep-app")
        .tool(
            "memory",
            json!({"action": "order", "keep": keep, "x": x, "y": y, "radius": radius}),
        )
        .await?;
    check!(T, r.ok, "read: the order: {}", r.error);
    Ok(r.result["id"].clone())
}

async fn forget(server: &Server, id: Value) -> R<()> {
    let r = server
        .game("keep-app")
        .tool("memory", json!({"action": "forget", "id": id}))
        .await?;
    check!(T, r.ok, "read: revoked: {}", r.error);
    Ok(())
}

async fn idle(server: &Server) -> R<()> {
    let from = tick(server).await?;
    while modl(server, "rcon.print(storage.engineers[0].job and 1 or 0)")
        .await?
        .trim()
        != "0"
    {
        check!(
            T,
            tick(server).await? < from + WINDOW,
            "read: the trip doesn't end"
        );
        wait_ticks(server, 60).await?;
    }
    Ok(())
}

/// Red before the round was tolerant: every trip ended at the first machine, and after three the goal was blocked.
async fn feedskip(server: &Server) -> R<()> {
    scene(server, SKIP_SET).await?;
    for trip in 1..=3 {
        let plan = modj(server, &format!("{PRELUDE}{SKIP_TRIP}")).await?;
        println!("read\tfeedskip\ttrip {trip}\tplan\t{plan}");
        idle(server).await?;
        let after = modj(server, &format!("{PRELUDE}{SKIP_AFTER}")).await?;
        println!("read\tfeedskip\ttrip {trip}\tafter\t{after}");
        if trip == 1 {
            check!(
                T,
                after["plates"][0] == json!(0) && (1..3).all(|i| int(&after["plates"][i]) > 0),
                "feedskip: the two after the one that refuses are fed in the first trip: {after}"
            );
        }
        check!(
            T,
            after["status"] == "ACTIVE",
            "feedskip: one machine that refuses doesn't block the goal: {after}"
        );
    }
    let plan = modj(server, &format!("{PRELUDE}{SKIP_TRIP}")).await?;
    idle(server).await?;
    let steps = plan["plan"].to_string();
    check!(
        T,
        !steps.contains("at 0.5") && steps.contains("at 4.5"),
        "feedskip: after three refusals the machine rests and the others are fed: {plan}"
    );
    let v = modj(server, &format!("{PRELUDE}{SKIP_WAITS}")).await?;
    println!("read\tfeedskip\trests\t{v}");
    check!(
        T,
        int(&v["told"]) == 1 && v["status"] == "ACTIVE",
        "feedskip: said once, and the goal runs: {v}"
    );
    check!(
        T,
        v["waiting"]
            .as_str()
            .is_some_and(|w| w.contains("into the machine at") && w.contains("failed 3 times")),
        "feedskip: with only that one left the goal says which and why: {v}"
    );
    Ok(())
}

/// Red on dcf3af70d: the take was dropped and the trip made all the same, each insert fetching from that very chest.
async fn feedfar(server: &Server) -> R<()> {
    scene(server, "rcon.print(1)").await?;
    let id = order(server, "labs", -20.0, 0.0, 6).await?;
    let v = modj(server, &format!("{PRELUDE}{FAR}")).await?;
    println!("read\tfeedfar\t{v}");
    forget(server, id).await?;
    let none = |x: &Value| x.as_object().is_some_and(|p| p.is_empty());
    let says = |x: &Value| x.as_str().is_some_and(|w| w.contains("sure death"));
    check!(
        T,
        v["way"] == "death" && v["to"] != "death",
        "feedfar: the scene: the chest is in danger, the lab isn't: {v}"
    );
    check!(
        T,
        none(&v["lab"]) && says(&v["why"]) && v["told"] == 1,
        "feedfar: no trip to the lab while its take can't be gone to, said once: {v}"
    );
    check!(
        T,
        none(&v["keep"]) && says(&v["note"]),
        "feedfar: nor keep-fed's, and its order says why: {v}"
    );
    Ok(())
}

/// Red on dcf3af70d: the trip ended well with nothing in any machine, and the same one was planned for ever.
async fn feednone(server: &Server) -> R<()> {
    scene(server, SKIP_SET).await?;
    modl(server, &format!("{PRELUDE}{NONE_SET}")).await?;
    // (A cell added by hand without its pole raised an unexpected error at the goal's next retry, if one came before the next case.)
    let v = modl(server, &format!("{PRELUDE}{NONE_WHOLE}")).await?;
    check!(
        T,
        v.trim() == "whole",
        "feednone: the scene's block has a plan: {v}"
    );
    for trip in 1..=3 {
        let plan = modj(server, &format!("{PRELUDE}{NONE_TRIP}")).await?;
        idle(server).await?;
        let after = modj(server, &format!("{PRELUDE}{SKIP_AFTER}")).await?;
        println!("read\tfeednone\ttrip {trip}\t{plan}\t{after}");
    }
    let after = modj(server, &format!("{PRELUDE}{SKIP_AFTER}")).await?;
    check!(
        T,
        after["status"] == "BLOCKED"
            && after["reason"]
                .as_str()
                .is_some_and(|w| w.contains("iron-plate")),
        "feednone: after three trips that put nothing in the goal has heard, with the reason: {after}"
    );
    Ok(())
}

async fn keeploop(server: &Server) -> R<()> {
    let drop = scene(server, LOOP_SET).await?;
    check!(
        T,
        drop.trim() == "true true",
        "read: the drills don't feed each other: {drop}"
    );
    let id = order(server, "fuel", -8.0, 5.0, 6).await?;
    let from = tick(server).await?;
    let (mut pack, mut trips, mut put, mut fullest) = (500, 0, 0, [0, 0]);
    while tick(server).await? < from + 36000 {
        wait_ticks(server, 120).await?;
        let v = modj(server, &format!("{PRELUDE}{LOOP_LOOK}")).await?;
        let now = int(&v["pack"]);
        if now < pack {
            trips += 1;
            put += pack - now;
            println!(
                "read\tkeeploop\ttrip {trips}\tat {}\t{v}",
                tick(server).await? - from
            );
        }
        pack = now;
        fullest = [fullest[0].max(int(&v["a"])), fullest[1].max(int(&v["b"]))];
    }
    println!("read\tkeeploop\tten minutes\ttrips {trips}\tcoal put in {put}\tfullest {fullest:?}");
    let v = modj(server, &format!("{PRELUDE}{LOOP_LOOK}")).await?;
    check!(
        T,
        put == 1 && int(&v["a"]) > 0 && int(&v["b"]) > 0,
        "keeploop: one coal starts a dead loop, which then feeds itself: {put} put in, {v}"
    );
    forget(server, id).await
}

async fn keepspare(server: &Server) -> R<()> {
    scene(server, SPARE_SET).await?;
    let id = order(server, "fuel", -8.0, 3.0, 8).await?;
    let from = tick(server).await?;
    let v = loop {
        wait_ticks(server, 120).await?;
        let v = modj(server, &format!("{PRELUDE}{SPARE_LOOK}")).await?;
        if int(&v[2]) > 0 || tick(server).await? > from + 10800 {
            break v;
        }
    };
    println!("read\tkeepspare\t{} ticks\t{v}", tick(server).await? - from);
    check!(
        T,
        int(&v[2]) > 0 && int(&v[0]) >= 38 && int(&v[1]) >= 38,
        "keepspare: the furnace is fuelled, and not with the coal of a player's drills: {v}"
    );
    forget(server, id).await
}

async fn drypair(server: &Server) -> R<()> {
    scene(server, DRY_SET).await?;
    let id = order(server, "fuel", -8.0, 5.0, 6).await?;
    wait_ticks(server, WINDOW).await?;
    let v = modj(server, &format!("{PRELUDE}{LOOP_LOOK}")).await?;
    println!("read\tdrypair\tafter {WINDOW} ticks\t{v}");
    check!(
        T,
        int(&v["a"]) >= 10,
        "drypair: a drill the other no longer feeds is fuelled like any other: {v}"
    );
    forget(server, id).await
}

async fn keeplabfuel(server: &Server) -> R<()> {
    scene(server, LABFUEL_SET).await?;
    let id = order(server, "both", -8.0, 0.0, 6).await?;
    wait_ticks(server, WINDOW).await?;
    let v = modj(server, &format!("{PRELUDE}{LABFUEL_LOOK}")).await?;
    println!("read\tkeeplabfuel\tafter {WINDOW} ticks\t{v}");
    check!(
        T,
        int(&v["packs"]) > 0 && int(&v["fuel"]) > 0,
        "keeplabfuel: a burner lab kept fed gets fuel as well as packs: {v}"
    );
    forget(server, id).await
}

async fn keeplabs(server: &Server) -> R<()> {
    let tech = scene(server, LABS_SET).await?;
    let id = order(server, "labs", 0.0, -8.0, 30).await?;
    let v = modj(server, &format!("{PRELUDE}{LABS_PLAN}")).await?;
    println!("read\tkeeplabs\t{}\tone trip\t{v}", tech.trim());
    forget(server, id).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let started = std::time::Instant::now();
    feedskip(server).await?;
    let v = scene(server, SAFE).await?;
    println!("read\tfeedsafe\t{}", v.trim());
    let v = v.trim().lines().last().unwrap_or_default().to_string();
    // (Red before every round asked: the lab was in the plan.)
    let safe: Value = serde_json::from_str(v.trim()).map_err(|e| format!("{e}: {v}"))?;
    check!(
        T,
        safe["level"] == "death"
            && safe["plan"].as_object().is_some_and(|p| p.is_empty())
            && safe["why"]
                .as_str()
                .is_some_and(|w| w.contains("sure death"))
            && safe["told"] == 1,
        "feedsafe: the lab the walk to is sure death is left, and that is said once: {safe}"
    );
    feedfar(server).await?;
    feednone(server).await?;
    keeploop(server).await?;
    keepspare(server).await?;
    drypair(server).await?;
    keeplabfuel(server).await?;
    keeplabs(server).await?;
    println!("read\ttime\t{} s", started.elapsed().as_secs());
    Ok(())
}
