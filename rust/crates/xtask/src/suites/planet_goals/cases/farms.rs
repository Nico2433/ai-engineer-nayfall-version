//! Goals fed by planting.
use super::*;

// Lignumis's wood: trees give 4 a mine, a peat tile 0.45 (a 10% by-product), so gathering wood hand-mines trees and the peat that
// comes in meanwhile stays small. Peat counted as it rises in the engineer's inventory while its job is about wood; the first
// machine-made pack's game minute is noted.
pub(super) const WOOD_PEAT_MAX: f64 = 100.0;
pub(super) const WOOD_FIRST_PACK: f64 = 25.0;

// A goal for a plant's product says it harvests existing plants (the executor waits for growing ones and never plants or replants a
// farm), and never claims drills or a line.
pub(super) const HARVESTS: &str = r"harvests existing [\w-]+(, [\w-]+)* near home and waits for growing ones; nothing plants or replants them";

pub(super) fn plant_goal(g: &Got, item: &str, plant: &str) -> Option<String> {
    let c = g.created;
    let (reason, fed, by_hand) = (
        or(&c["reason"], ""),
        or(&c["fed"], ""),
        or(&c["why_by_hand"], ""),
    );
    let text = format!("{reason} {fed} {by_hand}");
    if !is_match(
        &format!(
            r"NOT_MADE: {item} is harvested from existing [^;]*{plant}[^;]* near home \(nothing plants or replants them\), so it can't be a goal yet"
        ),
        &reason,
    ) {
        return Some(format!(
            "wanted NOT_MADE harvested from existing {plant}, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !is_match(HARVESTS, &fed) || !is_match(HARVESTS, &by_hand) {
        return Some(format!(
            "wanted fed and why_by_hand to say it harvests existing plants: {} | {}",
            s(&c["fed"]),
            s(&c["why_by_hand"])
        ));
    }
    if is_match("its own drills|self-running|by the main bus", &text) {
        return Some(format!("claims a line: {text}"));
    }
    if !is_match(r"To farm it with an agricultural tower: \S", &reason) {
        return Some(format!(
            "wanted the reason to say what farming it lacks: {}",
            s(&c["reason"])
        ));
    }
    (g.plants_lost > 0).then(|| format!("{} plants destroyed while still growing", g.plants_lost))
}

// Farms (farm.lua): the farm goal's state as the probe reads it (its tower, chest, seeds, power, frozen).
pub(super) const FARM_PROBE: &str = concat!(
    r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal "#,
    r#"for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.farm then goal = x end end "#,
    r#"if not goal then rcon.print("{}") return end local F, S = goal.farm, goal.farm.site "#,
    r#"local o = {status = goal.status, seeds = F.out_of_seeds and mod("words.init").say(F.out_of_seeds) or "", seed_goal = F.seed_goal or "", harvested = F.harvested, chest_max = F.chest_max or 0, growing = F.growing or 0, left = F.seeds_left or 0, "#,
    r#"bonus = S and S.bonus or 0, cells = S and S.cells or 0, others = {}, chest = {}, tower = false, "#,
    r#"auto = rec.auto and rec.auto.status or "", crafting = rec.crafting and true or false, queue = rec.entity.crafting_queue_size, "#,
    r#"paused_s = math.max(0, math.floor(((rec.auto and rec.auto.pause_until or 0) - game.tick) / 60))} "#,
    r#"if S then local t = s.find_entities_filtered{name = F.entity, position = S.tower, radius = 0.6}[1] o.tower = t ~= nil "#,
    r#"if t then local ok, fr = pcall(function() return t.frozen end) o.frozen = ok and fr or false o.powered = (not F.electric) or t.is_connected_to_electric_network() "#,
    r#"o.in_tower = t.get_inventory(defines.inventory.agricultural_tower_input).get_item_count(F.seed) o.at = t.position end "#,
    r#"local c = s.find_entities_filtered{type = "container", force = "player", position = S.chest, radius = 0.5}[1] "#,
    r#"if c then for _, it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do o.chest[it.name] = (o.chest[it.name] or 0) + it.count end end "#,
    r#"local ins = s.find_entities_filtered{type = "inserter", force = "player", position = S.inserter, radius = 0.5}[1] "#,
    r#"if ins then local fi = ins.get_fuel_inventory() local f = fi and fi.get_contents()[1] o.inserter = (f and (f.name .. "=" .. f.count) or "no fuel") .. "#,
    r#"(ins.held_stack.valid_for_read and (", holding " .. ins.held_stack.name) or "") end "#,
    r#"local ok = {} local names = {} for _, n in ipairs(F.products) do names[#names + 1] = n end "#,
    // (The tower also harvests the wild plants of other kinds in its area: their products are a harvest too.)
    r#"for _, w in ipairs(S and S.wild or {}) do local pr = prototypes.entity[w].mineable_properties for _, x in ipairs(pr and pr.products or {}) do names[#names + 1] = x.name end end "#,
    r#"for _, n in ipairs(names) do ok[n] = true local it = prototypes.item[n] local r = it and it.spoil_result if r then ok[r.name] = true end end "#,
    r#"local stray = {} for n in pairs(o.chest) do if not ok[n] then stray[#stray + 1] = n end end table.sort(stray) if #stray > 0 then o.stray = stray end "#,
    r#"for _, x in pairs(s.find_entities_filtered{area = F.area, force = "player"}) do local ty = x.type "#,
    r#"if not x.prototype.hidden and ty ~= "agricultural-tower" and ty ~= "inserter" and ty ~= "container" and ty ~= "electric-pole" and ty ~= "character" then o.others[#o.others + 1] = x.name end end end "#,
    r#"if #o.others == 0 then o.others = nil end o.wild = S and S.wild rcon.print(helpers.table_to_json(o))"#,
);

/// Prints the farm's chest and tower whenever they change (what the harvest does over the run).
pub(super) fn farm_watch(state: &mut State, p: &mut Value, min: f64) {
    let chest = if p["chest"].is_null() {
        "{}".into()
    } else {
        wire::stringify(&p["chest"])
    };
    let now = format!(
        "chest {chest}, inserter {}, engineer {}, tower seeds {}, growing {}, harvested {}",
        or(&p["inserter"], "-"),
        or(&p["auto"], "-"),
        or(&p["in_tower"], "-"),
        s(&p["growing"]),
        s(&p["harvested"])
    );
    if now != state.farm_seen {
        println!("  farm [{min:.1}m]: {now}");
    }
    state.farm_seen = now;
}

// A fluid line's state: its pump and what it pumps, its pipes, its machine (frozen?), parts that freeze and aren't kept warm
// (site.needs_heat without a heat source or the compat pack's heating), farm goals.
pub(super) const FLUID_PROBE: &str = concat!(
    r#"local M = {} M.FL = mod('fluid_line') "#,
    r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal, farms = nil, 0 "#,
    r#"for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.fluid then goal = x end if x.farm then farms = farms + 1 end end "#,
    r#"local o = {farms = farms, pipes = 0, cold_parts = 0} local F = goal and goal.block and goal.block.fluid "#,
    r#"if F then local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 0.6}[1] o.pump = pump ~= nil "#,
    r#"o.source = pump and pump.get_fluid_source_fluid() or nil "#,
    r#"for _, p in ipairs(F.pipes) do if s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] then o.pipes = o.pipes + 1 end end "#,
    r#"local m = s.find_entities_filtered{name = F.machine.entity, position = F.machine.position, radius = 0.6}[1] o.foundry = m ~= nil "#,
    r#"if m then local ok, fr = pcall(function() return m.frozen end) o.frozen = ok and fr or false o.lava = m.get_fluid_count("lava") o.made = m.products_finished end "#,
    r#"for _, x in pairs(s.find_entities_filtered{area = goal.block.area, force = "player"}) do if x.type ~= "character" and not x.prototype.hidden and not M.FL.warm(s, x.name, x.position, 0) then o.cold_parts = o.cold_parts + 1 end end "#,
    r#"local t = goal.tasks[#goal.tasks - 1] o.built = t and t.status o.build_reason = t and t.reason "#,
    r#"local code, why, st = M.FL.diagnose(rec, goal, true) local ok = not (code and st) o.connected = ok o.why = why and mod('words.init').say(why) end rcon.print(helpers.table_to_json(o))"#,
);

pub(super) const FED_FARM: &str = r"^planted by a tower \([\w-]+(, not placed yet| at \{.*\})\); seeds: (finite \(\d+ [\w-]+ left(, about as many harvests)?\)|self-seeding)$";

/// A farm run's expectation: an ACTIVE farm goal at creation (fed honest), a tower placed outside other machines' way, warm,
/// seeded, its harvest counted; then `more` (planet specifics).
pub(super) fn farm_goal(g: &Got, seed: &str, more: fn(&Value) -> Option<String>) -> Option<String> {
    let c = g.created;
    if c["status"] != "ACTIVE" {
        return Some(format!(
            "wanted an ACTIVE farm goal, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    let fed = or(&c["fed"], "");
    if !is_match(FED_FARM, &fed) {
        return Some(format!(
            "wanted fed to say planted by a tower and how the seeds go: {}",
            s(&c["fed"])
        ));
    }
    if is_match("self-running|its own drills", &fed) {
        return Some(format!("claims a line: {fed}"));
    }
    let p = g.probe;
    if !truthy(&p["tower"]) {
        return Some(format!("no tower placed yet ({} {})", g.status, g.reason));
    }
    if truthy(&p["others"]) {
        let others: Vec<String> = list(&p["others"]).iter().map(s).collect();
        return Some(format!(
            "other machines in the farm's area: {}",
            others.join(", ")
        ));
    }
    if truthy(&p["frozen"]) {
        return Some("the tower is frozen".into());
    }
    if p["powered"] == json!(false) {
        return Some("the tower has no power".into());
    }
    if !positive(&p["growing"]) && !positive(&p["in_tower"]) && !positive(&p["harvested"]) {
        return Some(format!("no {seed} in the tower or planted yet"));
    }
    if g.plants_lost > 0 {
        return Some(format!(
            "{} plants destroyed while still growing",
            g.plants_lost
        ));
    }
    more(p)
}

pub(super) fn gleba_farm(p: &Value) -> Option<String> {
    if p["powered"] != json!(true) {
        return Some("the tower isn't powered".into());
    }
    if !positive(&p["chest_max"]) {
        return Some(format!(
            "no yumako harvested into the chest yet (harvested {}, growing {}, in tower {}, chest {})",
            s(&p["harvested"]),
            s(&p["growing"]),
            s(&p["in_tower"]),
            s(&p["chest"])
        ));
    }
    if truthy(&p["stray"]) {
        let wild: Vec<String> = list(&p["wild"]).iter().map(s).collect();
        let wild = wild.join(", ");
        let stray: Vec<String> = list(&p["stray"]).iter().map(s).collect();
        return Some(format!(
            "the farm's chest holds more than the tower's harvest (yumako, the wild {}, their spoilage): {}",
            if wild.is_empty() { "none" } else { &wild },
            stray.join(", ")
        ));
    }
    None
}

pub(super) fn obsidiax_farm(p: &Value) -> Option<String> {
    if !positive(&p["chest_max"]) {
        return Some(format!(
            "no iron-rock-bacteria harvested into the chest yet (harvested {}, growing {}, chest {})",
            s(&p["harvested"]),
            s(&p["growing"]),
            s(&p["chest"])
        ));
    }
    if !positive(&p["bonus"]) {
        return Some(format!(
            "the site has no frozen cells (bonus {}): the compat pack's preference wasn't used",
            s(&p["bonus"])
        ));
    }
    if !positive(&p["chest"]["ice"]) {
        return Some(format!(
            "no ice in the chest from frozen cells yet (chest {})",
            s(&p["chest"])
        ));
    }
    // (Said when they run out, or: a goal making more from lava was added with the farm, which then isn't out of seeds.)
    if !or(&p["seeds"], "").starts_with("no more iron-rock-seed: ")
        && or(&p["seed_goal"], "").is_empty()
    {
        return Some(format!(
            "seeds running out not reported (seeds left {}, \"{}\")",
            s(&p["left"]),
            s(&p["seeds"])
        ));
    }
    // (Ice is Obsidiax's extra from a tower harvest on frozen ground.)
    let stray: Vec<String> = list(&p["stray"])
        .iter()
        .map(s)
        .filter(|n| n != "ice")
        .collect();
    (!stray.is_empty()).then(|| {
        format!(
            "the farm's chest holds more than the harvest: {}",
            stray.join(", ")
        )
    })
}
