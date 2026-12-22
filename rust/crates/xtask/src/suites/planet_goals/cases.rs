//! The runs of the TS file, in its order, with their setups, probes, watchers and expectations.
use super::after::After;
use super::belt::{BELT_PROBE, BeltOpts};
use super::{State, is_match, modlua, or, s, truthy};
use crate::R;
use crate::suites::util::{list, num, tpl};
use engineer_core::wire;
use serde_json::{Value, json};

/// What a run reached: the goal's status and reason, its product in chests, the goal as created, and the run's own probe as last
/// read (with the wood counters the Lignumis watcher keeps).
pub struct Got<'a> {
    pub status: &'a str,
    pub reason: &'a str,
    pub chests: f64,
    pub created: &'a Value,
    pub plants_lost: usize,
    pub probe: &'a Value,
    pub wood_peat: f64,
    pub first_pack: Option<f64>,
}

/// An error text when the expectation isn't met yet (or never will be).
pub type Expect = fn(&Got) -> Option<String>;
pub type Watch = fn(&mut State, &mut Value, f64);

/// Done before the goal is added: the Lua (given the surface's name as a Lua string) and what its answer must be.
pub struct Setup {
    pub code: fn(&str) -> String,
    pub check: fn(&str) -> R<()>,
}

pub struct Run {
    pub planet: &'static str,
    pub item: &'static str,
    pub per_minute: i64,
    pub expect: Expect,
    pub why: String,
    pub minutes: Option<f64>,
    pub probe: Option<String>,
    /// The recipe the goal is pinned to (the goal tool's `recipe`).
    pub recipe: Option<&'static str>,
    pub watch: Option<Watch>,
    pub after: Option<After>,
    pub setup: Option<Setup>,
    /// Run until the expectation is met even once the goal is COMPLETE (a farm completes at its first harvest).
    pub keep_going: bool,
    /// No goal: keep-busy on from the fresh start; `item` only labels the run.
    pub keep_busy: bool,
}

fn run(
    planet: &'static str,
    item: &'static str,
    per_minute: i64,
    why: &str,
    expect: Expect,
) -> Run {
    Run {
        planet,
        item,
        per_minute,
        expect,
        why: why.into(),
        minutes: None,
        probe: None,
        recipe: None,
        watch: None,
        after: None,
        setup: None,
        keep_going: false,
        keep_busy: false,
    }
}

fn setup(code: fn(&str) -> String) -> Option<Setup> {
    Some(Setup {
        code,
        check: |_| Ok(()),
    })
}

fn checked(code: fn(&str) -> String, check: fn(&str) -> R<()>) -> Option<Setup> {
    Some(Setup { code, check })
}

fn complete(g: &Got) -> Option<String> {
    (g.status != "COMPLETE").then(|| format!("wanted COMPLETE, got {} {}", g.status, g.reason))
}

// Lignumis's steam pack needs machines that burn piped steam, which no goal builds: the goal says so at once (before, it built five
// steam assemblers that stood idle with "no input fluid" for the whole run), about the recipe it has, naming where the steam comes
// from (before, it spoke of a locked three-stage variant and space travel).
fn steam_blocked(g: &Got) -> Option<String> {
    let said = g.status == "BLOCKED"
        && g.reason
            .starts_with("UNKNOWN_CAPABILITY: the steam-assembling-machine")
        && g.reason
            .contains("the recipe moist-stromatolite-remnant-desiccation")
        && !g.reason.contains("; ");
    (!said).then(|| {
        format!(
            "wanted one BLOCKED sentence about the steam assembler and its steam, got {} {}",
            g.status, g.reason
        )
    })
}

fn produces(g: &Got) -> Option<String> {
    (!(g.chests > 0.0)).then(|| {
        format!(
            "wanted some in the goal's chests, got none ({} {})",
            g.status, g.reason
        )
    })
}

// Lignumis's wood: trees give 4 a mine, a peat tile 0.45 (a 10% by-product), so gathering wood hand-mines trees and the peat that
// comes in meanwhile stays small. Peat counted as it rises in the engineer's inventory while its job is about wood; the first
// machine-made pack's game minute is noted.
const WOOD_PEAT_MAX: f64 = 100.0;
const WOOD_FIRST_PACK: f64 = 25.0;

// A goal for a plant's product says it harvests existing plants (the executor waits for growing ones and never plants or replants a
// farm), and never claims drills or a line.
const HARVESTS: &str = r"harvests existing [\w-]+(, [\w-]+)* near home and waits for growing ones; nothing plants or replants them";

fn plant_goal(g: &Got, item: &str, plant: &str) -> Option<String> {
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
const FARM_PROBE: &str = concat!(
    r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal "#,
    r#"for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.farm then goal = x end end "#,
    r#"if not goal then rcon.print("{}") return end local F, S = goal.farm, goal.farm.site "#,
    r#"local o = {status = goal.status, seeds = F.out_of_seeds or "", seed_goal = F.seed_goal or "", harvested = F.harvested, chest_max = F.chest_max or 0, growing = F.growing or 0, left = F.seeds_left or 0, "#,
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
fn farm_watch(state: &mut State, p: &mut Value, min: f64) {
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
const FLUID_PROBE: &str = concat!(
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
    r#"local code, why, st = M.FL.diagnose(rec, goal, true) local ok = not (code and st) o.connected = ok o.why = why end rcon.print(helpers.table_to_json(o))"#,
);

const FED_FARM: &str = r"^planted by a tower \([\w-]+(, not placed yet| at \{.*\})\); seeds: (finite \(\d+ [\w-]+ left(, about as many harvests)?\)|self-seeding)$";

/// A farm run's expectation: an ACTIVE farm goal at creation (fed honest), a tower placed outside other machines' way, warm,
/// seeded, its harvest counted; then `more` (planet specifics).
fn farm_goal(g: &Got, seed: &str, more: fn(&Value) -> Option<String>) -> Option<String> {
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
    if !(num(&p["growing"]) > 0.0) && !(num(&p["in_tower"]) > 0.0) && !(num(&p["harvested"]) > 0.0)
    {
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

fn gleba_farm(p: &Value) -> Option<String> {
    if p["powered"] != json!(true) {
        return Some("the tower isn't powered".into());
    }
    if !(num(&p["chest_max"]) > 0.0) {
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

fn obsidiax_farm(p: &Value) -> Option<String> {
    if !(num(&p["chest_max"]) > 0.0) {
        return Some(format!(
            "no iron-rock-bacteria harvested into the chest yet (harvested {}, growing {}, chest {})",
            s(&p["harvested"]),
            s(&p["growing"]),
            s(&p["chest"])
        ));
    }
    if !(num(&p["bonus"]) > 0.0) {
        return Some(format!(
            "the site has no frozen cells (bonus {}): the compat pack's preference wasn't used",
            s(&p["bonus"])
        ));
    }
    if !(num(&p["chest"]["ice"]) > 0.0) {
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

/// A scripted iron patch for the fitting fixtures: every iron tile within 230 of home removed, then `body` (Lua, with `put(x, y)`
/// making an iron tile of 20,000 on free land and `s` the surface) run.
fn patch_fixture(what: &str, body: &str) -> String {
    tpl(
        concat!(
            r#"local s = game.surfaces.nauvis for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do r.destroy() end "#,
            r#"local n = 0 local function put(x, y) if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 "#,
            r#"and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end "#,
            r#"@body@ storage.sources_seen = nil rcon.print("iron within 230 removed; @what@ of " .. n .. " iron tiles made")"#,
        ),
        &[("body", &body), ("what", &what)],
    )
}

fn patch_made(what: &str, out: &str) -> R<()> {
    if is_match(r"of [1-9]\d+ iron tiles", out) {
        Ok(())
    } else {
        Err(format!("The {what} fixture couldn't be set up: {out}"))
    }
}

fn belt_watch(state: &mut State, p: &mut Value, _min: f64) {
    state.belt_hand += p["hand"].as_f64().unwrap_or(0.0);
}

fn belt_run(planet: &'static str, item: &'static str, per_minute: i64, opts: BeltOpts) -> Run {
    Run {
        minutes: Some(45.0),
        probe: Some(BELT_PROBE.into()),
        after: Some(After::Belt(opts)),
        watch: Some(belt_watch),
        ..run(
            planet,
            item,
            per_minute,
            &format!(
                "COMPLETE, a belt line: {per_minute}/min measured into its chests over a game minute, lanes apart, fuel chest refilled"
            ),
            complete,
        )
    }
}

fn far_coal_expect(g: &Got) -> Option<String> {
    let c = g.created;
    if !or(&c["fed"], "").contains("fuel from its own coal drills") {
        return Some(format!(
            "wanted fuel drills planned, got {} | {}",
            s(&c["fed"]),
            s(&c["why_by_hand"])
        ));
    }
    if g.status != "BLOCKED" {
        return Some(format!("wanted BLOCKED, got {} {}", g.status, g.reason));
    }
    if !g.reason.contains("NO_FUEL_SITE")
        || !is_match(
            r"more than the [\d.]+/s the engineer can keep in by hand: ask for at most [\d.]+/s",
            g.reason,
        )
        || !g
            .reason
            .contains("no coal patch within 20 tiles of a belt line's head")
    {
        return Some(format!(
            "wanted NO_FUEL_SITE naming the limit and the reach, got {}",
            g.reason
        ));
    }
    None
}

fn wood_probe() -> String {
    concat!(
        r#"local s = storage.engineers[0].entity.surface local f = game.forces.player local labs, fueled = 0, 0 "#,
        r#"for _, l in pairs(s.find_entities_filtered{type = "lab", force = f}) do labs = labs + 1 local fi = l.get_fuel_inventory() if fi and not fi.is_empty() then fueled = fueled + 1 end end "#,
        r#"local made = 0 for _, m in pairs(s.find_entities_filtered{type = "assembling-machine", force = f}) do local r = m.get_recipe() if r and r.name == "wood-science-pack" then made = made + m.products_finished end end "#,
        r#"local rec = storage.engineers[0] "#,
        r#"rcon.print(helpers.table_to_json({researched = f.technologies["burner-automation"].researched, labs = labs, fueled = fueled, made = made, "#,
        r#"peat = rec.entity.get_item_count("peat"), job = rec.job and rec.job.describe or "-"}))"#,
    )
    .into()
}

fn wood_watch(state: &mut State, p: &mut Value, min: f64) {
    let peat = num(&p["peat"]);
    if state.wood_last_peat >= 0.0
        && peat > state.wood_last_peat
        && or(&p["job"], "").contains("wood")
    {
        state.wood_peat += peat - state.wood_last_peat;
    }
    state.wood_last_peat = peat;
    if num(&p["made"]) > 0.0 && state.first_pack.is_none() {
        state.first_pack = Some(min);
        println!(
            "  first machine-made wood pack at {min:.1} game min (peat while gathering wood so far: {})",
            state.wood_peat
        );
    }
    p["peat_while_wood"] = json!(state.wood_peat as i64);
    p["first_pack_min"] = json!(state.first_pack);
}

fn wood_expect(g: &Got) -> Option<String> {
    let p = g.probe;
    if g.wood_peat >= WOOD_PEAT_MAX {
        return Some(format!(
            "{} peat came in while gathering wood (wanted under {WOOD_PEAT_MAX}: wood from trees)",
            g.wood_peat
        ));
    }
    if !truthy(&p["researched"]) {
        return Some(format!(
            "burner-automation not researched (labs {}, fueled {}; {} {})",
            s(&p["labs"]),
            s(&p["fueled"]),
            g.status,
            g.reason
        ));
    }
    if !(num(&p["labs"]) > 0.0) {
        return Some("no lab built".into());
    }
    if !(num(&p["made"]) > 0.0) {
        return Some(format!(
            "no wood packs made by assemblers yet ({} {})",
            g.status, g.reason
        ));
    }
    if let Some(at) = g.first_pack.filter(|at| *at > WOOD_FIRST_PACK) {
        return Some(format!(
            "the first machine-made pack came at {at:.1} game min (wanted under {WOOD_FIRST_PACK})"
        ));
    }
    produces(g)
}

fn obsidiax_auto(g: &Got) -> Option<String> {
    if g.plants_lost > 0 {
        return Some(format!(
            "{} rock plants destroyed while still growing",
            g.plants_lost
        ));
    }
    if !is_match(HARVESTS, &or(&g.created["fed"], "")) {
        return Some(format!(
            "wanted fed to say it harvests existing plants, got {}",
            s(&g.created["fed"])
        ));
    }
    produces(g)
}

fn obsidiax_fluid(g: &Got) -> Option<String> {
    let c = g.created;
    if c["status"] != "ACTIVE" {
        return Some(format!(
            "wanted an ACTIVE goal, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !or(&c["fed"], "").starts_with("by its own pump (an obsidiax-offshore-pump on lava") {
        return Some(format!("wanted fed by its own pump, got {}", s(&c["fed"])));
    }
    let p = g.probe;
    if num(&p["farms"]) > 0.0 {
        return Some(format!("a farm goal was made ({})", s(&p["farms"])));
    }
    if !truthy(&p["pump"]) {
        return Some(format!("no pump yet ({} {})", g.status, g.reason));
    }
    if p["source"] != "lava" {
        return Some(format!("the pump pumps {}, not lava", s(&p["source"])));
    }
    if !(num(&p["pipes"]) > 0.0) {
        return Some("no pipes".into());
    }
    if !truthy(&p["foundry"]) {
        return Some("no ice foundry yet".into());
    }
    if truthy(&p["frozen"]) {
        return Some("the ice foundry is frozen".into());
    }
    if num(&p["cold_parts"]) > 0.0 {
        return Some(format!(
            "{} parts of the line freeze here and aren't kept warm",
            s(&p["cold_parts"])
        ));
    }
    if p["built"] != "COMPLETE" {
        return Some(format!(
            "BUILD isn't complete: {} {} ({} {})",
            s(&p["built"]),
            or(&p["build_reason"], ""),
            g.status,
            g.reason
        ));
    }
    if g.status != "COMPLETE" {
        return Some(format!(
            "wanted COMPLETE (VERIFY counts this foundry's output), got {} {}",
            g.status, g.reason
        ));
    }
    produces(g)
}

fn fulgora_fluid(g: &Got) -> Option<String> {
    let c = g.created;
    if c["status"] != "ACTIVE" {
        return Some(format!(
            "wanted an ACTIVE goal, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !or(&c["fed"], "")
        .starts_with("by its own pump (an offshore-pump on heavy-oil, piped to the chemical-plant)")
    {
        return Some(format!(
            "wanted fed by its own pump on heavy-oil, got {}",
            s(&c["fed"])
        ));
    }
    let p = g.probe;
    if !truthy(&p["pump"]) {
        return Some(format!("no pump yet ({} {})", g.status, g.reason));
    }
    if p["source"] != "heavy-oil" {
        return Some(format!("the pump pumps {}, not heavy-oil", s(&p["source"])));
    }
    if !truthy(&p["foundry"]) {
        return Some("no chemical plant yet".into());
    }
    produces(g)
}

fn fulgora_import(g: &Got) -> Option<String> {
    let c = g.created;
    let ask = &c["ask_owner"];
    let fuel = &ask["item"];
    if c["status"] != "BLOCKED" || !or(&c["reason"], "").contains("NEEDS_IMPORT") {
        return Some(format!(
            "wanted BLOCKED NEEDS_IMPORT, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !truthy(fuel) || !(num(&ask["count"]) >= 1.0) || list(&ask["planets"]).is_empty() {
        return Some(format!(
            "wanted ask_owner with a fuel, a count and planets, got {}",
            wire::stringify(ask)
        ));
    }
    let reason = or(&c["reason"], "");
    if !is_match(
        &format!("stone-furnace needs chemical fuel.*needs {}", s(fuel)),
        &reason,
    ) {
        return Some(format!(
            "the reason names the furnace and the fuel {}: {reason}",
            s(fuel)
        ));
    }
    if !reason.contains("mine fulgoran-ruin-vault to unlock recycling") {
        return Some(format!("wanted the vault hint: {reason}"));
    }
    if c["research_needed"].as_f64().unwrap_or(0.0) > 0.0 {
        return Some(format!(
            "wanted no research plan, got {}",
            s(&c["research_needed"])
        ));
    }
    None
}

// Keep-busy phases: each planet from a fresh start (the start's kit and state, keep-busy
// on, no owner goal, no research or supplies granted), its first target chosen from the game's prototypes at the start and
// printed. The probe reads the milestone record, research, job, goals and events, so a timeout dumps all of it.
fn kb_setup(_surface: &str) -> String {
    modlua(r#"M.MS = mod('milestones') M.W = mod('world')"#)
        + concat!(
            r#"local e = storage.engineers[0].entity local fx = M.W.frontier_facts(e.force, e.surface, e.position) "#,
            r#"local i = M.MS.choose({tick = game.tick, triggers = fx.triggers, labs = fx.labs}) storage.test_first = i.tech "#,
            r#"rcon.print("first target from the prototypes: " .. M.MS.text(i, game.tick) .. " (" .. i.kind .. ")")"#,
        )
}

/// (Run after the harness's `modlua("")` prefix, which defines M.)
pub fn kb_probe(extra: &str) -> String {
    [
        concat!(
            r#"M.MS = mod('milestones') "#,
            r#"local rec = storage.engineers[0] local e = rec.entity local f = e.force local r = M.MS.record_of(0, e.surface) or {} "#,
            r#"local tr = {} for _, t in ipairs(r.transitions or {}) do tr[#tr + 1] = math.floor(t.tick / 60) .. "s " .. t.state .. ": " .. tostring(t.reason):sub(1, 140) end "#,
            r#"local goals = {} for _, g in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do goals[#goals + 1] = g.id .. " " .. g.item .. " " .. g.origin .. " " .. g.status .. (g.reason and (" " .. tostring(g.reason):sub(1, 100)) or "") end "#,
            r#"local ev = {} for _, x in ipairs(storage.events or {}) do if x.owner == 0 and x.kind:find("^keep_busy") then ev[x.kind] = (ev[x.kind] or 0) + 1 end end "#,
            r#"local asks, told = {}, 0 for k, q in pairs(r.requests or {}) do asks[#asks + 1] = M.MS.request_text(q) end for _ in pairs(r.told or {}) do told = told + 1 end "#,
            r#"local first = storage.test_first local cur = f.current_research local o = {state = r.state or "-", reason = r.reason or "", tech = r.tech or "-", input = r.input or "", "#,
            r#"progress = r.progress or "", transitions = tr, first = first or "-", first_done = first ~= nil and f.technologies[first].researched, current = cur and cur.name or "-", "#,
            r#"research_progress = f.research_progress, job = rec.job and rec.job.describe or "-", goals = table.concat(goals, " | "), events = ev, asks = asks, told = told, "#,
            r#"inventory = (function() local l = {} for _, it in pairs(e.get_main_inventory().get_contents()) do l[#l + 1] = it.name .. "=" .. it.count end table.sort(l) return table.concat(l, " ") end)()} "#,
        ),
        extra,
        "rcon.print(helpers.table_to_json(o))",
    ]
    .concat()
}

pub fn blocked_state(state: &Value) -> bool {
    state == "needs_owner" || state == "nothing_left"
}

/// Moved on past the first target: another target, or an explained block.
fn past_first(p: &Value) -> Option<String> {
    if !truthy(&p["first_done"]) {
        return Some(format!(
            "the first target {} isn't researched (state {}: {}; job {})",
            s(&p["first"]),
            s(&p["state"]),
            s(&p["reason"]),
            s(&p["job"])
        ));
    }
    if p["tech"] != p["first"] && p["tech"] != "-" {
        return None;
    }
    if blocked_state(&p["state"]) && truthy(&p["reason"]) {
        return None;
    }
    Some(format!(
        "{} researched, but no next target or explained block yet (state {}: {}; target {})",
        s(&p["first"]),
        s(&p["state"]),
        s(&p["reason"]),
        s(&p["tech"])
    ))
}

fn recycling(g: &Got) -> Option<String> {
    let p = g.probe;
    if truthy(&p["recycling"]) || (blocked_state(&p["state"]) && truthy(&p["reason"])) {
        return None;
    }
    Some(format!(
        "recycling not researched ({}: {}; job {})",
        s(&p["state"]),
        s(&p["reason"]),
        s(&p["job"])
    ))
}

fn keep_busy(planet: &'static str, why: &str, extra: &str, expect: Expect, after: After) -> Run {
    Run {
        keep_busy: true,
        setup: setup(kb_setup),
        probe: Some(kb_probe(extra)),
        after: Some(after),
        ..run(planet, "keep-busy", 0, why, expect)
    }
}

pub fn runs() -> Vec<Run> {
    let mut runs = vec![
        run("nauvis", "iron-plate", 30, "COMPLETE", complete),
        run("nauvis", "stone-brick", 10, "COMPLETE", complete),
        run("nauvis", "stone-brick", 30, "COMPLETE", complete),
        belt_run("nauvis", "iron-plate", 60, BeltOpts::default()),
        // A belt line fitted to an irregular patch: every iron tile within 230 of home removed
        // and a crescent made by script (tiles 9 to 11 from (30, 10), its upper half), two tiles thick and curved, so no compact
        // row of 4 drills fits fully on it; the fitted row (drills touching the ore, slots skipped) delivers.
        Run {
            why: "COMPLETE, a belt line fitted to a crescent patch: no compact row, 60/min measured, lanes apart, no ore carried".into(),
            setup: checked(
                |_| {
                    concat!(
                        r#"local s = game.surfaces.nauvis for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do r.destroy() end "#,
                        r#"local n = 0 for x = 15, 45 do for y = -5, 15 do local d = math.sqrt((x + 0.5 - 30) ^ 2 + (y + 0.5 - 10) ^ 2) "#,
                        r#"if d >= 9 and d < 11 and y + 0.5 <= 11 and s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 "#,
                        r#"and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then "#,
                        r#"s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end end "#,
                        r#"local low = s.find_entities_filtered{name = "iron-ore", position = {30.5, -0.5}, radius = 0.1}[1] if low then low.amount = 300 end "#,
                        r#"storage.sources_seen = nil rcon.print("iron within 230 removed; a crescent of " .. n .. " iron tiles made round (30, 10), the one at (30, -1) holding " .. (low and low.amount or "none"))"#,
                    )
                    .into()
                },
                |out| {
                    if is_match(r"crescent of [1-9]\d+ iron", out) {
                        Ok(())
                    } else {
                        Err(format!("The crescent fixture couldn't be set up: {out}"))
                    }
                },
            ),
            ..belt_run("nauvis", "iron-plate", 60, BeltOpts {
                fitted: true,
                partial: true,
                low: Some((30, -1)),
                ..Default::default()
            })
        },
        // A straight patch 2 tiles thick with 2-tile gaps in it (columns 20-25, 28-33, 36-41): no 8 tiles of ore in a row, so no
        // compact row; the fitted row skips the slot over a gap.
        Run {
            why: "COMPLETE, a belt line fitted to a patch with gaps: a drill slot skipped, 60/min measured".into(),
            setup: checked(
                |_| {
                    patch_fixture(
                        "a gapped strip",
                        "for x = 20, 41 do if not (x >= 26 and x <= 27) and not (x >= 34 and x <= 35) then for y = 0, 1 do put(x, y) end end end",
                    )
                },
                |out| patch_made("a gapped strip", out),
            ),
            ..belt_run("nauvis", "iron-plate", 60, BeltOpts {
                fitted: true,
                skipped: true,
                ..Default::default()
            })
        },
        // A 20x4 patch (x 20-39, y 0-3) with stone walls (neutral) over it at columns 24 and 32: no compact row has room; the
        // fitted row skips the slots under the walls.
        Run {
            why: "COMPLETE, a belt line fitted round buildings on a patch: a drill slot skipped, 60/min measured".into(),
            setup: checked(
                |_| {
                    patch_fixture(
                        "a walled block",
                        concat!(
                            "for x = 20, 39 do for y = 0, 3 do put(x, y) end end ",
                            r#"for _, x in ipairs({24, 32}) do for y = 0, 3 do s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = "neutral"} end end"#,
                        ),
                    )
                },
                |out| patch_made("a walled block", out),
            ),
            ..belt_run("nauvis", "iron-plate", 60, BeltOpts {
                fitted: true,
                skipped: true,
                built: true,
                ..Default::default()
            })
        },
        // 120/min burns more coal than the engineer keeps in by hand (lines.lua fuel_budget): its own fuel drills on a coal patch
        // by the belt's head, feeding the fuel lane; at least 115/min measured.
        // (The test map's coal is ~65 tiles from its iron, past the feeder's 20: a 12x22 coal patch is made by script beside the
        // iron patch's west edge, on free land.)
        Run {
            setup: setup(|_| {
                concat!(
                    r#"local s = game.surfaces.nauvis local n = 0 for x = 2, 13 do for y = 14, 35 do "#,
                    r#"local box = {{x, y}, {x + 1, y + 1}} if s.count_entities_filtered{area = box, type = "resource"} == 0 and s.count_tiles_filtered{area = box, collision_mask = "water_tile"} == 0 then "#,
                    r#"s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} n = n + 1 end end end rcon.print(n .. " coal tiles made beside the iron (x 2-13, y 14-35)")"#,
                )
                .into()
            }),
            ..belt_run("nauvis", "iron-plate", 120, BeltOpts {
                tol: Some(5.0),
                patch: Some([2, 14, 13, 35]),
                ..Default::default()
            })
        },
        // The same with every coal tile within 256 of home removed and a coal patch made by script where no iron is within 45
        // tiles: fuel drills planned (coal is near home), but none within the feeder's reach of a row's head, so the goal is
        // blocked naming the hand budget's limit.
        Run {
            setup: checked(
                |_| {
                    modlua("")
                        + concat!(
                            r#"local s = game.surfaces.nauvis local e = storage.engineers[0].entity local c = e.position "#,
                            r#"for _, r in pairs(s.find_entities_filtered{name = "coal", position = c, radius = 256}) do r.destroy() end local at "#,
                            r#"for d = 60, 200, 8 do for a = 0, 15 do local p = {x = math.floor(c.x + d * math.cos(a * math.pi / 8)), y = math.floor(c.y + d * math.sin(a * math.pi / 8))} "#,
                            r#"local box = {{p.x, p.y}, {p.x + 8, p.y + 8}} if not at and s.count_entities_filtered{name = "iron-ore", position = p, radius = 45} == 0 "#,
                            r#"and s.count_entities_filtered{area = box, type = "resource"} == 0 and s.count_tiles_filtered{area = box, collision_mask = "water_tile"} == 0 then at = p end end end "#,
                            r#"if not at then rcon.print("ERROR: no free spot 60-200 tiles from home with no iron within 45 for the coal patch") return end "#,
                            r#"for x = 0, 7 do for y = 0, 7 do s.create_entity{name = "coal", position = {at.x + x + 0.5, at.y + y + 0.5}, amount = 5000} end end "#,
                            r#"storage.sources_seen = nil rcon.print("coal within 256 removed; an 8x8 coal patch made at " .. serpent.line(at))"#,
                        )
                },
                |out| {
                    if out.starts_with("ERROR") {
                        Err(format!("The far-coal fixture couldn't be set up: {out}"))
                    } else {
                        Ok(())
                    }
                },
            ),
            ..run("nauvis", "iron-plate", 120, "BLOCKED NO_FUEL_SITE: no coal patch near a line's head, the hand limit named", far_coal_expect)
        },
        // Where every drill would freeze (the surface's answer forced for mining drills: nothing on Nauvis does), the belt line's only room is
        // "cold": the goal is BLOCKED NO_WARM_SITE, not the NO_SITE of "no room" (a spot check that refused cold spots by itself once
        // hid the difference).
        Run {
            setup: checked(
                |_| {
                    modlua("")
                        + r#"mod('site').cold = function() return true end mod('site').needs_heat = function(_, proto) return proto ~= nil and proto.type == "mining-drill" end rcon.print("mining drills freeze here")"#
                },
                |_| Ok(()),
            ),
            ..run("nauvis", "iron-plate", 59, "BLOCKED NO_WARM_SITE: the only room for the line freezes", |g| {
                if g.status == "BLOCKED" && g.reason.contains("NO_WARM_SITE") && g.reason.contains("freezes") {
                    None
                } else {
                    Some(format!("wanted BLOCKED NO_WARM_SITE saying it freezes, got {} {}", g.status, g.reason))
                }
            })
        },
        run("gleba", "iron-plate", 10, "plates in chests (hand-fed from stromatolites)", produces),
        run("gleba", "stone-brick", 10, "COMPLETE or bricks in chests", |g| {
            if g.status == "COMPLETE" { None } else { produces(g) }
        }),
        run("gleba-reborn", "iron-plate", 10, "plates in chests", produces),
        // Keep-busy phases are the keep_busy runs below.
        Run {
            after: Some(After::LignumisLine),
            ..run("lignumis", "stone-brick", 10, "COMPLETE, a self-running burner line (drills into furnaces, no poles), chests only stone-brick", complete)
        },
        // A belt line on Lignumis's stone with peat as fuel: its wood belt researched by script (wood-logistics).
        Run {
            setup: setup(|_| {
                r#"game.forces.player.technologies["wood-logistics"].research_recursive() rcon.print("wood-logistics researched")"#.into()
            }),
            ..belt_run("lignumis", "stone-brick", 20, BeltOpts::default())
        },
        // Research in a burner lab: the vanilla lab is locked on Lignumis, its wood lab burns fuel and takes wood packs.
        // burner-automation (wood packs, hand-made) unlocks the burner assemblers that then make the packs.
        Run {
            minutes: Some(40.0),
            probe: Some(wood_probe()),
            watch: Some(wood_watch),
            ..run("lignumis", "wood-science-pack", 5, "burner-automation researched in a fueled wood lab, machine-made wood packs in chests", wood_expect)
        },
        // A rate that needs two or more assemblers of wood science: the column's consumers all deliver (no long inserters: west
        // outputs).
        Run {
            minutes: Some(40.0),
            after: Some(After::ManyConsumers),
            setup: setup(|_| {
                r#"game.forces.player.technologies["burner-automation"].researched = true rcon.print("burner-automation by script")"#.into()
            }),
            ..run("lignumis", "wood-science-pack", 6, "COMPLETE with two or more assemblers, each having delivered", complete)
        },
        // Rung 2 of the milestone ladder (eval's MILESTONE2_SETUP: the first pack's goal COMPLETE, its packs in a chest): the
        // second pack at the default rate, and the lab the model asked for after it. Neither may loop silently.
        Run {
            minutes: Some(60.0),
            setup: setup(|_| crate::eval::MILESTONE2_SETUP.into()),
            ..run("lignumis", "steam-science-pack", 0, "BLOCKED UNKNOWN_CAPABILITY from the rung-2 world (steam assemblers run on piped steam), nothing built to idle", steam_blocked)
        },
        Run {
            minutes: Some(60.0),
            setup: setup(|_| crate::eval::MILESTONE2_SETUP.into()),
            ..run("lignumis", "wood-lab", 6, "wood labs in the goal's chests from the rung-2 world, gold from stromatolites by hand (no drill on the deep gold patch)", produces)
        },
        // iron-plate when the profile finds it makeable, else stone-brick; its rock plants grow for 5 minutes first.
        run("obsidiax", "auto", 10, "bricks in chests, no rock plant lost while growing, fed says it harvests existing rock plants", obsidiax_auto),
        // Plant products (step E): harvested from existing plants, never a self-running planting line.
        run("gleba", "yumako", 10, "NOT_MADE, harvested from existing yumako-tree, no planting claimed", |g| plant_goal(g, "yumako", "yumako-tree")),
        // A farm with vanilla's electric tower: agriculture (and electronics) researched by script, the tower, seeds, poles, a
        // burner inserter, a chest and the inserter's fuel given, an electric energy interface at home.
        Run {
            keep_going: true,
            probe: Some(FARM_PROBE.into()),
            watch: Some(farm_watch),
            // The site search's time in the game (profiler), run again on the built farm (its own area now kept out).
            after: Some(After::FarmTimed),
            setup: setup(|surface| {
                modlua("")
                    + &tpl(
                        concat!(
                            r#"local f = game.forces.player for _, t in pairs({"agriculture", "electronics"}) do f.technologies[t].research_recursive() end "#,
                            r#"local s = game.surfaces[@S@] local e = storage.engineers[0].entity local c = e.position "#,
                            // (Gleba's yumako soil is ~200 tiles from the spawn: the network is put by the nearest soil, not at home.)
                            r#"local soil, sd for _, t in pairs(s.find_tiles_filtered{name = {"natural-yumako-soil", "artificial-yumako-soil", "overgrowth-yumako-soil"}, position = c, radius = 256}) do "#,
                            r#"local d = (t.position.x - c.x) ^ 2 + (t.position.y - c.y) ^ 2 if not sd or d < sd then soil, sd = t.position, d end end "#,
                            r#"local at = soil and {soil.x + (c.x - soil.x) * 12 / math.sqrt(sd), soil.y + (c.y - soil.y) * 12 / math.sqrt(sd)} or {c.x - 6, c.y - 6} "#,
                            r#"local q = s.find_non_colliding_position("electric-energy-interface", at, 30, 1, true) "#,
                            r#"local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 "#,
                            r#"local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} "#,
                            r#"for name, n in pairs({["agricultural-tower"] = 1, ["yumako-seed"] = 10, ["small-electric-pole"] = 50, ["burner-inserter"] = 1, ["wooden-chest"] = 1}) do e.insert{name = name, count = n} end "#,
                            r#"rcon.print("agriculture, electronics researched; nearest yumako soil " .. serpent.line(soil) .. ", interface at " .. serpent.line(q) .. "; tower, 10 yumako-seed, poles, burner inserter, chest given")"#,
                        ),
                        &[("S", &surface)],
                    )
            }),
            ..run("gleba", "yumako", 10, "a farm: powered tower on yumako soil outside other machines' way, seeded, yumako harvested into its chest (only the tower's harvest), seeds finite", |g| farm_goal(g, "yumako-seed", gleba_farm))
        },
        // At the start the burner inserter for the harvest needs iron plates, locked behind obsidiax-welcome.
        run("obsidiax", "iron-rock-bacteria", 10, "NOT_MADE, harvested from existing iron-rock-tree, says what farming lacks", |g| plant_goal(g, "iron-rock-bacteria", "iron-rock-tree")),
        // A farm (farm.lua): obsidiax-welcome researched by script, the east half around home frozen (as Obsidiax's first visit
        // freezes the ground near a player; the fixture doesn't). The tower, seeds and cubes come from the failed engineer's
        // chest; the inserter is made from rock bacteria plates.
        Run {
            keep_going: true,
            probe: Some(FARM_PROBE.into()),
            watch: Some(farm_watch),
            setup: setup(|surface| {
                tpl(
                    concat!(
                        r#"local f = game.forces.player f.technologies["obsidiax-welcome"].research_recursive() "#,
                        r#"local s = game.surfaces[@S@] local c = f.get_spawn_position(s) local list = {} "#,
                        r#"for _, t in pairs(s.find_tiles_filtered{name = "obsidiax-tile", position = c, radius = 60}) do if t.position.x > c.x then list[#list + 1] = {name = "frozen-obsidiax-tile", position = t.position} end end "#,
                        r#"s.set_tiles(list, true, false) rcon.print("obsidiax-welcome researched; " .. #list .. " tiles east of home frozen")"#,
                    ),
                    &[("S", &surface)],
                )
            }),
            ..run("obsidiax", "iron-rock-bacteria", 10, "a farm: tower from the chest placed warm (by lava) outside other machines' way, seeded, bacteria harvested into its chest, ice from frozen cells, seeds running out said", |g| farm_goal(g, "iron-rock-seed", obsidiax_farm))
        },
        // A fluid line (fluid_line.lua): rocks-iron-copper researched by script, the ice foundry, Obsidiax's pump, pipes and the
        // cell's burner inserter and chest given (the starter chest has none of them; its obsidian cubes fuel the foundry). A
        // pump on lava, pipes, a warm foundry making seeds into the goal's own chest; no farm goal.
        Run {
            probe: Some(FLUID_PROBE.into()),
            after: Some(After::FluidUpkeep),
            setup: setup(|_| {
                modlua("")
                    + concat!(
                        r#"game.forces.player.technologies["rocks-iron-copper"].research_recursive() local e = storage.engineers[0].entity "#,
                        r#"for name, n in pairs({["obsidiax-ice-foundry"] = 1, ["obsidiax-offshore-pump"] = 1, pipe = 30, ["burner-inserter"] = 1, ["wooden-chest"] = 1}) do e.insert{name = name, count = n} end "#,
                        r#"rcon.print("rocks-iron-copper researched; ice foundry, pump, 30 pipes, burner inserter, chest given")"#,
                    )
            }),
            ..run("obsidiax", "iron-rock-seed", 1, "a fluid line: a pump on lava piped to a warm ice foundry, new seeds in the goal's own chest, no farm goal", obsidiax_fluid)
        },
        // A fluid line on a second planet: solid fuel from heavy oil (Fulgora's oil ocean) in a powered chemical plant. The recipe
        // and the parts' recipes unlocked by script, the plant, pump, pipes, inserter, chest and poles given, an electric energy
        // interface with a pole by home for power.
        Run {
            recipe: Some("solid-fuel-from-heavy-oil"),
            probe: Some(FLUID_PROBE.into()),
            setup: setup(|surface| {
                modlua("")
                    + &tpl(
                        concat!(
                            r#"local f = game.forces.player for _, r in pairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end "#,
                            r#"local s = game.surfaces[@S@] local e = storage.engineers[0].entity "#,
                            r#"local q = s.find_non_colliding_position("electric-energy-interface", {e.position.x - 6, e.position.y - 6}, 30, 1, true) "#,
                            r#"local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 "#,
                            r#"local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} "#,
                            r#"for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end "#,
                            r#"rcon.print("solid-fuel-from-heavy-oil and the parts unlocked; electric energy interface at " .. serpent.line(q) .. " with a pole at " .. serpent.line(pq) .. "; plant, pump, 40 pipes, inserters, chests, 50 poles given")"#,
                        ),
                        &[("S", &surface)],
                    )
            }),
            ..run("fulgora", "solid-fuel", 10, "a fluid line: an offshore pump on heavy oil piped to a powered chemical plant, solid fuel in the goal's own chest", fulgora_fluid)
        },
        run("fulgora", "stone-brick", 10, "BLOCKED NEEDS_IMPORT of a fuel, ask_owner, vault hint", fulgora_import),
        run("fulgora-ext", "stone-brick", 10, "bricks in chests (stone from rocks, solid fuel)", produces),
        run("fulgora-ext", "iron-plate", 10, "NOT_MADE, collected by hand from ruins", |g| {
            let c = g.created;
            (!is_match(
                "NOT_MADE: iron-plate is collected by hand from [^;]*fulgoran-ruin[^;]*; to automate it: ",
                &or(&c["reason"], ""),
            ))
            .then(|| {
                format!(
                    "wanted NOT_MADE with the hand-collected text, got {} {}",
                    s(&c["status"]),
                    s(&c["reason"])
                )
            })
        }),
    ];
    // Checks along the way: the owner's goal takes over from keep-busy (Gleba), a blocked wait is told and wakes the AI once
    // (wherever a run ends blocked), and an unchanged idle decision is cheap (Fulgora: the selector's cached path).
    const RECYCLING: &str = r#"o.recycling = f.technologies["recycling"].researched "#;
    runs.extend([
        Run {
            minutes: Some(40.0),
            ..keep_busy(
                "lignumis",
                "keep-busy: wood-science-pack by lumber, burner-automation researched, machine-made wood packs, its goal verified",
                concat!(
                    r#"local made = 0 for _, m in pairs(e.surface.find_entities_filtered{type = "assembling-machine", force = f}) do local rr = m.get_recipe() "#,
                    r#"if rr and rr.name == "wood-science-pack" then made = made + m.products_finished end end o.made = made "#,
                    r#"o.wsp = f.technologies["wood-science-pack"].researched o.ba = f.technologies["burner-automation"].researched "#,
                ),
                |g| {
                    let p = g.probe;
                    if !truthy(&p["wsp"]) {
                        return Some(format!("wood-science-pack not researched ({}: {}; job {})", s(&p["state"]), s(&p["reason"]), s(&p["job"])));
                    }
                    if !truthy(&p["ba"]) {
                        return Some(format!("burner-automation not researched (current {} {}; goals {})", s(&p["current"]), s(&p["research_progress"]), s(&p["goals"])));
                    }
                    if !(num(&p["made"]) > 0.0) {
                        return Some(format!("no machine-made wood packs yet (goals {}; {}: {})", s(&p["goals"]), s(&p["state"]), s(&p["reason"])));
                    }
                    (!s(&p["goals"]).contains("wood-science-pack AUTONOMOUS COMPLETE")).then(|| {
                        format!("keep-busy's wood-science-pack goal isn't verified (COMPLETE) yet (goals {})", s(&p["goals"]))
                    })
                },
                After::PeatDrillAndScienceRate,
            )
        },
        keep_busy(
            "obsidiax",
            "keep-busy: a mature rock plant mined for obsidiax-welcome, then the next target or an explained block",
            "",
            |g| {
                if g.plants_lost > 0 {
                    Some(format!("{} rock plants destroyed while growing", g.plants_lost))
                } else {
                    past_first(g.probe)
                }
            },
            After::BlockedDedupe,
        ),
        keep_busy(
            "gleba",
            "keep-busy: its first trigger researched, then a pack target or an explained block; an owner goal takes over",
            "",
            |g| past_first(g.probe),
            After::OwnerGoal,
        ),
        keep_busy(
            "gleba-reborn",
            "keep-busy: its first trigger researched, then a pack target or an explained block",
            "",
            |g| past_first(g.probe),
            After::CancelStays,
        ),
        keep_busy(
            "fulgora",
            "keep-busy: the vault mined, recycling researched (or an explained block); an idle decision is cheap",
            RECYCLING,
            recycling,
            After::IdleDecision,
        ),
        keep_busy(
            "fulgora-ext",
            "keep-busy: the vault mined, recycling researched (or an explained block)",
            RECYCLING,
            recycling,
            After::BlockedDedupe,
        ),
    ]);
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runs_of_the_ts_file() {
        let runs = runs();
        assert_eq!(runs.len(), 35);
        assert_eq!(runs.iter().filter(|r| r.keep_busy).count(), 6);
        assert!(
            runs.iter()
                .all(|r| crate::planets::case(r.planet).is_some())
        );
    }
}
