-- How a car or tank is taken along a path: the request for one made for its own collision box, the steering from `riding_state`,
-- the stuck checks (back up and ask again). One code for the engineer in the seat and for the vehicle sent by remote with nobody in it
-- (the engine moves an empty car by `riding_state` as well: tested, `CASE=remote-engine`). A part of vehicle.lua.
local util = require("scripts.core.util")
local threat = require("scripts.combat.threat")
local M = {}

M.ARRIVE = 4             -- a vehicle this close to the target has arrived
local WAYPOINT = 5       -- a car takes the next waypoint at this distance
local STUCK_EVERY = 60   -- ticks between progress checks
local REVERSE_TICKS = 90
local MAX_REPATHS = 4
local TURN = 3             -- tiles: the turning circle a vehicle must be slow enough for when it isn't pointing where it goes
local MARGIN = 0.8       -- tiles kept clear round the vehicle's box on the route (dropped when no route has it)

-- A vehicle left going is stopped: a spidertron forgets where it was walking to, a car or tank brakes.
function M.stop(v)
  if not v.valid then return end
  if v.type == "spider-vehicle" then v.autopilot_destination = nil else M.brake(v) end
end

-- Whether `v` is free for engineer `rec`: nobody but its own character in it, and no other engineer's job (nor one it set aside or
-- has queued behind) calling, sending, walking to or driving it.
local function uses(job, v)
  -- (A clear job's chosen vehicle is in its plan until it gives it up; an upkeep job keeps the one it cut into in aside_upkeep.)
  return job ~= nil and (job.vehicle == v or (type(job.plan) == "table" and job.plan.vehicle == v and not job.abandoned)
    or uses(job.current, v) or uses(job.aside, v) or uses(job.aside_upkeep, v) or uses(job.then_job, v))
end
function M.free_for(rec, v)
  local driver = v.get_driver()
  if driver and driver ~= rec.entity then return false end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and uses(other.job, v) then return false end
  end
  return true
end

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
      if ent ~= v and ent ~= v.get_driver() and ent.is_entity_with_health and threat.collides(proto, ent.prototype) then near = near + 1 end
    end
    if near >= 3 then m = MARGIN * 3; walk.wide = true end
  end
  local padded = {left_top = {x = box.left_top.x - m, y = box.left_top.y - m}, right_bottom = {x = box.right_bottom.x + m, y = box.right_bottom.y + m}}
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
      if ent ~= v and ent ~= v.get_driver() and ent.valid and ent.is_entity_with_health and threat.collides(v.prototype, ent.prototype) then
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
  if walk.no_path then util.fail("No path for the " .. v.name .. " to " .. serpent.line(util.pos(target)) .. " (water, cliffs or trees in the way)") end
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
      if walk.repaths > MAX_REPATHS then util.fail("Stuck: the " .. v.name .. " can't get on toward " .. serpent.line(util.pos(target))) end
      job.reverse_until = game.tick + REVERSE_TICKS
      walk.path = nil
    end
  end
  return nil
end

return M
