//! The engineer's buildings and the construction robots in the game suite: ghosts are left to robots only when their network holds
//! the items (a personal roboport judged by its owner's grid), every way of building runs every hook once, a tile ghost that goes
//! mid-job doesn't fail it, and hand mining keeps clear of the nearest enemies.
use super::Ctx;
use super::tools::{JOB, done, parsed};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

/// `rec`, `e`, `s`, and `flat` (an empty grass square around a point) for every snippet.
const PRELUDE: &str = r###"local rec = storage.engineers[0] local e = rec.entity local s = e.surface
local function flat(x, y, r) s.request_to_generate_chunks({x, y}, math.ceil(r / 32) + 1) s.force_generate_chunk_requests()
  for _, o in pairs(s.find_entities_filtered{area = {{x - r, y - r}, {x + r, y + r}}}) do if o.type ~= "character" then o.destroy() end end
  local t = {} for i = x - r, x + r do for j = y - r, y + r do t[#t + 1] = {name = "grass-1", position = {i, j}} end end s.set_tiles(t) end
local function ghost(name, x, y) return s.create_entity{name = "entity-ghost", inner_name = name, position = {x, y}, force = e.force} end
local function count(name, x, y, r) return s.count_entities_filtered{name = name, position = {x, y}, radius = r} end
"###;

async fn lua(c: &Ctx<'_>, body: &str) -> R<Value> {
    parsed(&c.modlua(&format!("{PRELUDE} {body}")).await?)
}

async fn run_lua(c: &Ctx<'_>, body: &str) -> R<()> {
    let out = c
        .modlua(&format!("{PRELUDE} {body} rcon.print('ok')"))
        .await?;
    check_eq!(
        "game/builds-setup",
        out.trim(),
        "ok",
        "the setup ran: {out}"
    );
    Ok(())
}

async fn pause() {
    tokio::time::sleep(Duration::from_millis(500)).await;
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    run_lua(c, "storage.builds_from = {x = e.position.x, y = e.position.y} rec.job = nil e.get_inventory(defines.inventory.character_armor).clear()").await?;
    robots_need_items(c).await?;
    others_roboport(c).await?;
    every_hook_once(c).await?;
    tile_ghost_gone(c).await?;
    nearest_avoided(c).await?;
    mined_not_replaced(c).await?;
    if crate::suites::util::space_age() {
        recipe_the_planet_forbids(c).await?;
    }
    arm_of_a_lost_machine(c).await?;
    run_lua(
        c,
        "rec.job = nil e.teleport(storage.builds_from) storage.builds_from = nil",
    )
    .await?;
    Ok(())
}

/// A base roboport: its ghosts are its robots' only for what the network holds; the engineer builds the rest and leaves them theirs.
async fn robots_need_items(c: &Ctx<'_>) -> R<()> {
    let case = "game/robots-lack";
    const BASE: &str = r###"flat(600, -300, 30) e.teleport({600, -290}) e.get_main_inventory().clear()
local rp = s.create_entity{name = "roboport", position = {590, -310}, force = e.force} rp.insert{name = "construction-robot", count = 4}
local store = s.create_entity{name = "storage-chest", position = {594, -310}, force = e.force} store.insert{name = "wooden-chest", count = 1}
s.create_entity{name = "electric-energy-interface", position = {586, -310}, force = e.force}
s.create_entity{name = "medium-electric-pole", position = {588, -308}, force = e.force}"###;
    // (Ghosts are made and asked about in one command: a robot sent to one takes its item out of the network's count.)
    const GHOSTS: &str = r###"for i = 0, 2 do ghost("wooden-chest", 600.5 + i * 2, -299.5) end"###;
    const STORE: &str = r###"local st = s.find_entities_filtered{name = "storage-chest", position = {594, -310}, radius = 1}[1]"###;
    const SHARE: &str = r###"local J = mod("jobs") local g = s.find_entities_filtered{name = "entity-ghost", position = {602, -300}, radius = 10}
local share, n, lack = J.robots_share(rec, g) rcon.print(helpers.table_to_json({ghosts = #g, n = n, lack = lack[1] or "", cover = J.robots_cover(rec, g)}))"###;
    run_lua(c, BASE).await?;
    pause().await;
    check_eq!(
        case,
        lua(c, &format!("{GHOSTS} {SHARE}")).await?,
        json!({"ghosts":3,"n":1,"lack":"wooden-chest","cover":false}),
        "one held: one is theirs"
    );
    check_eq!(
        case,
        lua(
            c,
            &format!(r###"{STORE} st.insert{{name = "wooden-chest", count = 2}} {SHARE}"###)
        )
        .await?,
        json!({"ghosts":3,"n":3,"lack":"","cover":true}),
        "all held: all theirs"
    );
    run_lua(c, BASE).await?;
    pause().await;
    run_lua(
        c,
        &format!(r###"{GHOSTS} e.insert{{name = "wooden-chest", count = 2}}"###),
    )
    .await?;
    let started = c
        .tool("build_ghosts", json!({"x":602,"y":-300,"radius":10}))
        .await?;
    check_match!(
        case,
        started["started"].as_str().unwrap_or(""),
        "the construction robots lack wooden-chest",
        "it says what the robots lack: {started}"
    );
    let r = done(c, case, 120_000).await?;
    let res = &r["data"]["result"];
    check_eq!(
        case,
        res["robots_lack"],
        json!(["wooden-chest"]),
        "the result too: {r}"
    );
    for _ in 0..60 {
        let n = lua(
            c,
            r###"rcon.print(helpers.table_to_json({n = count("wooden-chest", 602, -300, 10)}))"###,
        )
        .await?;
        if n["n"] == json!(3) {
            return Ok(());
        }
        pause().await;
    }
    check!(case, false, "the three chests stand: {r}");
    Ok(())
}

/// Another character's personal roboport is judged by its own grid's charge and its own inventory, not the engineer's.
async fn others_roboport(c: &Ctx<'_>) -> R<()> {
    let case = "game/others-roboport";
    run_lua(
        c,
        r###"flat(700, -300, 40) e.teleport({730, -300}) e.get_main_inventory().clear()
local o = s.create_entity{name = "character", position = {700, -300}, force = e.force} storage.builds_other = o
o.get_inventory(defines.inventory.character_armor)[1].set_stack{name = "power-armor"} local grid = o.grid
grid.put{name = "personal-roboport-equipment"} grid.put{name = "battery-equipment"} grid.put{name = "battery-equipment"}
o.insert{name = "construction-robot", count = 2} o.insert{name = "wooden-chest", count = 1}
ghost("wooden-chest", 703.5, -299.5)"###,
    )
    .await?;
    const CHARGE: &str = r###"local o = storage.builds_other for _, q in ipairs(o.grid.equipment) do q.energy = q.max_energy end"###;
    const COVER: &str = r###"local J = mod("jobs") local g = s.find_entities_filtered{name = "entity-ghost", position = {703.5, -299.5}, radius = 1}
rcon.print(helpers.table_to_json({ghosts = #g, cover = #g > 0 and J.robots_cover(rec, g) or false}))"###;
    // (The grid's energy and the cell come a tick after the equipment; asked in the same command as the charge, before robots leave.)
    let mut seen = Value::Null;
    for _ in 0..20 {
        pause().await;
        seen = lua(c, &format!("{CHARGE} {COVER}")).await?;
        if seen["cover"] == json!(true) || seen["ghosts"] == json!(0) {
            break;
        }
    }
    check_eq!(
        case,
        seen["cover"],
        json!(true),
        "its charged roboport covers: {seen}"
    );
    run_lua(c, r###"ghost("wooden-chest", 697.5, -299.5) storage.builds_other.remove_item{name = "wooden-chest", count = 5}"###).await?;
    let drained = lua(c, &format!(r###"{CHARGE} storage.builds_other.insert{{name = "wooden-chest", count = 1}} for _, q in ipairs(storage.builds_other.grid.equipment) do q.energy = 0 end
local J = mod("jobs") local g = s.find_entities_filtered{{name = "entity-ghost", position = {{697.5, -299.5}}, radius = 1}}
rcon.print(helpers.table_to_json({{ghosts = #g, cover = J.robots_cover(rec, g)}}))"###)).await?;
    check_eq!(
        case,
        drained,
        json!({"ghosts":1,"cover":false}),
        "drained: it doesn't"
    );
    run_lua(c, r###"storage.builds_other.destroy() storage.builds_other = nil for _, g in pairs(s.find_entities_filtered{name = {"entity-ghost", "construction-robot"}, position = {700, -300}, radius = 40}) do g.destroy() end"###).await?;
    Ok(())
}

/// Placing, a drill with its chest, a turret or wall put down by script and a revived ghost: each building runs every hook once.
async fn every_hook_once(c: &Ctx<'_>) -> R<()> {
    let case = "game/build-hooks";
    run_lua(
        c,
        r###"flat(600, -200, 30) e.teleport({600, -200}) e.get_main_inventory().clear()
for i = 603, 606 do for j = -203, -198 do s.create_entity{name = "iron-ore", position = {i + 0.5, j + 0.5}, amount = 100} end end
e.insert{name = "stone-furnace", count = 1} e.insert{name = "burner-mining-drill", count = 1} e.insert{name = "wooden-chest", count = 2} e.insert{name = "stone-wall", count = 1}
ghost("wooden-chest", 596.5, -196.5)
local J, compat, triggers = mod("jobs"), mod("loader"), mod("triggers") storage.hooks = {}
local function note(kind, ent) storage.hooks[#storage.hooks + 1] = kind .. " " .. ent.name end
J.kept_placed, compat.kept_built, triggers.kept_built = J.on_placed, compat.built, triggers.built
J.on_placed = function(r, ent) note("placed", ent) return J.kept_placed(r, ent) end
compat.built = function(ent) note("compat", ent) return compat.kept_built(ent) end
triggers.built = function(r, ent) note("trigger", ent) return triggers.kept_built(r, ent) end"###,
    )
    .await?;
    c.tool("place", json!({"item":"stone-furnace","x":598,"y":-204}))
        .await?;
    done(c, case, 60_000).await?;
    c.tool(
        "place",
        json!({"item":"burner-mining-drill","x":605,"y":-200,"direction":0,"output":"chest"}),
    )
    .await?;
    done(c, case, 60_000).await?;
    c.tool("build_ghosts", json!({"x":596.5,"y":-196.5,"radius":3}))
        .await?;
    done(c, case, 60_000).await?;
    let r = lua(c, r###"local placed = mod("build_site").place(rec, {name = "stone-wall", position = {602.5, -194.5}, force = e.force})
local J, compat, triggers = mod("jobs"), mod("loader"), mod("triggers") J.on_placed, compat.built, triggers.built = J.kept_placed, compat.kept_built, triggers.kept_built
local mine = 0 for _, b in pairs(rec.built or {}) do if b.valid and b.position.x > 590 and b.position.y > -215 and b.position.y < -185 then mine = mine + 1 end end
table.sort(storage.hooks) rcon.print(helpers.table_to_json({wall = placed ~= nil, hooks = storage.hooks, mine = mine})) storage.hooks = nil"###).await?;
    let mut want: Vec<String> = [
        "burner-mining-drill",
        "stone-furnace",
        "stone-wall",
        "wooden-chest",
        "wooden-chest",
    ]
    .iter()
    .flat_map(|n| ["compat", "placed", "trigger"].map(|k| format!("{k} {n}")))
    .collect();
    want.sort();
    check_eq!(
        case,
        r["hooks"],
        json!(want),
        "every hook once per building: {r}"
    );
    check_eq!(case, r["mine"], json!(5), "all on the build list: {r}");
    Ok(())
}

/// A tile ghost that goes while the job runs (cancelled, or laid by someone else) is passed over.
async fn tile_ghost_gone(c: &Ctx<'_>) -> R<()> {
    let case = "game/tile-ghost-gone";
    run_lua(
        c,
        r###"flat(600, -100, 30) e.teleport({600, -100}) e.get_main_inventory().clear() e.insert{name = "stone-brick", count = 3}
for i = 0, 2 do s.create_entity{name = "tile-ghost", inner_name = "stone-path", position = {612.5 + i, -99.5}, force = e.force} end"###,
    )
    .await?;
    c.tool("build_ghosts", json!({"x":613,"y":-100,"radius":6}))
        .await?;
    run_lua(c, r###"local g = s.find_entities_filtered{name = "tile-ghost", area = {{612, -100}, {615, -99}}}
table.sort(g, function(a, b) return a.position.x < b.position.x end) g[2].destroy() g[3].destroy() s.set_tiles({{name = "stone-path", position = {614, -100}}})"###).await?;
    let r = c.wait_for(JOB, 60_000).await?;
    check_eq!(case, r["kind"], json!("job_done"), "the job goes on: {r}");
    check_eq!(
        case,
        r["data"]["result"]["built_by_others"],
        json!([{"name":"stone-path","count":1}]),
        "the tile laid meanwhile counts as built by somebody else, the cancelled one doesn't: {r}"
    );
    Ok(())
}

/// Hand mining keeps clear of the roaming enemies nearest it, however many farther ones there are.
async fn nearest_avoided(c: &Ctx<'_>) -> R<()> {
    let case = "game/mine-avoid";
    run_lua(
        c,
        r###"flat(1000, -300, 100) e.teleport({1000, -300}) e.get_main_inventory().clear()
for i = 1, 60 do local b = s.create_entity{name = "small-biter", position = {905 + (i % 10), -340 + math.floor(i / 10) * 2}, force = "enemy"} b.disabled_by_script = true end
local near = s.create_entity{name = "small-biter", position = {1045, -300}, force = "enemy"} near.disabled_by_script = true
s.create_entity{name = "tree-01", position = {1012, -300}} s.create_entity{name = "tree-01", position = {1000, -240}}"###,
    )
    .await?;
    c.tool("mine", json!({"name":"tree-01","count":1})).await?;
    let mut target = Value::Null;
    for _ in 0..20 {
        target = lua(c, r###"local t = rec.job and rec.job.target rcon.print(helpers.table_to_json({y = t and t.valid and math.floor(t.position.y) or 0}))"###).await?;
        if target["y"] != json!(0) {
            break;
        }
        pause().await;
    }
    c.tool("stop", json!({})).await?;
    run_lua(c, r###"for _, o in pairs(s.find_entities_filtered{area = {{890, -400}, {1100, -200}}}) do if o.type ~= "character" then o.destroy() end end"###).await?;
    check!(
        case,
        target["y"].as_i64().is_some_and(|y| y > -260 && y < -200),
        "the tree beside the near enemy is left alone: {target}"
    );
    Ok(())
}

/// Only a destroyed vehicle is replaced, and on the surface where it was: one mined (or removed by script) is just forgotten.
async fn mined_not_replaced(c: &Ctx<'_>) -> R<()> {
    let case = "game/vehicle-gone";
    let r = lua(
        c,
        r###"flat(600, 100, 20) local M = mod("memory") local saved = rec.memory local out = {}
for i, how in ipairs({"destroy", "die"}) do
  rec.memory = nil
  local car = s.create_entity{name = "car", position = {600, 100}, force = e.force}
  M.set_vehicle(rec, car, "bus") M.add(rec, "order", "keep me a bus", "bus", true)
  if how == "die" then car.die() else car.destroy() end
  local o = M.replacing(rec) out[i] = o and o.pending.surface or "none"
end
rec.memory = saved rcon.print(helpers.table_to_json(out))"###,
    )
    .await?;
    check_eq!(case, r, json!(["none", "nauvis"]), "{r}");
    Ok(())
}

/// A recipe whose surface conditions don't hold here (Fulgora's lightning rod on Nauvis) is refused by place and insert: the game
/// takes it from a script and the machine then crafts it.
async fn recipe_the_planet_forbids(c: &Ctx<'_>) -> R<()> {
    let at = lua(
        c,
        r###"rec.job = nil local x, y = math.floor(e.position.x) + 8, math.floor(e.position.y) + 8 flat(x, y, 6)
storage.rod = e.force.recipes["lightning-rod"].enabled e.force.recipes["lightning-rod"].enabled = true
e.insert{name = "assembling-machine-3", count = 1} e.insert{name = "steel-plate", count = 8}
s.create_entity{name = "assembling-machine-3", position = {x + 3.5, y + 0.5}, force = e.force}
rcon.print(helpers.table_to_json({x = x, y = y}))"###,
    )
    .await?;
    let (x, y) = (
        at["x"].as_f64().unwrap_or(0.0),
        at["y"].as_f64().unwrap_or(0.0),
    );
    let r = c
        .game
        .tool(
            "place",
            json!({"item": "assembling-machine-3", "x": x - 2.5, "y": y + 0.5, "recipe": "lightning-rod"}),
        )
        .await?;
    check!(
        "game/forbidden-recipe",
        !r.ok && r.error.contains("on nauvis"),
        "place refuses a recipe the planet forbids: {} {}",
        r.result,
        r.error
    );
    // (insert's `recipe` is only the mod's own steps': no tool call carries it.)
    let got = lua(
        c,
        &format!(
            r#"rec.job = nil local ok, err = pcall(mod("jobs").start, rec, "insert", {{item = "steel-plate", count = 8, x = {}, y = {}, recipe = "lightning-rod"}})
rcon.print(helpers.table_to_json({{ok = ok, error = type(err) == "table" and err.message or tostring(err)}}))"#,
            x + 3.5,
            y + 0.5
        ),
    )
    .await?;
    check!(
        "game/forbidden-recipe",
        got["ok"] == json!(false) && got["error"].as_str().unwrap_or("").contains("on nauvis"),
        "so does the insert job: {got}"
    );
    run_lua(
        c,
        "rec.job = nil e.force.recipes['lightning-rod'].enabled = storage.rod storage.rod = nil e.remove_item{name = 'assembling-machine-3', count = 1} e.remove_item{name = 'steel-plate', count = 8}",
    )
    .await?;
    Ok(())
}

/// An arm that held something else while its machine was missing is freed once the machine stands again: into the pack with the
/// engineer near, onto the ground for the robots with it far; a player's own arm keeps what it holds.
async fn arm_of_a_lost_machine(c: &Ctx<'_>) -> R<()> {
    run_lua(
        c,
        r###"rec.job = nil storage.arm_from = {x = e.position.x, y = e.position.y}
local x, y = math.floor(e.position.x) + 20, math.floor(e.position.y) + 20 flat(x, y, 10)
local P = mod("parts") local goal = {id = 999, surface = s.name, force = e.force.name, status = "COMPLETE", item = "iron-gear-wheel"}
local function lose(at_x, bound)
  local function machine() local m = s.create_entity{name = "assembling-machine-1", position = {at_x + 0.5, y + 0.5}, force = e.force} m.set_recipe("iron-gear-wheel") return m end
  local m = machine() local arm = s.create_entity{name = "inserter", position = {at_x + 0.5, y + 2.5}, direction = defines.direction.south, force = e.force}
  if bound then P.bind(rec.id, goal, m) P.bind(rec.id, goal, arm) end
  m.die() arm.held_stack.set_stack{name = "copper-plate", count = 1}
  local again = machine() if bound then P.built(again) else P.bind(rec.id, goal, again) end
  return arm
end
storage.near_arm = lose(x, true) storage.own_arm = lose(x - 6, false) storage.arm_spot = {x = x, y = y}
storage.had = e.get_item_count("copper-plate") e.teleport({x + 0.5, y + 4.5}) game.speed = 10"###,
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let near = lua(
        c,
        r###"local function held(a) return a.held_stack.valid_for_read and a.held_stack.name or "" end
rcon.print(helpers.table_to_json({near = held(storage.near_arm), own = held(storage.own_arm), pack = e.get_item_count("copper-plate") - storage.had}))"###,
    )
    .await?;
    check_eq!(
        "game/stuck-arm",
        near,
        json!({"near": "", "own": "copper-plate", "pack": 1}),
        "the goal's arm is freed into the pack, a player's own is left: {near}"
    );
    run_lua(
        c,
        r###"local x, y = storage.arm_spot.x, storage.arm_spot.y e.teleport({x + 40, y + 40})
local P = mod("parts") local arm = storage.near_arm local m = s.find_entities_filtered{type = "assembling-machine", position = {x + 0.5, y + 0.5}}[1]
m.die() arm.held_stack.set_stack{name = "copper-plate", count = 1}
local again = s.create_entity{name = "assembling-machine-1", position = {x + 0.5, y + 0.5}, force = e.force} again.set_recipe("iron-gear-wheel") P.built(again)"###,
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let far = lua(
        c,
        r###"local arm, ground = storage.near_arm, {}
for _, i in ipairs(s.find_entities_filtered{name = "item-on-ground", position = arm.position, radius = 3}) do
  ground[#ground + 1] = i.stack.name .. (i.to_be_deconstructed() and " marked" or "") i.destroy() end
rcon.print(helpers.table_to_json({held = arm.held_stack.valid_for_read, ground = ground}))"###,
    )
    .await?;
    check_eq!(
        "game/stuck-arm",
        far,
        json!({"held": false, "ground": ["copper-plate marked"]}),
        "with nobody near it is laid down for the robots: {far}"
    );
    run_lua(
        c,
        r###"local x, y = storage.arm_spot.x, storage.arm_spot.y
local P = mod("parts") local goal = {id = 999, surface = s.name, force = e.force.name, status = "COMPLETE", item = "iron-plate"}
local f = s.create_entity{name = "stone-furnace", position = {x + 6, y + 1}, force = e.force}
f.get_fuel_inventory().insert{name = "coal", count = 5} f.get_inventory(defines.inventory.crafter_input).insert{name = "iron-ore", count = 50}
local function arm(at_x, held) local a = s.create_entity{name = "inserter", position = {at_x, y + 2.5}, direction = defines.direction.south, force = e.force}
  P.bind(rec.id, goal, a) a.held_stack.set_stack{name = held, count = 1} return a end
storage.waits, storage.never = arm(x + 5.5, "copper-ore"), arm(x + 6.5, "copper-cable") storage.furnace = f game.speed = 10"###,
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    run_lua(c, r#"mod("parts").bind(rec.id, {id = 999, surface = s.name, force = e.force.name, status = "COMPLETE", item = "iron-plate"}, storage.furnace)"#).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let turn = lua(
        c,
        r###"local function held(a) return a.held_stack.valid_for_read and a.held_stack.name or "" end
rcon.print(helpers.table_to_json({recipe = storage.furnace.get_recipe() ~= nil, waits = held(storage.waits), never = held(storage.never)}))
storage.waits, storage.never, storage.furnace = nil, nil, nil"###,
    )
    .await?;
    check_eq!(
        "game/stuck-arm",
        turn,
        json!({"recipe": true, "waits": "copper-ore", "never": ""}),
        "a working furnace's next ore waits its turn: {turn}"
    );
    run_lua(
        c,
        "game.speed = 1 e.remove_item{name = 'copper-plate', count = 1} e.teleport(storage.arm_from) storage.arm_from, storage.near_arm, storage.own_arm, storage.arm_spot, storage.had = nil, nil, nil, nil, nil",
    )
    .await?;
    Ok(())
}
