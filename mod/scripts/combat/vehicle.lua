-- The `drive` tool: the engineer gets into a car, tank or spidertron of its force and takes it to a point.
--
-- What the game allows (Factorio 2.1 runtime API): `LuaEntity.set_driver` puts any character (a player-less one too) in a vehicle;
-- a car or tank is steered by script through `riding_state` (acceleration and direction, set every tick here from a path the
-- pathfinder gave for the vehicle's own collision box); a spidertron walks by itself with `autopilot_destination` and needs no path.
-- Trains are not covered. Fuel and ammo are put in by hand from what the engineer carries.
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local danger = require("scripts.combat.danger")
local arms = require("scripts.combat.arms")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local memory = require("scripts.crew.memory")
local M = {}

local SEARCH = 80            -- tiles around the engineer where it looks for a vehicle
local ARRIVE = 4             -- a vehicle this close to the target has arrived
local WAYPOINT = 5           -- a car takes the next waypoint at this distance
local STUCK_EVERY = 60       -- ticks between progress checks
local REVERSE_TICKS = 90
local MAX_REPATHS = 4
local MARGIN = 0.8          -- tiles kept clear round the vehicle's box on the route (dropped when no route has it)
local BOARD_REACH = 40   -- a vehicle this near is boarded without a judgement of the ground
local FUEL_FILL = 20
local AMMO_FILL = 20
local KINDS = {"car", "spider-vehicle"}
local FUELS = {"coal", "solid-fuel", "rocket-fuel", "wood"}

-- A place the vehicle is driven to: refused when danger.assess says deadly (worms by their real reach, a spawner with its units out within
-- its clearance, a quiet one only the ground next to it, ten roaming enemies...). Deaths there are a warning, never a refusal, and the
-- vehicle's own place is never refused: boarding what is within reach goes ahead.
local function refuse_danger(rec, target)
  local a = danger.assess(rec.entity.surface, target, rec.entity.force)
  if a.level == "deadly" then
    util.fail(serpent.line(util.pos(target)) .. " is too dangerous (" .. danger.describe(a) .. "). To attack what is there with the vehicle, " ..
      "call clear with vehicle (it drives there itself and fights from it)")
  end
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

-- The vehicle a drive takes: one within SEARCH of the engineer (`candidates`); else the one remembered by id or name (memory) wherever it
-- stands on the surface, else the nearest free one of its kind anywhere on the surface - which the engineer walks to (or, called by remote,
-- that walks to it). nil when the surface has none.
local function find_vehicle(rec, e, name, remembered)
  local list = candidates(e, name)
  if list[1] then return list[1] end
  local known = remembered and memory.vehicle_by_id(rec, remembered) or (name and memory.vehicle(rec, name))
  if known and known.entity and known.entity.valid and known.entity.surface == e.surface then
    local driver = known.entity.get_driver()
    if not driver or driver == e then return known.entity end
  end
  local far = {}
  for _, v in ipairs(e.surface.find_entities_filtered{force = e.force, type = KINDS}) do
    local driver = v.get_driver()
    if (not name or v.name == name) and (not driver or driver == e) then far[#far + 1] = v end
  end
  table.sort(far, function(a, b)
    local da, db = util.distance(a.position, e.position), util.distance(b.position, e.position)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  return far[1]
end

-- What a player has for a spidertron without a recipe: the remote (a shortcut that gives it, once its technology is researched). The
-- technology that still locks it for this force, or nil when it is free to have.
local function remote_locked(force)
  local ok, shortcuts = pcall(function() return prototypes.shortcut end)
  if not (ok and shortcuts) then return nil end
  local names = {}
  for name in pairs(shortcuts) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local sc = shortcuts[name]
    local oki, item = pcall(function() return sc.item_to_spawn end)
    local iname = oki and item and (type(item) == "string" and item or item.name) or nil
    local proto = iname and prototypes.item[iname]
    if proto and proto.type == "spidertron-remote" then
      local okt, tech = pcall(function() return sc.technology_to_unlock end)
      local tname = okt and tech and (type(tech) == "string" and tech or tech.name) or nil
      local okl, locked = pcall(function() return sc.unavailable_until_unlocked end)
      if tname and okl and locked and force.technologies[tname] and not force.technologies[tname].researched then return tname end
      return nil
    end
  end
  return nil
end

-- Fuel from the pack into an empty burner vehicle; ammo into its gun slots. Returns what was put in, for the result.
-- The fuel categories the vehicle's burner takes (read from its prototype), or nil.
local function fuel_categories(v)
  local ok, b = pcall(function() return v.prototype.burner_prototype end)
  local cats = ok and b and b.fuel_categories
  if not cats then return nil end
  local set = {}
  for k, c in pairs(cats) do set[type(k) == "string" and k or c] = true end
  return set
end

-- The best fuel the engineer carries for the vehicle (the most energy in its categories), or nil.
local function carried_fuel(e, v)
  local cats = fuel_categories(v)
  return cats and defense.fuel_for(e.get_main_inventory(), cats) or nil
end

-- What the vehicle needs that the engineer doesn't carry and the chests it may take from hold (jobs.allowed_chests: the owner's role
-- chests and the ones at a ping): fuel when it has none, and ammo for its guns with none loaded. {chest, item, count} each, by the
-- fuel's categories and the guns' ammo categories, read from the prototypes.
local function wanted_from_chests(rec, v)
  local e = rec.entity
  local chests = jobs.allowed_chests(rec, nil, nil, true)
  local out = {}
  if #chests == 0 then return out end
  local function best_in(accepts)
    local best
    for _, c in ipairs(chests) do
      for _, s in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
        if s.quality == nil or s.quality == "normal" or (type(s.quality) == "table" and s.quality.name == "normal") then
          local value = accepts(s.name)
          if value and (not best or value > best.value) then best = {chest = c, item = s.name, count = s.count, value = value} end
        end
      end
    end
    return best
  end
  local fuel = v.get_fuel_inventory()
  local cats = fuel_categories(v)
  if fuel and fuel.is_empty() and cats and not carried_fuel(e, v) then
    local f = best_in(function(name)
      local item = prototypes.item[name]
      if (item.fuel_value or 0) <= 0 then return nil end
      local okc, ic = pcall(function() return item.fuel_categories end)
      for k, c in pairs(okc and ic or {}) do
        if cats[type(k) == "string" and k or c] then return item.fuel_value end
      end
      return nil
    end)
    if f then out[#out + 1] = {chest = f.chest, item = f.item, count = math.min(f.count, FUEL_FILL)} end
  end
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local okg, guns = pcall(function() return v.prototype.indexed_guns end)
  if inv and okg and guns then
    -- The ammo of each empty gun comes from arms.pick, as for the guns it is loaded into (defense.fill_vehicle): by what it does against
    -- the enemies near the vehicle, never area ammo whose blast would reach something of ours there, never ammo of no damage.
    local near
    local function enemies()
      near = near or threat.enemies(e.surface, e.force, v.position, 150)
      return near
    end
    for i = 1, #inv do
      local gun = guns[i]
      if gun and not inv[i].valid_for_read then
        local name, chest, n = arms.in_chests(chests, {cats = arms.categories(gun.attack_parameters), enemies = enemies, e = e, at = v.position, ignore = v,
          filter = function(n) return e.get_item_count(n) == 0 and next(threat.ammo(n).damage) ~= nil end})
        if name then out[#out + 1] = {chest = chest, item = name, count = math.min(n, 2 * (prototypes.item[name].stack_size or 10))} end
      end
    end
  end
  return out
end

-- Fuel from the pack into an empty burner vehicle; returns what went in, as a line for the result (or nil).
local function fuel_up(e, v)
  local fuel = v.get_fuel_inventory()
  if fuel and fuel.is_empty() then
    local name = carried_fuel(e, v)
    if name and fuel.can_insert{name = name, count = 1} then
      local n = util.move_items(e.get_main_inventory(), fuel, name, nil, FUEL_FILL)
      if n > 0 then return "fuel " .. name .. " x" .. n end
    end
  end
end
local function supply(rec, e, v)
  local put = {}
  put[#put + 1] = fuel_up(e, v)
  -- Every gun of the vehicle gets the best ammo the engineer carries for it (defense.fill_vehicle: the same choice as arm, against the enemies near the vehicle).
  local filled = defense.fill_vehicle(rec, v)
  if filled then
    for _, line in ipairs(filled.guns) do put[#put + 1] = line end
    if filled.note then put[#put + 1] = filled.note end
  end
  return put
end

-- What arm uses of this file (looked up at call time through defense, which this file extends): the vehicle it equips - the nearest free one of
-- the force with an equipment grid, by the same search the drive tool makes - and the fuel it puts in.
defense.arm_vehicle = function(e)
  for _, v in ipairs(candidates(e)) do
    if v.grid then return v end
  end
end
defense.vehicle_fuel = fuel_up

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
  -- Inside a base (several of its own buildings round the vehicle) the route keeps a wide berth first, then the usual margin.
  if not walk.no_margin and not walk.wide_off then
    local near = 0
    for _, ent in ipairs(v.surface.find_entities_filtered{position = v.position, radius = 14, force = v.force}) do
      if ent ~= v and ent ~= rec.entity and ent.is_entity_with_health and threat.collides(proto, ent.prototype) then near = near + 1 end
    end
    if near >= 3 then m = MARGIN * 3; walk.wide = true end
  end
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
    or (job.obstacle and job.obstacle < 14 and speed > 0.03 + 0.009 * job.obstacle) then
    acceleration = defines.riding.acceleration.braking
  end
  job.last_direction = direction
  v.riding_state = {acceleration = acceleration, direction = direction}
end

local function leave(rec, v)
  if v and v.valid and v.get_driver() == rec.entity then v.set_driver(nil) end
  engineer.halt(rec)
end

---------------------------------------------------------------------------
-- Moving while fighting: a car or tank can't strafe and takes a while to get going, so it never stops with enemies about. It
-- circles the target (a spidertron walks the same circle by its autopilot); `away` drives off from it instead.

local OFFSETS = {0, -1 / 12, 1 / 12, -1 / 6, 1 / 6, -0.28, 0.28} -- (turns, off the way wanted)

-- Whether the vehicle's box at `p` meets a building, tree, rock or ground it can't drive on. Biters it just runs over. Things of its
-- own force keep a wider berth (`margin`, default 1.5 tiles round the box): no building of ours is ever scraped. (M.swept sweeps it along a way.)
local function blocked(v, p, margin)
  local box = v.prototype.collision_box
  local half = math.max(box.right_bottom.x, box.right_bottom.y) + 0.3
  local area = {{p.x - half, p.y - half}, {p.x + half, p.y + half}}
  if v.surface.count_tiles_filtered{area = area, collision_mask = "player"} > 0 then return true end
  for _, o in ipairs(v.surface.find_entities_filtered{area = area}) do
    if o ~= v and o.type ~= "unit" and o.type ~= "spider-unit" and o.type ~= "character" and o.type ~= "corpse" and o.type ~= "spider-leg"
      and threat.collides(v.prototype, o.prototype) then return true end
  end
  local wide = half + (margin or 1.5)
  for _, o in ipairs(v.surface.find_entities_filtered{area = {{p.x - wide, p.y - wide}, {p.x + wide, p.y + wide}}, force = v.force}) do
    if o ~= v and o.type ~= "character" and o.type ~= "corpse" and o.type ~= "spider-leg" and o.type ~= "car" and o.type ~= "spider-vehicle"
      and o.type ~= "entity-ghost" and threat.collides(v.prototype, o.prototype) then return true end
  end
  return false
end
-- How far along the way `(ux, uy)` (a unit vector) from `p` the vehicle's box is first blocked, within `distance` tiles: nil when the
-- whole way is free. The box is swept every 2.5 tiles, so what lies in the stopping distance and to the box's sides is seen.
function M.swept(v, p, ux, uy, distance)
  for d = 2.5, math.max(distance, 2.5), 2.5 do
    if blocked(v, {x = p.x + ux * d, y = p.y + uy * d}) then return d end
  end
  return nil
end

local function turret_turns(v)
  local ok, speed = pcall(function() return v.prototype.turret_rotation_speed end)
  return ok and speed ~= nil and speed > 0
end

-- How fast a wheeled vehicle can still turn a circle of `radius` tiles (the turning circle at speed v is v / (2 pi * rotation_speed)), and
-- the turning radius at speed `speed`: what steering has to respect, here and in the path-following of `drive`.
function M.speed_for(v, radius) return radius * 2 * math.pi * math.max(v.prototype.rotation_speed or 0.0035, 0.001) end
function M.turn_radius(v, speed) return math.abs(speed) / (2 * math.pi * math.max(v.prototype.rotation_speed or 0.0035, 0.001)) end

-- How many of the zones ({x, y, r}: a worm's reach, the room a spawner keeps) hold `p`.
local function zone_hits(zones, p)
  local n = 0
  for _, z in ipairs(zones or {}) do
    if (p.x - z.x) ^ 2 + (p.y - z.y) ^ 2 < z.r * z.r then n = n + 1 end
  end
  return n
end

-- How far along the way `(ux, uy)` from `p` the first zone holds the point, within `reach` tiles: the first of any, and the first of the
-- hard ones (a zone with `hard`: the room round a spawner; the others are a worm's reach, which is only steered from where it can be).
local function zone_run(zones, p, ux, uy, reach)
  local any, hard
  for d = 2.5, reach, 2.5 do
    local x, y = p.x + ux * d, p.y + uy * d
    for _, z in ipairs(zones) do
      if (x - z.x) ^ 2 + (y - z.y) ^ 2 < z.r * z.r then
        any = any or d
        if z.hard then hard = hard or d end
      end
    end
    if hard then break end
  end
  return any, hard
end

-- One tick of it. `m` keeps the state between ticks: give it a table of the job's own (`m.post`: where a spidertron goes instead of
-- round the target; `m.avoid`: zones a car or tank steers clear of while it circles; `m.goal`: a point it drives to instead of circling).
function M.orbit(rec, m, v, center, radius, away)
  local e = rec.entity
  local p = v.position
  local dx, dy = p.x - center.x, p.y - center.y
  local d = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  dx, dy = dx / d, dy / d
  if v.type == "spider-vehicle" then
    if not v.autopilot_destination or game.tick % 20 == 0 then
      m.side = m.side or 1
      if math.abs(v.speed) < 0.02 then m.slow = (m.slow or 0) + 1 else m.slow = 0 end
      if m.slow > 3 then m.side, m.slow = -m.side, 0 end
      local angle = math.atan2(dy, dx) + (away and 0 or m.side * 0.7)
      local r = away and math.max(d, radius) + 10 or radius
      -- (A `m.post` set by the job: a spot it chose round the outside of a group, not the circle through the middle of it.)
      v.autopilot_destination = (not away and m.post) or {x = center.x + math.cos(angle) * r, y = center.y + math.sin(angle) * r}
    end
    return
  end
  local heading = v.orientation * 2 * math.pi
  local hx, hy = math.sin(heading), -math.cos(heading)
  -- (The way round that it is already facing.)
  m.side = m.side or ((hx * -dy + hy * dx) >= 0 and 1 or -1)
  if game.tick >= (m.decide or 0) then
    m.decide = game.tick + 5
    local wx, wy
    if away then wx, wy = dx, dy
    elseif m.goal then
      -- (Going somewhere, not round something: straight at it, steering round what is in the way as it does round a target.)
      local gx, gy = m.goal.x - p.x, m.goal.y - p.y
      local gl = math.max(math.sqrt(gx * gx + gy * gy), 0.1)
      wx, wy = gx / gl, gy / gl
    elseif not turret_turns(v) then
      -- (Guns that only fire forward: passes at the target, out again when close.)
      if d < radius * 0.6 then m.out = true elseif d > radius * 1.2 then m.out = false end
      wx, wy = m.out and dx or -dx, m.out and dy or -dy
    else
      local err = math.max(math.min((d - radius) / radius * 2, 1.5), -1.5)
      wx, wy = -dy * m.side - dx * err, dx * m.side - dy * err
    end
    local want = math.atan2(wx, -wy) / (2 * math.pi)
    local ahead = math.max(4, math.abs(v.speed) * 45)
    local fires = defense.h.hazards(e)
    -- How far it can still turn: the radius of its tightest turn at this speed. The zones are looked for that far (and a few tiles
    -- more) along every heading, so it sees them in time to go round, and it only goes as fast as the room before the nearest allows.
    local turn = M.turn_radius(v, v.speed)
    local reach = math.max(ahead, 2.6 * turn)
    local cands = {}
    for i, off in ipairs(OFFSETS) do
      local a = (want + off) * 2 * math.pi
      local ax, ay = math.sin(a), -math.cos(a)
      local near = {x = p.x + ax * ahead / 2, y = p.y + ay * ahead / 2}
      local far = {x = p.x + ax * ahead, y = p.y + ay * ahead}
      local score = math.cos(off * 2 * math.pi) + 0.3 * (ax * hx + ay * hy)
        - 0.8 * math.min(defense.h.burning(fires, near, 2.5) + defense.h.burning(fires, far, 2.5), 3)
      -- (The first zone along it, and how soon: sooner is worse; out of the one it is in, the longest free run is best.)
      local any, hit
      if m.avoid and not away then
        any, hit = zone_run(m.avoid, p, ax, ay, reach)
        if hit then score = score - 4 * (1 - hit / reach) end
        if any then score = score - 0.5 * (1 - any / reach) end
      end
      cands[i] = {off = off, i = i, ax = ax, ay = ay, score = score, hit = hit}
    end
    table.sort(cands, function(a, b) if a.score ~= b.score then return a.score > b.score end return a.i < b.i end)
    local best, vmax
    for _, c in ipairs(cands) do
      if not M.swept(v, p, c.ax, c.ay, ahead) then
        best = want + c.off
        if c.hit then vmax = math.max(M.speed_for(v, c.hit / 1.4), 0.08) end
        break
      end
    end
    m.vmax = vmax
    m.want = best
    if math.abs(v.speed) < 0.03 then m.slow = (m.slow or 0) + 1 else m.slow = 0 end
    -- Blocked ahead, or not getting anywhere: back out and go round the other way.
    if (not best or m.slow > 10) and game.tick >= (m.reverse_until or 0) then
      m.reverse_until, m.slow, m.side = game.tick + 60, 0, -m.side
    end
  end
  local straight, left, right = defines.riding.direction.straight, defines.riding.direction.left, defines.riding.direction.right
  if game.tick < (m.reverse_until or 0) then
    v.riding_state = {acceleration = defines.riding.acceleration.reversing, direction = m.side > 0 and left or right}
    return
  end
  local diff = (((m.want or v.orientation) - v.orientation + 0.5) % 1) - 0.5
  -- As fast as it can still turn that circle in.
  local top = math.max(M.speed_for(v, radius) * 0.8, 0.08)
  local acceleration = (away or m.goal or math.abs(v.speed) < top * 1.25) and defines.riding.acceleration.accelerating or defines.riding.acceleration.nothing
  -- (Too fast for the room it has before a zone it has to turn from: off the throttle, and brakes when well over.)
  if m.vmax and not away and math.abs(v.speed) > m.vmax then
    acceleration = math.abs(v.speed) > m.vmax * 1.2 and defines.riding.acceleration.braking or defines.riding.acceleration.nothing
  end
  v.riding_state = {acceleration = acceleration, direction = diff > 0.02 and right or diff < -0.02 and left or straight}
end
defense.combat_drive = M.orbit

-- The remote's job: the empty spidertron walks by itself; done when it is there, failed - truthfully - when someone sits in it, it can't get on
-- (water, cliffs: no progress for ten seconds' worth of checks) or is gone.
local REMOTE_EVERY, REMOTE_STUCK = 120, 5
function M.remote_tick(rec, job, v)
  local e = rec.entity
  local driver = v.get_driver()
  if driver and driver ~= e then
    v.autopilot_destination = nil
    util.fail("Someone (" .. (driver.name or driver.type) .. ") got into the " .. v.name .. ": it stopped at " .. serpent.line(util.pos(v.position)))
  end
  local d = util.distance(v.position, job.target)
  if d <= ARRIVE then
    v.autopilot_destination = nil
    return {arrived = true, vehicle = v.name, position = util.pos(v.position), by = "remote (nobody in it, no remote item needed)"}
  end
  if not v.autopilot_destination then v.autopilot_destination = job.target end
  if game.tick - (job.checked or game.tick) >= REMOTE_EVERY then
    job.checked = game.tick
    if job.last and util.distance(job.last, v.position) < 1 then job.stuck = (job.stuck or 0) + 1 else job.stuck = 0 end
    job.last = {x = v.position.x, y = v.position.y}
    if job.stuck >= REMOTE_STUCK then
      v.autopilot_destination = nil
      util.fail("The " .. v.name .. " is stuck at " .. serpent.line(util.pos(v.position)) .. ", " .. math.floor(d) .. " tiles from " .. serpent.line(util.pos(job.target)) ..
        " (water, cliffs or something in the way): it didn't get on for " .. math.floor(REMOTE_STUCK * REMOTE_EVERY / 60) .. " seconds")
    end
  end
  job.checked = job.checked or game.tick
  return nil
end

jobs.kinds.drive = {
  start = function(rec, args)
    local e = rec.entity
    local target = {x = args.x, y = args.y}
    -- (`enter`: just get in. Where the vehicle stands is where "driving" ends; no danger to judge there.)
    if not args.enter then refuse_danger(rec, target) end
    local v = e.vehicle
    if not (v and v.valid) then
      v = find_vehicle(rec, e, args.vehicle, args.remembered)
      if not v then
        util.fail("No car, tank or spidertron of yours " .. (args.vehicle and ("called " .. args.vehicle .. " ") or "") ..
          "on this surface that nobody is driving. Place one first")
      end
    end
    -- Called by remote: a spidertron that nobody sits in walks to the point by its autopilot - what a player's remote does, which no item
    -- is needed for here (the shortcut gives it free once its technology is researched). A car or tank has no remote.
    if args.remote then
      if v.type ~= "spider-vehicle" then
        util.fail("The " .. v.name .. " is a " .. (v.type == "car" and "car or tank" or v.type) .. ": it must be driven (call drive without remote and I get in). Only a spidertron walks by a remote")
      end
      local driver = v.get_driver()
      if driver then
        util.fail("The " .. v.name .. " at " .. serpent.line(util.pos(v.position)) .. " has " .. (driver == e and "me" or ("someone (" .. (driver.name or driver.type) .. ")")) .. " in it: a remote only moves an empty one. Get out first or call drive without remote")
      end
      local locked = remote_locked(e.force)
      if locked then util.fail("A player has the spidertron remote free once " .. locked .. " is researched; it isn't, so no remote exists to call the " .. v.name .. " with") end
      return {target = target, vehicle = v, remote = true, leave = false, stage = "remote",
        describe = "calling the " .. v.name .. " to " .. serpent.line({args.x, args.y}) .. " by remote (nobody in it)"}
    end
    local fuel = v.get_fuel_inventory()
    if fuel and fuel.is_empty() and v.type == "car" then
      if not carried_fuel(e, v) then
        local from = wanted_from_chests(rec, v)
        local has_fuel = false
        for _, w in ipairs(from) do if (prototypes.item[w.item].fuel_value or 0) > 0 then has_fuel = true end end
        if not has_fuel then
          util.fail("The " .. v.name .. " at " .. serpent.line(util.pos(v.position)) .. " has no fuel and you carry none that it burns, and none is in the chests you may take from (the owner's role chests and the ones at a ping): bring some or ping the chest")
        end
      end
    end
    -- Fuel and ammo the chests hold that it needs: fetched first (walking to each, taking what it needs).
    local fetch = wanted_from_chests(rec, v)
    if #fetch > 0 and not args.enter then
      return {target = target, vehicle = v, leave = args.leave ~= false, stage = "fetch", fetch = fetch,
        describe = "driving the " .. v.name .. " to " .. serpent.line({args.x, args.y}) .. " (fetching fuel and ammo first)"}
    end
    if args.enter then
      return {target = {x = v.position.x, y = v.position.y}, vehicle = v, leave = false, stage = e.vehicle == v and "drive" or "approach",
        describe = "getting into the " .. v.name}
    end
    return {target = target, vehicle = v, leave = args.leave ~= false, stage = e.vehicle == v and "drive" or "approach",
      describe = "driving the " .. v.name .. " to " .. serpent.line({args.x, args.y})}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local v = job.vehicle
    if not v.valid then util.fail("The vehicle is gone") end
    if job.remote then return M.remote_tick(rec, job, v) end
    -- (A gun left empty - area ammo kept out beside the buildings at the start - is loaded once the vehicle is clear of them: fill_vehicle judges.)
    if game.tick % 120 == 0 and e.vehicle == v then
      local slots = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
      for i = 1, slots and #slots or 0 do
        if not slots[i].valid_for_read then defense.fill_vehicle(rec, v) break end
      end
    end
    local ok, result = pcall(function()
      if job.stage == "fetch" then
        local w = job.fetch[1]
        if not w then job.stage = e.vehicle == v and "drive" or "approach" return nil end
        if not w.chest.valid then table.remove(job.fetch, 1) return nil end
        job.current = job.current or jobs.kinds.walk.start(rec, {x = w.chest.position.x, y = w.chest.position.y})
        job.current.radius = 3
        if not jobs.kinds.walk.tick(rec, job.current) then return nil end
        job.current = nil
        util.move_items(w.chest.get_inventory(defines.inventory.chest), e.get_main_inventory(), w.item, nil, w.count)
        table.remove(job.fetch, 1)
        return nil
      end
      if job.stage == "approach" then
        -- Boarding what is within reach is never refused for danger (the owner's tank stood where the engineer had died, by a spawner);
        -- only a vehicle farther off is a trip to judge.
        if not job.current then
          if util.distance(e.position, v.position) <= BOARD_REACH then
            local box = v.bounding_box
            local size = math.max(box.right_bottom.x - box.left_top.x, box.right_bottom.y - box.left_top.y)
            job.current = {target = {x = v.position.x, y = v.position.y}, radius = 1.5 + size / 2, describe = "getting to the " .. v.name}
          else
            job.current = jobs.kinds.walk.start(rec, {x = v.position.x, y = v.position.y})
          end
        end
        if not jobs.kinds.walk.tick(rec, job.current) then return nil end
        job.current = nil
        local driver = v.get_driver()
        if driver and driver ~= e then util.fail("Someone else is driving the " .. v.name) end
        job.supplied = supply(rec, e, v)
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
      if walk.no_path and walk.wide and not walk.wide_off then
        walk.wide_off, walk.wide, walk.no_path = true, nil, nil
        request_path(rec, job, v)
        return nil
      end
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

-- A step of another job (arm's walk to far chests): the same drive, on to the point and out of it. The engineer boards the vehicle it is
-- beside, drives (or rides the spidertron) there by the same code, and gets out at the end.
jobs.kinds.ride = {
  start = function(rec, step)
    local job = jobs.kinds.drive.start(rec, {x = step.x, y = step.y, leave = true, vehicle = step.vehicle})
    job.describe = "riding the " .. job.vehicle.name .. " to " .. serpent.line({step.x, step.y})
    return job
  end,
  tick = function(rec, job) return jobs.kinds.drive.tick(rec, job) end,
}
-- The vehicle arm rides to far chests, if there is one: a free one of ours within 20 tiles of the engineer, that can move (a burner one with
-- fuel in it or fuel carried that it burns; a spidertron needs none). nil: it walks.
defense.ride_vehicle = function(rec, e, name)
  -- (One the owner named - by what they call it or by its kind - and no other: if that one isn't at hand it walks.)
  local known = name and memory.vehicle(rec, name)
  local list = (known and known.entity and known.entity.valid) and {known.entity} or candidates(e, name)
  for _, v in ipairs(list) do
    local driver = v.get_driver()
    if util.distance(v.position, e.position) <= 20 and (not driver or driver == e) then
      local fuel = v.get_fuel_inventory()
      if not (fuel and fuel.is_empty() and not carried_fuel(e, v)) then return v end
    end
  end
end

-- Gets the engineer out now (drive with leave and no target).
function M.leave_now(rec)
  local v = engineer.leave_vehicle(rec)
  engineer.halt(rec)
  if not v then return {left_vehicle = false, note = "The engineer isn't in a vehicle"} end
  return {left_vehicle = true, vehicle = v.name, position = util.pos(rec.entity.position)}
end

function M.drive(rec, args)
  if args.leave and args.x == nil and args.y == nil then return M.leave_now(rec) end
  if args.remote and (args.x == nil or args.y == nil) then util.fail("remote needs x and y (or here true: to where I stand): where the spidertron should walk to") end
  -- A vehicle named and no place: get in.
  if args.x == nil and args.y == nil and not args.leave then
    local copy = copies.shallow(args)
    copy.enter = true
    return jobs.start(rec, "drive", copy)
  end
  if type(args.x) ~= "number" or type(args.y) ~= "number" then util.fail("x and y must be numbers: where to drive (or leave true alone to get out)") end
  return jobs.start(rec, "drive", args)
end

return M
