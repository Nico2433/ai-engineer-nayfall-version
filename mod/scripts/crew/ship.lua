-- Space travel of an engineer (phase 1 of docs/plans/travel.md, proven in the engine with a player-less character): the platforms of its
-- force (`list`, `find`, the one it remembers), the rocket silo that sends it up, `rec.travel` while it is in a cargo pod or on a platform,
-- what changes with the surface it stands on (`switch_surface`: its build-order state is kept per surface) and what happens when the
-- platform goes with it aboard (`lost`). The job that does the trip is `job/kind_travel.lua`.
local util = require("scripts.core.util")
local memory = require("scripts.crew.memory")
local M = {}

local function status_name(entity)
  for key, value in pairs(defines.entity_status) do
    if value == entity.status then return key end
  end
  return tostring(entity.status)
end

local function alive(p)
  return p and p.valid and (p.scheduled_for_deletion or 0) == 0 and p.hub and p.hub.valid and p.surface and p.surface.valid
end

-- The force's platforms that exist, hidden ones left out, in index order.
function M.platforms(force)
  local out = {}
  for _, p in pairs(force.platforms) do
    if alive(p) and not p.hidden then out[#out + 1] = p end
  end
  table.sort(out, function(a, b) return a.index < b.index end)
  return out
end

-- Where a platform is, in words: the planet or location it orbits, or on its way.
function M.where(p)
  local at = p.space_location
  if at then return "at " .. at.name end
  local from = p.last_visited_space_location
  local connection = p.space_connection
  return "flying" .. (connection and (" along " .. connection.name) or "") .. (from and (" from " .. from.name) or "")
end

-- One platform as the model reads it: name, where, and whether a traveller can use it (a hub to land in, thrusters that move it).
function M.entry(p)
  local thrusters = p.surface.count_entities_filtered{type = "thruster", limit = 1}
  return {name = p.name, where = M.where(p), thrusters = thrusters > 0 or nil, no_thrusters = thrusters == 0 and "cannot move" or nil}
end

function M.list(rec)
  local out = {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do out[#out + 1] = M.entry(p) end
  return out
end

-- "name (where)" for each platform, for the sentence that asks which ship.
function M.list_text(rec)
  local names = {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    names[#names + 1] = p.name .. " (" .. M.where(p) .. (p.surface.count_entities_filtered{type = "thruster", limit = 1} == 0 and ", no thrusters" or "") .. ")"
  end
  return #names > 0 and table.concat(names, "; ") or "none"
end

local function plain(text) return (tostring(text):lower():gsub("^%s+", ""):gsub("%s+$", ""):gsub("^the%s+", ""):gsub("^my%s+", "")) end

-- A platform of the engineer's force by its name (any case, "the ship X" too): exact, else the one name that contains it. nil, and why.
function M.find(rec, name)
  local key = plain(name):gsub("^ship%s+", "")
  local exact, partial = nil, {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    local n = plain(p.name)
    if n == key then exact = p elseif n:find(key, 1, true) then partial[#partial + 1] = p end
  end
  if exact then return exact end
  if #partial == 1 then return partial[1] end
  return nil, (#partial > 1 and "Several ships match '" or "No ship called '") .. tostring(name) .. "'. Ships: " .. M.list_text(rec)
end

-- The ship it remembers as the one it travels on (memory action ship), or nil.
function M.remembered(rec)
  local s = memory.ship(rec)
  if not s then return nil end
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    if p.index == s.index then return p end
  end
  return nil
end

-- The ground a name means: a planet whose surface exists or can be made (a planet the force never visited has none yet).
function M.planet(name)
  local p = game.planets[plain(name)]
  return p
end
function M.planets_text()
  local names = {}
  for name in pairs(game.planets) do names[#names + 1] = name end
  table.sort(names)
  return table.concat(names, ", ")
end

-- The rocket silo of the engineer's force on its surface that is ready to launch (nearest), and otherwise what each one lacks.
function M.silo(rec)
  local e = rec.entity
  local best, best_d, states = nil, nil, {}
  for _, s in ipairs(e.surface.find_entities_filtered{type = "rocket-silo", force = e.force}) do
    local state = status_name(s)
    if state == "waiting_to_launch_rocket" then
      local d = util.distance(e.position, s.position)
      if not best_d or d < best_d then best, best_d = s, d end
    else
      states[#states + 1] = serpent.line(util.pos(s.position)) .. ": " .. state:gsub("_", " ")
    end
  end
  return best, states
end

-- Said briefly before leaving (never a refusal): what it carries and whether it could come back.
function M.warnings(rec, to_planet)
  local e, out = rec.entity, {}
  out[#out + 1] = "I arrive with my armor and guns only: no ammo, food or tools (my pack is left in chests first); have some sent, or tell me where the chests are there"
  local guns = e.get_inventory(defines.inventory.character_guns)
  if guns and guns.is_empty() then out[#out + 1] = "I carry no weapon" end
  if to_planet then
    local surface = to_planet.surface
    if not (surface and surface.count_entities_filtered{type = "rocket-silo", force = e.force, limit = 1} > 0) then
      out[#out + 1] = "there is no rocket silo of yours on " .. to_planet.name .. ", so I can't come back up from there unless one is built"
    end
  end
  return out
end

---------------------------------------------------------------------------
-- rec.travel: from the launch until it stands on a planet again.
--   {ship = platform index, name, from = surface it left, at = the surface its build-order state belongs to, stage = "pod" | "aboard"}

-- Its build-order state (rec.auto: home, plans, fails) is kept per surface: a base's home and ore plan are coordinates of that planet.
function M.switch_surface(rec, from, to)
  rec.auto_at = to
  if from == to then return end
  rec.auto_by_surface = rec.auto_by_surface or {}
  rec.auto_by_surface[from] = rec.auto
  rec.auto = rec.auto_by_surface[to]
  rec.auto_by_surface[to] = nil
  memory.changed_text(rec)
end

-- Where it is in the trip: in a pod (nothing to do), on a platform ("aboard"), or back on the ground (the trip is over: nil, "landed").
function M.update(rec)
  local t, e = rec.travel, rec.entity
  if not (t and e and e.valid) then return nil end
  if e.cargo_pod then t.stage = "pod" return t end
  local surface = e.surface
  if surface.name ~= (rec.auto_at or t.at) then
    M.switch_surface(rec, rec.auto_at or t.at, surface.name)
  end
  t.at = surface.name
  if surface.platform then
    -- (In the hub, as a player is: `LuaControl.hub`. Beside it only if a trip failed half way: "outside".)
    t.stage = e.hub and "aboard" or "outside"
    return t
  end
  M.restore(e.force, t.token)
  rec.travel = nil
  return nil, "landed"
end

-- Out of the hub in a pod to `destination` (a CargoDestination). A player in a hub leaves with LuaPlayer.land_on_planet; a character with no
-- player has no such action and the hub keeps it (`set_passenger` does nothing while it sits in the hub, and it doesn't walk out). BY SCRIPT,
-- in this one tick and never seen: a pod is made on a free hatch, the character crosses to another surface and back to a spot beside the
-- hub, and is put in the pod, which then flies as the game's own. Returns true, or false and why (the pod is only left empty; it stands
-- beside the hub and `update` says "outside", the job tries again).
function M.leave_hub(rec, carrier, destination)
  local e, hub = rec.entity, carrier.hub
  local pod = hub.create_cargo_pod()
  if not pod then return false, "the hub of " .. carrier.name .. " has no free cargo hatch right now" end
  local back = hub.surface.find_non_colliding_position("character", {x = hub.position.x + 4, y = hub.position.y + 4}, 10, 0.5)
  if not back then return false, "there is no room beside the hub of " .. carrier.name end
  if e.hub then
    local other = game.surfaces.nauvis or game.surfaces[1]
    local away = other.find_non_colliding_position("character", e.force.get_spawn_position(other), 20, 1) or e.force.get_spawn_position(other)
    e.teleport(away, other)
    e.teleport(back, hub.surface)
  end
  local ok = pcall(function() pod.set_passenger(e) end)
  if not (ok and e.cargo_pod) then
    rec.travel.stage = "outside"
    return false, "the pod did not take me: I'm standing beside the hub of " .. carrier.name
  end
  pod.cargo_pod_destination = destination
  rec.travel.stage = "pod"
  return true
end

-- Back into the hub (a trip that left it outside): a pod that parks there.
function M.enter_hub(rec, carrier)
  return M.leave_hub(rec, carrier, {type = defines.cargo_destination.station, station = carrier.hub})
end

-- The platform was deleted with the engineer on it (its body is gone too): a death by the ship, said as it is. It comes back where it left.
function M.lost(rec)
  local t = rec.travel
  if not t then return false end
  rec.travel = nil
  local dropped = rec.job
  rec.job, rec.crafting, rec.died_on = nil, false, t.from
  if dropped and dropped.describe and not dropped.auto and not dropped.quiet then
    util.emit(rec.id, "job_failed", {job = dropped.describe, reason = "The ship " .. tostring(t.name) .. " was lost with the engineer aboard: nothing it was doing is done."})
  end
  if rec.auto_by_surface and rec.auto_by_surface[t.from] then rec.auto, rec.auto_by_surface[t.from] = rec.auto_by_surface[t.from], nil end
  rec.auto_at = t.from
  util.emit(rec.id, "engineer_died", {cause = "its ship " .. tostring(t.name) .. " was deleted or destroyed with it aboard",
    note = "Everything it carried was lost with the platform (no corpse). It respawns on " .. tostring(t.from) .. " where it left from."})
  return true
end

-- `fly`: a temporary stop at `location` on the schedule of the ship the owner named as the engineer's, and the ship sent to it. Returns what it
-- changed (kept in `rec.travel.token`, or `rec.recall_token` before boarding): the record is found again by what it is, never by its index,
-- because the owner may edit the schedule meanwhile. The caller refuses a paused ship (it is told, not unpaused).
function M.send(p, location)
  local schedule = p.get_schedule()
  local records = schedule.get_records() or {}
  local at = schedule.current
  local index = #records + 1
  schedule.add_record{station = location, temporary = true, wait_conditions = {{type = "time", ticks = 3600}}, index = {schedule_index = index}}
  schedule.go_to_station(index)
  return {ship = p.index, station = location, current = at, current_station = records[at] and records[at].station}
end

-- Puts the schedule back: our temporary stop leaves (if the game hasn't already taken it off), the ship goes back to the stop it was heading to,
-- when that stop is still the same one; whatever else the owner changed stays.
function M.restore(force, token)
  if not token then return end
  for _, p in ipairs(M.platforms(force)) do
    if p.index == token.ship then
      local schedule = p.get_schedule()
      local records = schedule.get_records() or {}
      for i = #records, 1, -1 do
        if records[i].temporary and records[i].station == token.station then schedule.remove_record({schedule_index = i}) break end
      end
      records = schedule.get_records() or {}
      if token.current and records[token.current] and records[token.current].station == token.current_station then
        schedule.go_to_station(token.current)
      end
      return
    end
  end
end

-- Every couple of seconds (events_ticks): trips nobody is running a job for still end right (a stopped job in a pod), and a lost platform is noticed.
function M.sweep()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.travel then
      if rec.entity and rec.entity.valid then
        M.update(rec)
        -- (A trip that ended without finishing - stopped, failed - puts the ship's schedule back.)
        if rec.travel and rec.travel.token and not (rec.job and rec.job.kind == "travel") then
          M.restore(rec.entity.force, rec.travel.token)
          rec.travel.token = nil
        end
      else
        M.lost(rec)
      end
    elseif rec.entity and rec.entity.valid and not rec.entity.cargo_pod then
      if rec.recall_token and not (rec.job and rec.job.kind == "travel") then
        M.restore(rec.entity.force, rec.recall_token)
        rec.recall_token = nil
      end
      -- Any other change of surface (the owner's, a script's, a test's) also takes its build-order state along: coordinates of one planet mean nothing on another.
      local at = rec.entity.surface.name
      if rec.auto_at and rec.auto_at ~= at then M.switch_surface(rec, rec.auto_at, at) end
      rec.auto_at = at
    end
  end
end

-- A line of memory's index for the remembered ship.
memory.ship_text = function(rec, entry)
  -- (A dead engineer has no body to read its force from: its index says the name only until it is back.)
  if not (rec.entity and rec.entity.valid) then return entry.name end
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    if p.index == entry.index then return entry.name .. " (" .. M.where(p) .. ")" end
  end
  return entry.name .. " (gone)"
end

return M
