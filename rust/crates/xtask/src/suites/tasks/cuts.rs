//! What may cut the job the engineer is at, and what becomes of the cut job: danger, a player's words, a queued step, keep-busy, topping
//! up. Each row sets one of them on a job and says what must be left. `CASE=cuts`.
use super::free;
use super::*;
use crate::suites::util::{modj, modl, wait_ticks};

/// Rows that are wrong still: each goes with the change that puts it right.
const KNOWN: &[&str] = &[];
const CUT_PICKUP_ENDS: &str = "a pick-up cut by an attack is no failed one";

const ROWS: &str = r#"
local J, T, E, A = mod("job.jobs"), mod("job.tasks"), mod("crew.engineer"), mod("auto.autopilot")
local tools, chat, chain, D = mod("tool.tools"), mod("bridge_chat"), mod("core.job_chain"), mod("combat.defense")
local s, f, out, id = game.surfaces[1], game.forces.player, {}, 880
local function clean()
  for _, x in ipairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}, type = {"unit", "ammo-turret", "container", "wall", "car", "spider-vehicle", "resource", "furnace", "character-corpse", "character"}}) do
    if x.type ~= "character" or x.name ~= "character" or not storage.keep[x.unit_number] then x.destroy() end
  end
end
storage.keep = {}
for _, r in pairs(storage.engineers) do if r.entity and r.entity.valid then storage.keep[r.entity.unit_number] = true end end
local function player() return {index = 78, name = "t", valid = true, connected = true, admin = true, color = {1, 1, 1}, force = f,
  surface = s, position = {x = 0, y = 0}, gui = {screen = {}}, print = function() end} end
local function put(rec, name, x, y)
  local ent = s.create_entity{name = name, position = {x, y}, force = f}
  if rec then rec.built = rec.built or {} rec.built[ent.unit_number] = ent rec.built_index = nil end
  return ent
end
local function biter(x, y)
  local b = s.create_entity{name = "small-biter", position = {x, y}, force = "enemy"}
  b.disabled_by_script = true
  return b
end
local function under(rec)
  J.over(rec, "evade", {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, stance = "retreating", describe = "falling back"})
end
local function has(rec, fn) return chain.find(rec, fn) ~= nil end
local function at(rec)
  local names = {}
  for _, job in ipairs(chain.jobs(rec)) do names[#names + 1] = job.kind .. (job.defense and ("/" .. job.defense) or "") end
  return #names > 0 and table.concat(names, " over ") or "nothing"
end
local function row(name, fn)
  id = id + 1
  clean()
  local rec = E.create(78, s, f, {x = 6, y = 6}, {1, 1, 1}, "Cuts " .. id, id)
  local ok, right, what = pcall(fn, rec, rec.entity)
  if not ok then out[#out + 1] = {name, "raised", type(right) == "table" and right.message or tostring(right)}
  else out[#out + 1] = {name, right and "right" or "WRONG", tostring(what or at(rec))} end
  local v = rec.entity and rec.entity.valid and rec.entity.vehicle
  if v then v.destroy() end
  if rec.entity and rec.entity.valid then rec.entity.destroy() end
  storage.tasks[id], storage.goals[id], storage.engineers[id], storage.engineer_order, storage.sally = nil, nil, nil, nil, nil
  storage.guard = nil
  if storage.keep_busy then storage.keep_busy[id] = nil end
end
storage.tasks, storage.goals = storage.tasks or {}, storage.goals or {}
local function walk(rec, whose) J.start(rec, "walk", {x = 50, y = 50}, whose) return rec.job end
local function arming(rec) local job = walk(rec) job.defense, job.describe = "arm", "arming" return job end
local function low_turret(rec, e)
  local t = put(rec, "gun-turret", 12, 6)
  biter(30, 6)
  e.insert{name = "firearm-magazine", count = 50}
  rec.defense = {kit_on = false}
  return t
end

-- Each kind of job against each of what may want the engineer: k set aside, d decided again, f at nothing, - not cut.
local WHY = {"hit", "near", "vehicle_hit", "storm", "reload", "sally", "queue", "block"}
local JOBS = {
  {"nothing", nil, "ffffffff"},
  {"an order", {kind = "walk"}, "kkkkkk--"},
  {"a clear's fight", {kind = "clear", stage = "fight"}, "--------"},
  {"a clear between its fights", {kind = "clear", stage = "pick"}, "k-------"},
  {"an evade", {kind = "evade", defense = "evade"}, "--------"},
  {"a sally's fight", {kind = "clear", defense = "evade", stage = "fight"}, "--------"},
  {"the shelter", {kind = "shelter", defense = "shelter"}, "kkk-----"},
  {"a drive", {kind = "drive"}, "kk-kk---"},
  {"a trip", {kind = "travel"}, "kkkkk---"},
  {"a volley", {kind = "volley"}, "kkkkk---"},
  {"a gun going up", {kind = "steps", defense = "arty"}, "kkkkk---"},
  {"turrets going up", {kind = "steps", defense = "fortify"}, "kkkkk---"},
  {"the arming", {kind = "steps", defense = "arm"}, "kkkk----"},
  {"a reload", {kind = "steps", defense = "upkeep"}, "kkkk-k--"},
  {"the kit", {kind = "steps", defense = "kit"}, "kkkkkk--"},
  {"a repair", {kind = "repair", defense = "repair"}, "kkkkkk--"},
  {"a corpse trip", {kind = "recover", quiet = true}, "kkkkkk--"},
  {"a goal's job", {kind = "ghosts", auto = {origin = "PLAYER"}}, "kkkkkkdd"},
  {"a hung block's job", {kind = "ghosts", block = 5}, "kkkkkkd-"},
  {"an order in a seat", {kind = "walk"}, "--k-----", true},
  {"nothing in a seat", nil, "--f---ff", true},
}
for _, x in ipairs(JOBS) do
  row("who cuts " .. x[1], function(rec)
    if x[4] then put(nil, "tank", 2, 6).set_driver(rec.entity) end
    rec.job = x[2]
    local got = ""
    for _, why in ipairs(WHY) do
      local how = J.may_break(rec, why)
      got = got .. (how and how:sub(1, 1) or "-")
    end
    rec.job = nil
    return got == x[3], got .. " for " .. x[3]
  end)
end
row("the shelter is tagged as its own, and isn't what it was asked", function(rec, e)
  local job = walk(rec)
  e.health = 60
  mod("combat.storm").struck(e)
  local tag, asked = rec.job.defense, J.asked(rec)
  return tag == "shelter" and asked == job, tostring(tag) .. ", asked " .. tostring(asked and asked.kind)
end)
row("struck by lightning in a fight, it fights on", function(rec, e)
  rec.job = {kind = "clear", describe = "clearing", stage = "pick"}
  biter(14, 6)
  e.health = 60
  mod("combat.storm").struck(e)
  return rec.job.kind == "clear"
end)
row("a turret is reloaded over a walk", function(rec, e)
  walk(rec) low_turret(rec, e) mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return rec.job.defense == "upkeep" and rec.job.aside_upkeep ~= nil
end)
row("a turret isn't reloaded out of a vehicle's seat", function(rec, e)
  low_turret(rec, e)
  local tank = put(nil, "tank", 2, 6) tank.set_driver(e)
  rec.job = {kind = "drive", vehicle = tank, describe = "driving"}
  mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return rec.job.kind == "drive"
end)
row("a turret isn't reloaded out of the shelter", function(rec, e)
  low_turret(rec, e)
  rec.job = {kind = "shelter", defense = "shelter", started = game.tick, describe = "sheltering"}
  mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return rec.job.kind == "shelter"
end)
for _, tag in ipairs({"none", "arty", "fortify", "refuel", "drills"}) do
  local leaves = tag ~= "arty" and tag ~= "fortify"
  row((leaves and "a sally leaves a walk: " or "a sally doesn't leave ") .. tag, function(rec, e)
    local S, est = D.sally, mod("combat.clear_estimate")
    local job = walk(rec)
    if not leaves then job.defense = tag end
    if tag == "refuel" then J.hold_order(rec) walk(rec, {held_order = true, origin = "PLAYER", what = "a trip"}) end
    if tag == "drills" then rec.job, rec.starter = nil, {ores = {}, order = {kind = "give", args = {item = "iron-plate", count = 5}}, since = game.tick} end
    rec.defense = {kit_on = true}
    storage.sally = nil
    local wall = put(nil, "stone-wall", 20, 6)
    S.on_bite(wall)
    local roamers, outmatched = est.roamers, est.outmatched
    est.roamers, est.outmatched = function() return {biter(21, 7)} end, function() return false end
    local ok, err = pcall(S.tick)
    est.roamers, est.outmatched = roamers, outmatched
    if not ok then error(err, 0) end
    local went = rec.job ~= nil and rec.job.sally ~= nil
    local what = at(rec)
    if went then J.abandon(rec) end
    -- (What it left goes on: the trip, the order behind it.)
    if tag == "refuel" then return went and rec.held_order == job and rec.job.auto ~= nil, what end
    if tag == "drills" then return went and rec.starter ~= nil and rec.job == nil, what end
    return went == leaves and rec.job == job, what
  end)
end
row("'stop following me' while it evades", function(rec)
  rec.job = {kind = "follow", describe = "following"}
  under(rec)
  local ok, err = pcall(chat.player_says, player(), "stop following me", rec.id)
  return not has(rec, function(j) return j.kind == "follow" end), at(rec) .. (ok and "" or " (" .. tostring(err) .. ")")
end)
row("keep-busy off while its job waits under an evade", function(rec)
  walk(rec, {what = "a build", origin = "AUTONOMOUS"})
  under(rec)
  A.reset(rec, false)
  return not has(rec, function(j) return j.auto end) and has(rec, function(j) return j.kind == "evade" end)
end)
row("a goal cancelled while its job waits under an evade", function(rec)
  storage.goals[rec.id] = {next = 2, list = {{id = "g1", kind = "automate", item = "iron-gear-wheel", rate = 60, origin = "PLAYER", status = "ACTIVE",
    surface = s.name, force = f.name, trace = {}, tasks = {}, made = 0, units = {}, samples = {}}}}
  walk(rec, {goal_id = "g1", origin = "PLAYER", what = "a build", label = "gears"})
  under(rec)
  tools.run(rec.id, "goal", {action = "cancel", id = "g1"})
  return not has(rec, function(j) return j.auto end) and has(rec, function(j) return j.kind == "evade" end)
end)
row("'stop following me' while it arms first", function(rec)
  local arm = arming(rec)
  J.start_after(rec, "walk", {x = 1, y = 1})
  arm.then_job.kind = "follow"
  pcall(chat.player_says, player(), "stop following me", rec.id)
  return rec.job == arm and arm.then_job == nil
end)
row("a goal paused while the step for it waits under an evade", function(rec)
  storage.goals[rec.id] = {next = 2, list = {{id = "g1", kind = "automate", item = "iron-gear-wheel", rate = 60, origin = "PLAYER", status = "ACTIVE",
    surface = s.name, force = f.name, trace = {}, tasks = {}, made = 0, units = {}, samples = {}}}}
  walk(rec, {for_goal = "g1", origin = "PLAYER", what = "gathering", label = "gears"})
  under(rec)
  tools.run(rec.id, "goal", {action = "pause", id = "g1"})
  return not has(rec, function(j) return j.auto end) and has(rec, function(j) return j.kind == "evade" end)
end)
for _, whose in ipairs({"kit", "block", "auto"}) do
  row("craft over a job that tells nobody its end: " .. whose, function(rec, e)
    local chest = put(rec, "wooden-chest", 9, 6)
    chest.insert{name = "iron-plate", count = 100}
    walk(rec, whose == "auto" and {what = "a build", origin = "AUTONOMOUS"} or whose == "block" and {block = 5} or nil)
    if whose == "kit" then rec.job.defense = "kit" end
    local ok, r = pcall(tools.run, rec.id, "craft", {recipe = "iron-gear-wheel", count = 5})
    return ok, ok and serpent.line(r):sub(1, 90) or tostring(type(r) == "table" and r.message or r):sub(1, 200)
  end)
end
row("the same mine asked again while it evades", function(rec)
  for x = 0, 3 do s.create_entity{name = "iron-ore", position = {12.5 + x, 20.5}, amount = 500} end
  tools.run(rec.id, "mine", {name = "iron-ore", count = 5})
  local mine = rec.job
  under(rec)
  local r = tools.run(rec.id, "mine", {name = "iron-ore", count = 5})
  return r.already_running == true and has(rec, function(j) return j == mine end)
end)
row("a come asked while the arming waits under an evade", function(rec)
  local arm = arming(rec)
  under(rec)
  J.start_after(rec, "walk", {x = 1, y = 1})
  return has(rec, function(j) return j == arm end) and arm.then_job ~= nil
end)
row("take all while it is arming", function(rec, e)
  local arm = arming(rec)
  put(rec, "steel-chest", 9, 6).insert{name = "heavy-armor", count = 5}
  local ok, r = pcall(tools.run, rec.id, "take", {x = 9.5, y = 6.5, all = true})
  return not ok and rec.job == arm, at(rec) .. (ok and "" or " (" .. tostring(type(r) == "table" and r.message or r):sub(1, 80) .. ")")
end)
row("take all while it is arming, the owner having written since", function(rec, e)
  local arm = arming(rec)
  arm.begun = game.tick - 60
  rec.owner_wrote = game.tick - 30
  put(rec, "steel-chest", 9, 6).insert{name = "heavy-armor", count = 5}
  tools.run(rec.id, "take", {x = 9.5, y = 6.5, all = true})
  return rec.job.kind == "take"
end)
row("a cut trip for what the kit put away is made later", function(rec, e)
  put(rec, "wooden-chest", 9, 6).insert{name = "pipe", count = 20}
  local d = {kit_on = true, swapped = {items = {pipe = 20}, from = {{item = "pipe", count = 20, x = 9.5, y = 6.5}}, tick = game.tick - 2000}}
  rec.defense = d
  D.kit.tick(rec, e)
  if not (rec.job and rec.job.defense == "kit") then error("no trip: " .. at(rec)) end
  walk(rec)
  return d.swapped ~= nil and #d.swapped.from == 1, d.swapped and "remembered" or "forgotten: 20 pipes stay in the chest"
end)
row("of a cut trip only what it hadn't fetched is left", function(rec, e)
  put(rec, "wooden-chest", 9, 6).insert{name = "pipe", count = 20}
  local pipe, belt = {item = "pipe", count = 20, x = 9.5, y = 6.5}, {item = "transport-belt", count = 5, x = 9.5, y = 6.5}
  local d = {kit_on = true, swapped = {items = {pipe = 20}, from = {pipe, belt}, tick = game.tick - 2000}}
  rec.defense = d
  D.kit.tick(rec, e)
  rec.job.index, rec.job.current = 1, nil
  walk(rec)
  return d.swapped ~= nil and #d.swapped.from == 1 and d.swapped.from[1].item == "transport-belt", d.swapped and serpent.line(d.swapped.from) or "nothing"
end)
row("a cut repair is taken up later", function(rec)
  local wall = put(rec, "stone-wall", 20, 6)
  wall.health = 50
  rec.defense = {kit_on = false}
  mod("guard_places").damaged(wall)
  J.start(rec, "repair", {defense = "repair"})
  walk(rec)
  local r = mod("guard_places").damaged_unit(rec, wall.unit_number)
  return r, r and "remembered" or "forgotten: the wall stays damaged"
end)
-- In a vehicle: what its own work may take it out for, and what not.
local function seat(rec, e, how)
  local car = put(nil, "tank", 6, 10)
  car.insert{name = "coal", count = 5}
  car.set_driver(e)
  if how == "told to stay" then rec.stay_in = car end
  if how == "with somebody" then car.set_passenger(s.create_entity{name = "character", position = {0, 12}, force = f}) end
  if how == "moving" then car.speed = 0.1 end
  return car
end
local function idle_turret(rec, x, rounds)
  local t = put(rec, "gun-turret", x, 6)
  if rounds > 0 then t.insert{name = "firearm-magazine", count = rounds} end
  -- (Into its own pack: inserted into a seated character they go to the vehicle's gun, and it would hold only the few its hand gun keeps.)
  rec.entity.get_main_inventory().insert{name = "firearm-magazine", count = 100}
  rec.defense = {kit_on = false}
  return t
end
row("the upkeep's turn, a turret to load: it takes it", function(rec, e)
  idle_turret(rec, 40, 0)
  local took = mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return took and rec.job.defense == "upkeep" and rec.defense.had_turn == true, tostring(took) .. ", " .. at(rec)
end)
row("the upkeep's turn, nothing it can load or make: no turn taken, twice over", function(rec, e)
  idle_turret(rec, 40, 0) e.clear_items_inside()
  local J, try = mod("jobs"), mod("combat.defense").try_upkeep
  local first, second = J.upkeep_turn(rec, try), J.upkeep_turn(rec, try)
  return not first and not second and rec.job == nil and rec.defense.had_turn == nil,
    tostring(first) .. " " .. tostring(second) .. ", " .. at(rec)
end)
row("both want it: the upkeep, then keep-busy though the turret still wants loading, then the upkeep", function(rec, e)
  idle_turret(rec, 40, 0)
  local function turn()
    rec.job, rec.defense.next_upkeep = nil, nil
    return mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep), rec.job and rec.job.defense
  end
  local a, first = turn()
  local b, between = turn()
  local c, again = turn()
  return a == true and first == "upkeep" and b == false and between == nil and c == true and again == "upkeep",
    table.concat({tostring(a), tostring(first), tostring(b), tostring(between), tostring(c), tostring(again)}, " ")
end)
for _, how in ipairs({"alone", "told to stay", "with somebody", "moving"}) do
  row("an empty turret out of reach, in a vehicle " .. how, function(rec, e)
    seat(rec, e, how) idle_turret(rec, 40, 0)
    mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
    return (e.vehicle == nil) == (how == "alone") and (rec.job ~= nil) == (how == "alone")
  end)
end
row("out of a spidertron that stands still", function(rec, e)
  local spider = put(nil, "spidertron", 6, 12)
  spider.set_driver(e)
  return e.vehicle == spider and E.may_get_out(rec)
end)
row("a low turret out of reach, in a vehicle", function(rec, e)
  seat(rec, e, "alone") idle_turret(rec, 40, 2)
  mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return e.vehicle ~= nil and rec.job == nil
end)
row("a turret in reach is loaded from the seat", function(rec, e)
  seat(rec, e, "alone")
  local t = idle_turret(rec, 10, 0)
  mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  local n = t.get_inventory(defines.inventory.turret_ammo).get_item_count()
  return e.vehicle ~= nil and rec.job == nil and n > 0, n .. " rounds, " .. at(rec)
end)
for _, how in ipairs({"alone", "told to stay"}) do
  row("only its gun's rounds held, seated by an empty turret, " .. how .. ": it says it is short", function(rec, e)
    seat(rec, e, how)
    local t = put(rec, "gun-turret", 10, 6)
    e.get_main_inventory().insert{name = "firearm-magazine", count = 3}
    rec.defense = {kit_on = false}
    -- (With the force's production on it says so a pass later, once the base is read: far-stock/unread. Off, in this one call.)
    local was = settings.global["ai-engineer-use-force-production"].value
    settings.global["ai-engineer-use-force-production"] = {value = false}
    mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
    local n = t.get_inventory(defines.inventory.turret_ammo).get_item_count()
    local short = rec.defense.short
    settings.global["ai-engineer-use-force-production"] = {value = was}
    return n == 0 and rec.job == nil and e.vehicle ~= nil and short ~= nil, n .. " rounds, " .. at(rec) .. ", short " .. serpent.line(short)
  end)
end
row("better ammo waits till it is out of the vehicle", function(rec, e)
  seat(rec, e, "alone") idle_turret(rec, 40, 10)
  e.get_main_inventory().insert{name = "piercing-rounds-magazine", count = 100}
  mod("jobs").upkeep_turn(rec, mod("combat.defense").try_upkeep)
  return e.vehicle ~= nil and rec.job == nil
end)
for _, how in ipairs({"on foot", "in a vehicle"}) do
  row("its corpse, " .. how, function(rec, e)
    if how ~= "on foot" then seat(rec, e, "alone") end
    local corpse = s.create_entity{name = "character-corpse", position = {20, 6}, inventory_size = 10, force = f}
    corpse.get_inventory(defines.inventory.character_corpse).insert{name = "iron-plate", count = 10}
    rec.corpses = {{entity = corpse, position = {x = 20, y = 6}, surface = s.name, tick = game.tick, items = 0, gear = {}}}
    storage.engineer_order = nil
    mod("crew.corpse").tick()
    local went = rec.job ~= nil and rec.job.kind == "recover"
    if corpse.valid then corpse.destroy() end
    return went == (how == "on foot")
  end)
end
row("told to get in, it is to stay in", function(rec, e)
  local car = put(nil, "tank", 9, 6)
  car.insert{name = "coal", count = 5}
  J.start(rec, "drive", {enter = true})
  for _ = 1, 4 do if rec.job then local done = J.kinds.drive.tick(rec, rec.job) if done then rec.job = nil end end end
  local stays = e.vehicle == car and rec.stay_in == car
  walk(rec)
  return stays and e.vehicle == nil and rec.stay_in == nil, (stays and "stayed, " or "didn't, ") .. at(rec)
end)
-- As if `n` ticks had gone by since: all it noted is that much older.
local function later(job, n)
  for k, v in pairs(job) do
    if type(v) == "table" then later(v, n) elseif type(v) == "number" and v >= game.tick - 1000 and k ~= "count" then job[k] = v - n end
  end
end
local function cut_long(rec, job)
  rec.job = job
  under(rec)
  later(job, 50000)
  J.abandon(rec)
end
row("a clear cut for long has the time it had left", function(rec)
  local job = {kind = "clear", describe = "clearing", stage = "pick", since = game.tick - 200, progress = game.tick - 100}
  cut_long(rec, job)
  return job.since == game.tick - 200 and job.progress == game.tick - 100, "since " .. (game.tick - job.since) .. ", progress " .. (game.tick - job.progress)
end)
row("a building job cut for long has the time it had left", function(rec)
  local job = {kind = "ghosts", describe = "building", started = game.tick - 200, since = game.tick - 100}
  cut_long(rec, job)
  return job.started == game.tick - 200 and job.since == nil, "started " .. (game.tick - job.started) .. " ago"
end)
row("a tree being taken down is no failed one after a cut", function(rec)
  local job = {kind = "unmark", describe = "taking down", skip = {}, current = {kind = "pickup", name = "tree-01", since = game.tick - 100}}
  cut_long(rec, job)
  return job.current.since == nil, "since " .. (game.tick - (job.current.since or game.tick))
end)
row("ore being mined isn't given up on after a cut", function(rec)
  local job = {kind = "mine", describe = "mining", arg = "iron-ore", wanted = 5, stalled_since = game.tick - 50}
  cut_long(rec, job)
  return job.stalled_since == nil, "stalled " .. (game.tick - (job.stalled_since or game.tick))
end)
for _, whose in ipairs({"auto", "block"}) do
  row("a queued step over " .. (whose == "auto" and "keep-busy's job" or "a hung block's job"), function(rec)
    walk(rec, whose == "auto" and {what = "a build", origin = "AUTONOMOUS"} or {block = 5})
    local before = rec.job
    T.add(rec.id, "walk_to", {x = 0, y = 40}, "a", "owner")
    T.tick()
    return rec.job ~= before and rec.job.task ~= nil
  end)
end
-- Upkeep's trips ask knowledge/calm for the walk: none goes into sure death.
local U = mod("auto.autopilot_upkeep")
-- (Put here in the tick of the last ask: in play it would have walked here. What is kept of who is about goes with it.)
local function raid(x, y) storage.kept_about = nil for i = 0, 29 do biter(x + i % 10, y + math.floor(i / 10)) end end
local function upkeep_visits(rec)
  local a = U.maintenance(rec, A.survey(rec))
  local out = {raided = 0, safe = 0}
  for _, step in ipairs(a and a.args.steps or {}) do
    local side = step.x > 0 and "raided" or "safe"
    out[side] = out[side] + 1
  end
  return out.raided .. "+" .. out.safe
end
local function left_said(rec)
  local n = 0
  for _, x in ipairs(rec.auto and rec.auto.log or {}) do if x.text:find("sure death", 1, true) then n = n + 1 end end
  return n
end
local function plates_at(rec, x, y)
  local t = put(rec, "stone-furnace", x, y)
  t.get_output_inventory().insert{name = "iron-plate", count = 50}
  t.get_fuel_inventory().insert{name = "coal", count = 40}
  return t
end
row("a raid stands by its furnaces: it takes from the others, and from those once the raid leaves", function(rec, e)
  e.get_main_inventory().clear()
  for i = 0, 5 do plates_at(rec, 40 + 2 * i, 6) end
  local other = plates_at(rec, -44, 6)
  raid(40, 10)
  local first, again = upkeep_visits(rec), upkeep_visits(rec)
  other.destroy()
  local only = upkeep_visits(rec)
  local said = left_said(rec)
  for _, u in ipairs(s.find_entities_filtered{type = "unit"}) do u.destroy() end
  local after = upkeep_visits(rec)
  local got = table.concat({first, again, only, said, after}, " ")
  return got == "0+1 0+1 0+0 1 6+0", got
end)
row("urgent refuelling neither walks into the raid nor saves coal for it", function(rec, e)
  put(rec, "stone-furnace", 40, 6)
  put(rec, "stone-furnace", -44, 6)
  e.get_main_inventory().clear()
  e.insert{name = "coal", count = 5}
  raid(40, 10)
  local got = upkeep_visits(rec)
  return got == "0+1", got
end)
"#;

const ROWS_END: &str = r#"
clean()
rcon.print(helpers.table_to_json(out))
"#;

/// A chest being picked up, an attack longer than a pick-up may take, and on with it.
const CUT_PICKUP: &str = r#"
local J, E = mod("job.jobs"), mod("crew.engineer")
local s = game.surfaces[1]
local rec = E.create(78, s, game.forces.player, {x = 6, y = 6}, {1, 1, 1}, "Cut pickup", 879)
storage.cut_chest = s.create_entity{name = "steel-chest", position = {8.5, 6.5}, force = game.forces.player}
rec.built = {[storage.cut_chest.unit_number] = storage.cut_chest}
rec.defense = {kit_on = false}
J.start(rec, "pickup", {x = 8.5, y = 6.5})
J.kinds.pickup.tick(rec, rec.job)
J.kinds.pickup.tick(rec, rec.job)
storage.cut_since = rec.job.since ~= nil
J.over(rec, "evade", {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick + 500, stance = "retreating", describe = "falling back"})
rcon.print(tostring(storage.cut_since))
"#;

/// Keep-busy on, a drill out of fuel and coal for it in the pack, in a tank with somebody.
const RIDE: &str = r#"
local E = mod("crew.engineer")
local s, f = game.surfaces[1], game.forces.player
local rec = E.create(78, s, f, {x = 6, y = 6}, {1, 1, 1}, "Taken along", 878)
local drill = s.create_entity{name = "burner-mining-drill", position = {20, 20}, force = f}
local tank = s.create_entity{name = "tank", position = {6, 12}, force = f}
for x = 0, 9 do for y = 0, 9 do s.create_entity{name = "iron-ore", position = {15.5 + x, 15.5 + y}, amount = 5000} end end
rec.built = {[drill.unit_number] = drill}
rec.defense = {kit_on = false}
rec.entity.insert{name = "coal", count = 50}
tank.insert{name = "coal", count = 5}
tank.set_driver(rec.entity)
local other = s.create_entity{name = "character", position = {0, 14}, force = f}
tank.set_passenger(other)
storage.keep_busy = storage.keep_busy or {}
storage.keep_busy[878] = true
storage.cut_ride = {drill, tank, other}
rcon.print(tostring(rec.entity.vehicle == tank and tank.get_passenger() == other))
"#;

/// Keep-busy's own work doesn't take it out of a vehicle somebody shares with it, and does once they are gone.
async fn taken_along(server: &Server) -> R<()> {
    let set = modl(server, &RIDE.lines().collect::<Vec<_>>().join(" ")).await?;
    check_eq!("tasks/cuts", set.trim(), "true", "both sit in the tank");
    let state = "local r = storage.engineers[878] rcon.print((r.entity.vehicle and 'in ' or 'out ') .. tostring((r.auto or {}).status))";
    let waits = server
        .until("keep-busy having work for it", 60.0, async || {
            let r = modl(server, state).await?;
            Ok((r.starts_with("out") || r.contains("staying in the vehicle")).then_some(r))
        })
        .await?;
    check_match!(
        "tasks/cuts",
        waits.as_str(),
        "^in staying in the vehicle I sit in; to do once I'm out: ",
        "it stays with whoever took it along"
    );
    modl(server, "storage.cut_ride[3].destroy() rcon.print(1)").await?;
    let out = server
        .until("it getting out to work", 120.0, async || {
            let r = modl(server, state).await?;
            Ok(r.starts_with("out").then_some(r))
        })
        .await?;
    println!("  alone in the vehicle it gets out: {}", out.trim());
    modl(server, "storage.keep_busy[878] = nil local r = storage.engineers[878] r.entity.destroy() storage.engineers[878], storage.engineer_order = nil, nil for _, x in pairs(storage.cut_ride) do if x.valid then x.destroy() end end storage.cut_ride = nil rcon.print(1)").await?;
    Ok(())
}

/// A Stop leaves a repair stopped, for a minute of the game's own clocks, and forgets nothing. (name, what stops it, whether that
/// holds mending, what then lets go of it.) The model's `stop` under the autopilot holds nothing.
const STOPPED: [(&str, &str, bool, &str); 3] = [
    (
        "'stop' during a repair, autopilot off",
        "tools.run(rec.id, 'stop', {})",
        true,
        "chat.player_says(player, 'carry on', rec.id)",
    ),
    (
        "'stop' in the chat while it evades over a repair, autopilot on",
        "chat.switch_busy(rec.id, true) J.over(rec, 'evade', {kind = 'evade', defense = 'evade', started = game.tick, last_seen = game.tick, \
         stance = 'retreating', describe = 'falling back'}) chat.player_says(player, 'stop', rec.id)",
        true,
        "chat.switch_busy(rec.id, true)",
    ),
    (
        "the model's 'stop' during a repair, autopilot on",
        "chat.switch_busy(rec.id, true) tools.run(rec.id, 'stop', {})",
        false,
        "",
    ),
];
const STOP_AT: &str = "local J, E, P = mod('job.jobs'), mod('crew.engineer'), mod('guard_places') local tools, chat = mod('tool.tools'), mod('bridge_chat') \
    local s, f, rec = game.surfaces[1], game.forces.player, storage.engineers[877] \
    local player = {index = 78, name = 't', valid = true, connected = true, admin = true, color = {1, 1, 1}, force = f, surface = s, \
    position = {x = 0, y = 0}, gui = {screen = {}}, print = function() end} ";

async fn stopped(server: &Server, wrong: &mut Vec<(String, String)>) -> R<()> {
    let state = format!(
        "{STOP_AT} local w = storage.cut_wall rcon.print(helpers.table_to_json({{health = math.floor(w.health), whole = w.health == w.max_health, \
         listed = P.damaged_unit(rec, w.unit_number) ~= nil, job = rec.job and rec.job.kind or 'none'}}))"
    );
    let speed = modl(server, "rcon.print(game.speed) game.speed = 10").await?;
    for (name, stop, holds, go) in STOPPED {
        modl(server, &format!(
            "{STOP_AT} storage.guard = nil rec = E.create(78, s, f, {{x = 6, y = 6}}, {{1, 1, 1}}, 'Stopped', 877) rec.defense = {{kit_on = false}} \
             rec.entity.insert{{name = 'repair-pack', count = 5}} local w = s.create_entity{{name = 'stone-wall', position = {{20, 6}}, force = f}} \
             w.health = 50 storage.cut_wall = w P.damaged(w) J.start(rec, 'repair', {{defense = 'repair'}}) {stop} rcon.print(1)"
        ))
        .await?;
        wait_ticks(server, 3600).await?;
        let after = modj(server, &state).await?;
        println!("  a minute after {name}: {after}");
        let stayed = after["health"] == 50 && after["listed"] == true && after["job"] == "none";
        if holds != stayed || (!holds && after["whole"] != true) {
            wrong.push((name.to_string(), format!("a minute after: {after}")));
        }
        if holds {
            modl(server, &format!("{STOP_AT} {go} rcon.print(1)")).await?;
            wait_ticks(server, 3600).await?;
            let after = modj(server, &state).await?;
            println!("  a minute after it is let go: {after}");
            if after["whole"] != true {
                wrong.push((name.to_string(), format!("let go, a minute after: {after}")));
            }
        }
        modl(server, &format!(
            "{STOP_AT} chat.switch_busy(877, false) storage.tasks[877] = nil rec.entity.destroy() storage.engineers[877], storage.engineer_order = nil, nil \
             storage.cut_wall.destroy() storage.cut_wall, storage.guard = nil, nil rcon.print(1)"
        ))
        .await?;
    }
    modl(
        server,
        &format!("game.speed = {} rcon.print(1)", speed.trim()),
    )
    .await?;
    Ok(())
}

pub(super) async fn cuts(server: &Server) -> R<()> {
    let code = |lua: &str| {
        lua.lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut wrong: Vec<(String, String)> = vec![];
    for row in list(&modj(server, &code(&[ROWS, free::ROWS, ROWS_END].concat())).await?) {
        let [name, how, what] = [0, 1, 2].map(|i| row[i].as_str().unwrap_or_default().to_string());
        println!("  {how}: {name} ({what})");
        if how != "right" {
            wrong.push((name, what));
        }
    }
    let begun = modl(server, &code(CUT_PICKUP)).await?;
    check_eq!(
        "tasks/cuts",
        begun.trim(),
        "true",
        "the pick-up had begun when it was cut"
    );
    let ended = server
        .until("the cut pick-up ending", 60.0, async || {
            let r = modl(server, "local r = storage.engineers[879] rcon.print(r.job and 'busy' or serpent.line(r.last_end))").await?;
            Ok((r.trim() != "busy").then(|| r.trim().to_string()))
        })
        .await?;
    modl(server, "local r = storage.engineers[879] if r.entity.valid then r.entity.destroy() end storage.engineers[879], storage.engineer_order = nil, nil if storage.cut_chest.valid then storage.cut_chest.destroy() end storage.cut_chest, storage.cut_since, storage.keep = nil, nil, nil rcon.print(1)").await?;
    if !ended.contains("ok = true") {
        wrong.push((CUT_PICKUP_ENDS.to_string(), ended));
    }
    stopped(server, &mut wrong).await?;
    let fixed = KNOWN
        .iter()
        .filter(|k| !wrong.iter().any(|(name, _)| name == *k));
    let bad: Vec<String> = wrong
        .iter()
        .filter(|(name, _)| !KNOWN.contains(&name.as_str()))
        .map(|(name, what)| format!("{name}: {what}"))
        .chain(fixed.map(|k| format!("{k}: right by now, so it leaves KNOWN")))
        .collect();
    check!(
        "tasks/cuts",
        bad.is_empty(),
        "{} wrong:\n{}",
        bad.len(),
        bad.join("\n")
    );
    taken_along(server).await?;
    println!("  who may cut whom holds ({} faults known)", KNOWN.len());
    Ok(())
}
