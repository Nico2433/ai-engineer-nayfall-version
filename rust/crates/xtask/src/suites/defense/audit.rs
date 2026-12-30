//! Pieces and ammo are moved, never made or lost; and what stops, counts as free or is reported matches what happened.
use super::*;

/// `rec`, `e`, `s`, and `tally`: every item of every quality the engineer holds, wears or has on the ground round it, with the
/// equipment in `grid` and the vehicles given.
const PRELUDE: &str = "local rec = storage.engineers[0] local e = rec.entity local s = e.surface \
local function tally(grid, vehicles) local out = {} \
  local function add(name, quality, n) local k = name .. '/' .. quality out[k] = (out[k] or 0) + n end \
  local function inv(i) if i then for _, st in ipairs(i.get_contents()) do add(st.name, st.quality, st.count) end end end \
  inv(e.get_main_inventory()) inv(e.get_inventory(defines.inventory.character_ammo)) \
  if grid then for _, q in ipairs(grid.equipment) do add(q.prototype.take_result.name, q.quality.name, 1) end end \
  for _, v in ipairs(vehicles or {}) do inv(v.get_inventory(defines.inventory.car_ammo)) inv(v.get_inventory(defines.inventory.car_trunk)) end \
  for _, i in ipairs(s.find_entities_filtered{type = 'item-entity', position = e.position, radius = 20}) do add(i.stack.name, i.stack.quality.name, i.stack.count) end \
  return out end";

async fn ask(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{PRELUDE} {code}")).await
}

pub(super) async fn audit(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    let mut feed = Feed::new(server.game("defense-audit"));
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    set_kit(server, false).await?;
    arm_changes_nothing_in_a_look(server, &feed).await?;
    grid_conserves(server).await?;
    estimate_moves_nothing(server).await?;
    vehicles_stop_and_are_shared(server).await?;
    built_index(server).await?;
    triggers_and_kit(server).await?;
    arm_counts_the_pack(server).await?;
    siege_filters_released(server, &feed).await?;
    shells_keep_quality(server).await?;
    spider_aim_shared(server).await?;
    searches(server, &mut feed).await?;
    repair_list(server).await?;
    Ok(())
}

/// `arm`'s searches share one set of answers each (`handcraft.look`), true only while nothing moves: whatever `arm` changes the pack
/// by is called with no look open. Asked of an `arm` that swaps a gun and crafts an armor, then of one that puts an armor on.
async fn arm_changes_nothing_in_a_look(server: &Server, feed: &Feed) -> R<()> {
    let case = "defense/audit-look";
    ask(server, "_G.look_seen = {calls = {}, inside = {}} _G.look_was = {} \
        for _, at in ipairs({{'crafts', 'order'}, {'worn', 'exchange'}, {'util', 'move_stack'}, {'arms', 'unload_unsafe'}}) do \
          local m, name = mod(at[1]), at[2] local f = m[name] _G.look_was[#_G.look_was + 1] = {m, name, f} \
          m[name] = function(...) _G.look_seen.calls[name] = true if rawget(mod('handcraft'), 'looking') then _G.look_seen.inside[name] = true end return f(...) end end \
        rcon.print(helpers.table_to_json({ok = true}))").await?;
    for (pack, gun) in [
        (
            "e.get_main_inventory().insert{name = 'iron-plate', count = 40} e.get_main_inventory().insert{name = 'submachine-gun'}",
            "submachine-gun",
        ),
        (
            "e.get_main_inventory().insert{name = 'heavy-armor'}",
            "pistol",
        ),
    ] {
        ask(server, &format!("mod('crafts').stop(rec) mod('crafts').resume(rec) e.clear_items_inside() {pack} e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name = 'pistol'}} \
            e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name = 'firearm-magazine', count = 100}} rcon.print(helpers.table_to_json({{ok = true}}))")).await?;
        let said = tool(feed, "defense", json!({"action": "arm"})).await?;
        check!(
            case,
            said["equipped"]["weapons"].to_string().contains(gun),
            "armed with the {gun}: {said}"
        );
    }
    let seen = ask(server, "for _, w in ipairs(_G.look_was) do w[1][w[2]] = w[3] end rcon.print(helpers.table_to_json(_G.look_seen)) _G.look_seen, _G.look_was = nil, nil \
        mod('crafts').stop(rec) mod('crafts').resume(rec) e.clear_items_inside()").await?;
    check!(
        case,
        ["order", "exchange"]
            .iter()
            .all(|n| seen["calls"][n] == true),
        "the arms did craft, put on and move: {seen}"
    );
    check!(
        case,
        seen["inside"].as_array().is_some_and(Vec::is_empty) || seen["inside"] == json!({}),
        "nothing is changed while a look is open: {seen}"
    );
    Ok(())
}

/// The grid plan with one item at two qualities, and a layout that only fits once the pieces are moved: every item of every quality
/// is there afterwards, and what stayed in kept its charge.
async fn grid_conserves(server: &Server) -> R<()> {
    let case = "defense/audit-grid";
    let two = ask(server, "e.clear_items_inside() e.insert{name = 'modular-armor'} local armor = e.get_inventory(defines.inventory.character_armor) armor[1].set_stack{name = 'modular-armor'} local grid = armor[1].grid \
        grid.put{name = 'solar-panel-equipment', quality = 'uncommon'} grid.put{name = 'solar-panel-equipment', quality = 'uncommon'} grid.put{name = 'battery-equipment', quality = 'uncommon'} \
        e.insert{name = 'battery-equipment', count = 1} e.insert{name = 'solar-panel-equipment', count = 2} e.insert{name = 'energy-shield-equipment', count = 1} \
        local before = tally(grid) local fitted = mod('defense').h.grid_fill(grid, e.get_main_inventory()) \
        rcon.print(helpers.table_to_json({before = before, after = tally(grid), fitted = fitted, pieces = #grid.equipment}))").await?;
    check_eq!(
        case,
        two["after"],
        two["before"],
        "every item of every quality, before and after: {two}"
    );
    check!(
        case,
        two["pieces"].as_i64().is_some_and(|n| n > 3),
        "something was fitted: {two}"
    );
    // Batteries in columns 1 and 3 leave no two free columns for the exoskeleton: the grid is laid out again round them.
    println!("audit grid two: {two}");
    let tight = ask(server, "e.clear_items_inside() local armor = e.get_inventory(defines.inventory.character_armor) armor.clear() armor[1].set_stack{name = 'modular-armor'} local grid = armor[1].grid \
        for _, x in ipairs({1, 3}) do local q = grid.put{name = 'battery-equipment', position = {x, 1}} q.energy = 1000000 end \
        e.insert{name = 'exoskeleton-equipment'} e.insert{name = 'solar-panel-equipment', count = 13} \
        local before = tally(grid) mod('defense').h.grid_fill(grid, e.get_main_inventory()) \
        local charge, legs = 0, 0 for _, q in ipairs(grid.equipment) do if q.type == 'battery-equipment' then charge = charge + q.energy end if q.name == 'exoskeleton-equipment' then legs = legs + 1 end end \
        rcon.print(helpers.table_to_json({before = before, after = tally(grid), charge = charge, legs = legs}))").await?;
    check_eq!(
        case,
        tight["after"],
        tight["before"],
        "nothing made or lost by the new layout: {tight}"
    );
    check!(
        case,
        tight["legs"] == 1 && tight["charge"] == 2_000_000,
        "the exoskeleton fits and the batteries keep their charge: {tight}"
    );
    println!("audit grid tight: {tight}");
    modl(server, &format!("{PRELUDE} e.get_inventory(defines.inventory.character_armor).clear() e.clear_items_inside() rcon.print(1)")).await?;
    Ok(())
}

/// Weighing two cars for a clear moves nothing; only the one chosen is loaded, as it is boarded, and no magazine is made or lost.
async fn estimate_moves_nothing(server: &Server) -> R<()> {
    let case = "defense/audit-estimate";
    const COUNT: &str = "local function held(i) return i and i.get_item_count('firearm-magazine') or 0 end \
        local cars = storage.audit_cars rcon.print(helpers.table_to_json({pack = held(e.get_main_inventory()), gun = held(e.get_inventory(defines.inventory.character_ammo)), \
        a = held(cars[1].get_inventory(defines.inventory.car_ammo)) + held(cars[1].get_inventory(defines.inventory.car_trunk)), \
        b = held(cars[2].get_inventory(defines.inventory.car_ammo)) + held(cars[2].get_inventory(defines.inventory.car_trunk))}))";
    modl(server, &format!("{PRELUDE} rec.job = nil e.clear_items_inside() e.teleport({{0, 0}}) storage.audit_cars = {{}} \
        for i = 1, 2 do local c = s.create_entity{{name = 'car', position = {{4 * i, 6}}, force = e.force}} c.insert{{name = 'coal', count = 5}} storage.audit_cars[i] = c end \
        e.insert{{name = 'firearm-magazine', count = 200}} storage.audit_nest = s.create_entity{{name = 'biter-spawner', position = {{80, 0}}, force = 'enemy'}} rcon.print(1)")).await?;
    let before = ask(server, COUNT).await?;
    let plan = ask(server, "local P = mod('clear_vehicle') P.tune.wreck_limit = 100 local best, why = P.vehicle_plan(rec, {storage.audit_nest}) P.tune.wreck_limit = 0.6 \
        storage.audit_plan = best rcon.print(helpers.table_to_json({chosen = best ~= nil, why = why}))").await?;
    check!(case, plan["chosen"] == true, "a car takes it: {plan}");
    let weighed = ask(server, COUNT).await?;
    check_eq!(
        case,
        weighed,
        before,
        "nothing moved by the estimate: {weighed}"
    );
    let loaded = ask(server, &format!("local P = mod('clear_vehicle') local job = {{plan = storage.audit_plan, group = {{storage.audit_nest}}}} P.board_load(rec, job) P.board_load(rec, job) {COUNT}")).await?;
    let n = |v: &Value, k: &str| v[k].as_i64().unwrap_or(-1);
    let total = |v: &Value| {
        ["pack", "gun", "a", "b"]
            .iter()
            .map(|k| n(v, k))
            .sum::<i64>()
    };
    check_eq!(
        case,
        total(&loaded),
        total(&before),
        "magazines conserved: {loaded}"
    );
    check!(
        case,
        (n(&loaded, "a") > 0) != (n(&loaded, "b") > 0),
        "one car loaded, the other left alone: {loaded}"
    );
    modl(server, &format!("{PRELUDE} for _, c in ipairs(storage.audit_cars) do c.destroy() end storage.audit_nest.destroy() storage.audit_cars, storage.audit_plan, storage.audit_nest = nil, nil, nil e.clear_items_inside() rcon.print(1)")).await?;
    Ok(())
}

/// A stopped job forgets where a spidertron was walking; a vehicle another engineer's job is on isn't free; a removed engineer
/// leaves a spidertron's targeting as its owner had it.
async fn vehicles_stop_and_are_shared(server: &Server) -> R<()> {
    let case = "defense/audit-vehicles";
    let r = ask(server, "local J = mod('jobs') local route = mod('vehicle_route') rec.job = nil e.teleport({0, 0}) \
        local spider = s.create_entity{name = 'spidertron', position = {6, 0}, force = e.force} spider.set_driver(e) spider.autopilot_destination = {60, 0} \
        rec.job = {kind = 'walk', describe = 'x'} J.cancel(rec) local stopped = spider.autopilot_destination == nil spider.set_driver(nil) \
        local other = mod('engineer').create(77, s, e.force, {x = 0, y = 20}, {1, 1, 1}, 'Other', 771) \
        local free = route.free_for(rec, spider) other.job = {kind = 'steps', current = {kind = 'ride', vehicle = spider}} local taken = route.free_for(rec, spider) \
        local own = route.free_for(other, spider) other.job = {kind = 'clear', plan = {vehicle = spider}} local planned = route.free_for(rec, spider) \
        other.job = {kind = 'steps', aside_upkeep = {kind = 'ride', vehicle = spider}} local upkeep = route.free_for(rec, spider) other.job = nil \
        local was = spider.vehicle_automatic_targeting_parameters was.auto_target_without_gunner = true spider.vehicle_automatic_targeting_parameters = was \
        other.defense = {aim = {vehicle = spider, was = was}} spider.vehicle_automatic_targeting_parameters = {auto_target_with_gunner = false, auto_target_without_gunner = false} \
        local body = other.entity.unit_number storage.arm_priority = storage.arm_priority or {} storage.arm_priority[body] = {name = 'small-biter', tick = 0} \
        mod('roster').remove_engineer(771) \
        local dies = mod('engineer').create(78, s, e.force, {x = 0, y = 24}, {1, 1, 1}, 'Dies', 781) local dead = dies.entity.unit_number storage.arm_priority[dead] = {name = 'small-biter', tick = 0} \
        dies.entity.die() local forgot = storage.arm_priority[dead] == nil mod('roster').remove_engineer(781) \
        local restored = spider.vehicle_automatic_targeting_parameters.auto_target_without_gunner spider.destroy() \
        rcon.print(helpers.table_to_json({stopped = stopped, free = free, taken = taken, own = own, planned = planned, upkeep = upkeep, restored = restored, gone = storage.engineers[771] == nil, pruned = storage.arm_priority[body] == nil, forgot = forgot}))").await?;
    check_eq!(
        case,
        r,
        json!({"stopped":true,"free":true,"taken":false,"own":true,"planned":false,"upkeep":false,"restored":true,"gone":true,"pruned":true,"forgot":true}),
        "{r}"
    );
    Ok(())
}

/// `owned()` (its by-type index) names what a full walk of `rec.built` does: after more is built, after one dies and one is mined.
async fn built_index(server: &Server) -> R<()> {
    let case = "defense/audit-owned";
    let r = ask(server, r###"local H, B = mod("defense").h, mod("build_site") local saved, index = rec.built, rec.built_index rec.built, rec.built_index = {}, nil
e.teleport({0, 0}) e.clear_items_inside() local made = {}
local function put(name, x) local c = s.create_entity{name = name, position = {x, 20}, force = e.force} made[#made + 1] = c B.registered(rec, c) return c end
local types = {["ammo-turret"] = true, container = true}
local function same() local want = {} for _, c in pairs(rec.built) do if c.valid and types[c.type] and c.surface == e.surface then want[#want + 1] = c.unit_number end end
  table.sort(want) local got = {} for _, c in ipairs(H.owned(rec, types)) do got[#got + 1] = c.unit_number end
  return #want == #got and table.concat(want, ",") == table.concat(got, ","), #got end
local out = {}
local a, b = put("gun-turret", 4), put("wooden-chest", 8) put("small-electric-pole", 12) out[1] = {same()}
local c = put("gun-turret", 16) out[2] = {same()}
a.die() b.mine{inventory = e.get_main_inventory()} out[3] = {same()}
for _, x in ipairs(made) do if x.valid then x.destroy() end end rec.built, rec.built_index = saved, index
rcon.print(helpers.table_to_json(out))"###).await?;
    check_eq!(
        case,
        r,
        json!([[true, 2], [true, 3], [true, 1]]),
        "as the walk, at every step: {r}"
    );
    Ok(())
}

/// A craft-item technology is still credited from the engineer's own crafts, and the kit's yes-or-no on turrets matches the
/// valuation it replaced.
async fn triggers_and_kit(server: &Server) -> R<()> {
    let case = "defense/audit-cheap";
    let r = ask(server, r###"local A, T, H = mod("arms"), mod("triggers"), mod("handcraft") local out = {}
for _, n in ipairs({0, 1}) do local held = function(i) return i == "gun-turret" and n or 0 end
  local recipe = e.force.recipes["gun-turret"] local was = recipe.enabled
  for _, on in ipairs({false, true}) do recipe.enabled = on out[#out + 1] = A.available(e.force, "ammo-turret", held) == (A.item_for(e.force, "ammo-turret", held, e) ~= nil) end
  recipe.enabled = was end
local tech, item for name, t in pairs(prototypes.technology) do local tr = t.research_trigger
  if tr and tr.type == "craft-item" and (not tech or name < tech) and e.force.technologies[name].enabled then tech, item = name, type(tr.item) == "table" and tr.item.name or tr.item end end
local ft = e.force.technologies[tech] local was = ft.researched ft.researched = false
for _, p in pairs(ft.prerequisites) do p.researched = true end
local before = T.progress(e.force, tech) local recipe
for name, p in pairs(prototypes.recipe) do if H.makes(p, item) > 0 and (not recipe or name == item) then recipe = name end end
rec.queued = {[recipe] = 1} T.update(rec, {})
out[#out + 1] = ft.researched or T.progress(e.force, tech) > before ft.researched = was
rcon.print(helpers.table_to_json(out))"###).await?;
    check_eq!(case, r, json!([true, true, true, true, true]), "{r}");
    Ok(())
}

/// A gun with a few better rounds still loaded, over several passes (what a pass queues is put in the pack before the next one): the
/// plain ones are made only while the pack holds few of them (they were made ten more a pass, for ever: a thousand magazines, and all
/// the wood of a Lignumis start with them). Once there is a fight's worth of plain ones they are loaded in place of the few (A: under
/// `ENOUGH` rounds gives way), and the two kinds are not traded back.
async fn arm_counts_the_pack(server: &Server) -> R<()> {
    let case = "defense/audit-ammo";
    let r = ask(server, r###"local D, C = mod("defense"), mod("crafts") local out = {} local main = e.get_main_inventory()
local g, a = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
for _, held in ipairs({0, 30}) do C.stop(rec) C.resume(rec) main.clear() g.clear() a.clear()
  g[1].set_stack{name = "pistol", count = 1} a[1].set_stack{name = "piercing-rounds-magazine", count = 2}
  if held > 0 then main.insert{name = "firearm-magazine", count = held} end main.insert{name = "iron-plate", count = 200}
  local passes = {}
  for i = 1, 5 do D.arm(rec, {quiet = true}) local n = C.queued(rec, "firearm-magazine")
    passes[i] = {loaded = a[1].valid_for_read and a[1].name, makes = n > 0}
    C.stop(rec) C.resume(rec) if n > 0 then main.insert{name = "firearm-magazine", count = n} end end
  out[#out + 1] = passes end
C.stop(rec) C.resume(rec) main.clear() g.clear() a.clear()
g[1].set_stack{name = "pistol", count = 1} a[1].set_stack{name = "firearm-magazine", count = 4} main.insert{name = "piercing-rounds-magazine", count = 2}
local fired = {}
for i = 1, 5 do D.arm(rec, {quiet = true}) fired[i] = a[1].valid_for_read and a[1].name
  if a[1].valid_for_read and a[1].count > 1 then a[1].count = a[1].count - 1 end end
out[#out + 1] = fired
C.stop(rec) C.resume(rec) main.clear() rcon.print(helpers.table_to_json(out))"###).await?;
    let pass = |loaded: &str, makes: bool| json!({"loaded": loaded, "makes": makes});
    let better = pass("piercing-rounds-magazine", true);
    let plain = pass("firearm-magazine", false);
    // (The edge itself: the loaded kind fired a magazine down after each pass changes once, where it falls under `ENOUGH`.)
    let (few, other) = ("firearm-magazine", "piercing-rounds-magazine");
    // (The first pass to load them still tops them up.)
    let topped = pass("firearm-magazine", true);
    check_eq!(
        case,
        r,
        json!([
            [better, topped, plain, plain, plain],
            [plain, plain, plain, plain, plain],
            [few, few, other, other, other]
        ]),
        "{r}"
    );
    Ok(())
}

/// A job holding a siege's filtered turrets, ended half way by `stop` or by another job: every turret back to targeting as it likes.
async fn siege_filters_released(server: &Server, feed: &Feed) -> R<()> {
    let case = "defense/audit-siege-release";
    const HELD: &str = r###"e.teleport({0, 0}) storage.audit_turrets = storage.audit_turrets or {s.create_entity{name = "gun-turret", position = {4, 4}, force = e.force}, s.create_entity{name = "gun-turret", position = {8, 4}, force = e.force}}
rec.job = nil mod("jobs").start(rec, "walk", {x = 60, y = 0}) mod("core.turret_filter").set(storage.audit_turrets, {"small-biter", "medium-biter"})
rec.job.aside = {kind = "clear", describe = "a siege", siege = {filtered = {storage.audit_turrets[1], storage.audit_turrets[2]}}} rcon.print(helpers.table_to_json({ok = true}))"###;
    const TURRETS: &str = r###"local out = {} for i, t in ipairs(storage.audit_turrets) do out[i] = {#t.priority_targets, t.ignore_unprioritised_targets} end
rcon.print(helpers.table_to_json({turrets = out, job = rec.job and rec.job.kind or "none"}))"###;
    let free = json!([[0, false], [0, false]]);
    ask(server, HELD).await?;
    let held = ask(server, TURRETS).await?;
    check_eq!(
        case,
        held["turrets"],
        json!([[2, true], [2, true]]),
        "filtered: {held}"
    );
    feed.game.tool("stop", json!({})).await?;
    let stopped = ask(server, TURRETS).await?;
    check_eq!(case, stopped["turrets"], free, "after stop: {stopped}");
    check_eq!(case, stopped["job"], json!("none"), "stopped: {stopped}");
    ask(server, HELD).await?;
    ask(server, r###"mod("jobs").start(rec, "walk", {x = -60, y = 0}) rcon.print(helpers.table_to_json({ok = true}))"###).await?;
    let replaced = ask(server, TURRETS).await?;
    check_eq!(
        case,
        replaced["turrets"],
        free,
        "after another job: {replaced}"
    );
    modl(server, &format!("{PRELUDE} mod('jobs').cancel(rec) for _, t in ipairs(storage.audit_turrets) do t.destroy() end storage.audit_turrets = nil rcon.print(1)")).await?;
    Ok(())
}

/// A spidertron held by defense and by a fleet at once: its owner's targeting comes back when the last lets go, not before.
async fn spider_aim_shared(server: &Server) -> R<()> {
    let got = ask(server, "local v = s.create_entity{name = 'spidertron', position = {e.position.x + 8, e.position.y}, force = e.force} \
        local own = {auto_target_without_gunner = true, auto_target_with_gunner = false} \
        local off = {auto_target_without_gunner = false, auto_target_with_gunner = false} \
        local function is() local p = v.vehicle_automatic_targeting_parameters return p.auto_target_without_gunner and not p.auto_target_with_gunner end \
        local job, defense = rec.job, rec.defense local out = {} \
        local function held() v.vehicle_automatic_targeting_parameters = off rec.defense = {aim = {vehicle = v, was = own}} rec.job = {kind = 'clear', fleet = {{vehicle = v, was = own}}} end \
        held() mod('core.spider_aim').restore(rec) out.defense_first = is() mod('clear_fleet').release(rec.job) out.then_fleet = is() \
        held() mod('clear_fleet').release(rec.job) out.fleet_first = is() mod('core.spider_aim').restore(rec) out.then_defense = is() \
        rec.job, rec.defense = job, defense v.destroy() rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        "defense/audit-spider-aim",
        got,
        json!({"defense_first": false, "then_fleet": true, "fleet_first": false, "then_defense": true}),
        "the owner's targeting is back: {got}"
    );
    Ok(())
}

/// Shells of a quality go into a gun as they are.
async fn shells_keep_quality(server: &Server) -> R<()> {
    let got = ask(server, "e.clear_items_inside() e.insert{name = 'artillery-shell', quality = 'rare', count = 3} \
        local g = s.create_entity{name = 'artillery-turret', position = {e.position.x + 4, e.position.y}, force = e.force} \
        local put = mod('defense_shared').top_up_guns(rec, {g}, 'artillery-shell', 3) \
        local gun = '' for _, st in ipairs(g.get_inventory(defines.inventory.turret_ammo).get_contents()) do gun = gun .. st.quality .. '/' .. st.count end \
        g.destroy() rcon.print(helpers.table_to_json({put = put, gun = gun, left = e.get_item_count({name = 'artillery-shell', quality = 'rare'})}))").await?;
    check_eq!(
        "defense/audit-shells",
        got,
        json!({"put": 3, "gun": "rare/3", "left": 0}),
        "{got}"
    );
    Ok(())
}
