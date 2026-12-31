//! A save whose mod was removed: what the engineers keep by name (ores, items, recipes, technologies, a planet) is no longer in the
//! game when it is loaded. `CASE=gone` runs only this; `GONE=place,craft,...` picks what is in the save (everything by default), to
//! see which of them breaks.
//!
//! The save is made with a small mod of our own (`fixture`), in the middle of what names its things. It is loaded without it and runs
//! 1,200 ticks: no script error, each owner is told once, what can't go on ended or is blocked with the reason, and no name of the mod
//! is left in `storage` but where it is only said.
use super::super::util::{errors_in, list};
use super::modl;
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::path::Path;

const CASE: &str = "migration/gone";

fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-gone";
    let info = json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    let data = r#"
local function copy(kind, from, name) local p = table.deepcopy(data.raw[kind][from]) p.name = name return p end
local ore = copy("resource", "iron-ore", "gone-ore")
ore.minable.result, ore.minable.results, ore.autoplace = "gone-ore", nil, nil
local bar = copy("item", "iron-plate", "gone-bar")
local widget = copy("item", "iron-gear-wheel", "gone-widget")
local tech = copy("technology", "logistics", "gone-tech")
tech.prerequisites, tech.effects = {}, {{type = "unlock-recipe", recipe = "gone-gizmo"}}
tech.unit, tech.research_trigger = nil, {type = "craft-item", item = "gone-widget", count = 100}
local planet = copy("planet", "nauvis", "gone-planet")
local function building(kind, from, name)
  local made, item = copy(kind, from, name), copy("item", from, name)
  made.minable.result, item.place_result = name, name
  data:extend({made, item})
end
building("lab", "lab", "gone-lab")
building("inserter", "inserter", "gone-inserter")
data:extend({ore, copy("item", "iron-ore", "gone-ore"), bar, widget, copy("item", "iron-gear-wheel", "gone-gizmo"), tech, planet,
  {type = "recipe", name = "gone-bar", categories = {"smelting"}, enabled = true, energy_required = 3.2,
    ingredients = {{type = "item", name = "gone-ore", amount = 1}}, results = {{type = "item", name = "gone-bar", amount = 1}}},
  {type = "recipe", name = "gone-widget", categories = {"crafting"}, enabled = true, energy_required = 5,
    ingredients = {{type = "item", name = "iron-plate", amount = 1}}, results = {{type = "item", name = "gone-widget", amount = 1}}},
  {type = "recipe", name = "gone-gizmo", categories = {"crafting"}, enabled = false, energy_required = 5,
    ingredients = {{type = "item", name = "gone-widget", amount = 1}}, results = {{type = "item", name = "gone-gizmo", amount = 1}}},
})
"#;
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

const WORLD: &str = concat!(
    "local s = game.surfaces[1] s.peaceful_mode = true for _, e in pairs(s.find_entities_filtered{area = {{-120, -120}, {120, 120}}}) do if e.type ~= 'character' then e.destroy() end end ",
    "local t = {} for x = -120, 119 do for y = -120, 119 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) ",
    "local x = 0 for _, name in ipairs({'iron-ore', 'copper-ore', 'coal', 'stone', 'gone-ore'}) do for i = 0, 9 do for j = 0, 9 do s.create_entity{name = name, position = {x - 40 + i + 0.5, -40 + j + 0.5}, amount = 5000} end end x = x + 14 end ",
    "game.forces.player.chart(s, {{-96, -96}, {96, 96}}) rcon.print('ready')",
);

/// What each case puts in the save, in the mod's own shapes: through its tools and functions where one can be had in a moment.
/// Engineers 0 (memory, crafts, goals, kit), 3 (the flight), 5 (jobs), 7 (facts, an outpost) and 9 (kit) are the test owner's.
pub(in crate::suites) const CASES: [(&str, &str); 12] = [
    (
        "place",
        "mod('memory').set_place(rec(0), 'gold field', {x = 21, y = -35}, 'nauvis')",
    ),
    (
        "craft",
        concat!(
            "local c = mod('crew.crafts') c.order(rec(0), {recipe = 'iron-chest', count = 10, by = 'request'}) ",
            "c.order(rec(0), {recipe = 'gone-widget', count = 5, by = 'request'})",
        ),
    ),
    (
        "awaits",
        concat!(
            "local g = mod('goals').add(rec(0), 'iron-gear-wheel', 10, 'PLAYER') g.awaits = {'gone-bar'} ",
            "mod('goals').block(rec(0), g, 'NEEDS_IMPORT', 'bring some gone-bar')",
        ),
    ),
    (
        "goal",
        "mod('goals').add(rec(0), 'gone-widget', 30, 'PLAYER') mod('goals').add(rec(0), 'copper-cable', 30, 'PLAYER')",
    ),
    (
        // (Blocks: one for an item that goes, one for an item that stays and takes one that goes.)
        "block",
        concat!(
            "local g = mod('goals').add_custom(rec(0), {kind = 'automate', item = 'pipe', rate = 0, origin = 'PLAYER', surface = 'nauvis', force = 'player', ",
            "key = 'hung:pipe:nauvis', status = 'ACTIVE', trace = {}, created = game.tick, hung = {boxes = {}, block = 2}, ",
            "tasks = {{kind = 'BUILD', target = 'pipe', item = 'pipe', executor = 'hung', rate = 0}}}) ",
            "local function block(id, item, goal, takes) return {id = id, engineer = 0, goal = item, goal_id = goal, force = 'player', phase = 'blocked', from = 'build', ",
            "takes = takes, tries = 0, started = 0, mark = {x = 0, y = 0}, names = {pole = 'small-electric-pole', chest = 'wooden-chest'}} end ",
            "storage.blocks = {next = 3, list = {block(1, 'gone-widget', nil, {}), block(2, 'pipe', g.id, {['gone-bar'] = 1})}}",
        ),
    ),
    (
        "kit",
        concat!(
            "local r = rec(9) r.defense = r.defense or {} r.defense.kit_on = true ",
            "mod('tools').run(9, 'place', {item = 'wooden-chest', x = 46, y = 46})",
        ),
    ),
    (
        "ride",
        concat!(
            "local r = rec(3) local p = game.planets['gone-planet'] if not p.surface then p.create_surface() end ",
            "r.travel = {name = 'gone-planet', from = 'nauvis', at = 'nauvis', stage = 'pod'} ",
            "r.ride = {unit = r.entity.unit_number, from = 'nauvis', planet = 'gone-planet', spot = {x = 0, y = 0}, at = game.tick + 1000000}",
        ),
    ),
    (
        "job",
        "mod('tasks').add(5, 'mine', {name = 'gone-ore', count = 10}, 'gold', 'ai') mod('tasks').add(5, 'walk_to', {x = 30, y = 30}, 'after', 'ai')",
    ),
    (
        // (A mod's electric lab built for research, on a surface keep-busy never ran on: no works are kept yet.)
        "lab",
        concat!(
            "local r = rec(0) local st = mod('autopilot_core').state(r) st.works = nil ",
            "st.lab_spot = {poles = {}, lab = {x = 60.5, y = 60.5}, name = 'gone-lab'} st.burner_lab = {x = 70, y = 60, name = 'gone-lab'}",
        ),
    ),
    (
        // (Parts a player upgraded to a mod's: of keep-busy's works, of a goal, of the ore plan and of a guarded place's.)
        "parts",
        concat!(
            "local r = rec(5) local function part(x) return {name = 'gone-inserter', type = 'inserter', x = x, y = 60.5, dir = 0, quality = 'normal'} end ",
            "local st = mod('autopilot_core').state(r) st.works = {surface = 'nauvis', parts = {['60,60'] = part(60.5)}} ",
            "st.ore_plan = {done = true, surface = 'nauvis', fields = {}, parts = {['62,60'] = 'gone-inserter'}} ",
            "local g = mod('goals').add(r, 'iron-gear-wheel', 5, 'PLAYER') g.parts = {['64,60'] = part(64.5)}",
        ),
    ),
    (
        "facts",
        concat!(
            "local r = rec(7) local job = {key = 'k', rev = '0/0', force = r.entity.force.index, surface = r.entity.surface.index, center = {x = 0, y = 0}, sliced = true} ",
            "local world = mod('knowledge.world') while (job.step or 1) < 9 do world.frontier_step(job, r.entity.force, r.entity.surface, job.center) end ",
            "storage.milestones = storage.milestones or {} storage.milestones[7] = {job = job, records = {nauvis = {surface_index = 1, told = {}, transitions = {}, ",
            "requests = {['import:gone-tech'] = {items = {'gone-bar'}, count = 5, what = 'gone-tech'}}}}} storage.keep_busy[7] = true",
        ),
    ),
    (
        "outpost",
        "local ok, err = pcall(mod('tools').run, 7, 'mine_patch', {resource = 'gone-ore', drills = 2}) if not ok then error(serpent.line(err)) end",
    ),
];

fn picked(name: &str) -> bool {
    crate::case::selector("GONE").is_none_or(|v| v.split(',').any(|x| x == name))
}

const REC: &str = "local function rec(id) return storage.engineers[id] end ";

async fn build(server: &Server, save: &Path) -> R<()> {
    server.lua("rcon.print(1)").await?;
    check_eq!(CASE, server.lua(WORLD).await?.trim(), "ready", "the world");
    let app = server.game("gone");
    app.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
    for (id, x) in [(3, 10.0), (5, 20.0), (7, 30.0), (9, 40.0)] {
        app.test_engineer(0, id, None, Some((x, 10.0))).await?;
    }
    let said = modl(
        server,
        &format!(
            "{REC} for _, id in ipairs({{0, 3, 5, 7, 9}}) do for n, k in pairs({{['iron-plate'] = 800, ['copper-plate'] = 200, wood = 50, coal = 100, stone = 100, ['wooden-chest'] = 2, ['burner-mining-drill'] = 8, ['stone-furnace'] = 8}}) do rec(id).entity.insert{{name = n, count = k}} end end rcon.print('ok')"
        ),
    )
    .await?;
    check_eq!(CASE, said.trim(), "ok", "the supplies");
    let set_up = async |name: &str| -> R<()> {
        for (_, code) in CASES.iter().filter(|(n, _)| *n == name && picked(name)) {
            let said = modl(server, &format!("{REC} {code} rcon.print('ok')")).await?;
            check_eq!(CASE, said.trim(), "ok", "{name} is set up");
        }
        Ok(())
    };
    // (The job last: it would be done before the save.)
    for (name, _) in CASES.iter().filter(|(n, _)| *n != "job") {
        set_up(name).await?;
    }
    if picked("kit") {
        // (What its last pass lacked, as it would be with a recipe of the mod's in the kit.)
        server.lua("game.speed = 5 rcon.print(1)").await?;
        server
            .until("a kit pass that changes nothing", 120.0, async || {
                let set = modl(server, "local d = storage.engineers[9].defense if d.kit_idle and next(storage.engineers[9].built or {}) then d.kit_idle.lacking, d.kit_idle.stock = {'gone-bar'}, 0 rcon.print('set') end").await?;
                Ok((set.trim() == "set").then_some(()))
            })
            .await?;
    }
    server.lua("game.speed = 1 rcon.print(1)").await?;
    if picked("job") {
        set_up("job").await?;
        server
            .until("the queued mining to start", 30.0, async || {
                let kind = modl(server, "local j = storage.engineers[5].job local t = storage.tasks[5].list[1] rcon.print(j and j.kind or serpent.line(t))").await?;
                if kind.contains("failed") || kind.contains("done") {
                    return Err(kind);
                }
                Ok((kind.trim() == "mine").then_some(()))
            })
            .await?;
    }
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    if picked("ride") {
        // (In the air at the save, whatever the others took; down soon after the load.)
        modl(server, "storage.engineers[3].ride.at = game.tick + 300").await?;
    }
    if picked("craft") {
        // (What a trip is for as an earlier build wrote it: no count, nobody's. Now that no tick reads it before the save.)
        modl(server, "local r = storage.engineers[0] r.crafts = r.crafts or {} r.crafts.trip = {till = game.tick + 100000, items = {['iron-plate'] = true, ['gone-bar'] = true}}").await?;
    }
    let errors = errors_in(&server.log());
    check!(
        CASE,
        errors.is_empty(),
        "no script error before the save: {errors:?}"
    );
    server.keep_save(save).await
}

/// Where a name of the removed mod still stands in `storage`: `path = name`, keys and values, whole strings only (a sentence may say it).
const LEFT: &str = concat!(
    "local out, seen = {}, {} local function walk(v, path) if type(v) == 'string' and v:match('^gone%-%l+$') then out[#out + 1] = path .. ' = ' .. v end ",
    "if type(v) ~= 'table' or seen[v] then return end seen[v] = true for k, x in pairs(v) do ",
    "if type(k) == 'string' and k:match('^gone%-%l+$') then out[#out + 1] = path .. ' has ' .. k end walk(x, path .. '.' .. tostring(k)) end end ",
    "walk(storage, 'storage') table.sort(out) rcon.print(helpers.table_to_json({left = out}))",
);

/// What became of it: each owner told once, what is still possible goes on.
const STATE: &str = concat!(
    "local bad = {} local function want(ok, what) if not ok then bad[#bad + 1] = what end end ",
    "local said = {} for id, log in pairs(storage.chat_log) do for _, l in ipairs(log) do local t = serpent.line(l) if t:find('in this game any more', 1, true) or t:find('any more: the mod', 1, true) then said[id] = (said[id] or 0) + 1 end end end ",
    "local e = storage.engineers ",
    "for _, book in pairs(storage.goals) do for _, g in ipairs(book.list) do ",
    "if g.item == 'gone-widget' or g.item == 'gone-ore' then want(g.status == 'BLOCKED' and g.reason:find('^GONE: '), g.item .. ': ' .. g.status .. ' ' .. tostring(g.reason)) ",
    "elseif not g.hung then want(g.status ~= 'BLOCKED' or not g.reason:find('gone-'), g.item .. ': ' .. g.status .. ' ' .. tostring(g.reason)) end end end ",
    "local blocks = storage.blocks and storage.blocks.list or {} local b = blocks[2] ",
    "if b then want(not blocks[1] and not b.takes and b.phase == 'blocked' and b.mark, 'the blocks: ' .. serpent.line(blocks)) end ",
    "for _, book in pairs(storage.goals) do for _, g in ipairs(book.list) do if g.hung then ",
    "want(b and g.status == 'BLOCKED' and g.reason:find('^NOT_MADE: gone%-bar'), 'the hung goal: ' .. g.status .. ' ' .. tostring(g.reason)) end end end ",
    "for _, p in ipairs(e[0].memory and e[0].memory.places or {}) do want(p.gone and not p.link, 'the place is not flagged') end ",
    "want(not e[3].ride and not e[3].travel and e[3].entity.valid and e[3].entity.surface.name == 'nauvis', 'the flight did not end on nauvis') ",
    "local t = (storage.tasks or {})[5] and storage.tasks[5].list[1] want(not t or t.status == 'failed' and tostring(t.reason):find('gone%-ore'), 'the task: ' .. serpent.line(t)) ",
    // (Four matters of engineer 0's, one line each, kept though no player is here: two goals, the hung one and the place.)
    "for id, n in pairs(said) do want(n <= 4, 'engineer ' .. id .. ' said it ' .. n .. ' times') end ",
    "rcon.print(table.concat(bad, '; '))",
);

async fn check_loaded(server: &Server) -> R<()> {
    let tick = async || -> R<u64> {
        let t = server.lua("rcon.print(game.tick)").await?;
        t.trim().parse().map_err(|_| format!("[{CASE}] tick: {t}"))
    };
    let names = server
        .lua("rcon.print(prototypes.item['gone-bar'] == nil and prototypes.entity['gone-ore'] == nil)")
        .await?;
    check_eq!(CASE, names.trim(), "true", "the mod is gone");
    let end = tick().await? + 1200;
    server.lua("game.tick_paused = false rcon.print(1)").await?;
    server
        .until("1,200 ticks without the mod", 120.0, async || {
            Ok((tick().await? >= end).then_some(()))
        })
        .await?;
    let errors = errors_in(&server.log());
    check!(CASE, errors.is_empty(), "no script error: {errors:?}");
    let left: Value =
        serde_json::from_str(&modl(server, LEFT).await?).map_err(|e| e.to_string())?;
    // (Only said: what a goal was for, what a task asked, what the app is still to be told, why a remembered place is no longer valid.)
    let said = |l: &str| {
        // (A stopped goal's reason names what is gone: it is what it says.)
        let goal = l.contains("storage.goals.")
            && (l.contains(".item = ") || l.contains(".gone = ") || l.contains(".why.name = "));
        let place = l.contains(".memory.places.") && l.contains(".gone.");
        goal || place || l.contains("storage.tasks.") || l.contains("storage.events.")
    };
    let bad: Vec<Value> = list(&left["left"])
        .into_iter()
        .filter(|l| !said(l.as_str().unwrap_or("")))
        .collect();
    check!(
        CASE,
        bad.is_empty(),
        "names of the removed mod are left: {bad:#?}"
    );
    let bad = modl(server, STATE).await?;
    check!(CASE, bad.trim().is_empty(), "what it said and kept: {bad}");
    Ok(())
}

pub async fn run(session: &Session) -> R<()> {
    let keep = crate::case::selector("KEEP_SAVES").is_some();
    let save = OwnSave::new("migration-gone")?.keep(keep);
    let mut o = StartOptions::port(ports::MIGRATION);
    o.fixture_mods = vec![fixture()];
    session
        .server(o, async |server: &Server| build(server, &save).await)
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save.to_path_buf());
    let result = session
        .server(o, async |server: &Server| check_loaded(server).await)
        .await;
    result?;
    println!("  a save whose mod was removed loads and goes on");
    Ok(())
}
