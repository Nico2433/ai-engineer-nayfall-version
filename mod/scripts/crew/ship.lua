-- Space travel of an engineer: the platforms of its
-- force (`list`, `find`, the one it remembers), the rocket silo that sends it up, `rec.travel` while it is in a cargo pod or on a platform,
-- what changes with the surface it stands on (`switch_surface`: its build-order state is kept per surface) and what happens when the
-- platform goes with it aboard (`lost`). The job that does the trip is `job/kind_travel.lua`.
local words = require("scripts.words.init")
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local memory = require("scripts.crew.memory")
local engineer = require("scripts.crew.engineer")
local body = require("scripts.crew.engineer_body")
local by_planet = require("scripts.crew.by_planet")
local names = require("scripts.core.names")
local chain = require("scripts.core.job_chain")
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

-- The one of `force` with that index, if M.platforms would list it (asked on every tick of a trip: no list made for it).
function M.platform(force, index)
  local p = force.platforms[index]
  if p and alive(p) and not p.hidden then return p end
end

-- Where a platform is, in words: the planet or location it orbits, or on its way.
local function whereabouts(p)
  local at, from, along = p.space_location, p.last_visited_space_location, p.space_connection
  return {at = at and at.name, along = along and along.name, from = from and from.name}
end

function M.where(p)
  local w = whereabouts(p)
  return words.say({code = "ship_where", at = w.at, along = w.along, from = w.from})
end

local function thruster_count(p) return p.surface.count_entities_filtered{type = "thruster", limit = 1} end

-- One platform as the model reads it: name, where, and whether a traveller can use it (a hub to land in, thrusters that move it).
function M.entry(p)
  local thrusters = thruster_count(p)
  return {name = p.name, where = M.where(p), thrusters = thrusters > 0 or nil, no_thrusters = thrusters == 0 and "cannot move" or nil}
end

function M.list(rec)
  local out = {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do out[#out + 1] = M.entry(p) end
  return out
end

-- "name (where)" for each platform, for the sentence that asks which ship.
-- The force's platforms as the facts of the list (words/crew_words.lua ship_list).
local function ship_rows(rec)
  local rows = {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    local row = whereabouts(p)
    row.name, row.no_thrusters = p.name, thruster_count(p) == 0 or nil
    rows[#rows + 1] = row
  end
  return rows
end

function M.list_text(rec) return words.say({code = "ship_list", ships = ship_rows(rec)}) end

local plain = names.plain

-- A platform of the engineer's force by its name (any case, "the ship X" too): exact, else the one name that contains it. nil, and why.
-- `exact_only`: only a name that is the whole name (a planet's name must beat "Vulcanus Runner").
function M.find(rec, name, exact_only)
  local key = plain(name):gsub("^ship%s+", "")
  local exact, partial = nil, {}
  for _, p in ipairs(M.platforms(rec.entity.force)) do
    local n = plain(p.name)
    if n == key then exact = p elseif n:find(key, 1, true) then partial[#partial + 1] = p end
  end
  if exact then return exact end
  if exact_only then return nil end
  if #partial == 1 then return partial[1] end
  if #partial > 1 then return nil, {code = "several_ships", name = tostring(name), ships = ship_rows(rec)}, true end
  return nil, {code = "no_ship", name = tostring(name), ships = ship_rows(rec)}, false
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
  local names = sorted.keys(game.planets)
  return table.concat(names, ", ")
end

local function silos(surface, force) return surface.find_entities_filtered{type = "rocket-silo", force = force} end

-- The rocket silo of the engineer's force on its surface that is ready to launch (nearest), and otherwise what each one lacks.
function M.silo(rec)
  local e = rec.entity
  local best, best_d, states = nil, nil, {}
  for _, s in ipairs(silos(e.surface, e.force)) do
    local state = status_name(s)
    -- (A rocket the owner has filled with cargo for a ship is theirs: it isn't used for a passenger.)
    local cargo = false
    local ok, inv = pcall(function() return s.get_inventory(defines.inventory.rocket_silo_rocket) end)
    if ok and inv and not inv.is_empty() then cargo = true end
    if s.prototype.launch_to_space_platforms == false then
      -- (A rocket that goes somewhere else by its mod's own rules: never launched by us.)
      states[#states + 1] = geometry.short_text(s.position) .. ": its rocket doesn't fly to ships"
    elseif cargo and state == "waiting_to_launch_rocket" then
      states[#states + 1] = geometry.short_text(s.position) .. ": its rocket is loaded with cargo"
    elseif state == "waiting_to_launch_rocket" then
      local d = util.distance(e.position, s.position)
      if not best_d or d < best_d then best, best_d = s, d end
    else
      states[#states + 1] = geometry.short_text(s.position) .. ": " .. state:gsub("_", " ")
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
    local up = false
    for _, s in ipairs(surface and silos(surface, e.force) or {}) do
      if s.prototype.launch_to_space_platforms ~= false then up = true break end
    end
    if not up then
      out[#out + 1] = "there is no rocket silo of yours on " .. to_planet.name .. ", so I can't come back up from there unless one is built"
    end
  end
  return out
end

---------------------------------------------------------------------------
-- rec.travel: from the launch until it stands on a planet again.
--   {ship = platform index, name, from = surface it left, at = the surface its build-order state belongs to, stage = "pod" | "aboard"}

-- What it has of the planet (its home, plans and fails, what it remembers of attacks, what it tried there) stays with the planet:
-- crew/by_planet.lua says what does.
function M.switch_surface(rec, from, to)
  rec.auto_at = to
  if from == to then return end
  by_planet.switch(rec, from, to)
  memory.changed_text(rec)
  -- (Its name above its head and its marker on the map are render objects of the body: they end when the body changes surface.)
  engineer.decorate(rec)
end

-- The surface the engineer is on, or was last, is deleted or cleared: its home and plans there with it. (Those of the other surfaces it
-- was on: core/kept.lua.)
function M.forget_surface(_, name)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if (rec.auto_at or e and e.valid and e.surface.name or rec.died_on) == name then by_planet.forget_here(rec) end
  end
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
  M.restore(t.token)
  rec.travel = nil
  return nil, "landed"
end

local RETRY = 30 -- ticks between two tries to leave the hub

-- A pod that lands hurts what stands where it comes down (a first test killed an engineer a second pod landed on): whether another pod is coming down
-- on that surface, or somebody of the force stands within LANDING_ROOM of the spot. It waits for them (it doesn't choose another place).
local LANDING_ROOM = 4 -- (what has landed steps aside before the job ends; see kind_travel)
function M.landing_blocked(surface, spot, rec)
  -- A pod coming down near the spot (the base's own deliveries elsewhere on the planet don't count), and another engineer's pod that has left
  -- its hub for about this spot and is still in the air.
  if surface.count_entities_filtered{position = spot, radius = 3 * LANDING_ROOM, type = "cargo-pod", limit = 1} > 0 then return true end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local t = other ~= rec and other.travel
    if t and t.stage == "pod" and t.landing == surface.name and t.landing_spot and util.distance(t.landing_spot, spot) <= 3 * LANDING_ROOM then return true end
  end
  for _, c in ipairs(surface.find_entities_filtered{position = spot, radius = LANDING_ROOM, type = "character"}) do
    if c ~= rec.entity then return true end
  end
  return false
end

-- Out of the hub in a pod to `destination` (a CargoDestination). A player in a hub leaves with LuaPlayer.land_on_planet; a character with no
-- player has no such action and the hub keeps it (`set_passenger` does nothing while it sits in the hub, and it doesn't walk out). BY SCRIPT,
-- in this one tick and never seen: the spot beside the hub is looked for first, a pod is made on a free hatch, the character crosses to another
-- surface and back to that spot, and is put in the pod, which then flies as the game's own. Returns true, or false and why. Any failure
-- destroys the pod it made (an empty one would hold a hatch); if it ended up beside the hub `update` says "outside" and `enter_hub` puts
-- it back in; the caller waits RETRY ticks before another try.
function M.leave_hub(rec, carrier, destination)
  local e, hub = rec.entity, carrier.hub
  local back = hub.surface.find_non_colliding_position("character", {x = hub.position.x + 4, y = hub.position.y + 4}, 10, 0.5)
  if not back then return false, {code = "no_room_by_hub", platform = carrier.name} end
  local pod = hub.create_cargo_pod()
  if not pod then return false, {code = "no_hatch", platform = carrier.name} end
  local function give_up(why)
    if pod.valid then pod.destroy() end
    return false, why
  end
  if e.hub then
    local other = game.surfaces.nauvis or game.surfaces[1]
    local away = other.find_non_colliding_position("character", e.force.get_spawn_position(other), 20, 1) or e.force.get_spawn_position(other)
    if not e.teleport(away, other) or e.surface ~= other then return give_up({code = "no_exit_hub", platform = carrier.name}) end
    -- (It is on the other surface now: it has to come back to the platform, beside the hub.)
    local back_ok = false
    for _ = 1, 3 do
      if e.teleport(back, hub.surface) and e.surface == hub.surface then back_ok = true break end
    end
    if not back_ok then
      M.release(rec)
      rec.travel = nil -- (it really stands on that surface now: it is not aboard, and the world says so)
      return give_up({code = "cannot_return", platform = carrier.name, surface = e.surface.name, at = {x = e.position.x, y = e.position.y}})
    end
  end
  local ok = pcall(function() pod.set_passenger(e) end)
  if not (ok and e.cargo_pod) then
    rec.travel.stage = "outside"
    return give_up({code = "pod_refused", platform = carrier.name})
  end
  pod.cargo_pod_destination = destination
  rec.travel.stage = "pod"
  return true
end
M.RETRY = RETRY

-- Back into the hub (a trip that left it outside): a pod that parks there.
function M.enter_hub(rec, carrier)
  return M.leave_hub(rec, carrier, {type = defines.cargo_destination.station, station = carrier.hub})
end

-- Whether a travel job is the engineer's, or set aside for a moment under another (evade, upkeep): its schedule stop is still wanted then.
function M.traveling(rec)
  return chain.find(rec, function(job) return job.kind == "travel" end) ~= nil
end

-- Every stop of the ship it asked for is put back (a trip ended, its body died or was removed).
function M.release(rec)
  if rec.travel and rec.travel.token then M.restore(rec.travel.token) rec.travel.token = nil end
  if rec.recall_token then M.restore(rec.recall_token) rec.recall_token = nil end
end

-- The engineer died on its way (the death handler): the trip is over, nothing of it is left on the ship, and the death is the death
-- (`died_on` stays where it died: a platform's is brought back to the planet it orbits by the respawn).
function M.died(rec)
  M.release(rec)
  rec.travel = nil
end

-- The platform was deleted with the engineer on it (its body vanished without dying): a death by the ship, said as it is. It comes back
-- where it left.
function M.lost(rec)
  local t = rec.travel
  if not t then return false end
  M.release(rec)
  rec.travel = nil
  local dropped = body.lost_job(rec)
  rec.died_on = t.from
  -- (What was kept for the planet it comes back to is there again; the ship's goes with the ship.)
  local at = rec.auto_at or t.at
  if at and at ~= t.from then
    by_planet.switch(rec, at, t.from)
    by_planet.forget(rec, at)
  end
  if dropped then
    util.emit(rec.id, "job_failed", {job = dropped.describe, reason = "The ship " .. tostring(t.name) .. " was lost with the engineer aboard: nothing it was doing is done."})
  end
  rec.auto_at = t.from
  util.emit(rec.id, "engineer_died", {cause = "its ship " .. tostring(t.name) .. " was deleted or destroyed with it aboard",
    note = "Everything it carried was lost with the platform (no corpse). It respawns on " .. tostring(t.from) .. " where it left from."})
  return true
end

-- The claim on `p`'s schedule that somebody still holds, or nil (claims of engineers that are gone or no longer hold a stop are dropped).
local function claim_of(p)
  local claim = (storage.ship_claims or {})[p.index]
  if not claim then return nil end
  for id in pairs(claim.holders) do
    local other = storage.engineers[id]
    if not (other and ((other.travel and other.travel.token) or other.recall_token)) then claim.holders[id] = nil end
  end
  if next(claim.holders) then return claim end
  storage.ship_claims[p.index] = nil
end

local function claimed_text(p, claim)
  local names = {}
  for id in pairs(claim.holders) do names[#names + 1] = (storage.engineers[id] or {}).name or tostring(id) end
  table.sort(names)
  return p.name .. " is already sent to " .. claim.station .. " for " .. table.concat(names, ", ") .. ": one place at a time. Wait for them, or ask your owner"
end

-- Why `p` won't get to `location` (a space location's name) as things stand, or nil; nil too when it is there.
-- `flyer`: the engineer that is to send it, so another's claim for another place counts (not its own: a new trip of its own
-- replaces the old one's stop). The one question of `travel`, before anything is done, and of its waits.
function M.stuck(p, location, flyer)
  local at = p.space_location
  if at and at.name == location then return nil end
  if thruster_count(p) == 0 then return p.name .. " is " .. M.where(p) .. " and can't move: it has no thrusters. Ask your owner to build some" end
  if p.paused then return p.name .. " is paused: I don't unpause a ship. Unpause it (or bring it to " .. location .. " yourself) and ask again" end
  local claim = flyer and claim_of(p)
  if claim and claim.station ~= location and (not claim.holders[flyer.id] or table_size(claim.holders) > 1) then
    return claimed_text(p, claim)
  end
end

-- Whether `p`'s schedule has a stop at `location` (it is heading there, or will): its own, or one an interrupt sends it to.
function M.heads_for(p, location)
  local schedule = p.get_schedule()
  local lists = {schedule.get_records() or {}}
  for _, interrupt in ipairs(schedule.get_interrupts()) do lists[#lists + 1] = interrupt.targets end
  for _, list in ipairs(lists) do
    for _, r in ipairs(list) do
      if r.station == location then return true end
    end
  end
  return false
end

-- `fly`: a temporary stop at `location` on the schedule of the ship the owner named as the engineer's, and the ship sent to it. Returns what it
-- changed (kept in `rec.travel.token`, or `rec.recall_token` before boarding). Our stop is known by its wait: 3600 ticks plus the engineer's id
-- (`recall`: ten minutes plus the id, the time to walk to the chests and the silo), so it is never mistaken for the owner's or another
-- engineer's stop at the same planet. One claim a ship (`storage.ship_claims`): a second engineer may ask for the same place and shares
-- it (the ship goes back to its own schedule when the last one is done), never for another place. The caller asks M.stuck first.
function M.send(p, location, rec, recall)
  storage.ship_claims = storage.ship_claims or {}
  local claim = claim_of(p)
  if claim and claim.station ~= location then util.fail(claimed_text(p, claim)) end
  local schedule = p.get_schedule()
  local records = schedule.get_records() or {}
  local at, at_station = schedule.current, records[schedule.current] and records[schedule.current].station
  -- (A second engineer sharing the stop returns the ship to what the OWNER had it heading to, not to the first one's stop.)
  if claim then at, at_station = claim.current, claim.current_station end
  local index = #records + 1
  local ticks = (recall and 36000 or 3600) + rec.id
  schedule.add_record{station = location, temporary = true, wait_conditions = {{type = "time", ticks = ticks}}, index = {schedule_index = index}}
  schedule.go_to_station(index)
  claim = claim or {station = location, holders = {}, current = at, current_station = at_station}
  claim.holders[rec.id] = true
  storage.ship_claims[p.index] = claim
  return {ship = p.index, force = p.force.name, station = location, ticks = ticks, who = rec.id, current = at, current_station = at_station}
end

-- Puts the schedule back: our stop leaves (if the game hasn't already taken it off), and the last one to leave sends the ship back to the stop it
-- was heading to, when that stop is still the same one and the owner hasn't paused the ship (a pause is never undone); whatever else the owner
-- changed stays.
function M.restore(token)
  if not token then return end
  local force = game.forces[token.force]
  if not force then return end
  for _, p in ipairs(M.platforms(force)) do
    if p.index == token.ship then
      local schedule = p.get_schedule()
      local records = schedule.get_records() or {}
      for i = #records, 1, -1 do
        local r = records[i]
        local w = r.wait_conditions and r.wait_conditions[1]
        if r.temporary and r.station == token.station and w and w.type == "time" and w.ticks == token.ticks then
          schedule.remove_record({schedule_index = i})
          break
        end
      end
      local claim = (storage.ship_claims or {})[p.index]
      if claim then
        claim.holders[token.who] = nil
        if next(claim.holders) == nil then storage.ship_claims[p.index] = nil claim = nil end
      end
      records = schedule.get_records() or {}
      if not claim and not p.paused and token.current and records[token.current] and records[token.current].station == token.current_station then
        schedule.go_to_station(token.current)
      end
      return
    end
  end
  -- (The ship is gone: its claim with it.)
  if storage.ship_claims then storage.ship_claims[token.ship] = nil end
end

-- Every couple of seconds (events_ticks): trips nobody is running a job for still end right (a stopped job in a pod), a schedule is put back,
-- and a lost platform is noticed.
function M.sweep()
  util.each_engineer("the ship sweep", function(rec)
    if rec.travel then
      if rec.entity and rec.entity.valid then
        M.update(rec)
        -- (A trip that ended without finishing - stopped, failed - puts the ship's schedule back; one only set aside for a moment does not.)
        if rec.travel and rec.travel.token and not M.traveling(rec) then
          M.restore(rec.travel.token)
          rec.travel.token = nil
        end
      else
        M.lost(rec)
      end
    elseif rec.entity and rec.entity.valid and not rec.entity.cargo_pod then
      if rec.recall_token and not M.traveling(rec) then
        M.restore(rec.recall_token)
        rec.recall_token = nil
      end
      -- Any other change of surface (the owner's, a script's, a test's) also takes its build-order state along: coordinates of one planet mean nothing on another.
      local at = rec.entity.surface.name
      if rec.auto_at and rec.auto_at ~= at then M.switch_surface(rec, rec.auto_at, at) end
      rec.auto_at = at
    end
  end)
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
