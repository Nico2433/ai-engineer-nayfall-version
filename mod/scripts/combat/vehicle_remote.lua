-- The remote's drive: a vehicle nobody sits in is sent to a point, what a player does from the map. Which vehicles: those whose prototype
-- says `allow_remote_driving` (util.remote_driving; the engine doesn't expose it at runtime). A spidertron walks by its
-- `autopilot_destination`; a car or tank is steered by `riding_state` along a path for its own box (vehicle_route.lua: the very same
-- path-following, braking near own buildings and stuck checks as from the seat; an empty car moves like a driven one, tested).
-- What the engine does NOT allow (tested, `CASE=remote-engine`): `shooting_state` of a car or tank with nobody in it fails ("Entity is
-- not character") and its guns don't fire by themselves, so nothing is attacked by remote; trains stay out.
-- A part of vehicle.lua.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local danger = require("scripts.combat.danger")
local route = require("scripts.combat.vehicle_route")
local compat = require("scripts.compat.loader")
local M = {}

local EVERY, STUCK = 120, 5      -- a spidertron's progress is looked at every 120 ticks; this many looks without moving is stuck
local AHEAD = 100            -- tiles of the way looked at for enemies while it goes
local DANGER_EVERY = 600         -- ticks between looks at what stands on the rest of the way

-- What a player has for a spidertron without a recipe: the remote (a shortcut that gives it, once its technology is researched). The
-- technology that still locks it for this force, or nil when it is free to have.
local function remote_locked(force)
  local ok, shortcuts = pcall(function() return prototypes.shortcut end)
  if not (ok and shortcuts) then return nil end
  local names = sorted.keys(shortcuts)
  for _, name in ipairs(names) do
    local sc = shortcuts[name]
    local oki, item = pcall(function() return sc.item_to_spawn end)
    local iname = oki and item and (type(item) == "string" and item or item.name) or nil
    local proto = iname and prototypes.item[iname]
    if proto and proto.type == "spidertron-remote" then
      local okt, tech = pcall(function() return sc.technology_to_unlock end)
      local tname = okt and tech and (type(tech) == "string" and tech or tech.name) or nil
      -- (The runtime doesn't tell `unavailable_until_unlocked`: a remote's shortcut that names a technology waits for it, as the base one does.)
      if tname and force.technologies[tname] and not force.technologies[tname].researched then return tname end
      return nil
    end
  end
  return nil
end

local function burning(v)
  local ok, left = pcall(function() return v.burner and v.burner.remaining_burning_fuel end)
  return ok and (left or 0) > 0
end

-- Why `v` can't be sent by remote now, or nil. The second result is true when the engineer could still get in and drive it itself:
-- the vehicle has no remote driving or no fuel (it fuels it from what it carries). Someone inside, another force or another surface
-- are no one's to fix by getting in.
function M.refusal(rec, v)
  local e = rec.entity
  if v.force.index ~= e.force.index then return "it isn't one of yours (it is the " .. v.force.name .. " force's)", false end
  if v.surface ~= e.surface then return "it is on " .. v.surface.name .. " and you are on " .. e.surface.name, false end
  local who = route.occupant(v)
  if who then
    return (who == e and "I am" or (route.who(who) .. " sits")) .. " in it: a remote only moves an empty one", false
  end
  local busy = route.taken(rec, v)
  if busy then return busy, false end
  if not util.remote_driving(v) then
    return "a player can't drive it from the map (its prototype doesn't allow remote driving): call drive without remote and I get in", true
  end
  local fuel = v.get_fuel_inventory()
  if fuel and fuel.is_empty() and not burning(v) then
    return "it has no fuel and nobody is there to put any in", true
  end
  return nil
end

-- The job's fields for sending `v` to `target`; fails, saying why, when it can't be sent (a refusal above, the remote's technology
-- still missing for a spidertron, enemies' reach somewhere on the way).
function M.start(rec, v, target)
  local why = M.refusal(rec, v)
  if why then util.fail("The " .. route.name(v) .. " at " .. serpent.line(util.pos(v.position)) .. " can't be sent by remote: " .. why) end
  if v.type == "spider-vehicle" then
    local locked = remote_locked(rec.entity.force)
    if locked then util.fail("A player has the spidertron remote free once " .. locked .. " is researched; it isn't, so no remote exists to call the " .. route.name(v) .. " with") end
  end
  local a = danger.assess_route(v.surface, v.position, target, v.force)
  if a.level == "deadly" then
    util.fail("Not sending the " .. route.name(v) .. " by remote: the way to " .. serpent.line(util.pos(target)) .. " is too dangerous (" ..
      danger.describe(a) .. (a.at and (" near " .. serpent.line(a.at)) or "") .. ") and nobody is in it to fight or flee")
  end
  v = compat.boarding(v)
  return {target = target, vehicle = v, remote = true, leave = false, stage = "remote",
    describe = "calling the " .. route.name(v) .. " to " .. serpent.line({target.x, target.y}) .. " by remote (nobody in it)"}
end

-- Stops the vehicle a remote job left going (the job ended: done, failed, stopped or replaced). A car keeps its last `riding_state`.
function M.release(job)
  local v = job.vehicle
  if not (v and v.valid and (job.remote or job.stage == "call")) then return end
  route.stop(v)
end

-- The point on the straight way from `from` to `to` at most AHEAD tiles on.
function M.ahead(from, to)
  local d = util.distance(from, to)
  if d <= AHEAD then return to end
  return {x = from.x + (to.x - from.x) * AHEAD / d, y = from.y + (to.y - from.y) * AHEAD / d}
end

-- One tick of the remote's trip to `target` (the job's own, or the engineer's place while the vehicle is called to it): nil while it
-- goes, the result when it has arrived, a failure - truthfully - when someone sits in it, it has no fuel left, enemies stand on the
-- way, it can't get on (water, cliffs: no progress for a spidertron's five looks, a car's own stuck checks) or it is gone.
function M.tick(rec, job, v, target)
  target = target or job.target
  local e = rec.entity
  local who = route.occupant(v)
  if who and who ~= e then
    M.release(job)
    util.fail("Someone (" .. route.who(who) .. ") got into the " .. route.name(v) .. ": it stopped at " .. serpent.line(util.pos(v.position)))
  end
  local d = util.distance(v.position, target)
  if d <= route.ARRIVE then
    if v.type == "spider-vehicle" then
      v.autopilot_destination = nil
    elseif not route.stopped(v) then
      return nil
    end
    return {arrived = true, vehicle = route.name(v), position = util.pos(v.position), by = "remote (nobody in it" .. (v.type == "spider-vehicle" and ", no remote item needed" or "") .. ")"}
  end
  local fuel = v.get_fuel_inventory()
  if fuel and fuel.is_empty() and not burning(v) then
    M.release(job)
    util.fail("The " .. route.name(v) .. " ran out of fuel at " .. serpent.line(util.pos(v.position)) .. ", " .. math.floor(d) .. " tiles from " .. serpent.line(util.pos(target)))
  end
  job.looked = job.looked or game.tick
  if game.tick - job.looked >= DANGER_EVERY then
    job.looked = game.tick
    -- (Only the next AHEAD tiles: the whole way was judged at the start; what is far off is judged when it comes near.)
    local a = danger.assess_route(v.surface, v.position, M.ahead(v.position, target), v.force)
    if a.level == "deadly" then
      M.release(job)
      util.fail("The " .. route.name(v) .. " stopped at " .. serpent.line(util.pos(v.position)) .. ": the rest of the way is too dangerous (" .. danger.describe(a) .. ")")
    end
  end
  if v.type ~= "spider-vehicle" then
    local ok, err = pcall(route.follow, rec, job, v, target)
    if not ok then
      M.release(job)
      error(err, 0)
    end
    return nil
  end
  if not v.autopilot_destination then v.autopilot_destination = target end
  if game.tick - (job.checked or game.tick) >= EVERY then
    job.checked = game.tick
    if job.last and util.distance(job.last, v.position) < 1 then job.stuck = (job.stuck or 0) + 1 else job.stuck = 0 end
    job.last = {x = v.position.x, y = v.position.y}
    if job.stuck >= STUCK then
      v.autopilot_destination = nil
      util.fail("The " .. route.name(v) .. " is stuck at " .. serpent.line(util.pos(v.position)) .. ", " .. math.floor(d) .. " tiles from " .. serpent.line(util.pos(target)) ..
        " (water, cliffs or something in the way): it didn't get on for " .. math.floor(STUCK * EVERY / 60) .. " seconds")
    end
  end
  job.checked = job.checked or game.tick
  return nil
end

-- The state of a trip that starts again toward another point (the call that brings a vehicle to the engineer, then the ride).
function M.reset(job)
  job.current, job.checked, job.stuck, job.last, job.looked, job.obstacle, job.reverse_until = nil, nil, nil, nil, nil, nil, nil
end

return M
