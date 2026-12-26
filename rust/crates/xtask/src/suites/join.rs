//! A player who joins halfway: server A plays a world (its module locals warm), and at each save point one command pauses the game,
//! sets `ticks_to_run` and saves. A runs those ticks; server B loads the save (module locals cold, as a joiner's are) and runs as
//! many from the tick the save holds, which on a busy machine is later than the command's; A goes on to the same tick. Paused
//! there, both dump the mod's whole `storage` and the game around it (engineers, entities of every force, production statistics,
//! research), and any line that differs is a desync in a real game. Nothing is typed into A's console between the save and its
//! first stop, nor into either while they run to the tick compared.
//!
//! Each save point waits (in the save's own command) until the work it names is really going on, and prints it. `POINTS=a,b` picks
//! points by name (the world's state builds up in their order, so one left out changes what the later ones see). `TICKS` (900) is how
//! long both run. `TEST_SPACE_AGE=1` adds Space Age and a third engineer on Gleba, whose keep-busy reads the research frontier.
//!
//! `JOIN_BUS=1` instead: a standing bus and one engineer, asked for red science with no place named, and a save point inside
//! each stage of the block that goes up (finding the bus, choosing recipes, watching the lines, shape, site, ghosts, the
//! build, the taps, measuring).
//!
//! A real save, run by hand and not part of any suite list: `JOIN_SAVE=<save.zip> JOIN_MODS=<a private copy of its mods folder>
//! cargo xtask test join`. Both servers get a copy of that folder with this tree's mod in it, keep-busy is switched on for every
//! engineer, and the save points are taken after the load and twice later. Never point it at the game's own folders.
mod going;

use super::block_build::ITEMS;
use super::block_bus;
use super::util::{LUA_OBJ, OWN_TABLES, PRELUDE, errors_in, modj, space_age};
use crate::case::{Selection, select};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, exclusive_dir, private_dir};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const HELPERS: &str = concat!(
    "local function ids() local o = {} for id in pairs(storage.engineers) do o[#o + 1] = id end table.sort(o) return o end ",
    "local function any(f) for _, id in ipairs(ids()) do local r = storage.engineers[id] if r.entity and r.entity.valid and f(r, r.entity, id) then return true end end return false end ",
    "local function walking() return any(function(_, e) return e.walking_state.walking end) end ",
    "local function crafting() return any(function(_, e) return e.crafting_queue_size > 0 end) end ",
    "local function waiting() return any(function(r) return r.crafts ~= nil and r.crafts.list ~= nil and #r.crafts.list > 0 end) end ",
    "local function working() return any(function(r) return r.job ~= nil end) end ",
    // Every open search under a goal: "key(stage)".
    "local function searches(g) local o = {} local function walk(t, d) for k, v in pairs(t) do if type(v) == 'table' then ",
    "if type(k) == 'string' and k:find('search$') then o[#o + 1] = k .. '(' .. tostring(v.stage or '') .. ')' elseif d < 3 then walk(v, d + 1) end end end end ",
    "walk(g, 0) table.sort(o) return o end ",
    "local function goals(id) return ((storage.goals or {})[id] or {}).list or {} end ",
    "local function searching(pat) return any(function(_, _, id) for _, g in pairs(goals(id)) do for _, s in ipairs(searches(g)) do if s:find(pat) then return true end end end return false end) end ",
    "local function open_goals() local n = 0 any(function(_, _, id) for _, g in pairs(goals(id)) do if g.status ~= 'COMPLETE' and g.status ~= 'CANCELLED' then n = n + 1 break end end end) return n end ",
    "local function frontier() return any(function(_, _, id) local c = (storage.milestones or {})[id] local j = c and c.job return j ~= nil and not j.result and (j.step or 1) > 2 end) end ",
    // Two engineers' plans looked for at once (goals_planning), each search half-way; begun again when they were through before the look.
    "local function plans_halfway() local G, n = mod('goals'), 0 for id, item in pairs({[0] = 'utility-science-pack', [11] = 'production-science-pack'}) do ",
    "local done = G.planned(storage.engineers[id], item, 30) for _, j in ipairs(storage.goal_plans[id]) do if j.machine then n = n + 1 end end ",
    "if done then storage.goal_plans = nil return false end end return n == 2 end ",
    "local function units() local n = 0 for _, s in pairs(game.surfaces) do n = n + s.count_entities_filtered{force = 'enemy', type = 'unit'} end return n end ",
    "local function shells() local n = 0 for _, s in pairs(game.surfaces) do n = n + s.count_entities_filtered{type = 'artillery-projectile'} end return n end ",
    "local function busy() local o = {} for _, id in ipairs(ids()) do local r = storage.engineers[id] local e = r.entity ",
    "local l = '    engineer ' .. id .. ' (owner ' .. tostring(r.owner) .. '): job ' .. (r.job and (r.job.kind .. ' \"' .. tostring(r.job.describe or ''):sub(1, 60) .. '\"') or '-') ",
    "if e and e.valid then l = l .. (e.walking_state.walking and ', walking' or '') .. ', crafting ' .. e.crafting_queue_size .. ', waiting ' .. #((r.crafts or {}).list or {}) end ",
    "if r.auto then l = l .. ', auto \"' .. tostring(r.auto.status):sub(1, 90) .. '\"' end ",
    "local j = ((storage.milestones or {})[id] or {}).job if j then l = l .. ', frontier job step ' .. tostring(j.step) end o[#o + 1] = l ",
    "for _, g in pairs(goals(id)) do o[#o + 1] = '      ' .. g.id .. ' ' .. tostring(g.item or g.kind) .. ' ' .. g.status .. ' ' .. table.concat(searches(g), ' ') .. (g.status == 'BLOCKED' and tostring(g.reason):sub(1, 120) or '') end end ",
    "o[#o + 1] = '    enemy units ' .. units() .. ', shells in flight ' .. shells() .. ', path requests ' .. table_size(storage.path_requests or {}) ",
    "return table.concat(o, '\\n') end ",
);

/// One line a value, `path<TAB>value`: the whole of `storage`, then the game around it.
const DUMP: &str = concat!(
    "local out = {} local function emit(p, v) out[#out + 1] = p .. '\\t' .. v end ",
    "local function lit(v) local t = type(v) if t == 'number' then return string.format('%.17g', v) end if t == 'userdata' then return obj(v) end ",
    "return (tostring(v):gsub('[\\n\\t]', ' ')) end ",
    "local seen = {} local function walk(p, v) if type(v) ~= 'table' then emit(p, lit(v)) return end ",
    "if seen[v] then emit(p, '=the table at ' .. seen[v]) return end seen[v] = p ",
    "if getmetatable(v) then emit(p .. '.<metatable>', 'set') end ",
    "local keys, n = {}, 0 for k, x in pairs(v) do n = n + 1 local s = k if type(k) == 'table' then s = '<' .. (seen[k] or 'key ' .. n) .. '>' elseif type(k) ~= 'number' then s = lit(k) end keys[#keys + 1] = {t = type(k), s = s, x = x} end ",
    "table.sort(keys, function(a, b) if a.t ~= b.t then return a.t < b.t end return a.s < b.s end) ",
    "if #keys == 0 then emit(p, '{}') end for _, e in ipairs(keys) do walk(p .. '.' .. tostring(e.s), e.x) end end ",
    "walk('storage', storage) seen = {} ",
    "local function contents(inv) local o = {} for _, c in ipairs(inv.get_contents()) do local k = c.name .. '/' .. c.quality o[k] = (o[k] or 0) + c.count end return o end ",
    "local function try(f) local ok, v = pcall(f) if ok then return v end end ",
    "local function describe(e) local d = {direction = e.direction, health = try(function() return e.health end), force = e.force.name} ",
    "for _, k in ipairs({'energy', 'temperature', 'crafting_progress', 'products_finished', 'status', 'orientation', 'speed', 'mining_progress', 'amount'}) do d[k] = try(function() return e[k] end) end ",
    "d.recipe = try(function() return e.get_recipe().name end) d.fluids = try(function() return e.get_fluid_contents() end) ",
    "if e.type == 'inserter' then d.held = try(function() return e.held_stack.valid_for_read and (e.held_stack.name .. ' ' .. e.held_stack.count) or nil end) end ",
    "if e.name == 'item-on-ground' then d.stack = try(function() return e.stack.name .. ' ' .. e.stack.count end) end ",
    "for i = 1, 12 do local c = try(function() local inv = e.get_inventory(i) return inv and contents(inv) end) if c and next(c) then d['inventory' .. i] = c end end return d end ",
    "walk('game.tick', game.tick) ",
    "local ids = {} for id in pairs(storage.engineers) do ids[#ids + 1] = id end table.sort(ids) ",
    "for _, id in ipairs(ids) do local e = storage.engineers[id].entity if e and e.valid then local p = 'game.engineer.' .. id ",
    "walk(p .. '.position', {e.position.x, e.position.y, e.surface.name}) walk(p .. '.health', e.health) walk(p .. '.walking', e.walking_state) ",
    "walk(p .. '.mining', e.mining_state.mining) walk(p .. '.shooting', e.shooting_state) walk(p .. '.queue', e.crafting_queue or {}) ",
    "walk(p .. '.queue_progress', e.crafting_queue_size > 0 and e.crafting_queue_progress or 0) ",
    "for name, i in pairs({main = defines.inventory.character_main, guns = defines.inventory.character_guns, ammo = defines.inventory.character_ammo, armor = defines.inventory.character_armor, trash = defines.inventory.character_trash}) do ",
    "local inv = e.get_inventory(i) if inv then walk(p .. '.' .. name, contents(inv)) end end end end ",
    "local forces, mine = {}, {} for name in pairs(game.forces) do forces[#forces + 1] = name end table.sort(forces) ",
    "for _, name in ipairs(forces) do if name ~= 'neutral' then mine[#mine + 1] = name end end ",
    "local surfaces = {} for _, s in pairs(game.surfaces) do surfaces[#surfaces + 1] = s end table.sort(surfaces, function(a, b) return a.index < b.index end) ",
    "for _, s in ipairs(surfaces) do local list, ground = {}, {} ",
    "local function add(e) local k = 'game.entity.' .. s.name .. '.' .. e.name .. '@' .. e.position.x .. ',' .. e.position.y .. '#' .. tostring(e.unit_number) ",
    "local d = describe(e) list[#list + 1] = {k = k, d = d, t = serpent.line(d, {sortkeys = true, comment = false})} end ",
    "for _, e in ipairs(s.find_entities_filtered{force = mine}) do add(e) end ",
    "local nature = {} for _, e in ipairs(s.find_entities_filtered{force = 'neutral'}) do if e.name == 'item-on-ground' or e.type == 'container' then add(e) else ",
    "local n = nature[e.name] or {count = 0, amount = 0} nature[e.name] = n n.count = n.count + 1 if e.type == 'resource' then n.amount = n.amount + e.amount end end end ",
    "table.sort(list, function(a, b) if a.k ~= b.k then return a.k < b.k end return a.t < b.t end) ",
    "local last, n = nil, 0 for _, x in ipairs(list) do n = x.k == last and n + 1 or 0 last = x.k walk(x.k .. (n > 0 and ('~' .. n) or ''), x.d) end ",
    "walk('game.nature.' .. s.name, nature) ",
    "for _, f in ipairs(mine) do local force = game.forces[f] local p = 'game.statistics.' .. s.name .. '.' .. f ",
    "for name, get in pairs({item = 'get_item_production_statistics', fluid = 'get_fluid_production_statistics', kill = 'get_kill_count_statistics', build = 'get_entity_build_count_statistics'}) do ",
    "local st = force[get](s) walk(p .. '.' .. name, {input = st.input_counts, output = st.output_counts}) end end end ",
    "for _, f in ipairs(mine) do local force = game.forces[f] local done = {} for name, t in pairs(force.technologies) do if t.researched then done[name] = t.level end end ",
    "local queue = {} for _, t in ipairs(force.research_queue) do queue[#queue + 1] = t.name end ",
    "walk('game.research.' .. f, {current = force.current_research and force.current_research.name, progress = force.research_progress, queue = queue, researched = done}) end ",
);

/// The fluid line's recipe: the base game has no item made from one fluid alone.
fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-water-brick";
    (
        name.into(),
        vec![
            (
                "info.json".into(),
                json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]})
                    .to_string(),
            ),
            (
                "data.lua".into(),
                r#"data:extend({
  {type = "item", name = "join-water-brick", icon = "__base__/graphics/icons/stone-brick.png", subgroup = "intermediate-product", stack_size = 100},
  {type = "recipe", name = "join-water-brick", categories = {"crafting-with-fluid"}, enabled = true, energy_required = 2,
   ingredients = {{type = "fluid", name = "water", amount = 10}}, results = {{type = "item", name = "join-water-brick", amount = 1}}},
})
"#
                .into(),
            ),
        ],
    )
}

fn ticks() -> i64 {
    crate::case::selector("TICKS")
        .and_then(|v| v.parse().ok())
        .unwrap_or(900)
}

async fn tick_of(server: &Server) -> R<i64> {
    let t = server.lua("rcon.print(game.tick)").await?;
    t.trim().parse().map_err(|_| format!("no tick: {t}"))
}

/// How long the tick may stand still short of where the game has to get: however long the ticks take on a busy machine.
const STILL: Duration = Duration::from_secs(120);

/// Waits without asking the server anything for as long as the ticks should take, then until it stands at `to`. It fails when the
/// tick stops moving short of it, not by how long it has been.
async fn stands_at(server: &Server, to: i64) -> R<()> {
    tokio::time::sleep(Duration::from_secs_f64(ticks() as f64 / 60.0 + 3.0)).await;
    let (mut last, mut since) = (0, Instant::now());
    loop {
        let t = tick_of(server).await?;
        check!("join/ticks", t <= to, "the game ran past tick {to}, to {t}");
        if t == to {
            return Ok(());
        }
        if t != last {
            (last, since) = (t, Instant::now());
        }
        check!(
            "join/ticks",
            since.elapsed() < STILL,
            "the game stands at tick {t}, short of {to}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

pub(super) async fn dump(server: &Server, label: &str) -> R<String> {
    let said = server
        .mod_lua(&format!(
            "{LUA_OBJ}{DUMP}helpers.write_file('join-{label}.txt', table.concat(out, '\\n')) rcon.print(#out)"
        ))
        .await?;
    check!(
        "join/dump",
        said.trim().parse::<usize>().is_ok_and(|n| n > 100),
        "the dump said: {said}"
    );
    let path = server
        .folder()
        .join("script-output")
        .join(format!("join-{label}.txt"));
    let started = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(&path)
            && text.lines().count() == said.trim().parse::<usize>().unwrap_or(0)
        {
            return Ok(text);
        }
        check!(
            "join/dump",
            started.elapsed() < Duration::from_secs(60),
            "{} never appeared whole",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The lines of `a` that `b` has otherwise or not at all, then what only `b` has.
pub(super) fn differences(a: &str, b: &str) -> Vec<String> {
    let parse = |t: &str| -> Vec<(String, String)> {
        t.lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(p, v)| (p.to_string(), v.to_string()))
            .collect()
    };
    let (a, b) = (parse(a), parse(b));
    let mut other: HashMap<&str, &str> = b.iter().map(|(p, v)| (p.as_str(), v.as_str())).collect();
    let mut out = vec![];
    let cut = |s: &str| s.chars().take(200).collect::<String>();
    for (p, v) in &a {
        match other.remove(p.as_str()) {
            Some(w) if w == v => {}
            Some(w) => out.push(format!(
                "{p}\n      warm: {}\n      cold: {}",
                cut(v),
                cut(w)
            )),
            None => out.push(format!("{p}\n      warm: {}\n      cold: -", cut(v))),
        }
    }
    for (p, v) in &b {
        if other.contains_key(p.as_str()) {
            out.push(format!("{p}\n      warm: -\n      cold: {}", cut(v)));
        }
    }
    out
}

/// This run's folder under `.local/join` (another variant may be running from the same tree). Its saves go when it ends, also after a
/// failure; the folder stays only for the dumps of a difference.
struct RunDir(PathBuf);

impl Drop for RunDir {
    fn drop(&mut self) {
        for entry in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|x| x == "zip") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

struct Run<'a> {
    session: &'a Session,
    /// How B is started (the save is filled in).
    cold: StartOptions,
    dir: PathBuf,
    only: Selection,
    failed: RefCell<Vec<String>>,
    /// How long both run from the next save point.
    ticks: std::cell::Cell<i64>,
}

impl Run<'_> {
    /// What `server` (`side` of point `name`) holds in `storage` that a joiner wouldn't (`util::OWN_TABLES`) fails the run.
    async fn walk(&self, server: &Server, name: &str, side: &str) -> R<()> {
        let said = server
            .mod_lua(&format!("{PRELUDE} {OWN_TABLES} rcon.print(own_tables())"))
            .await?;
        println!("  {name}, {side}: own-tables {}", said.trim());
        if said.trim() != "ok" {
            let found = format!("{name}, {side}, own-tables: {}", said.trim());
            self.failed.borrow_mut().push(found);
        }
        Ok(())
    }

    /// One save point on A: waits for `when` (Lua, with the helpers), saves in the same command, runs both and compares.
    async fn point(&self, a: &Server, name: &str, when: &str) -> R<()> {
        self.sampled(a, name, when, "").await.map(|_| ())
    }

    /// `point`, and what `sample` (Lua that defines `sample()`) gives at the save and on the joiner after its last tick; None
    /// when the point is left out.
    async fn sampled(
        &self,
        a: &Server,
        name: &str,
        when: &str,
        sample: &str,
    ) -> R<Option<(Value, Value)>> {
        if !self.only.take(name) {
            return Ok(None);
        }
        let n = self.ticks.get();
        let file = format!("join-{name}");
        std::fs::create_dir_all(a.folder().join("saves")).map_err(|e| e.to_string())?;
        let now = if sample.is_empty() { "{}" } else { "sample()" };
        let command = format!(
            "{HELPERS} {sample} if not ({when}) then rcon.print('no') return end local b = busy() local now = helpers.table_to_json({now}) game.tick_paused = true game.ticks_to_run = {n} game.server_save('{file}') rcon.print(game.tick .. '\\n' .. now .. '\\n' .. b)"
        );
        let parsed = |t: &str| -> R<Value> {
            serde_json::from_str(t.trim()).map_err(|e| format!("{name}: not JSON ({e}): {t}"))
        };
        let started = Instant::now();
        let (tick, before, busy) = loop {
            let said = a.mod_lua(&command).await?;
            if let Some((t, rest)) = said.trim_end().split_once('\n')
                && let Ok(t) = t.trim().parse::<i64>()
                && let Some((now, busy)) = rest.split_once('\n')
            {
                break (t, parsed(now)?, busy.to_string());
            }
            check!("join/point", said.trim() == "no", "{name}: {said}");
            if started.elapsed() > Duration::from_secs(180) {
                let now = a.mod_lua(&format!("{HELPERS} rcon.print(busy())")).await?;
                return Err(format!(
                    "[join/point] {name}: never happened ({when}); now:\n{now}"
                ));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        println!("\n=== {name}: saved at tick {tick}, {n} ticks ===\n{busy}");
        let save = self.dir.join(format!("{file}.zip"));
        take(&a.folder().join("saves").join(format!("{file}.zip")), &save).await?;
        stands_at(a, tick + n).await?;
        let warm = RefCell::new(String::new());
        let mut options = self.cold.clone();
        options.save = Some(save.clone());
        let cold = RefCell::new(String::new());
        let after = RefCell::new(json!({}));
        let result = self
            .session
            .server(options, async |b: &Server| {
                // Counted from the tick the loaded save has, not the one the save's command answered with: on a busy machine the save is
                // written ticks later, and its own count of ticks left to run may not end where the warm server's did. The joiner runs
                // `n` ticks from where it is, and the warm server goes on to the same tick.
                let end = b
                    .lua(&format!(
                        "game.tick_paused = true game.ticks_to_run = {n} rcon.print(game.tick + {n})"
                    ))
                    .await?;
                let end: i64 = end.trim().parse().map_err(|_| format!("no tick: {end}"))?;
                a.lua(&format!("game.ticks_to_run = {end} - game.tick rcon.print(1)"))
                    .await?;
                stands_at(a, end).await?;
                *warm.borrow_mut() = dump(a, name).await?;
                stands_at(b, end).await?;
                *cold.borrow_mut() = dump(b, name).await?;
                // (After both dumps: the walk itself fills caches.)
                self.walk(a, name, "warm").await?;
                self.walk(b, name, "cold").await?;
                if !sample.is_empty() {
                    let now = b
                        .mod_lua(&format!(
                            "{sample} rcon.print(helpers.table_to_json(sample()))"
                        ))
                        .await?;
                    *after.borrow_mut() = parsed(&now)?;
                }
                let errors = errors_in(&b.log());
                check!(
                    "join/log",
                    errors.is_empty(),
                    "the cold server's log: {errors:?}"
                );
                Ok(())
            })
            .await;
        let _ = std::fs::remove_file(&save);
        result?;
        let errors = errors_in(&a.log());
        check!(
            "join/log",
            errors.is_empty(),
            "the warm server's log: {errors:?}"
        );
        let warm = warm.into_inner();
        let differ = differences(&warm, &cold.borrow());
        if differ.is_empty() {
            println!(
                "  {name}: identical ({} lines compared)",
                warm.lines().count()
            );
        } else {
            let shown = differ
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n    ");
            println!("  {name}: {} difference(s):\n    {shown}", differ.len());
            for (side, text) in [("warm", &warm), ("cold", &*cold.borrow())] {
                let to = self.dir.join(format!("{file}-{side}.txt"));
                std::fs::write(&to, text).map_err(|e| e.to_string())?;
                println!("  the whole {side} dump: {}", to.display());
            }
            self.failed.borrow_mut().push(format!(
                "{name}: {} difference(s), first {}",
                differ.len(),
                differ[0]
            ));
        }
        a.lua("game.tick_paused = false rcon.print(1)").await?;
        Ok(Some((before, after.into_inner())))
    }
}

/// The save the server is writing at `from`, once it stops growing.
async fn take(from: &Path, to: &Path) -> R<()> {
    let started = Instant::now();
    let mut last = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let len = std::fs::metadata(from).map(|m| m.len()).unwrap_or(0);
        if len > 0 && len == last {
            std::fs::copy(from, to).map_err(|e| e.to_string())?;
            return Ok(());
        }
        last = len;
        check!(
            "join/save",
            started.elapsed() < Duration::from_secs(120),
            "{} wasn't written",
            from.display()
        );
    }
}

async fn tool(game: &crate::game::Game, name: &str, args: serde_json::Value) -> R<()> {
    let r = game.tool(name, args.clone()).await?;
    println!(
        "  setup: {name} {args} -> {}",
        if r.ok {
            "ok".to_string()
        } else {
            r.error.clone()
        }
    );
    check!("join/setup", r.ok, "{name} {args}: {}", r.error);
    Ok(())
}

const WORLD: &str = concat!(
    r#"local s = game.surfaces[1] s.peaceful_mode = true s.request_to_generate_chunks({0,0}, 8) s.force_generate_chunk_requests() "#,
    r#"for _, e in pairs(s.find_entities_filtered{force = "enemy"}) do e.destroy() end "#,
    r#"local f = game.forces.player for _, n in ipairs({'steam-power','electronics','automation-science-pack','automation','logistics','fluid-handling','gun-turret','electric-mining-drill'}) do if f.technologies[n] then f.technologies[n].researched = true end end "#,
    r#"f.chart(s, {{-256,-256},{256,256}}) rcon.print("ok")"#,
);

const POWER: &str = concat!(
    r#"local s = game.surfaces[1] local f = game.forces.player f.technologies["fluid-handling"].researched = true f.technologies["automation-2"].researched = true "#,
    r#"local at = s.find_non_colliding_position("substation", {-12, -12}, 30, 1) s.create_entity{name = "substation", position = at, force = f} "#,
    r#"local by = s.find_non_colliding_position("electric-energy-interface", {at.x - 3, at.y}, 10, 1) s.create_entity{name = "electric-energy-interface", position = by, force = f} rcon.print("ok")"#,
);

/// The force's production on, a fed chest of plates 150 tiles off and none in anyone's pack: far sources are asked for, out of the
/// one kept look at the force's chests and drills.
const FAR: &str = concat!(
    "settings.global['ai-engineer-use-force-production'] = {value = true} local s, f = game.surfaces[1], game.forces.player ",
    "local at = s.find_non_colliding_position('rocket-silo', {150, 40}, 60, 1) local x, y = math.floor(at.x) + 0.5, math.floor(at.y) + 0.5 ",
    "s.create_entity{name = 'transport-belt', position = {x - 2, y}, force = f} s.create_entity{name = 'burner-inserter', position = {x - 1, y}, direction = defines.direction.west, force = f} ",
    "s.create_entity{name = 'steel-chest', position = {x, y}, force = f}.insert{name = 'iron-plate', count = 4000} ",
    "for _, r in pairs(storage.engineers) do local n = r.entity.get_item_count('iron-plate') if n > 0 then r.entity.remove_item{name = 'iron-plate', count = n} end end rcon.print('ok')",
);

const SUPPLIES: &str = concat!(
    "local items = {{'iron-plate', 800}, {'copper-plate', 600}, {'iron-gear-wheel', 100}, {'wood', 100}, {'coal', 200}, {'stone', 200}, {'stone-furnace', 30}, ",
    "{'burner-mining-drill', 30}, {'electric-mining-drill', 20}, {'transport-belt', 600}, {'inserter', 60}, {'burner-inserter', 30}, {'small-electric-pole', 100}, ",
    "{'pipe', 100}, {'pipe-to-ground', 40}, {'offshore-pump', 3}, {'boiler', 4}, {'steam-engine', 8}, {'assembling-machine-2', 10}, {'wooden-chest', 20}} ",
    "for _, r in pairs(storage.engineers) do for _, i in ipairs(items) do r.entity.insert{name = i[1], count = i[2]} end end rcon.print('ok')",
);

/// Turrets by the engineer with biters coming at them, and an artillery turret with a nest in its range.
const FIGHT: &str = concat!(
    "local s = game.surfaces[1] s.peaceful_mode = false local e = storage.engineers[0].entity local p = e.position ",
    "local function put(name, x, y, force) local at = s.find_non_colliding_position(name, {p.x + x, p.y + y}, 40, 1) return at and s.create_entity{name = name, position = at, force = force or e.force} end ",
    "for i = -2, 2 do local t = put('gun-turret', 6, i * 3) if t then t.insert{name = 'firearm-magazine', count = 100} end end ",
    "local a = put('artillery-turret', -10, 0) if a then a.insert{name = 'artillery-shell', count = 15} end ",
    "for i = 1, 4 do put('biter-spawner', 150 + i * 6, i * 6, 'enemy') end ",
    "local g = s.create_unit_group{position = {p.x + 45, p.y}, force = 'enemy'} for i = 1, 40 do local u = put('medium-biter', 45 + i % 5, i % 9, 'enemy') if u then g.add_member(u) end end ",
    "g.set_command{type = defines.command.attack_area, destination = p, radius = 20} g.start_moving() rcon.print(a and 'ok' or 'no artillery')",
);

async fn build(a: &Server, save: &Path) -> R<()> {
    a.lua("rcon.print(1)").await?;
    a.lua(WORLD).await?;
    let app = a.game("join-app");
    app.test_spawn(Some((0.0, 0.0)), None, None).await?;
    app.test_engineer(7, 11, Some("Second"), Some((3.0, 3.0)))
        .await?;
    let other = a.game("join-app2");
    other.call("test_pair", json!({"owner": 7})).await?;
    // (Owners 5 and 6 plan the outpost and the fluid line: an engineer works one goal at a time.)
    for (owner, id, app) in [(5, 21, "join-app3"), (6, 22, "join-app4")] {
        a.game("join-app")
            .test_engineer(owner, id, None, Some((-3.0, (id - 18) as f64)))
            .await?;
        a.game(app)
            .call("test_pair", json!({"owner": owner}))
            .await?;
    }
    if space_age() {
        a.lua(concat!(
            "local s = game.planets.gleba.create_surface() s.request_to_generate_chunks({0,0}, 8) s.force_generate_chunk_requests() ",
            "for _, x in pairs(s.find_entities_filtered{force = 'enemy'}) do x.destroy() end rcon.print('ok')",
        ))
        .await?;
        app.call(
            "test_engineer",
            json!({"owner": 9, "id": 12, "name": "Third", "surface": "gleba"}),
        )
        .await?;
    }
    check!(
        "join/setup",
        a.mod_lua(SUPPLIES).await?.trim() == "ok",
        "the supplies"
    );
    app.test_keep_busy(true).await?;
    if space_age() {
        a.mod_lua("mod('bridge_chat').set_busy(12, true) rcon.print('ok')")
            .await?;
    }
    tool(&other, "walk_to", json!({"x": 90, "y": 60})).await?;
    a.keep_save(save).await
}

/// The points of the made world, on A loaded from its starting save.
async fn made(run: &Run<'_>, a: &Server) -> R<()> {
    let app = a.game("join-app");
    let other = a.game("join-app2");
    let t0 = tick_of(a).await?;
    run.point(
        a,
        "after-load",
        &format!("game.tick >= {} and (walking() or working())", t0 + 60),
    )
    .await?;
    tool(
        &app,
        "craft",
        json!({"recipe": "iron-gear-wheel", "count": 60}),
    )
    .await?;
    tool(
        &other,
        "craft",
        json!({"recipe": "electronic-circuit", "count": 80}),
    )
    .await?;
    tool(&other, "walk_to", json!({"x": -90, "y": -60})).await?;
    run.point(a, "build-order", "walking() and crafting()")
        .await?;
    tool(
        &app,
        "goal",
        json!({"item": "electronic-circuit", "per_minute": 30}),
    )
    .await?;
    tool(
        &other,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 60}),
    )
    .await?;
    run.point(
        a,
        "two-owners-planning",
        "open_goals() >= 2 and searching('search')",
    )
    .await?;
    run.point(a, "goal-plans", "plans_halfway()").await?;
    tool(
        &a.game("join-app3"),
        "mine_patch",
        json!({"resource": "iron-ore", "drills": 3}),
    )
    .await?;
    run.point(a, "outpost-search", "searching('^search%(')")
        .await?;
    // (Saved with the look some way into its 600 ticks: both must search again at the same tick, or at the next chest built.)
    if run.only.picks("far-look") {
        let set = "settings.global['ai-engineer-use-force-production'] =";
        a.mod_lua(FAR).await?;
        let age = "(storage.standing and next(storage.standing) and game.tick - storage.standing[next(storage.standing)].at or -1)";
        run.point(a, "far-look", &format!("{age} >= 60 and {age} < 540"))
            .await?;
        a.mod_lua(&format!("{set} {{value = false}} for _, r in pairs(storage.engineers) do r.entity.insert{{name = 'iron-plate', count = 800}} end rcon.print(1)"))
            .await?;
    }
    // (Its machine is an assembling machine 2 on power.)
    a.lua(POWER).await?;
    tool(
        &a.game("join-app4"),
        "goal",
        json!({"item": "join-water-brick", "per_minute": 20}),
    )
    .await?;
    run.point(a, "fluid-search", "searching('fluid_search')")
        .await?;
    a.lua(
        "game.forces.player.technologies['logistic-science-pack'].researched = true rcon.print(1)",
    )
    .await?;
    let t = tick_of(a).await?;
    let when = if space_age() {
        "frontier()".to_string()
    } else {
        format!("game.tick >= {}", t + 2)
    };
    run.point(a, "research-finished", &when).await?;
    let said = a.mod_lua(FIGHT).await?;
    check!("join/setup", said.trim() == "ok", "the fight: {said}");
    tool(
        &app,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 160, "y": 12, "hold": false, "spot": true}),
    )
    .await?;
    run.point(a, "fight", "units() > 0 and shells() > 0")
        .await?;
    going::point(run, a).await
}

/// A bus, an engineer beside it with what the block takes, and the plates on the lines.
async fn bus_build(a: &Server, save: &Path) -> R<()> {
    a.lua("rcon.print(1)").await?;
    modj(a, &block_bus::world(&block_bus::CASES[0])).await?;
    a.game("join-app")
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        a,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(a, ITEMS).await?;
    modj(a, "game.speed = 30 rcon.print('{}')").await?;
    let to = tick_of(a).await? + 3600;
    a.until("the plates on the lines", 300.0, async || {
        Ok((tick_of(a).await? >= to).then_some(()))
    })
    .await?;
    // (Pairs of empty belts, no bus: enough that sorting the belts near home takes several steps, and reading the places too.)
    modj(a, "local s = game.surfaces[1] for k = 0, 21 do local y = 40 + 5 * math.floor(k / 2) + k % 2 for x = -90, 90 do assert(s.create_entity{name = 'transport-belt', position = {x + 0.5, y + 0.5}, force = game.forces.player}) end end rcon.print('{}')").await?;
    a.keep_save(save).await
}

/// A save inside each stage of a hung block, in the order they come.
async fn bus_points(run: &Run<'_>, a: &Server) -> R<()> {
    a.lua("rcon.print(1)").await?;
    // (The first stages are a few ticks long: slow enough that each tick can be caught.)
    a.lua("game.speed = 0.1 rcon.print(1)").await?;
    // (JOIN_AUTO: asked as keep-busy asks.)
    let call = if crate::case::selector("JOIN_AUTO").is_some() {
        "auto(storage.engineers[storage.who], 'automation-science-pack', 60, 18000)"
    } else {
        "try(storage.engineers[storage.who], 'automation-science-pack', nil)"
    };
    let ask = format!("(function() {PRELUDE} mod('block_goal').{call} return true end)()");
    let phase = |p: &str| {
        format!(
            "storage.blocks and storage.blocks.list[1] and storage.blocks.list[1].phase == '{p}'"
        )
    };
    // (A stage a few ticks long is run a few ticks, so that the next one is still to come.)
    for (name, when, n) in [
        ("bus-find", ask, 1),
        (
            "bus-sorting",
            "storage.blocks.list[1].search and storage.blocks.list[1].search.belts".into(),
            1,
        ),
        (
            "bus-reading",
            "storage.blocks.list[1].search and storage.blocks.list[1].search.places".into(),
            1,
        ),
        // (Saved after the search's first tick, so that the warm server holds its graph and the cold one must build it.)
        ("bus-recipes", phase("recipes"), 60),
        ("bus-budget", phase("budget"), 900),
        ("bus-shape", phase("shape"), 8),
        ("bus-site", phase("site"), 8),
        ("bus-ghosts", phase("ghosts"), 3),
        ("bus-building", phase("build"), 600),
        ("bus-taps", phase("taps"), 30),
        ("bus-measure", phase("measure"), 900),
    ] {
        run.ticks.set(n);
        if name == "bus-budget" {
            a.lua("game.speed = 1 rcon.print(1)").await?;
        }
        run.point(a, name, &when).await?;
    }
    Ok(())
}

/// The points of a real save: keep-busy on for everyone.
async fn real(run: &Run<'_>, a: &Server) -> R<()> {
    a.lua("rcon.print(1)").await?;
    let t0 = tick_of(a).await?;
    let said = a
        .mod_lua("local C = mod('bridge_chat') local n = 0 for id, r in pairs(storage.engineers) do if r.entity and r.entity.valid then C.set_busy(id, true) n = n + 1 end end rcon.print(n)")
        .await?;
    println!("  keep-busy on for {} engineer(s)", said.trim());
    for (name, after) in [("after-load", 90), ("later", 1800), ("much-later", 5400)] {
        run.point(a, name, &format!("game.tick >= {}", t0 + after))
            .await?;
    }
    Ok(())
}

/// Every save point's name (made world, bus, real save): what `POINTS` takes.
#[rustfmt::skip]
pub(super) const POINTS: [&str; 22] = [
    "after-load", "build-order", "two-owners-planning", "outpost-search", "far-look", "fluid-search", "research-finished", "fight", "on-the-way",
    "bus-find", "bus-sorting", "bus-reading", "bus-recipes", "bus-budget", "bus-shape", "bus-site", "bus-ghosts",
    "bus-building", "bus-taps", "bus-measure", "later", "much-later",
];

pub async fn run() -> R<()> {
    let real_save = crate::case::selector("JOIN_SAVE").map(PathBuf::from);
    let real_mods = crate::case::selector("JOIN_MODS").map(PathBuf::from);
    check!(
        "join",
        real_save.is_some() == real_mods.is_some(),
        "JOIN_SAVE and JOIN_MODS go together"
    );
    let bus = std::env::var_os("JOIN_BUS").is_some();
    with_session("join", async |s: &Session| {
        let own = RunDir(exclusive_dir(&private_dir(&[".local", "join"])?, "run")?);
        let dir = own.0.clone();
        let mut options = StartOptions::port(ports::JOIN);
        options.unwatched = true;
        options.ready_timeout = Some(Duration::from_secs(600));
        if let Some(mods) = &real_mods {
            options.mods_from = Some(mods.clone());
        } else {
            options.space_age = space_age() && !bus;
            options.fixture_mods = vec![fixture()];
        }
        let mut cold = options.clone();
        cold.port = Some(ports::JOIN_2);
        let start = match &real_save {
            Some(save) => save.clone(),
            None => {
                let save = dir.join("start.zip");
                s.server(options.clone(), async |a: &Server| {
                    if bus {
                        bus_build(a, &save).await
                    } else {
                        build(a, &save).await
                    }
                })
                .await?;
                save
            }
        };
        let run = Run {
            session: s,
            cold,
            dir,
            only: select("POINTS", &POINTS)?,
            failed: RefCell::new(vec![]),
            ticks: std::cell::Cell::new(ticks()),
        };
        options.save = Some(start);
        s.server(options, async |a: &Server| {
            if real_save.is_some() {
                real(&run, a).await
            } else if bus {
                bus_points(&run, a).await
            } else {
                made(&run, a).await
            }
        })
        .await?;
        let failed = run.failed.borrow();
        check!(
            "join",
            failed.is_empty(),
            "a joining player would desync:\n  {}",
            failed.join("\n  ")
        );
        Ok(())
    })
    .await
}
