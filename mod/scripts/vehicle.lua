-- The `drive` tool: the engineer gets into a car, tank or spidertron of its force and takes it to a point.
--
-- What the game allows (Factorio 2.1 runtime API): `LuaEntity.set_driver` puts any character (a player-less one too) in a vehicle;
-- a car or tank is steered by script through `riding_state` (acceleration and direction, set every tick here from a path the
-- pathfinder gave for the vehicle's own collision box); a spidertron walks by itself with `autopilot_destination` and needs no path.
-- Trains are not covered. Fuel and ammo are put in by hand from what the engineer carries.
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local jobs = require("scripts.jobs")
local danger = require("scripts.danger")
local threat = require("scripts.threat")
local M = {}

local SEARCH = 80            -- tiles around the engineer where it looks for a vehicle
local ARRIVE = 4             -- a vehicle this close to the target has arrived
local WAYPOINT = 5           -- a car takes the next waypoint at this distance
local STUCK_EVERY = 60       -- ticks between progress checks
local REVERSE_TICKS = 90
local MAX_REPATHS = 4
local MARGIN = 0.8          -- tiles kept clear round the vehicle's box on the route (dropped when no route has it)
local FUEL_FILL = 20
local AMMO_FILL = 20
local KINDS = {"car", "spider-vehicle"}
local FUELS = {"coal", "solid-fuel", "rocket-fuel", "wood"}

local function refuse_danger(rec, target)
  local surface = rec.entity.surface
  local base = util.base_near(util.enemy_bases(surface, target, util.NEST_CLEARANCE), target)
  if base then
    util.fail(serpent.line(util.pos(target)) .. " is " .. math.floor(util.distance(base.position, target)) .. " tiles from an enemy " ..
      base.name .. "; its defenders would destroy the vehicle. Pick a spot at least " .. util.NEST_CLEARANCE .. " tiles from it")
  end
  local a = danger.assess(surface, target)
  if a.level == "deadly" then util.fail(serpent.line(util.pos(target)) .. " is too dangerous (" .. danger.describe(a) .. ")") end
end

-- The vehicles the engineer could take: its own seat first, then the nearest free ones of its force.
local function candidates(e, name)
  local out = {}
  for _, v in ipairs(e.surface.find_entities_filtered{position = e.position, radius = SEARCH, force = e.force, type = KINDS}) do
    local driver = v.get_driver()
    if (not name or v.name == name) and (not driver or driver == e) then out[#out + 1] = v end
  end
  table.sort(out, function(a, b)
    local da, db = util.distance(a.position, e.position), util.distance(b.position, e.position)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  return out
end

-- Fuel from the pack into an empty burner vehicle; ammo into its gun slots. Returns what was put in, for the result.
local function supply(e, v)
  local put = {}
  local fuel = v.get_fuel_inventory()
  if fuel then
    for _, name in ipairs(FUELS) do
      if prototypes.item[name] and fuel.is_empty() and fuel.can_insert{name = name, count = 1} and e.get_item_count(name) > 0 then
        local n = util.move_items(e.get_main_inventory(), fuel, name, nil, FUEL_FILL)
        if n > 0 then put[#put + 1] = "fuel " .. name .. " x" .. n end
      end
    end
  end
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  if inv and inv.is_empty() then
    local best
    for _, s in ipairs(e.get_main_inventory().get_contents()) do
      local p = prototypes.item[s.name]
      if p.type == "ammo" and inv.can_insert{name = s.name, count = 1} and (not best or s.name < best) then best = s.name end
    end
    if best then
      local n = util.move_items(e.get_main_inventory(), inv, best, nil, AMMO_FILL)
      if n > 0 then put[#put + 1] = "ammo " .. best .. " x" .. n end
    end
  end
  return put
end

local function brake(v)
  if v.valid and v.type == "car" then
    v.riding_state = {acceleration = defines.riding.acceleration.braking, direction = defines.riding.direction.straight}
  end
end

local function request_path(rec, job, v)
  local walk = job.current.walk
  walk.path, walk.index, walk.no_path = nil, 1, nil
  local proto = v.prototype
  -- (A margin round the box keeps the route off the walls of its own buildings; with none possible the plain box is tried. What the
  -- vehicle drives over, like a transport belt, isn't an obstacle to the pathfinder at all: it reads the collision masks.)
  local box = proto.collision_box
  local m = walk.no_margin and 0 or MARGIN
  local padded = {left_top = {x = box.left_top.x - m, y = box.left_top.y - m}, right_bottom = {x = box.right_bottom.x + m, y = box.right_bottom.y + m}}
  walk.request = rec.entity.surface.request_path{bounding_box = padded, collision_mask = proto.collision_mask,
    start = v.position, goal = job.target, force = rec.entity.force, radius = ARRIVE - 0.5, entity_to_ignore = v,
    can_open_gates = true, pathfind_flags = {cache = false}}
  storage.path_requests[walk.request] = rec
end

-- One tick of steering toward the next waypoint (a car or tank).
local function steer(v, job, walk, rec)
  local pos = v.position
  -- Slows near what it would hit: own things whose collision layers meet the vehicle's, read from the prototypes every 10 ticks.
  if game.tick % 10 == 0 then
    local nearest
    for _, ent in ipairs(v.surface.find_entities_filtered{position = pos, radius = 8, force = v.force}) do
      if ent ~= v and ent ~= rec.entity and ent.valid and ent.is_entity_with_health and threat.collides(v.prototype, ent.prototype) then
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
  local aim = wp and wp.position or job.target
  local heading = (math.atan2(aim.x - pos.x, -(aim.y - pos.y)) / (2 * math.pi)) % 1
  local diff = ((heading - v.orientation + 0.5) % 1) - 0.5
  local direction = defines.riding.direction.straight
  if diff > 0.015 then direction = defines.riding.direction.right elseif diff < -0.015 then direction = defines.riding.direction.left end
  local acceleration = defines.riding.acceleration.accelerating
  local speed = math.abs(v.speed)
  if (util.distance(pos, job.target) < 16 and speed > 0.12) or (math.abs(diff) > 0.3 and speed > 0.1)
    or (job.obstacle and job.obstacle < 7 and speed > 0.09) then
    acceleration = defines.riding.acceleration.braking
  end
  job.last_direction = direction
  v.riding_state = {acceleration = acceleration, direction = direction}
end

local function leave(rec, v)
  if v and v.valid and v.get_driver() == rec.entity then v.set_driver(nil) end
  engineer.halt(rec)
end

jobs.kinds.drive = {
  start = function(rec, args)
    local e = rec.entity
    local target = {x = args.x, y = args.y}
    refuse_danger(rec, target)
    local v = e.vehicle
    if not (v and v.valid) then
      local list = candidates(e, args.vehicle)
      v = list[1]
      if not v then
        util.fail("No car, tank or spidertron of yours " .. (args.vehicle and ("called " .. args.vehicle .. " ") or "") .. "within " .. SEARCH ..
          " tiles that nobody is driving. Place one (or walk to it) first")
      end
    end
    local fuel = v.get_fuel_inventory()
    if fuel and fuel.is_empty() and v.type == "car" then
      local have = false
      for _, name in ipairs(FUELS) do if e.get_item_count(name) > 0 then have = true end end
      if not have then
        util.fail("The " .. v.name .. " at " .. serpent.line(util.pos(v.position)) .. " has no fuel and you carry none (coal, solid fuel or wood): insert some into it first")
      end
    end
    return {target = target, vehicle = v, leave = args.leave ~= false, stage = e.vehicle == v and "drive" or "approach",
      describe = "driving the " .. v.name .. " to " .. serpent.line({args.x, args.y})}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local v = job.vehicle
    if not v.valid then util.fail("The vehicle is gone") end
    local ok, result = pcall(function()
      if job.stage == "approach" then
        job.current = job.current or jobs.kinds.walk.start(rec, {x = v.position.x, y = v.position.y})
        if not jobs.kinds.walk.tick(rec, job.current) then return nil end
        job.current = nil
        local driver = v.get_driver()
        if driver and driver ~= e then util.fail("Someone else is driving the " .. v.name) end
        job.supplied = supply(e, v)
        v.set_driver(e)
        if v.get_driver() ~= e then util.fail("Couldn't get into the " .. v.name .. " at " .. serpent.line(util.pos(v.position))) end
        engineer.halt(rec)
        job.stage = "drive"
        return nil
      end
      if v.get_driver() ~= e then util.fail("The engineer is no longer in the " .. v.name) end
      job.current = job.current or {walk = {target = job.target, radius = ARRIVE, strict = true}}
      local walk = job.current.walk
      local d = util.distance(v.position, job.target)
      if d <= ARRIVE then
        if v.type == "spider-vehicle" then
          v.autopilot_destination = nil
        else
          brake(v)
          if math.abs(v.speed) > 0.01 then return nil end
        end
        if job.leave then leave(rec, v) end
        return {arrived = true, position = util.pos(v.position), vehicle = v.name, left_vehicle = job.leave or nil,
          supplied = job.supplied and #job.supplied > 0 and job.supplied or nil,
          damaged = (rec.defense and rec.defense.repairs and next(rec.defense.repairs)) and "it hit buildings of yours on the way: they are remembered and I repair them when idle, from repair packs" or nil,
          clearance = job.margin_dropped and "no route kept a margin from buildings: drove the tightest one" or nil,
          note = (not job.leave) and "Still in the vehicle: call drive with leave true to get out." or nil}
      end
      if v.type == "spider-vehicle" then
        if not v.autopilot_destination then v.autopilot_destination = job.target end
        return nil
      end
      -- A car or tank: a path for its own size, then steered along it; stuck means back up and ask again.
      if walk.no_path and not walk.no_margin then
        walk.no_margin, walk.no_path = true, nil
        job.margin_dropped = true
        request_path(rec, job, v)
        return nil
      end
      if walk.no_path then util.fail("No path for the " .. v.name .. " to " .. serpent.line(util.pos(job.target)) .. " (water, cliffs or trees in the way)") end
      if not walk.path then
        brake(v)
        if not walk.request and game.tick >= (walk.retry_at or 0) then request_path(rec, job, v) end
        return nil
      end
      if job.reverse_until and game.tick < job.reverse_until then
        local opposite = job.last_direction == defines.riding.direction.left and defines.riding.direction.right or defines.riding.direction.left
        v.riding_state = {acceleration = defines.riding.acceleration.reversing, direction = opposite}
        return nil
      end
      job.reverse_until = nil
      steer(v, job, walk, rec)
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
          if walk.repaths > MAX_REPATHS then util.fail("Stuck: the " .. v.name .. " can't get on toward " .. serpent.line(util.pos(job.target))) end
          job.reverse_until = game.tick + REVERSE_TICKS
          walk.path = nil
        end
      end
      return nil
    end)
    if not ok then
      -- A failed drive leaves the vehicle stopped and the engineer on foot.
      brake(v)
      leave(rec, v)
      error(result, 0)
    end
    return result
  end,
}

-- Gets the engineer out now (drive with leave and no target).
function M.leave_now(rec)
  local v = engineer.leave_vehicle(rec)
  engineer.halt(rec)
  if not v then return {left_vehicle = false, note = "The engineer isn't in a vehicle"} end
  return {left_vehicle = true, vehicle = v.name, position = util.pos(rec.entity.position)}
end

function M.drive(rec, args)
  if args.leave and args.x == nil and args.y == nil then return M.leave_now(rec) end
  if type(args.x) ~= "number" or type(args.y) ~= "number" then util.fail("x and y must be numbers: where to drive (or leave true alone to get out)") end
  return jobs.start(rec, "drive", args)
end

return M
