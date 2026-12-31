//! After an engineer, a player, a surface or a team is gone, nothing in the save is still kept for it (core/kept.lua), and what was going
//! on there ended with the reason, told once. The whole of `storage` is walked for what is left, not the mod's own list.
use super::*;
use crate::suites::util::{LUA_LEFT, list};

const PRE: &str = r#"
local R, E, T, G, gui, bridge = mod("roster"), mod("crew.engineer"), mod("job.tasks"), mod("goals"), mod("gui"), mod("net.bridge")
local s, f = game.surfaces[1], game.forces.player
local function put(path, key, value)
  local t = storage
  for part in path:gmatch("[^.]+") do t[part] = t[part] or {} t = t[part] end
  t[key] = value
end
"#;

/// An engineer with an entry in everything that is kept by engineer, then removed.
const ENGINEER: &str = r#"
local id = 987654
local rec = E.create(78, s, f, {x = 6, y = 6}, {1, 1, 1}, "Going", id)
G.add(rec, "iron-gear-wheel", 30, "PLAYER")
T.add(id, "walk_to", {x = 100, y = 0}, "a", "owner")
gui.log(id, "Going", "hello")
mod("core.util").emit(id, "reminder", {})
for _, key in ipairs({"keep_busy", "ai_turn", "status", "event_lost", "msg_tick", "request_since"}) do put(key, id, 1) end
for _, key in ipairs({"hands_off", "request_points", "mark_ticks", "own_tags"}) do put(key, id, {}) end
put("grants", id, {[5] = true})
put("pings", id, {{by = "x", index = 5, x = 1, y = 1, surface = s.name, tick = 1, force = "player"}})
put("placed_pings", #(storage.placed_pings or {}) + 1, {id = id, surface = s.name, x = 1, y = 1, tick = game.tick, force = "player"})
put("selected", 5, id)
put("chat_guest", 5, id)
put("path_requests", 999999, rec)
mod("production.outside").ask_take(rec, "coal", {count = 1, position = {x = 1, y = 1}, n = 1, x = 1, y = 1})
mod("core.budget").turn(id .. ":g1", nil, false)
local before = #left(id)
local ok, why = R.remove_engineer(id)
rcon.print(helpers.table_to_json({ok = ok ~= nil, before = before, left = left(id), order = #mod("core.util").engineer_order() == table_size(storage.engineers)}))
"#;

/// A player with an entry in everything kept by player, whose one engineer can't be emptied when they are removed.
const PLAYER: &str = r#"
local p, id = 64987, 987655
local rec = E.create(p, s, f, {x = 9, y = 6}, {1, 1, 1}, "Stuck", id)
rec.entity.insert{name = "iron-plate", count = 5}
local other = E.create(78, s, f, {x = 12, y = 6}, {1, 1, 1}, "Other", 987656)
T.add(987656, "walk_to", {x = 100, y = 0}, "a", "owner")
storage.tasks[987656].list[1].asker = p
put("grants", 987656, {[p] = true})
put("pings", 987656, {{by = "x", index = p, x = 1, y = 1, surface = s.name, tick = 1, force = "player"}})
for _, key in ipairs({"options", "pair_fails", "chat_step", "chat_follow", "chat_quiet", "chat_hover", "chat_light", "chat_view", "clear_armed", "remove_armed", "blueprint_snap_off"}) do
  put(key, p, {})
end
put("selected", p, 987656)
put("timelapses", p, {engineer = 987656, interval = 1000000, next = game.tick + 1000000, folder = "x"})
other.memory = other.memory or {chests = {}, vehicles = {}, places = {}, entries = {}, next = 2}
table.insert(other.memory.entries, {id = 1, kind = "order", text = "stay", by = "x", by_index = p, tick = 1})
local spill, chest = R.spill, R.rescue_chest
R.spill, R.rescue_chest = function() return false end, function() end
local ok, err = pcall(bridge.player_removed, p)
R.spill, R.rescue_chest = spill, chest
local kept_it = storage.engineers[id] and storage.engineers[id].entity.get_item_count("iron-plate")
local out = {ok = ok, err = tostring(err), left = left(p), kept = kept_it, owner = storage.engineers[id] and storage.engineers[id].owner}
if R.sweep then R.sweep() end
out.swept = storage.engineers[id] == nil
R.remove_engineer(987656)
if storage.engineers[id] then R.remove_engineer(id) end
rcon.print(helpers.table_to_json(out))
"#;

/// An engineer with goals and tasks on three surfaces: one to be deleted, one to be cleared, one to be called otherwise; and a team that
/// joins another.
const PLACES: &str = r#"
local id = 987657
local rec = E.create(78, s, f, {x = 6, y = 6}, {1, 1, 1}, "Places", id)
local names = {"gone-place", "cleared-place", "old-place"}
for i, name in ipairs(names) do
  local on = game.create_surface(name)
  on.request_to_generate_chunks({0, 0}, 0)
  on.force_generate_chunk_requests()
  local goal = G.add(rec, ({"iron-gear-wheel", "copper-cable", "iron-stick"})[i], 30, "PLAYER")
  goal.surface, goal.key = name, "automate:x:30:" .. name
  T.add(id, "walk_to", {x = 100, y = i}, name, "owner")
  storage.tasks[id].list[i].surface = name
  rec.auto_by_surface = rec.auto_by_surface or {}
  rec.auto_by_surface[name] = {home = {x = 1, y = 1}}
  rec.defense_by_surface = rec.defense_by_surface or {}
  rec.defense_by_surface[name] = {}
  for _, key in ipairs({"layout_index", "outlet_epoch", "layout_revs", "deaths"}) do put(key, name, key == "deaths" and {} or key == "layout_index" and {version = 0} or 1) end
  put("sources_seen", name .. "|0,0|x", {found = true, till = game.tick + 100000})
  put("fuel_items", name .. "|1", {fuel = "coal", till = game.tick + 100000})
  put("bus_refused", "player|" .. name .. "|x", {})
  put("outside.arrivals", on.index .. "|1", {coal = {{tick = game.tick, n = 1000}}})
  put("outside.handed", on.index .. "|1", {coal = true})
  put("had_here", "1|" .. on.index .. "|coal", {stamp = "", had = true})
  put("arm_far", on.index .. " 1", {tick = game.tick, at = false})
  put("attack_counts.at", on.index .. ":1:0:0", {tick = game.tick, count = 1})
  storage.attack_counts.n = storage.attack_counts.n or 0
  put("sally", on.index .. ":1:0:0", {key = on.index .. ":1:0:0", first = game.tick, last = game.tick, position = {x = 1, y = 1}, what = "x", surface = on.index, force = 1})
  put("base_supply", "scans", (storage.base_supply or {}).scans or {})
  put("base_supply.cells", on.index .. "|1", {x = {}})
  put("base_supply.res_sigs", on.index, {})
end
local lost = game.create_force("gone-team")
local goal = G.add(rec, "pipe", 30, "PLAYER")
goal.force, goal.farm_of = "gone-team", nil
goal.probe = {force = "gone-team"}
put("aggressors", "gone-team", {enemy = 1})
put("aggressors", "player", {["gone-team"] = 1})
put("trigger_progress", "gone-team/x", 1)
put("research_rev", lost.index, 7)
storage.test_gone = {gone = game.surfaces["gone-place"].index, cleared = game.surfaces["cleared-place"].index, team = lost.index,
  rev = (storage.research_rev or {})[f.index] or 0}
game.surfaces["old-place"].name = "new-place"
game.surfaces["cleared-place"].clear()
game.delete_surface("gone-place")
game.merge_forces(lost, f)
rcon.print(1)
"#;

const PLACES_AFTER: &str = r#"
local id, was = 987657, storage.test_gone
storage.test_gone = nil
local rec, out = storage.engineers[id], {goals = {}, tasks = {}, said = {}}
for _, line in ipairs(rec.auto and rec.auto.log or {}) do
  local place, ended = tostring(line.text):match("^(%S+) isn't there any more.* ended: (.*)$")
  if place then out.said[#out.said + 1] = place .. ": " .. ended end
end
for _, g in ipairs(G.list(id)) do out.goals[g.item] = {status = g.status, reason = g.reason, surface = g.surface, key = g.key, force = g.force, probe = g.probe and g.probe.force} end
for _, t in ipairs(storage.tasks[id].list) do out.tasks[t.title] = {status = t.status, reason = t.reason, surface = t.surface} end
out.moved = rec.auto_by_surface["new-place"] ~= nil and (storage.layout_revs or {})["new-place"] ~= nil
out.left = {}
for _, at in ipairs(left("gone-place", "cleared-place", "old-place", "gone-team")) do
  if not (at:find("^%.goals%.") or at:find("^%.tasks%.") or at:find("^%.chat_log%.") or at:find("^%.events%.")) then out.left[#out.left + 1] = at end
end
for name, index in pairs({gone = was.gone, cleared = was.cleared}) do
  for _, key in ipairs({"arrivals", "handed"}) do if storage.outside[key][index .. "|1"] then out.left[#out.left + 1] = key .. " of " .. name end end
  if (storage.had_here or {})["1|" .. index .. "|coal"] then out.left[#out.left + 1] = "had_here of " .. name end
  local supply = storage.base_supply or {}
  for key, t in pairs({arm_far = storage.arm_far or {}, attack_counts = (storage.attack_counts or {}).at or {}, sally = storage.sally or {}, cells = supply.cells or {}}) do
    for at in pairs(t) do if at:match("^%d+") == tostring(index) then out.left[#out.left + 1] = key .. " of " .. name end end
  end
  if (supply.res_sigs or {})[index] then out.left[#out.left + 1] = "res_sigs of " .. name end
  if name == "gone" and (storage.ground or {})[index] then out.left[#out.left + 1] = "ground of " .. name end
end
if (storage.research_rev or {})[was.team] then out.left[#out.left + 1] = "research_rev" end
out.looked_again = ((storage.research_rev or {})[f.index] or 0) > was.rev
local goal = G.add(rec, "copper-cable", 60, "PLAYER")
goal.belt_search = {tiles = {}}
G.cancel(id, goal)
out.search = goal.belt_search ~= nil
R.remove_engineer(id)
if game.surfaces["new-place"] then game.delete_surface("new-place") end
if game.surfaces["cleared-place"] then game.delete_surface("cleared-place") end
rcon.print(helpers.table_to_json(out))
"#;

async fn part(server: &Server, code: &str) -> R<Value> {
    let code: Vec<&str> = PRE.lines().chain(code.lines()).collect();
    modj(server, &format!("{LUA_LEFT}{}", code.join(" "))).await
}

pub(super) async fn gone(server: &Server) -> R<()> {
    let mut bad = Vec::new();
    let mut want = |what: &str, ok: bool, seen: &Value| {
        if !ok {
            bad.push(format!("{what}: {seen}"));
        }
    };
    let r = part(server, ENGINEER).await?;
    want("an engineer was removed", r["ok"] == json!(true), &r);
    want(
        "it had entries everywhere",
        num(&r["before"]) >= 20.0,
        &r["before"],
    );
    want(
        "nothing of a removed engineer",
        list(&r["left"]).is_empty(),
        &r["left"],
    );
    want("the engineers' order", r["order"] == json!(true), &r);
    let r = part(server, PLAYER).await?;
    want("a player was removed", r["ok"] == json!(true), &r);
    want(
        "nothing of a removed player",
        list(&r["left"]).is_empty(),
        &r["left"],
    );
    want(
        "what can't be emptied stays, whole, and is nobody's",
        r["kept"] == json!(5) && r["owner"] == json!(0),
        &r,
    );
    want(
        "and goes when there is room again",
        r["swept"] == json!(true),
        &r,
    );
    part(server, PLACES).await?;
    // (A surface goes, and teams merge, at the end of the tick.)
    server
        .until("the surface and the team are gone", 20.0, async || {
            let there = server
                .lua("rcon.print(tostring(game.surfaces['gone-place'] ~= nil or game.forces['gone-team'] ~= nil))")
                .await?;
            Ok((there.trim() == "false").then_some(()))
        })
        .await?;
    let r = part(server, PLACES_AFTER).await?;
    want(
        "nothing of a surface or a team that is gone",
        list(&r["left"]).is_empty(),
        &r["left"],
    );
    for (item, place) in [
        ("iron-gear-wheel", "gone-place"),
        ("copper-cable", "cleared-place"),
    ] {
        let g = &r["goals"][item];
        let why = g["reason"].as_str().unwrap_or("");
        want(
            "a goal there ended with the reason",
            g["status"] == json!("CANCELLED") && why.contains(place),
            g,
        );
        let t = &r["tasks"][place];
        let why = t["reason"].as_str().unwrap_or("");
        want(
            "a task for it failed with the reason",
            t["status"] == json!("failed") && why.contains(place),
            t,
        );
    }
    want(
        "each place told once",
        {
            let mut said = list(&r["said"]);
            said.sort_by_key(|x| x.to_string());
            said.len() == 2
                && said[0].as_str().is_some_and(|s| {
                    s.starts_with("cleared-place: copper-cable (") && !s.contains(", ")
                })
                && said[1].as_str().is_some_and(|s| {
                    s.starts_with("gone-place: iron-gear-wheel (") && !s.contains(", ")
                })
        },
        &r["said"],
    );
    let g = &r["goals"]["iron-stick"];
    want(
        "a goal follows its surface's new name",
        g["status"] == json!("ACTIVE")
            && g["surface"] == json!("new-place")
            && g["key"] == json!("automate:x:30:new-place"),
        g,
    );
    want(
        "and a task, the home and the plans",
        r["tasks"]["old-place"]["surface"] == json!("new-place") && r["moved"] == json!(true),
        &r,
    );
    let g = &r["goals"]["pipe"];
    want(
        "a goal follows its team into another",
        g["force"] == json!("player") && g["probe"] == json!("player"),
        g,
    );
    want(
        "what can be had is asked again",
        r["looked_again"] == json!(true),
        &r["looked_again"],
    );
    want(
        "a cancelled goal holds no search",
        r["search"] == json!(false),
        &r["search"],
    );
    check!(
        "roster/gone",
        bad.is_empty(),
        "{}\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("  nothing is kept of an engineer, a player, a surface or a team that is gone");
    Ok(())
}
