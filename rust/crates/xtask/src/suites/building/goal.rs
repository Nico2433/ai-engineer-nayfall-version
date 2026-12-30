//! The scenes of a goal's own building: a line whose first spot is taken, a part lost to biters, a belt turned.
use super::{json, lua, until};
use crate::R;
use crate::server::Server;
use crate::suites::util::{int, wait_ticks};
use serde_json::json as js;

/// A clean field with iron and coal under it.
const ORE: &str = "clean_scene() for x = 8, 44 do for y = -12, 12 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
  for x = -30, -20 do for y = -5, 5 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
  storage.sources_seen, storage.sources_counts = nil, nil";

/// A goal for iron plates at `rate` a minute, waited until its site is chosen: nothing of it can be built yet, the pack is empty.
async fn planned(server: &Server, rate: i64) -> R<String> {
    lua(server, &format!("{ORE} rcon.print(1)")).await?;
    let added = server
        .game("test-app")
        .tool_ok("goal", js!({"item": "iron-plate", "per_minute": rate}))
        .await?;
    let id = added["id"]
        .as_str()
        .ok_or("the goal has no id")?
        .to_string();
    server.lua("game.speed=10").await?;
    until(
        server,
        "the line's site",
        7200,
        &format!("local g = G.get(0, '{id}') rcon.print(g.block and 'ok' or '')"),
    )
    .await?;
    Ok(id)
}

/// Lua: everything `places` takes in the pack, coal too, and the job on hand (gathering) stopped so that the next decision places.
const SUPPLY: &str = "local n = {} for _, pl in ipairs(places) do n[pl[1]] = (n[pl[1]] or 0) + 1 end \
  local names = {} for k in pairs(n) do names[#names + 1] = k end table.sort(names) \
  for _, k in ipairs(names) do e.insert{name = k, count = n[k] + 5} end e.insert{name = 'coal', count = 300} J.stop(rec)";

/// The line of `lines.rs` with a wall of nobody's on its first part's spot. Two words: how many other parts stand once it is
/// blocked, and how many trips of the line until it says so, with its code.
pub(super) async fn taken_line(server: &Server) -> R<(String, String, String)> {
    let id = planned(server, 30).await?;
    lua(
        server,
        &format!(
            "local g = G.get(0, '{id}') local places = mod('lines').places(g.block) \
             local at = places[1][2].position storage.t_wall = put('stone-wall', at.x - 0.5, at.y - 0.5) \
             local was = J.on_auto_finished storage.t_trips = {{}} \
             J.on_auto_finished = function(r, job, ok, result) \
               if job.auto and job.auto.label == 'iron-plate line' then storage.t_trips[#storage.t_trips + 1] = tostring(ok) .. ' at step ' .. tostring(job.index) .. ': ' .. tostring(result) end \
               return was(r, job, ok, result) end \
             {SUPPLY} rcon.print(1)"
        ),
    )
    .await?;
    let waited = until(
        server,
        "the line blocked",
        36000,
        &format!(
            "local g = G.get(0, '{id}') rcon.print(g.status == 'BLOCKED' and 'blocked' or '')"
        ),
    )
    .await;
    let v = json(
        server,
        &format!(
            "local g = G.get(0, '{id}') local places = mod('lines').places(g.block) local up = 0 \
             for i = 2, #places do if mod('util').standing(s, f, prototypes.item[places[i][1]].place_result.name, places[i][2].position) then up = up + 1 end end \
             J.on_auto_finished = mod('autopilot').finished \
             rcon.print(helpers.table_to_json({{up = up, of = #places - 1, status = g.status, reason = tostring(g.reason), trips = storage.t_trips}}))"
        ),
    )
    .await?;
    println!("  taken line: {v}");
    waited?;
    let (up, of) = (int(&v["up"]), int(&v["of"]));
    let last = match up {
        0 => "none up".to_string(),
        n if n == of => "others up".to_string(),
        _ => format!("{up} of {of} up"),
    };
    let trips = v["trips"].as_array().map_or(0, Vec::len);
    let code = v["reason"]
        .as_str()
        .and_then(|r| r.split(':').next())
        .unwrap_or("");
    let first = if trips <= 1 && code == "NO_PLACEMENT" {
        "NO_PLACEMENT at once".to_string()
    } else {
        format!("{code} after {trips}")
    };
    Ok((last, first, id))
}

/// Takes the wall away from a goal that is blocked for it: whether it goes on by itself and its parts all go up.
async fn wall_away(server: &Server, id: &str) -> R<String> {
    lua(
        server,
        "storage.t_wall.destroy() game.speed = 20 rcon.print(1)",
    )
    .await?;
    let done = until(
        server,
        "gone on and built",
        36000,
        &format!(
            "local g = G.get(0, '{id}') rcon.print(g.status ~= 'BLOCKED' and g.block and g.block.placed and 'built' or '')"
        ),
    )
    .await;
    if done.is_ok() {
        return Ok("built".to_string());
    }
    lua(
        server,
        &format!("local g = G.get(0, '{id}') rcon.print(g.status .. ' ' .. tostring(g.reason):sub(1, 200))"),
    )
    .await
}

pub(super) async fn line_back(server: &Server) -> R<String> {
    let (_, _, id) = taken_line(server).await?;
    wall_away(server, &id).await
}

/// A line that stood, a drill of it destroyed and a wall put where it was: the goal isn't stopped, shows what stands where (never "resume",
/// which refuses it), and the drill goes back up once the wall is gone, with nothing said any more.
pub(super) async fn line_stood(server: &Server) -> R<String> {
    let (_, _, id) = taken_line(server).await?;
    let built = wall_away(server, &id).await?;
    if built != "built" {
        return Ok(built);
    }
    let view =
        format!("local g = G.get(0, '{id}') local said = G.describe(g, false, rec).problem or '' ");
    lua(
        server,
        "local d = s.find_entities_filtered{name = 'burner-mining-drill', force = f}[1] \
         storage.t_drills = s.count_entities_filtered{name = 'burner-mining-drill', force = f} local p = d.position d.die() \
         storage.t_wall = put('stone-wall', p.x - 0.5, p.y - 0.5) rcon.print(1)",
    )
    .await?;
    let said = until(
        server,
        "the wall shown",
        36000,
        &format!("{view}rcon.print(said:find('stands where') and (g.status .. ' ' .. said) or '')"),
    )
    .await;
    let Ok(said) = said else {
        return lua(
            server,
            &format!("{view}rcon.print(g.status .. ' ' .. said:sub(1, 200))"),
        )
        .await;
    };
    if said.starts_with("BLOCKED") || said.contains("resume") {
        return Ok(said);
    }
    lua(server, "storage.t_wall.destroy() rcon.print(1)").await?;
    until(
        server,
        "the drill back and nothing shown",
        36000,
        &format!(
            "{view}rcon.print(not said:find('stands where') and s.count_entities_filtered{{name = 'burner-mining-drill', force = f}} == storage.t_drills and 'back' or '')"
        ),
    )
    .await?;
    Ok("shown, back".to_string())
}

/// A goal that never stood, with a part lost, fails three trips at one part and is blocked: whether its counts are kept.
pub(super) async fn lost_block(server: &Server) -> R<String> {
    let v = json(
        server,
        "clean_scene() local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') goal.lost = true \
         for _ = 1, 3 do mod('autopilot').finished(rec, {describe = 'building', kind = 'steps', auto = {goal_id = goal.id, label = 'machines'}, \
         index = 1, steps = {{action = 'place', item = 'transport-belt', x = 1.5, y = 1.5}}}, false, 'made up') end \
         local status, failed = goal.status, goal.failed storage.goals = {} \
         rcon.print(helpers.table_to_json({status = status, kept = failed ~= nil}))",
    )
    .await?;
    println!("  lostblock: {v}");
    if v["status"] != "BLOCKED" {
        return Err(format!("three failures didn't block it: {v}"));
    }
    Ok(if v["kept"] == true {
        "kept"
    } else {
        "forgotten"
    }
    .to_string())
}

/// A gear column built by script, `t_arm` the first of its inserters by tile.
const COLUMN: &str = "clean_scene() e.teleport({-40, 40}) kit() e.insert{name = 'iron-plate', count = 2000} \
  put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5) \
  local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') plan_out(rec) \
  for i = 1, 900 do decide(goal) if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed then break end end \
  assert(goal.block and goal.block.placed, 'the column isn\\'t built: ' .. goal.status .. ' ' .. tostring(goal.reason)) \
  local keys = {} for k, p in pairs(goal.parts) do if p.type == 'inserter' and p.unit then keys[#keys + 1] = k end end table.sort(keys) \
  local part = goal.parts[keys[1]] local arm = s.find_entities_filtered{name = part.name, position = {part.x, part.y}}[1] \
  local item = arm.prototype.items_to_place_this[1].name \
  storage.t_arm = {goal = goal.id, name = arm.name, x = arm.position.x, y = arm.position.y, item = item} storage.events = {}";

/// Lua: the inserter that stands where the lost one was, or nil.
const NEW: &str = "local t = storage.t_arm local new = s.find_entities_filtered{name = t.name, position = {t.x, t.y}}[1]";

/// Waits for the mod to put the lost inserter back.
async fn put_back(server: &Server, read: &str) -> R<String> {
    server.lua("game.speed=10").await?;
    let got = until(
        server,
        "the inserter put back",
        18000,
        &format!("{NEW} if new then {read} else rcon.print('') end"),
    )
    .await;
    match got {
        Ok(word) => Ok(word),
        Err(_) => {
            let v = lua(server, "local g = G.get(0, storage.t_arm.goal) rcon.print(g.status .. ' ' .. tostring(g.reason) .. ' ' .. tostring(g.lost_why and mod('words.init').say(g.lost_why)))").await?;
            println!("  not put back: {v}");
            Ok("not put back".to_string())
        }
    }
}

pub(super) async fn quality(server: &Server) -> R<String> {
    let v = json(
        server,
        &format!(
            "{COLUMN} local at, dir = arm.position, arm.direction arm.destroy() \
             local m = s.create_entity{{name = storage.t_arm.name, position = at, direction = dir, force = f, quality = 'uncommon'}} \
             rec.built[m.unit_number] = m mod('parts').bind(rec.id, goal, m) mod('parts').died(m) m.destroy() \
             e.clear_items_inside() e.insert{{name = item, count = 1, quality = 'uncommon'}} e.insert{{name = item, count = 5}} e.insert{{name = 'coal', count = 20}} \
             goal.parts_checked = nil local lost = mod('parts').lost(goal) \
             rcon.print(helpers.table_to_json({{lost = #lost, quality = lost[1] and lost[1][2].quality}}))"
        ),
    )
    .await?;
    println!("  quality, the ledger after the loss: {v}");
    if int(&v["lost"]) != 1 || v["quality"] != "uncommon" {
        return Err(format!(
            "the ledger doesn't have one uncommon part lost: {v}"
        ));
    }
    put_back(server, "rcon.print(new.quality.name)").await
}

pub(super) async fn settings(server: &Server) -> R<String> {
    let v = json(
        server,
        &format!(
            "{COLUMN} assert(arm.filter_slot_count > 0, 'the inserter has no filter slot') arm.use_filters = true arm.set_filter(1, 'iron-plate') \
             f.create_ghost_on_entity_death = true local at = arm.position arm.die() \
             local ghost = s.find_entities_filtered{{type = 'entity-ghost', position = at}}[1] \
             local ok, filter = pcall(function() return ghost.get_filter(1) end) \
             e.clear_items_inside() e.insert{{name = item, count = 1}} e.insert{{name = 'coal', count = 20}} goal.parts_checked = nil \
             rcon.print(helpers.table_to_json({{ghost = ghost ~= nil, filter = tostring(ok and filter and filter.name or filter), use = ghost and ghost.use_filters, lost = #mod('parts').lost(goal)}}))"
        ),
    )
    .await?;
    println!("  settings, the ghost before anything is built: {v}");
    if v["ghost"] != true {
        return Err(format!("the game left no ghost: {v}"));
    }
    if int(&v["lost"]) != 1 {
        return Err(format!("the inserter isn't counted as lost: {v}"));
    }
    put_back(
        server,
        "local x = new.get_filter(1) rcon.print(new.use_filters and x and x.name == 'iron-plate' and 'filter' or 'no filter')",
    )
    .await
}

/// A belt line that runs, one of its belts turned by script: whether anything says so when its parts are looked at.
pub(super) async fn turned(server: &Server) -> R<String> {
    let id = planned(server, 60).await?;
    let mode = lua(
        server,
        &format!("local g = G.get(0, '{id}') rcon.print(g.line.mode or 'direct')"),
    )
    .await?;
    if mode != "belt" {
        return Err(format!(
            "60 plates a minute gave a {mode} line, with no belts"
        ));
    }
    lua(
        server,
        &format!("local g = G.get(0, '{id}') local places = mod('belt_line').places(g) {SUPPLY} rcon.print(1)"),
    )
    .await?;
    server.lua("game.speed=20").await?;
    until(
        server,
        "the belt line measured",
        120000,
        &format!("local g = G.get(0, '{id}') rcon.print(g.status == 'COMPLETE' and 'ok' or '')"),
    )
    .await?;
    let before = plates_in_a_minute(server).await?;
    let v = lua(
        server,
        &format!(
            "local g = G.get(0, '{id}') local keys = {{}} for k, p in pairs(g.parts) do if p.name == 'transport-belt' and p.unit then keys[#keys + 1] = k end end table.sort(keys) \
             local p = g.parts[keys[math.ceil(#keys / 2)]] local b = s.find_entities_filtered{{name = p.name, position = {{p.x, p.y}}}}[1] \
             local was = b.direction b.direction = (was + 4) % 16 g.parts_checked = nil \
             mod('news').state(rec).said = {{}} mod('news').state(rec).news = nil storage.events = {{}} storage.t_traced = #g.trace \
             storage.t_belt = mod('geometry').short_text(b.position) \
             rcon.print(#keys .. ' belts; one at ' .. storage.t_belt .. ' turned from ' .. was .. ' to ' .. b.direction)"
        ),
    )
    .await?;
    println!("  turned: {v}");
    let after = plates_in_a_minute(server).await?;
    println!(
        "  turned: iron plates made in the 3600 ticks before the turn {before}, after it {after}"
    );
    let v = json(
        server,
        &format!(
            "local g = G.get(0, '{id}') local n = mod('news').state(rec) local trace = {{}} for i = storage.t_traced + 1, #g.trace do trace[#trace + 1] = g.trace[i] end \
             local texts = {{tostring(n.news), ends(), tostring(g.reason)}} for _, list in ipairs({{n.said or {{}}, storage.events, trace}}) do \
             local keys = {{}} for k in pairs(list) do keys[#keys + 1] = k end table.sort(keys, function(a, b) return tostring(a) < tostring(b) end) \
             for _, k in ipairs(keys) do texts[#texts + 1] = type(list[k]) == 'string' and list[k] or serpent.line(list[k]) end end \
             local said = '' for _, text in ipairs(texts) do if text:find('%f[%a]turn') and text:find(storage.t_belt, 1, true) then said = text break end end \
             rcon.print(helpers.table_to_json({{looked = g.parts_checked ~= nil, status = g.status, said = said, all = table.concat(texts, ' | '):sub(1, 600)}}))"
        ),
    )
    .await?;
    println!("  turned, 3600 ticks on: {v}");
    if v["looked"] != true {
        return Err(format!("its parts weren't looked at again: {v}"));
    }
    if v["said"] == "" {
        return Ok("silent".to_string());
    }
    let again = said_again(server, &id).await?;
    if !again.is_empty() {
        return Ok(format!("said again: {again}"));
    }
    arm_turned(server).await
}

/// Two more looks at the same turned belt: what is said of it then ("" for nothing).
async fn said_again(server: &Server, id: &str) -> R<String> {
    for _ in 0..2 {
        lua(
            server,
            &format!("local g = G.get(0, '{id}') local n = mod('news').state(rec) n.log, n.news = {{}}, nil g.parts_checked = nil rcon.print(1)"),
        )
        .await?;
        wait_ticks(server, 900).await?;
        let v = lua(
            server,
            &format!(
                "local g = G.get(0, '{id}') assert(g.parts_checked, 'not looked at again') \
                 for _, x in ipairs(mod('news').state(rec).log) do if x.text:find('turned round', 1, true) then rcon.print(x.text) return end end"
            ),
        )
        .await?;
        if !v.is_empty() {
            return Ok(v);
        }
    }
    println!("  turned: nothing more said in two more looks");
    Ok(String::new())
}

/// An arm of a column turned by a player: said, left as set, and the column is still built up (a lost chest goes back).
async fn arm_turned(server: &Server) -> R<String> {
    lua(
        server,
        &format!(
            "{COLUMN} arm.direction = (arm.direction + 8) % 16 storage.t_arm.turned = arm.direction \
             local at for _, k in ipairs((function() local out = {{}} for k, p in pairs(goal.parts) do if p.type == 'container' and p.unit then out[#out + 1] = k end end table.sort(out) return out end)()) do at = goal.parts[k] break end \
             local chest = s.find_entities_filtered{{name = at.name, position = {{at.x, at.y}}}}[1] mod('parts').died(chest) chest.destroy() \
             storage.t_chest_at = {{name = at.name, x = at.x, y = at.y}} mod('news').state(rec).log = {{}} goal.parts_checked = nil rcon.print(1)"
        ),
    )
    .await?;
    server.lua("game.speed=10").await?;
    until(
        server,
        "the lost chest put back beside the turned arm",
        18000,
        "local c = storage.t_chest_at rcon.print(s.find_entities_filtered{name = c.name, position = {c.x, c.y}}[1] and 'back' or '')",
    )
    .await?;
    let v = json(
        server,
        &format!(
            "{NEW} local g = G.get(0, t.goal) local said = '' for _, x in ipairs(mod('news').state(rec).log) do if x.text:find('turned round', 1, true) then said = x.text end end \
             rcon.print(helpers.table_to_json({{left = new.direction == t.turned, status = g.status, said = said}}))"
        ),
    )
    .await?;
    println!("  turned, an arm of a column: {v}");
    Ok(
        if v["left"] == true && v["status"] != "BLOCKED" && v["said"] != "" {
            "said".to_string()
        } else {
            format!("the turned arm: {v}")
        },
    )
}

/// The iron plates the force makes in the next 3600 ticks.
async fn plates_in_a_minute(server: &Server) -> R<i64> {
    const READ: &str =
        "rcon.print(f.get_item_production_statistics(s).get_input_count('iron-plate'))";
    let read = async || {
        lua(server, READ)
            .await?
            .parse::<i64>()
            .map_err(|e| e.to_string())
    };
    let from = read().await?;
    wait_ticks(server, 3600).await?;
    Ok(read().await? - from)
}
