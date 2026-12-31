//! The block on the owner's own bus: a copy of their save with a copy of their mods, both from private copies. Red then
//! green science asked for as `goal add` does, built and measured, with what the owner's machines got before and meanwhile.
//! Red has to be built. Green is built, or refused for want of room that the suite's own look confirms (`room.rs`).
//! Skipped without OWNER_SAVE (the save) and OWNER_MODS (its mods folder).
mod room;

use super::util::modj;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use std::path::PathBuf;
use std::time::Duration;

const T: &str = "block-owner";
const RED: &str = "automation-science-pack";
const GREEN: &str = "logistic-science-pack";

/// A point of the owner's bus (two lines heading east), and where their mark would be.
const MARK: (i64, i64) = (10, 70);

/// What passes on each line of the bus, over the meter's ten seconds.
async fn meter(server: &Server) -> R<serde_json::Value> {
    modj(server, "local rec = storage.engineers[storage.survey] local e = rec.entity storage.meter = mod('bus_meter').start(e.surface, mod('block_build').get(storage.block).bus) rcon.print('{}')").await?;
    for _ in 0..600 {
        let got = modj(
            server,
            "rcon.print(helpers.table_to_json({done = mod('bus_meter').step(storage.meter)}))",
        )
        .await?;
        if got["done"] == serde_json::json!(true) {
            return modj(
                server,
                "rcon.print(helpers.table_to_json(mod('bus_meter').result(storage.meter)))",
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err("the meter didn't end".into())
}

/// Crafts finished a minute by the machines that stood before anything was built, by recipe, over `ticks`.
async fn takers(server: &Server, ticks: i64) -> R<serde_json::Value> {
    const COUNT: &str = "local out = {} for _, m in ipairs(storage.old) do if m.valid then local r = m.get_recipe() or (m.type == 'furnace' and m.previous_recipe and m.previous_recipe.name) \
        local name = r and (type(r.name) == 'string' and r.name or r.name.name) if name then out[name] = (out[name] or 0) + m.products_finished end end end local wait = {['iron-plate'] = 0, ['copper-plate'] = 0} for _, m in ipairs(storage.old) do if m.valid and (m.status == defines.entity_status.item_ingredient_shortage or m.status == defines.entity_status.no_ingredients) then \
        local r = m.get_recipe() local inv = m.get_inventory(defines.inventory.crafter_input) if r and inv then for _, i in ipairs(r.ingredients) do if wait[i.name] and inv.get_item_count(i.name) < i.amount then wait[i.name] = wait[i.name] + 1 end end end end end \
        rcon.print(helpers.table_to_json({tick = game.tick, made = out, wait = wait}))";
    let first = modj(server, COUNT).await?;
    let until = first["tick"].as_i64().unwrap_or(0) + ticks;
    // (The machines waiting for a plate, looked at through the window: the sign that they get less than they want.)
    let (mut iron, mut copper, mut looks) = (0.0, 0.0, 0.0);
    server
        .until_every(
            "the game to run on",
            500.0,
            Duration::from_millis(500),
            async || {
                let t = modj(server, COUNT).await?;
                iron += t["wait"]["iron-plate"].as_f64().unwrap_or(0.0);
                copper += t["wait"]["copper-plate"].as_f64().unwrap_or(0.0);
                looks += 1.0;
                Ok((t["tick"].as_i64().unwrap_or(0) >= until).then_some(()))
            },
        )
        .await?;
    println!(
        "  machines waiting for iron-plate {:.1}, for copper-plate {:.1} (mean of {looks} looks)",
        iron / looks,
        copper / looks
    );
    let last = modj(server, COUNT).await?;
    let minutes =
        (last["tick"].as_f64().unwrap_or(0.0) - first["tick"].as_f64().unwrap_or(0.0)) / 3600.0;
    let mut out = serde_json::Map::new();
    for (name, n) in last["made"].as_object().into_iter().flatten() {
        let rate =
            (n.as_f64().unwrap_or(0.0) - first["made"][name].as_f64().unwrap_or(0.0)) / minutes;
        out.insert(
            name.clone(),
            serde_json::json!((rate * 10.0).round() / 10.0),
        );
    }
    Ok(out.into())
}

/// What the block's own entities report, by name and status, and what reaches the end of its branches.
async fn inside(server: &Server) -> R<serde_json::Value> {
    modj(server, "local b = mod('block_build').get(storage.block) local names = {} for n, v in pairs(defines.entity_status) do names[v] = n end local out = {} \
        for _, t in ipairs(b.todo) do local x = game.surfaces.nauvis.find_entity(t.name, t.position) \
          if x and (x.type == 'assembling-machine' or x.type == 'inserter') then local k = (x.type == 'inserter' and 'inserter' or (x.get_recipe() and x.get_recipe().name or x.name)) .. ' ' .. tostring(names[x.status]) out[k] = (out[k] or 0) + 1 end end \
        rcon.print(helpers.table_to_json(out))").await
}

/// Asks for `goal` hung from the bus, as `goal add` does, the engineer given what it lacks with OWNER_GIVE, and measures what it gives.
/// The ticks of the block's work, by phase, since `from` lines of its file: how many, the worst, and how many over 4 ms.
fn ticks(server: &Server, from: usize) {
    let log = server.script_output("ticks.txt");
    let mut phases: std::collections::BTreeMap<String, (usize, f64, usize)> = Default::default();
    for x in log.lines().skip(from) {
        let Some((phase, time)) = x.split_once(" Duration: ") else {
            continue;
        };
        let Ok(ms) = time.trim().trim_end_matches("ms").parse::<f64>() else {
            continue;
        };
        let p = phases.entry(phase.to_string()).or_default();
        p.0 += 1;
        p.1 = p.1.max(ms);
        p.2 += usize::from(ms > 4.0);
    }
    for (phase, (n, worst, over)) in phases {
        println!("  ticks in {phase}: {n}, worst {worst:.2} ms, {over} over 4 ms");
    }
}

/// Ground for a refused block, taken from this copy of the save: of the places beside its bus from the mark on, on either
/// side, the one with the fewest buildings, never water or an earlier block of ours. A chest with anything in it (one held the
/// world's steel) has its contents put in a chest of the engineer's own by its home, given to it: nothing is lost. Resources stay. `none`: no place
/// with at most 60 buildings, so nothing is taken.
const MAKE_ROOM: &str = "local frame, geometry, bus_read, B = mod('frame'), mod('geometry'), mod('bus_read'), mod('block_build') local b = B.get(storage.block) local bus, block = b.bus, b.block \
    local s = game.surfaces.nauvis local ours = {} for _, o in pairs(storage.blocks.list) do for _, list in ipairs({o.todo or {}, o.tap_parts or {}}) do for _, t in ipairs(list) do \
      local x = s.find_entity(t.name, t.position) if x and x.unit_number then ours[x.unit_number] = true end end end end \
    local i = bus_read.tile_of(bus, b.mark) local best \
    for _, k in ipairs({0, 20, 40}) do for _, side in ipairs({1, -1}) do \
      local edge = side == 1 and bus.lines[#bus.lines].y or bus.lines[1].y \
      local box = frame.box(frame.make(bus.dir, side == -1), frame.at(bus.m, bus.o, i + k, side == 1 and edge or edge + 1), -2, 1, block.w + 2, block.h + 2) \
      local found, buildings, bad = {}, 0, s.count_tiles_filtered{area = box, collision_mask = 'water_tile'} > 0 \
      for _, x in ipairs(s.find_entities_filtered{area = box, type = geometry.PASSABLE, invert = true}) do \
        if x.type ~= 'resource' then found[#found + 1] = x if x.unit_number and ours[x.unit_number] then bad = true end \
          if not (x.type == 'tree' or x.type == 'simple-entity') then buildings = buildings + 1 end end end \
      if not bad and buildings <= 60 and (not best or buildings < best.buildings) then best = {found = found, buildings = buildings, side = side, along = k, box = box} end \
    end end \
    if not best then rcon.print(helpers.table_to_json({none = true})) return end \
    local taken, moved = {}, {} local lt, rb = best.box.left_top, best.box.right_bottom \
    for _, x in ipairs(best.found) do if x.valid and (x.type == 'container' or x.type == 'logistic-container') and not x.get_inventory(defines.inventory.chest).is_empty() then \
      local rec = storage.engineers[storage.survey] local home, to = mod('where').home(rec), nil \
      for r = 2, 40 do for dx = -r, r do for dy = -r, r do if not to and math.max(math.abs(dx), math.abs(dy)) == r then local p = {x = math.floor(home.x) + dx + 0.5, y = math.floor(home.y) + dy + 0.5} \
        if (p.x < lt.x - 1 or p.x > rb.x + 1 or p.y < lt.y - 1 or p.y > rb.y + 1) and s.can_place_entity{name = 'steel-chest', position = p, force = x.force} \
            and s.count_entities_filtered{area = {{p.x - 1.4, p.y - 1.4}, {p.x + 1.4, p.y + 1.4}}, type = {'transport-belt', 'underground-belt', 'splitter', 'inserter'}} == 0 then to = p end end end end if to then break end end \
      local c = s.create_entity{name = 'steel-chest', position = assert(to, 'no place for a chest near home'), force = x.force} rec.built[c.unit_number] = c mod('memory').designate(rec, c, 'storage') \
      for _, k in ipairs(x.get_inventory(defines.inventory.chest).get_contents()) do local n = c.insert{name = k.name, count = k.count, quality = k.quality} assert(n == k.count, 'the chest is too small') end \
      moved[#moved + 1] = x.name .. ' ' .. x.position.x .. ',' .. x.position.y .. ' -> a chest given to the engineer by home at ' .. to.x .. ',' .. to.y .. ' with ' .. serpent.line(c.get_inventory(defines.inventory.chest).get_contents()) \
      x.destroy{raise_destroy = true} \
    elseif x.valid then taken[x.name] = (taken[x.name] or 0) + 1 x.destroy{raise_destroy = true} end end \
    local g = mod('goals').get(storage.survey, storage.goal) if B.resume(g) then mod('goals').take_up(storage.survey, g) end \
    rcon.print(helpers.table_to_json({side = bus_read.side_name(bus, best.side), along = best.along, buildings = best.buildings, box = best.box, taken = taken, moved = moved}))";

/// For each part the engineer still lacks: what its recipe takes, what it holds of that, and what getting it says.
const SHORT: &str = "local b = mod('block_build').get(storage.block) local rec = storage.engineers[b.engineer] local e = rec.entity local out = {} \
    for name in pairs(b.to_craft or {}) do local left = 0 for _, g in ipairs(b.ghosts or {}) do if g.valid and g.ghost_name == name then left = left + 1 end end \
      if left > 0 and e.get_item_count(name) < left then local r = e.force.recipes[name] local takes = {} for _, i in ipairs(r and r.ingredients or {}) do takes[#takes + 1] = i.name .. ' ' .. i.amount * left .. ' held ' .. e.get_item_count(i.name) end \
        local ok, action, waiting = pcall(mod('jobs').get_items, rec, {{name, left}}, 'ghosts') \
        out[name] = {left = left, takes = takes, ok = ok, action = ok and action and (action.kind .. ' ' .. tostring(action.describe or serpent.line(action.args))) or tostring(action), waiting = tostring(waiting and mod('words.init').say(waiting))} end end \
    rcon.print(helpers.table_to_json(out))";

/// OWNER_DRY: every Lua piece of this suite asked once in a few minutes, to find the harness's own slips before a real run: the
/// windows are seconds long, the block's ghosts are raised by script with its bill in the pack, and nothing is judged.
fn dry() -> bool {
    crate::case::selector("OWNER_DRY").is_some()
}

async fn hang(server: &Server, goal: &str) -> R<()> {
    println!("\n== {goal}");
    let from = server.script_output("ticks.txt").lines().count();
    // (OWNER_NOMARK: no place named; the bus near home is looked for. The look for room goes by the mark, so without it
    // no refusal is confirmed.)
    let marked = crate::case::selector("OWNER_NOMARK").is_none();
    let at = if !marked {
        "nil".to_string()
    } else {
        format!("{{x = {}, y = {}}}", MARK.0, MARK.1)
    };
    let added = modj(server, &format!(
        "local rec = storage.engineers[storage.survey] local prof = helpers.create_profiler() local g, _, why = mod('block_goal').try(rec, '{goal}', {at}) prof.stop() helpers.write_file('ticks.txt', {{'', 'add ', prof, '\\n'}}, true) \
         if g then storage.goal = g.id storage.block = g.hung.block end rcon.print(helpers.table_to_json({{id = g and g.id, why = why, force_production = mod('base_supply').on()}}))",
    ))
    .await?;
    println!("goal add: {added}");
    check!(T, !added["id"].is_null(), "the block is refused: {added}");
    let mut given = false;
    let mut last = String::new();
    let mut made_room = false;
    let mut said = 0.0;
    let mut raised = false;
    let mut confirmed = false;
    let end = server
        .until_every("the taps", 1500.0, Duration::from_secs(1), async || {
            let s = modj(server, "local b = mod('block_build').get(storage.block) local left = 0 for _, g in ipairs(b.ghosts or {}) do if g.valid then left = left + 1 end end \
                rcon.print(helpers.table_to_json({phase = b.phase, why = b.why, waiting = b.waiting and mod('words.init').say(b.waiting), left = left, all = b.todo and #b.todo, bill = b.bill, to_craft = b.to_craft, tick = game.tick, started = b.started, \
                where = (function() local p = storage.engineers[b.engineer].entity.position return math.floor(p.x) .. ',' .. math.floor(p.y) end)(), \
                job = (function() local rec = storage.engineers[b.engineer] local j = rec.job local g = mod('goals').get(storage.survey, storage.goal) local q = rec.entity.crafting_queue \
                local g1 = j and j.todo and j.index and j.todo[j.index] local m = j and j.making local c = m and m.current \
                return (j and tostring(j.describe or j.kind) or 'no job') .. (g1 and (' | at ' .. tostring(g1.item)) or '') .. (m and (' | getting: ' .. tostring(m.kind) .. ' ' .. tostring(m.describe or '') .. ' ' .. tostring(c and c.kind or '') .. ' ' .. tostring(c and c.args and (c.args.name or c.args.item) or '')) or '') .. ((j and j.retry_at) and ' | waiting' or '') .. ' | crafting ' .. (q and (q[1].recipe .. ' x' .. q[1].count) or 'nothing') .. ' | goal ' .. tostring(g and g.status) .. ' ' .. tostring(g and g.reason or '') end)()}))").await?;
            if !given && !s["to_craft"].is_null() {
                given = true;
                let info = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({rate = b.block.rate, w = b.block.w, h = b.block.h, machines = b.machines, side = b.site.side, x = mod('bus_read').center(b.bus, b.site.x0, 0).x, left = b.left, totals = b.totals, takes = b.takes, warning = b.warning}))").await?;
                println!("planned {:.1} game minutes after the request: {info}", (s["tick"].as_f64().unwrap_or(0.0) - s["started"].as_f64().unwrap_or(0.0)) / 3600.0);
                println!("the bus: {}", modj(server, "local b = mod('block_build').get(storage.block) local ys = {} for _, l in ipairs(b.bus.lines) do ys[#ys + 1] = {y = mod('bus_read').center(b.bus, 0, l.y).y, from = mod('bus_read').center(b.bus, l.from, l.y).x, to = mod('bus_read').center(b.bus, l.to, l.y).x} end rcon.print(helpers.table_to_json({said = mod('bus_read').describe(b.bus), lines = ys, taps = #b.bus.taps}))").await?);
                println!("needs: {}", s["bill"]);
                println!("to craft (not in the engineer's inventory): {}", s["to_craft"]);
                // (By itself unless OWNER_GIVE: giving it its parts hid a build that gave them up.)
                if crate::case::selector("OWNER_GIVE").is_some() {
                    modj(server, "local b = mod('block_build').get(storage.block) local e = storage.engineers[b.engineer].entity for name, n in pairs(b.to_craft) do e.insert{name = name, count = n} end rcon.print('{}')").await?;
                }
            }
            let line = format!("{} {} {}", s["phase"], s["why"], s["waiting"]);
            let line = format!("{line} (ghosts {}/{}) {}", s["left"], s["all"], s["job"]);
            let minutes = (s["tick"].as_f64().unwrap_or(0.0) - s["started"].as_f64().unwrap_or(0.0)) / 3600.0;
            if line != last || minutes >= said + 1.0 {
                said = minutes;
                println!("  {minutes:.1} min, at {}: {line}", s["where"]);
                last = line;
            }
            if dry() && !raised && s["phase"] == serde_json::json!("build") {
                raised = true;
                modj(server, "local b = mod('block_build').get(storage.block) local e = storage.engineers[b.engineer].entity for name, n in pairs(b.bill) do e.insert{name = name, count = n} end \
                    for _, g in ipairs(b.ghosts or {}) do if g.valid then g.revive{raise_revive = true} end end rcon.print('{}')").await?;
                println!("dry run: ghosts raised by script");
            }
            let refused = s["why"].as_str().filter(|_| s["phase"] == serde_json::json!("blocked"));
            if let Some(why) = refused.filter(|w| w.starts_with("NO_ROOM")) {
                // (Every refusal is looked into, on the world it was said in: before ground is cleared and after.)
                let size = room::needs(why).filter(|_| marked);
                if let Some(size) = size {
                    room::none_free(server, MARK.0, size).await?;
                    confirmed = true;
                }
                if !made_room {
                    made_room = true;
                    let made = modj(server, MAKE_ROOM).await?;
                    println!("room made on this copy: {made}");
                    if let Some(size) = size.filter(|_| made["none"].is_null()) {
                        room::finds_the_cleared(server, MARK.0, size).await?;
                    }
                    confirmed = false;
                    return Ok(None);
                }
            }
            Ok(["measure", "done", "blocked", "cancelled"].iter().any(|p| s["phase"] == serde_json::json!(p)).then_some(s))
        })
        .await?;
    if dry() || end["phase"] == serde_json::json!("blocked") {
        println!("short of: {}", modj(server, SHORT).await?);
    }
    println!("told the player:\n{}", server.script_output("notes.txt"));
    if goal == GREEN && confirmed && end["phase"] == serde_json::json!("blocked") {
        println!("{goal} is refused for want of room, and the suite finds none either");
        ticks(server, from);
        return Ok(());
    }
    check!(
        T,
        dry()
            || end["phase"] == serde_json::json!("measure")
            || end["phase"] == serde_json::json!("done"),
        "the block ends blocked or cancelled: {end}"
    );
    println!(
        "tapped {:.1} game minutes after the request",
        (end["tick"].as_f64().unwrap_or(0.0) - end["started"].as_f64().unwrap_or(0.0)) / 3600.0
    );
    let chest = "local b = mod('block_build').get(storage.block) local n = 0 for _, t in ipairs(b.todo) do if t.name == 'wooden-chest' then \
        for _, x in ipairs(game.surfaces.nauvis.find_entity(t.name, t.position).get_inventory(defines.inventory.chest).get_contents()) do n = n + x.count end end end \
        rcon.print(helpers.table_to_json({n = n, tick = game.tick}))";
    if crate::case::selector("OWNER_QUICK").is_some() {
        server
            .until_every("the block to be measured", 500.0, Duration::from_secs(2), async || {
                let s = modj(server, "rcon.print(helpers.table_to_json({phase = mod('block_build').get(storage.block).phase}))").await?;
                Ok((s["phase"] != serde_json::json!("measure")).then_some(()))
            })
            .await?;
        ticks(server, from);
        return complete(server).await;
    }
    let (settle, window) = if dry() { (60, 600) } else { (10800, 14400) };
    takers(server, settle).await?;
    let a = modj(server, chest).await?;
    let during = takers(server, window).await?;
    let b = modj(server, chest).await?;
    let rate = (b["n"].as_f64().unwrap_or(0.0) - a["n"].as_f64().unwrap_or(0.0)) * 60.0
        / (b["tick"].as_f64().unwrap_or(0.0) - a["tick"].as_f64().unwrap_or(0.0));
    println!("{goal} measured: {rate:.3}/s over four game minutes");
    println!("the taps' splitters: {}", modj(server, "local out = {} for _, x in ipairs(game.surfaces.nauvis.find_entities_filtered{type = 'splitter'}) do if x.splitter_output_priority ~= 'none' then out[#out + 1] = {x = x.position.x, y = x.position.y, priority = x.splitter_output_priority} end end rcon.print(helpers.table_to_json(out))").await?);
    println!("in the block: {}", inside(server).await?);
    println!("the machines that stood before, crafts a minute: {during}");
    println!("on the lines: {}", meter(server).await?);
    complete(server).await
}

/// The goal's end, which has to be a finished one.
async fn complete(server: &Server) -> R<()> {
    let got = modj(server, "local g = mod('goals').get(storage.survey, storage.goal) rcon.print(helpers.table_to_json({status = g.status, reason = g.reason, short = g.short}))").await?;
    println!("goal: {got}");
    check!(
        T,
        dry() || got["status"] == serde_json::json!("COMPLETE"),
        "the goal isn't complete: {got}"
    );
    Ok(())
}

pub async fn run() -> R<()> {
    let (Some(save), Some(mods)) = (
        std::env::var_os("OWNER_SAVE").map(PathBuf::from),
        std::env::var_os("OWNER_MODS").map(PathBuf::from),
    ) else {
        crate::case::skip("block-owner", "OWNER_SAVE and OWNER_MODS aren't set");
        return Ok(());
    };
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BLOCK_OWNER);
        o.save = Some(save.clone());
        o.mods_from = Some(mods.clone());
        o.ready_timeout = Some(Duration::from_secs(600));
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let who = modj(server, "local out = {} for _, id in ipairs(mod('util').engineer_order()) do local r = storage.engineers[id] if r.entity and r.entity.valid then out[#out + 1] = {id = id, x = r.entity.position.x, y = r.entity.position.y, surface = r.entity.surface.name} end end rcon.print(helpers.table_to_json({engineers = out}))").await?;
            println!("engineers in the save: {who}");
            let id = who["engineers"][0]["id"].as_i64();
            let id = match id {
                Some(id) => id,
                None => {
                    server.game(T).test_spawn(Some((MARK.0 as f64, MARK.1 as f64 + 8.0)), None, None).await?;
                    1
                }
            };
            modj(server, &format!("storage.survey = {id} rcon.print('{{}}')")).await?;
            modj(server, "local rec = storage.engineers[storage.survey] mod('bridge_chat').set_busy(storage.survey, false) mod('jobs').cancel(rec) \
                storage.old = game.surfaces.nauvis.find_entities_filtered{type = {'assembling-machine', 'furnace'}, force = rec.entity.force} game.speed = 20 rcon.print('{}')").await?;
            modj(server, "local B = mod('block_build') local run = B.tick B.tick = function() local b = storage.block and B.get(storage.block) local phase = b and b.phase \
                local prof = helpers.create_profiler() run() prof.stop() if phase and phase ~= 'done' then helpers.write_file('ticks.txt', {'', phase, ' ', prof, '\\n'}, true) end end rcon.print('{}')").await?;
            modj(server, "local gui = mod('gui') local note = gui.note gui.note = function(id, text, ...) helpers.write_file('notes.txt', game.tick .. ' ' .. text .. '\\n', true) return note(id, text, ...) end rcon.print('{}')").await?;
            room::bus(server, MARK).await?;
            let befores: &[i32] = if dry() || crate::case::selector("OWNER_QUICK").is_some() { &[] } else { &[1, 2] };
            for again in befores {
                println!("\nthe machines that stand, crafts a minute, before ({again}): {}", takers(server, 14400).await?);
            }
            // (The control: the same stretch of game with nothing built, to tell a drop from the save's own drift.)
            if crate::case::selector("OWNER_CONTROL").is_some() {
                for window in 3..=6 {
                    takers(server, 10800).await?;
                    println!("\nthe machines that stand, crafts a minute, nothing built ({window}): {}", takers(server, 14400).await?);
                }
                return Ok(());
            }
            for goal in [RED, GREEN] {
                hang(server, goal).await?;
                if dry() {
                    break;
                }
            }
            println!("Block owner survey done.");
            Ok(())
        })
        .await
    })
    .await
}
