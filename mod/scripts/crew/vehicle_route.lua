-- How a car or tank is taken along a path: the request for one made for its own collision box, the steering from `riding_state`,
-- the stuck checks (back up and ask again). One code for the engineer in the seat and for the vehicle sent by remote with nobody in it
-- (the engine moves an empty car by `riding_state` as well: tested, `CASE=remote-engine`). A part of vehicle.lua.
local guard = require("scripts.core.guard")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local threat = require("scripts.knowledge.threat")
local compat = require("scripts.compat.loader")
local built = require("scripts.core.built")
local chain = require("scripts.core.job_chain")
local locate = require("scripts.core.where")
local M = {}

M.ARRIVE = 4             -- a vehicle this close to the target has arrived
local WAYPOINT = 5       -- a car takes the next waypoint at this distance
local STUCK_EVERY = 60   -- ticks between progress checks
local REVERSE_TICKS = 90
local MAX_REPATHS = 4
local TURN = 3             -- tiles: the turning circle a vehicle must be slow enough for when it isn't pointing where it goes
local GOAL_NEAR = 10 -- tiles round a blocked goal searched for a free spot
local MARGIN = 0.8       -- tiles kept clear round the vehicle's box on the route (dropped when no route has it)

-- A vehicle left going is stopped: a spidertron forgets where it was walking to, a car or tank brakes.
function M.stop(v)
  if not v.valid then return end
  if v.type == "spider-vehicle" then v.autopilot_destination = nil else M.brake(v) end
end

-- Who sits in it. Some mods drive their vehicles with a character of their own: no player behind it, none of our engineers, and
-- hidden or not selectable by its prototype. That is nobody: the seat is taken over and the character kept aside as passenger.
-- Anyone else is somebody (an offline player's character too).
local function autopilot(x)
  if not x or x.object_name == "LuaPlayer" or x.type ~= "character" or x.player then return false end
  if not (x.prototype.hidden or not x.prototype.selectable_in_game) then return false end
  for _, id in ipairs(util.engineer_order()) do
    if storage.engineers[id].entity == x then return false end
  end
  return true
end
-- The one in `v` who counts, or nil: the driver, or whoever rides beside an autopilot.
function M.occupant(v)
  local driver = v.get_driver()
  if not autopilot(driver) then return driver end
  local passenger = v.get_passenger()
  if passenger and not autopilot(passenger) then return passenger end
end

-- Somebody who counts and sits in `v` beside `me`, or nil.
function M.companion(v, me)
  for _, x in pairs({v.get_driver(), v.get_passenger()}) do
    if x ~= me and not autopilot(x) then return x end
  end
end

-- The vehicle's name as the player knows it: a mod's hidden stand-in for one answers to the plain one.
function M.name(v)
  local p = v.prototype
  local plain = p.hidden and p.factoriopedia_alternative
  if plain then return plain.name end
  -- (A variant a mod makes per gun, "<vehicle>-<gun>", is said as the vehicle it is.)
  for _, gun in pairs(gunproto.guns(p) or {}) do
    local base = v.name:sub(-#gun.name - 1) == "-" .. gun.name and v.name:sub(1, -#gun.name - 2)
    if base and prototypes.entity[base] then return base end
  end
  return v.name
end
function M.is_kind(v, name) return v.name == name or M.name(v) == name end

function M.who(x)
  if x.object_name == "LuaPlayer" then return x.name end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity == x then return rec.name or "another engineer" end
  end
  local player = x.player or x.associated_player
  return player and player.name or ("a " .. x.name)
end

local function uses(job, v)
  -- (A clear job's chosen vehicle is in its plan until it gives it up.)
  if job and (job.members or job.fleet) then
    for _, m in ipairs(job.members or job.fleet) do
      if m.vehicle == v and not m.ended then return true end
    end
  end
  return job ~= nil and (job.vehicle == v or (type(job.plan) == "table" and job.plan.vehicle == v and not job.abandoned)
    or uses(job.current, v))
end
local function taken_by(v, name)
  return "the " .. M.name(v) .. " at " .. serpent.line(util.pos(v.position)) .. " is taken: " .. name
end
-- Why `v` isn't engineer `rec`'s to get into because somebody sits there, or nil.
function M.seated(rec, v)
  local who = M.occupant(v)
  if who and who ~= rec.entity then return taken_by(v, M.who(who) .. " sits in it") end
end
-- The same, or another engineer's job (or one it set aside or has queued behind) calling, sending, walking to or driving it.
function M.taken(rec, v)
  local why = M.seated(rec, v)
  if why then return why end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and chain.find(other, function(job) return uses(job, v) end) then return taken_by(v, (other.name or "another engineer") .. " is on it") end
  end
end
function M.free_for(rec, v) return M.taken(rec, v) == nil end

-- The force's vehicles on this surface by unit number, within `radius` of the engineer (nil: all of them): THE list of them.
function M.vehicles(e, radius)
  local out = e.surface.find_entities_filtered{position = radius and e.position, radius = radius, force = e.force, type = containers.VEHICLE_TYPES}
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end

-- Puts the engineer in the driver's seat; an autopilot there moves to the passenger's (storage.pilots) until M.restore. Returns the
-- vehicle as it is now (a mod may swap the entity) and whether the engineer sits at the wheel.
function M.seat(rec, v)
  v = compat.boarding(v)
  local e = rec.entity
  local before = v.get_driver()
  if before == e then return v, true end
  if M.occupant(v) then return v, false end
  local gunner = v.driver_is_gunner
  v.set_driver(e)
  if v.get_driver() ~= e then return v, false end
  if before then
    v.set_passenger(before)
    if v.get_passenger() ~= before then -- (no seat to keep it in: it stays where it was)
      v.set_driver(before)
      return v, false
    end
    storage.pilots = storage.pilots or {}
    storage.pilots[#storage.pilots + 1] = {vehicle = v, pilot = before, rider = e, gunner = gunner}
    v.driver_is_gunner = true -- (else whoever sits beside the driver works the guns: the engineer's never fired)
  end
  return v, true
end

-- Every tick: once the engineer is out of the seat (got out, died, thrown out, the vehicle gone), the autopilot kept aside takes it
-- again. It is never left standing on the ground: one with no vehicle to go back to is removed.
function M.restore()
  local list = storage.pilots
  if not list then return end
  for i = #list, 1, -1 do
    local r = list[i]
    local v, p, e = r.vehicle, r.pilot, r.rider
    if not (v.valid and e.valid and p.valid and v.get_driver() == e) then
      table.remove(list, i)
      if v.valid then v.driver_is_gunner = r.gunner end
      if p.valid then
        if v.valid then
          if p.vehicle == v then
            if not v.get_driver() then v.set_passenger(nil) v.set_driver(p) end
          elseif not p.vehicle then
            if not v.get_driver() then v.set_driver(p) elseif not v.get_passenger() then v.set_passenger(p) end
            if not p.vehicle then p.destroy() end
          end
        elseif not p.vehicle then
          p.destroy()
        end
      end
    end
  end
end

-- A mod swapped a vehicle for another entity (AAI's `on_entity_replaced`, called on every interface that has it): what we remember and
-- do with the old one goes on with the new one.
local function swap(t, old, new, seen)
  seen[t] = true
  for k, x in pairs(t) do
    if type(x) == "table" then
      if not seen[x] then swap(x, old, new, seen) end
    elseif x == old then
      t[k] = new
    end
  end
end
guard.interface("ai-engineer-vehicles", {on_entity_replaced = function(data)
  local old, new = data.old_entity, data.new_entity
  if not (old and old.valid and new and new.valid) or not containers.is_vehicle(new.type) then return end
  local seen = {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.built and rec.built[old.unit_number] then
      built.remove(rec, old.unit_number)
      built.add(rec, new)
      rec.own_view = nil
    end
    -- (Its buildings, thousands and each about five times, needn't be walked.)
    for _, key in ipairs({"built", "built_index", "built_info", "own_view"}) do
      if rec[key] then seen[rec[key]] = true end
    end
  end
  swap(storage.engineers, old, new, seen)
  if storage.pilots then swap(storage.pilots, old, new, seen) end
  for _, r in ipairs(storage.pilots or {}) do
    if r.vehicle == new then new.driver_is_gunner = true end
  end
  script.register_on_object_destroyed(new)
end})

-- A car or tank stopped by braking (an empty one keeps the last `riding_state` it was given, so it must be told).
function M.brake(v)
  if v.valid and v.type == "car" then
    v.riding_state = {acceleration = defines.riding.acceleration.braking, direction = defines.riding.direction.straight}
  end
end

-- Brakes until the car stands, then lets go of the pedal; true once it does.
function M.stopped(v)
  if v.type ~= "car" then return true end
  if math.abs(v.speed) > 0.01 then
    M.brake(v)
    return false
  end
  v.riding_state = {acceleration = defines.riding.acceleration.nothing, direction = defines.riding.direction.straight}
  return true
end

local function request_path(rec, job, v, target)
  local walk = job.current.walk
  walk.path, walk.index, walk.no_path = nil, 1, nil
  local proto = v.prototype
  -- (A margin round the box keeps the route off the walls of its own buildings; with none possible the plain box is tried. What the
  -- vehicle drives over, like a transport belt, isn't an obstacle to the pathfinder at all: it reads the collision masks.)
  local box = proto.collision_box
  local m = walk.no_margin and 0 or MARGIN
  -- Inside a base (several of its own buildings round the vehicle) the route keeps a wide berth first, then the usual margin.
  if not walk.no_margin and not walk.wide_off then
    local near = 0
    for _, ent in ipairs(v.surface.find_entities_filtered{position = v.position, radius = 14, force = v.force}) do
      if ent ~= v and not (ent.type == "character" and ent.vehicle == v) and ent.is_entity_with_health and threat.collides(proto, ent.prototype) then near = near + 1 end
    end
    if near >= 3 then m = MARGIN * 3; walk.wide = true end
  end
  local padded = geometry.grow(box, m)
  walk.request = rec.entity.surface.request_path{bounding_box = padded, collision_mask = proto.collision_mask,
    start = v.position, goal = target, force = rec.entity.force, radius = M.ARRIVE - 0.5, entity_to_ignore = v,
    can_open_gates = true, pathfind_flags = {cache = false}}
  storage.path_requests[walk.request] = rec
end

-- One tick of steering toward the next waypoint (a car or tank).
local function steer(v, job, walk, rec, target)
  local pos = v.position
  -- Slows near what it would hit: own things whose collision layers meet the vehicle's, read from the prototypes every 10 ticks.
  if game.tick % 10 == 0 then
    local nearest
    for _, ent in ipairs(v.surface.find_entities_filtered{position = pos, radius = 8, force = v.force}) do
      if ent ~= v and ent.valid and not (ent.type == "character" and ent.vehicle == v) and ent.is_entity_with_health and threat.collides(v.prototype, ent.prototype) then
        local d = util.distance(pos, ent.position)
        if not nearest or d < nearest then nearest = d end
      end
    end
    job.obstacle = nearest
  end
  local wp = walk.path[walk.index]
  while wp and util.distance(pos, wp.position) < WAYPOINT do
    walk.index = walk.index + 1
    wp = walk.path[walk.index]
  end
  local aim = wp and wp.position or target
  local heading = (math.atan2(aim.x - pos.x, -(aim.y - pos.y)) / (2 * math.pi)) % 1
  local diff = ((heading - v.orientation + 0.5) % 1) - 0.5
  local direction = defines.riding.direction.straight
  if diff > 0.015 then direction = defines.riding.direction.right elseif diff < -0.015 then direction = defines.riding.direction.left end
  local acceleration = defines.riding.acceleration.accelerating
  local speed = math.abs(v.speed)
  -- (Too fast to turn onto the way it wants: a tank with a waypoint behind it circled it at full speed for ever, its turning circle
  -- being wider than the distance at which a waypoint counts. So it only goes as fast as it can still turn a circle of TURN tiles.)
  local too_fast = math.abs(diff) > 0.05 and speed > math.max(TURN * 2 * math.pi * (v.prototype.rotation_speed or 0.01), 0.05)
  if too_fast or (util.distance(pos, target) < 16 and speed > 0.12) or (math.abs(diff) > 0.3 and speed > 0.1)
    or (job.obstacle and job.obstacle < 14 and speed > 0.03 + 0.009 * job.obstacle) then
    acceleration = defines.riding.acceleration.braking
  end
  job.last_direction = direction
  v.riding_state = {acceleration = acceleration, direction = direction}
end

-- One tick of taking the car or tank `v` toward `target` along a path for its own size, its walk kept in `job.current.walk` (where the
-- pathfinder's answer is delivered: jobs_walking.path_finished). Fails when there is no path or it can't get on; nil while it goes.
function M.follow(rec, job, v, target)
  if not (job.current and job.current.walk) then job.current = {walk = {target = target, radius = M.ARRIVE, strict = true}} end
  local walk = job.current.walk
  if walk.no_path and walk.wide and not walk.wide_off then
    walk.wide_off, walk.wide, walk.no_path = true, nil, nil
    request_path(rec, job, v, target)
    return nil
  end
  if walk.no_path and not walk.no_margin then
    walk.no_margin, walk.no_path = true, nil
    job.margin_dropped = true
    request_path(rec, job, v, target)
    return nil
  end
  -- (Something stands on the goal, or it is water: the nearest spot the vehicle fits, within GOAL_NEAR, becomes the goal. Over 8
  -- trips each by car and tank, the three with a blocked goal failed without it and arrived with it; the other ticks didn't change.
  -- Straight-path preference and slowing before curves, measured the same way, were no better and slower: left out.)
  -- (A named place keeps its point: no other goal is picked, the ground round it will do. Not on the call to the engineer.)
  local named = job.named and job.stage ~= "call"
  if walk.no_path and not (job.goal_moved or named) then
    local spot = v.surface.find_non_colliding_position(v.name, target, GOAL_NEAR, 0.5)
    if spot then
      job.goal_moved = "the target can't be stood on: went to the nearest free spot, " .. serpent.line(util.pos(spot))
      target.x, target.y = spot.x, spot.y
      walk.no_path, walk.no_margin, walk.wide_off = nil, nil, nil
      request_path(rec, job, v, target)
      return nil
    end
  end
  if walk.no_path and named then
    job.point = job.point or {x = target.x, y = target.y}
    local spot, tried = locate.beside(v.surface, v.name, job.point, v.position, job.tried or 0)
    if spot then
      job.tried, walk.no_path = tried, nil
      target.x, target.y = spot.x, spot.y
      request_path(rec, job, v, target)
      return nil
    end
  end
  if walk.no_path then util.fail("No path for the " .. M.name(v) .. " to " .. serpent.line(util.pos(job.point or target)) .. " (water, cliffs or trees in the way)") end
  if not walk.path then
    M.brake(v)
    if not walk.request and game.tick >= (walk.retry_at or 0) then request_path(rec, job, v, target) end
    return nil
  end
  if job.reverse_until and game.tick < job.reverse_until then
    local opposite = job.last_direction == defines.riding.direction.left and defines.riding.direction.right or defines.riding.direction.left
    v.riding_state = {acceleration = defines.riding.acceleration.reversing, direction = opposite}
    return nil
  end
  job.reverse_until = nil
  steer(v, job, walk, rec, target)
  walk.checked = walk.checked or game.tick
  if game.tick - walk.checked >= STUCK_EVERY then
    walk.checked = game.tick
    if walk.last and util.distance(walk.last, v.position) < 0.5 then
      walk.stuck = (walk.stuck or 0) + 1
    else
      walk.stuck = 0
    end
    walk.last = {x = v.position.x, y = v.position.y}
    if walk.stuck >= 2 then
      walk.stuck, walk.repaths = 0, (walk.repaths or 0) + 1
      if walk.repaths > MAX_REPATHS then util.fail("Stuck: the " .. M.name(v) .. " can't get on toward " .. serpent.line(util.pos(target))) end
      job.reverse_until = game.tick + REVERSE_TICKS
      walk.path = nil
    end
  end
  return nil
end

return M
