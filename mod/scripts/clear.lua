-- Extermination (the `clear` job): the enemy nests and worms round a point (or the ones the base's pollution reaches) are cleared
-- with what there is, in this order per group: artillery flares from range, turret creep (loaded turrets put just inside their range,
-- left to fire, picked up again, moved on), a spidertron. A group is only taken on when the estimate says it can be beaten (enemy
-- health and damage, read from the prototypes with their resistances, against the turrets and ammo there are); else it says what
-- is missing. Turrets are placed and loaded by the engineer's own hands.
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local jobs = require("scripts.jobs")
local threat = require("scripts.threat")
local defense = require("scripts.defense")
local H = defense.h
local M = {}

local SCAN = 500              -- how far nests are looked for (charted ground and what is in sight, unless a point is named)
local SIGHT = 100             -- the engineer sees this far by itself
local BASE_RADIUS = 200       -- "near the base" without a radius
local POINT_RADIUS = 32       -- round a named point
local LINK = 20               -- nests and worms this close to each other are one group
local TURRET_CAP = 12
local MARGIN = 1.25           -- on the turrets the estimate asks for
local GROUP_TICKS = 5 * 60 * 60
local NO_PROGRESS = 40 * 60
local SPIT_TICKS = 90           -- between two hits of a spit, at the most often
local CHEST_ROUNDS = 200      -- turret ammo fetched from chests, with up to TURRET_CAP turrets
local CALM = 10 * 60          -- no biter near this long after the shells: the survivors aren't coming

local function hostile(force, entity) return entity.force ~= force and force.is_enemy(entity.force) end

-- Spawners and worms (any mod's: enemy `unit-spawner` and `turret` entities) round `center`.
local function targets(e, center, radius, charted, polluted)
  local out = {}
  for _, t in ipairs(e.surface.find_entities_filtered{position = center, radius = radius, type = {"unit-spawner", "turret"}}) do
    local p = t.position
    if hostile(e.force, t) and (not charted or util.distance(p, e.position) <= SIGHT
      or e.force.is_chunk_charted(e.surface, {math.floor(p.x / 32), math.floor(p.y / 32)}))
      and (not polluted or e.surface.get_pollution(p) > 0) then out[#out + 1] = t end
  end
  return out
end

-- Groups of targets linked by LINK, the nearest to `from` first.
local function groups(list, from)
  table.sort(list, function(a, b)
    local da, db = util.distance(a.position, from), util.distance(b.position, from)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  local used, out = {}, {}
  for i, first in ipairs(list) do
    if not used[i] then
      used[i] = true
      local group = {first}
      local k = 1
      while group[k] do
        for j, other in ipairs(list) do
          if not used[j] and util.distance(group[k].position, other.position) <= LINK then used[j] = true; group[#group + 1] = other end
        end
        k = k + 1
      end
      out[#out + 1] = group
    end
  end
  return out
end

local function alive(list)
  local out = {}
  for _, t in ipairs(list) do if t.valid then out[#out + 1] = t end end
  return out
end

local function counts(list)
  local spawners, worms = 0, 0
  for _, t in ipairs(list) do if t.type == "unit-spawner" then spawners = spawners + 1 else worms = worms + 1 end end
  return spawners, worms
end

local function home(rec)
  local e = rec.entity
  return (rec.auto and rec.auto.home) or e.force.get_spawn_position(e.surface)
end

-- For `defense` status: the nearest charted groups.
function M.summary(rec)
  local e = rec.entity
  local list = targets(e, e.position, SCAN, true)
  if #list == 0 then return nil end
  local out = {total = #list, groups = {}}
  for i, group in ipairs(groups(list, e.position)) do
    if i > 5 then break end
    local spawners, worms = counts(group)
    out.groups[i] = {at = util.pos(group[1].position), spawners = spawners, worms = worms,
      distance = math.floor(util.distance(e.position, group[1].position)),
      polluted = e.surface.get_pollution(group[1].position) > 0 or nil}
  end
  return out
end
defense.nests = M.summary

---------------------------------------------------------------------------
-- The estimate

-- The unit a spawner is most likely to send at this evolution.
local function spawned(proto, evolution)
  local best, best_w
  for _, r in ipairs(proto.result_units or {}) do
    local points, weight = r.spawn_points, 0
    for i, p in ipairs(points) do
      local q = points[i + 1]
      if evolution >= p.evolution_factor then
        local w = p.weight or p.spawn_weight or 0
        if q and evolution < q.evolution_factor then
          local f = (evolution - p.evolution_factor) / (q.evolution_factor - p.evolution_factor)
          w = w + f * ((q.weight or q.spawn_weight or 0) - w)
        end
        weight = w
      end
    end
    if not best_w or weight > best_w then best, best_w = r.unit, weight end
  end
  return best and prototypes.entity[best]
end

-- What has to be fought: {proto, n} per spawner, worm and the units the spawners keep.
local function foes(e, group)
  local by, list = {}, {}
  local function add(proto, n)
    if not by[proto.name] then by[proto.name] = {proto = proto, n = 0}; list[#list + 1] = by[proto.name] end
    by[proto.name].n = by[proto.name].n + n
  end
  local evolution = game.forces.enemy.get_evolution_factor(e.surface)
  for _, t in ipairs(group) do
    add(t.prototype, 1)
    if t.type == "unit-spawner" then
      local unit = spawned(t.prototype, evolution)
      if unit then add(unit, t.prototype.max_count_of_owned_units or 7) end
    end
  end
  return list
end

-- How many of the turrets are kept busy by what the nests send while under attack (a new unit every spawn cooldown, shorter
-- the more evolved the enemy): each unit's shots, whole, against the shots a turret has a second.
local function keeping_up(e, group, ammo, per_second, mult)
  local evolution = game.forces.enemy.get_evolution_factor(e.surface)
  local info, busy = threat.ammo(ammo), 0
  for _, t in ipairs(group) do
    local c = t.type == "unit-spawner" and t.prototype.spawn_cooldown
    local unit = c and spawned(t.prototype, evolution)
    if unit then
      local theirs, per_shot = threat.resistances(unit), 0
      for kind, amount in pairs(info.damage) do per_shot = per_shot + threat.after(amount * mult, theirs[kind]) end
      local interval = c.min + (c.max - c.min) * evolution -- (min: at evolution 0, the longer one)
      busy = busy + math.ceil(unit.get_max_health() / math.max(per_shot, 0.1)) / per_second * 60 / math.max(interval, 1)
    end
  end
  return busy
end

local function damage_per_second(proto, resist)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return 0 end
  local sum = 0
  for kind, amount in pairs(threat.attack(proto).damage) do sum = sum + threat.after(amount, resist[kind]) end
  -- (A spit's cooldown says nothing of how often it lands: measured on the base worms, a hit every 1.5 to 3 seconds.)
  return sum * (ap.damage_modifier or 1) * 60 / math.max(ap.cooldown or 60, ap.type == "stream" and SPIT_TICKS or 1)
end

-- How far a nest or worm reaches: a worm by its spit, a nest by its guards.
local function reach_of(t)
  local ok, ap = pcall(function() return t.prototype.attack_parameters end)
  return math.max(ok and ap and ap.range or 0, 16)
end

local function worm_range(t)
  if t.type ~= "turret" then return 0 end
  local ok, ap = pcall(function() return t.prototype.attack_parameters end)
  return ok and ap and ap.range or 0
end

-- Where to stand, place and wait for a group. The nearest nest (else worm) is shot at from just inside the turrets' range, from the
-- engineer's own side (up to 45 degrees off it where that keeps the hands less far inside a worm's reach: further round would mean
-- walking through the reaches to get there). The hands stand as far back as they can still build from. `depth`: how far inside
-- the worst worm's reach that spot is.
local function positions(e, group, range)
  local first, best_key
  for _, t in ipairs(group) do
    local key = util.distance(e.position, t.position) + (t.type == "unit-spawner" and 0 or 1000)
    if not best_key or key < best_key then first, best_key = t, key end
  end
  local own = math.atan2(e.position.y - first.position.y, e.position.x - first.position.x)
  local best
  for k = 0, 4 do
    local turn = (k % 2 == 0 and 1 or -1) * math.ceil(k / 2) * math.pi / 8
    local a = own + turn
    local function at(d) return {x = first.position.x + math.cos(a) * d, y = first.position.y + math.sin(a) * d} end
    local stand, depth = at(range + 5), 0
    for _, t in ipairs(group) do depth = math.max(depth, worm_range(t) - util.distance(stand, t.position)) end
    if not best or depth < best.depth - 0.5 then best = {depth = depth, at = at(range - 3), stand = stand, a = a} end
  end
  -- (Where to wait: straight back from there, out of every reach.)
  local far = util.NEST_CLEARANCE + 4
  for _, t in ipairs(group) do far = math.max(far, reach_of(t) + util.distance(t.position, first.position) + 8) end
  local safe = {x = first.position.x + math.cos(best.a) * far, y = first.position.y + math.sin(best.a) * far}
  return best.at, best.stand, safe, first, best.depth
end

-- What placing from inside worm reach would cost: the run in and out at walking speed, under every worm that covers the spot.
local function dash(e, group, stand, depth)
  if depth <= 0 then return 0 end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local seconds = 2 * depth / math.max(e.character_running_speed * 60, 1) + 1.5
  local damage = 0
  for _, t in ipairs(group) do
    if worm_range(t) > util.distance(stand, t.position) then damage = damage + damage_per_second(t.prototype, resist) * seconds end
  end
  local shield = armor.valid_for_read and armor.grid and armor.grid.shield or 0
  return damage, e.health + shield
end

-- Seconds one gun takes for all of `list` (ammo's damage after resistances, at `per_second` shots, damage times `mult`), the
-- damage a second they deal to a body with `resist`, or nil and the enemy the ammo can't hurt.
local function fight(list, ammo, per_second, mult, resist)
  local info, seconds, incoming = threat.ammo(ammo), 0, 0
  for _, f in ipairs(list) do
    local theirs, per_shot = threat.resistances(f.proto), 0
    for kind, amount in pairs(info.damage) do per_shot = per_shot + threat.after(amount * mult, theirs[kind]) end
    if per_shot < 0.5 then return nil, f.proto.name end
    seconds = seconds + f.n * f.proto.get_max_health() / (per_shot * per_second)
    incoming = incoming + f.n * damage_per_second(f.proto, resist)
  end
  return seconds, incoming
end

local function craftable(e, name)
  local recipe = e.force.recipes[name]
  return (recipe and recipe.enabled) and e.get_craftable_count(name) or 0
end

-- The turret creep plan for a group, or nil and why not.
local function turret_plan(rec, group)
  local e = rec.entity
  local held = function(n) return e.get_item_count(n) end
  local turret = H.item_for(e.force, "ammo-turret", held, e)
  if not turret then return nil, "no gun turret can be made yet" end
  local proto = prototypes.item[turret].place_result
  local cats = H.categories_of(proto.attack_parameters)
  local ammo = H.best_ammo(e, cats, 10) or H.craftable_ammo(e, cats) or H.best_ammo(e, cats) or H.makeable_ammo(e.force, cats)
  if not ammo then return nil, "no ammo for " .. turret .. " can be made yet" end
  local ap = proto.attack_parameters
  local category = prototypes.item[ammo].ammo_category.name
  local mult = (ap.damage_modifier or 1) * (1 + e.force.get_ammo_damage_modifier(category))
    * (1 + e.force.get_turret_attack_modifier(proto.name))
  local rate = 60 / math.max(ap.cooldown, 1) * (1 + e.force.get_gun_speed_modifier(category))
  local list = foes(e, group)
  local seconds, incoming = fight(list, ammo, rate, mult, threat.resistances(proto))
  if not seconds then return nil, incoming .. " resists " .. ammo .. ": better ammo is needed" end
  local busy = keeping_up(e, group, ammo, rate, mult)
  local n = math.max(math.ceil(math.sqrt(incoming * seconds / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 2)
  -- (The turrets busy with what spawns don't shoot the nests: the fight lasts longer and takes their rounds too.)
  seconds = seconds * n / (n - busy)
  -- (A spare half on the rounds, and no turret with less than 10 magazines.)
  local magazines = math.max(math.ceil(seconds * rate * 1.5 / math.max(prototypes.item[ammo].magazine_size or 1, 1)), n * 10)
  local _, stand, _, _, depth = positions(e, group, ap.range)
  local cost, health = dash(e, group, stand, depth)
  if cost > (health or 0) * 0.5 and depth > 0 then
    local worst, r = nil, 0
    for _, t in ipairs(group) do if worm_range(t) > r then worst, r = t, worm_range(t) end end
    return nil, "the " .. worst.name .. " out-ranges " .. turret .. " (" .. math.floor(r) .. " against " .. math.floor(ap.range) ..
      " tiles) and no side lets me place turrets without standing in its reach for too long (about " .. math.floor(cost) ..
      " damage): artillery, a tank or a spidertron, or much better armor"
  end
  local turrets, rounds = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
  if n > TURRET_CAP then
    return nil, "too strong for " .. turret .. " with " .. ammo .. " (it would take " .. n .. " at once, over " .. TURRET_CAP ..
      "): better ammo, or artillery"
  end
  if turrets < n or rounds < magazines then
    return nil, "need " .. n .. " " .. turret .. " (have or can make " .. turrets .. ") and " .. magazines .. " " .. ammo ..
      " (have or can make " .. rounds .. ")"
  end
  return {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range}
end

-- A spidertron of ours that can take the group, or nil and why not.
local function spider_plan(rec, group)
  local e = rec.entity
  local list = e.surface.find_entities_filtered{position = e.position, radius = 80, force = e.force, type = "spider-vehicle"}
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  local why = "no spidertron of yours is near"
  for _, v in ipairs(list) do
    local driver = v.get_driver()
    if not driver or driver == e then
      defense.fill_vehicle(rec, v, {})
      local range, ammo = engineer.vehicle_range(v)
      if range <= 0 then why = "the " .. v.name .. " has no ammo"
      else
        local rate, category = 1, prototypes.item[ammo].ammo_category.name
        for _, gun in pairs(v.prototype.indexed_guns or {}) do
          local ap = gun.attack_parameters
          if H.categories_of(ap)[category] then rate = 60 / math.max(ap.cooldown, 1) break end
        end
        local mult = 1 + e.force.get_ammo_damage_modifier(category)
        local seconds, incoming = fight(foes(e, group), ammo, rate, mult, threat.resistances(v.prototype))
        if not seconds then why = incoming .. " resists " .. ammo
        elseif incoming * seconds / 2 > v.health * 0.6 then why = "the group would wreck the " .. v.name .. " with " .. ammo
        else return {vehicle = v, range = range, ammo = ammo} end
      end
    end
  end
  return nil, why
end

local function loaded_artillery(e, group)
  local reach = {}
  for _, a in ipairs(e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}) do
    if a.get_item_count() > 0 then
      local _, manual = defense.ranges(a)
      for _, t in ipairs(group) do
        if util.distance(a.position, t.position) <= manual then reach[#reach + 1] = a break end
      end
    end
  end
  return reach[1] ~= nil
end

-- A nest or worm not in the group whose reach covers the spidertron's way there (it walks straight).
local function in_the_way(e, group)
  local from, to = e.position, group[1].position
  for _, t in ipairs(group) do if util.distance(from, t.position) < util.distance(from, to) then to = t.position end end
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.sqrt(dx * dx + dy * dy)
  local mine = {}
  for _, t in ipairs(group) do mine[t.unit_number] = true end
  for _, t in ipairs(targets(e, {x = from.x + dx / 2, y = from.y + dy / 2}, len / 2 + 50)) do
    if not mine[t.unit_number] then
      local p = t.position
      local along = len > 0 and ((p.x - from.x) * dx + (p.y - from.y) * dy) / len or 0
      local ok, ap = pcall(function() return t.prototype.attack_parameters end)
      -- (Short of the last stretch, where the group's own neighbours stand.)
      if along > 0 and along < len - LINK and math.abs((p.x - from.x) * dy - (p.y - from.y) * dx) / len < math.max(ok and ap and ap.range or 0, 16) + 4 then
        return t
      end
    end
  end
end

-- How to take a group: {method, ...} or nil and why each way fails.
local function choose(rec, job, group)
  local why = {}
  if not job.no_artillery and loaded_artillery(rec.entity, group) then return {method = "artillery"} end
  why[#why + 1] = job.artillery_why or "no loaded artillery in range"
  local plan, no = turret_plan(rec, group)
  if plan then plan.method = "turrets"; return plan end
  why[#why + 1] = no
  local other = in_the_way(rec.entity, group)
  if other then plan, no = nil, "the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. " is on the spidertron's way: clear it first"
  else plan, no = spider_plan(rec, group) end
  if plan then plan.method = "spidertron"; return plan end
  why[#why + 1] = no
  return nil, table.concat(why, "; ")
end

---------------------------------------------------------------------------
-- The job

local function report(job, stopped)
  local left = 0
  for _, g in ipairs(job.groups) do left = left + #alive(g) end
  local standing = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then standing[#standing + 1] = util.pos(t.position) end end
  return {cleared = job.total - left, nests_left = left, methods = job.methods,
    turrets_placed = job.placed, turrets_recovered = job.recovered, turrets_lost = job.lost,
    ammo_used = job.ammo_used, artillery_shells_aimed = job.flares, turrets_still_standing = #standing > 0 and standing or nil,
    stopped = stopped, survivors = job.survivors, armed = job.armed,
    note = job.flares > 0 and (job.survivors and ("Survivors came after the shelling: I " ..
      (job.survivors.turrets_put_down > 0 and "put turrets down round me and picked them up after" or "kept away from them") ..
      "; fortify (urgent) if more reach the base.") or "Shelling draws the biters that are left to the guns: none reached me.") or nil}
end

local function finish(job, stopped)
  if stopped and job.total == #alive(job.all) and job.placed == 0 and job.flares == 0 then util.fail("Not cleared: " .. stopped) end
  return report(job, stopped)
end

-- The path the engineer is about to walk against nests and worms (the group's own left out when `dashing` in at it: that is what
-- the estimate counted): why not to take it, or nil. Walking away from one is never refused.
local function path_threat(rec, job, path, dashing)
  local e = rec.entity
  local mine = {}
  for _, t in ipairs(dashing and job.group or {}) do if t.valid then mine[t.unit_number] = true end end
  local points, from, far = {}, e.position, 0
  for _, waypoint in ipairs(path) do
    local to = waypoint.position
    local steps = math.max(math.ceil(util.distance(from, to) / 4), 1)
    for i = 1, steps do
      local p = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
      points[#points + 1] = p
      far = math.max(far, util.distance(e.position, p))
    end
    from = to
  end
  local others = {}
  for _, t in ipairs(targets(e, e.position, far + 50)) do if not mine[t.unit_number] then others[#others + 1] = t end end
  for _, p in ipairs(points) do
    for _, t in ipairs(others) do
      local d = util.distance(p, t.position)
      if d < reach_of(t) + 2 and d < util.distance(e.position, t.position) - 4 then
        return "the way there passes within reach of the " .. t.name .. " at " .. serpent.line(util.pos(t.position)) .. ": clear it first"
      end
    end
  end
end

-- Walks (under `current`: where jobs.path_finished looks for a job's walk): true when there; false and why when the path the
-- pathfinder gave isn't safe (`check`).
local function walk(rec, job, to, check, dashing)
  local sub = job.current
  if not sub or util.distance(sub.target, to) > 2 then sub = {target = {x = to.x, y = to.y}, radius = 2}; job.current = sub end
  if jobs.kinds.walk.tick(rec, sub) then job.current = nil; engineer.halt(rec); return true end
  local path = sub.walk and sub.walk.path
  if check and path and sub.checked ~= path then
    sub.checked = path
    local why = path_threat(rec, job, path, dashing)
    if why then job.current = nil; engineer.halt(rec); return false, why end
  end
  return false
end

local function ground(e, p)
  return e.surface.find_non_colliding_position("character", p, 12, 0.5) or p
end

local function away(from, toward, distance)
  local x, y = toward.x - from.x, toward.y - from.y
  local len = math.sqrt(x * x + y * y)
  if len < 0.1 then x, y, len = -1, 0, 1 end
  return {x = from.x + x / len * distance, y = from.y + y / len * distance}
end

local function place(rec, job, plan)
  local e = rec.entity
  local at, toward = job.at, job.first
  local ux, uy = toward.x - at.x, toward.y - at.y
  local len = math.max(math.sqrt(ux * ux + uy * uy), 0.1)
  ux, uy = ux / len, uy / len
  job.turrets, job.loaded = {}, 0
  local per_row = math.ceil(plan.n / 2)
  for i = 0, plan.n - 1 do
    if e.get_item_count(plan.turret) == 0 then break end
    local side, row = (i % per_row - (per_row - 1) / 2) * 2.2, math.floor(i / per_row) * -2.2
    local ideal = {x = at.x - uy * side + ux * row, y = at.y + ux * side + uy * row}
    local spot = e.surface.find_non_colliding_position(plan.proto, ideal, 4, 0.5, true)
    if spot and util.can_build(e.surface, e.force, plan.proto, spot, 0) then
      local t = e.surface.create_entity{name = plan.proto, position = spot, force = e.force, raise_built = true}
      if t then
        e.remove_item{name = plan.turret, count = 1}
        job.turrets[#job.turrets + 1] = t
        job.placed = job.placed + 1
        local inv = t.get_inventory(defines.inventory.turret_ammo)
        job.loaded = job.loaded + util.move_from(e, inv, plan.ammo, nil, plan.each)
      end
    end
  end
  return #job.turrets
end

local function standing(job)
  local out = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then out[#out + 1] = t end end
  job.lost = job.lost + #(job.turrets or {}) - #out
  job.turrets = out
  return out
end

local function next_stage(job, stage) job.stage, job.current = stage, nil end

-- Biters come, or acid burns under it: strafe like the evade reaction does (defense.kite), but never deeper into a nest's or
-- worm's reach. Returns the direction, or nil to go on with what it was doing.
local function dodge(rec, job)
  local e = rec.entity
  local units = {}
  for _, u in ipairs(defense.hostile_near(e, 14)) do if u.type ~= "turret" and u.type ~= "unit-spawner" then units[#units + 1] = u end end
  local fires = H.hazards(e)
  if #units == 0 and H.burning(fires, e.position, 1.6) == 0 then return nil end
  rec.defense = rec.defense or {}
  local direction
  if #units > 0 then direction = defense.kite(rec, units)
  elseif job.safe then direction = H.step_toward(e, job.safe.x - e.position.x, job.safe.y - e.position.y, fires) end
  if not direction then return nil end
  local a = direction / 16 * 2 * math.pi
  local ahead = {x = e.position.x + math.sin(a) * 6, y = e.position.y - math.cos(a) * 6}
  for _, t in ipairs(targets(e, e.position, 60)) do
    local d = util.distance(ahead, t.position)
    if d < reach_of(t) + 2 and d < util.distance(e.position, t.position) then return nil end
  end
  return direction
end

local function move(rec, job)
  if game.tick % 5 == 0 then job.dodge = dodge(rec, job) end
  if job.dodge then
    job.current, job.walked_off = nil, nil
    rec.entity.walking_state = {walking = true, direction = job.dodge}
    job.dodged = (job.dodged or 0) + 1
    return true
  end
end

local stages = {}

function stages.pick(rec, job)
  local group
  for _, g in ipairs(job.groups) do
    local left = alive(g)
    if #left > 0 then group = left break end
  end
  if not group then return finish(job) end
  local plan, why = choose(rec, job, group)
  if not plan then return finish(job, why) end
  job.group, job.plan, job.since = group, plan, game.tick
  job.methods[plan.method] = true
  local d = util.pos(group[1].position)
  job.describe = "clearing the nests at " .. serpent.line(d) .. " with " .. plan.method
  if plan.method == "artillery" then next_stage(job, "artillery")
  elseif plan.method == "spidertron" then next_stage(job, "board")
  else next_stage(job, "prepare") end
end

-- After the shells: what is left of the nest comes for the guns and for whoever stands near. Turrets put down round the engineer
-- when they come close (and picked up once it's calm), and kept at a distance.
function stages.guard(rec, job)
  local e = rec.entity
  move(rec, job)
  if not job.dodge then e.walking_state = {walking = false} end
  if game.tick % 30 ~= 0 then return end
  local nearest, nd
  for _, u in ipairs(defense.hostile_near(e, 50)) do
    local d = util.distance(e.position, u.position)
    if u.type ~= "turret" and u.type ~= "unit-spawner" and (not nd or d < nd) then nearest, nd = u, d end
  end
  if nearest then
    job.quiet_since = game.tick
    job.survivors = job.survivors or {turrets_put_down = 0}
    if nd < 30 and not job.guard_turrets then
      local had = {}
      for unit in pairs(rec.built or {}) do had[unit] = true end
      for _ = 1, 2 do H.drop_turrets(rec, nearest.position) end
      job.guard_turrets = {}
      for unit, t in pairs(rec.built or {}) do if not had[unit] then job.guard_turrets[#job.guard_turrets + 1] = t end end
      table.sort(job.guard_turrets, function(a, b) return a.unit_number < b.unit_number end)
      job.survivors.turrets_put_down = #job.guard_turrets
    end
  end
  if game.tick - job.quiet_since < CALM and game.tick - job.guard_since < 3 * CALM then return end
  for _, t in ipairs(job.guard_turrets or {}) do if t.valid then e.mine_entity(t) end end
  job.guard_turrets = nil
  next_stage(job, "pick")
end

function stages.artillery(rec, job)
  local left = alive(job.group)
  if #left == 0 then
    job.guard_since, job.quiet_since, job.safe = game.tick, game.tick, nil
    next_stage(job, "guard")
    return
  end
  if game.tick < (job.next_flare or 0) then return end
  if game.tick - job.since > GROUP_TICKS then job.no_artillery, job.artillery_why = true, "the artillery didn't finish them" next_stage(job, "pick") return end
  -- One flare at a time, the nests in turn (one still standing after its shell gets another).
  job.aim = (job.aim or 0) % #left + 1
  local ok, result = pcall(defense.artillery, rec, {mode = "fire", x = left[job.aim].position.x, y = left[job.aim].position.y})
  if not ok then
    job.no_artillery, job.artillery_why = true, type(result) == "string" and result or "the artillery can't fire there"
    next_stage(job, "pick")
    return
  end
  job.flares = job.flares + (result.flares or 0)
  job.next_flare = game.tick + 600
end

function stages.prepare(rec, job)
  local e, plan = rec.entity, job.plan
  if e.crafting_queue_size > 0 then return end
  for _, want in ipairs({{plan.turret, plan.n}, {plan.ammo, plan.n * plan.each}}) do
    local short = want[2] - e.get_item_count(want[1])
    if short > 0 and H.craft(rec, want[1], short, true) > 0 then return end
  end
  job.at, job.stand, job.safe, job.first = nil, nil, nil, nil
  local at, stand, safe, first = positions(e, job.group, plan.range)
  job.at, job.stand, job.safe, job.first = at, ground(e, stand), ground(e, safe), {x = first.position.x, y = first.position.y}
  next_stage(job, "muster")
end

-- Out of every reach on the side it will go in from.
function stages.muster(rec, job)
  local there, why = walk(rec, job, job.safe, true)
  if why then return finish(job, why) end
  if there then next_stage(job, "approach") end
end

-- Badly hurt on the way in: back out, then say so.
local function hurt(rec, job)
  local e = rec.entity
  if e.health >= e.max_health * 0.35 then return false end
  job.flee_why = "I was getting badly hurt going in: better armor, artillery or a tank"
  next_stage(job, "flee")
  return true
end

function stages.flee(rec, job)
  if walk(rec, job, job.safe) then return finish(job, job.flee_why) end
end

function stages.approach(rec, job)
  if hurt(rec, job) then return end
  local there, why = walk(rec, job, job.stand, true, true)
  if why then return finish(job, why) end
  if not there then return end
  if place(rec, job, job.plan) == 0 then return finish(job, "no turret could be placed near the nests") end
  job.progress, job.health = game.tick, nil
  next_stage(job, "wait")
end

function stages.wait(rec, job)
  local e = rec.entity
  if not move(rec, job) then
    local there = job.walked_off or walk(rec, job, job.safe)
    job.walked_off = there or nil
    if there then e.walking_state = {walking = false} end
  end
  if game.tick % 30 ~= 0 then return end
  local turrets = standing(job)
  if #turrets == 0 then return finish(job, "all the turrets there were destroyed") end
  local health, in_range = 0, 0
  for _, t in ipairs(alive(job.group)) do
    for _, turret in ipairs(turrets) do
      if util.distance(turret.position, t.position) <= job.plan.range then
        health, in_range = health + t.health, in_range + 1
        break
      end
    end
  end
  if in_range == 0 then next_stage(job, "recover") return end
  -- (Out of rounds: picked up, loaded again and put back, a few times at most.)
  local rounds = 0
  for _, t in ipairs(turrets) do rounds = rounds + t.get_inventory(defines.inventory.turret_ammo).get_item_count() end
  if rounds == 0 then
    job.dry = (job.dry or 0) + 1
    if job.dry > 3 then job.stalled = 2 end
    next_stage(job, "recover")
    return
  end
  if not job.health or health < job.health - 1 then job.health, job.progress = health, game.tick end
  if game.tick - job.progress > NO_PROGRESS then
    job.stalled = (job.stalled or 0) + 1
    next_stage(job, "recover")
  end
  -- Badly hurt while waiting: further off.
  if e.health < e.max_health * 0.4 then job.safe, job.walked_off = ground(e, away(job.first, job.safe, 70)), nil end
end

function stages.recover(rec, job)
  job.walked_off = nil
  if hurt(rec, job) then return end
  local there, why = walk(rec, job, job.stand, true, true)
  if why then return finish(job, why) end
  if not there then return end
  local e, plan = rec.entity, job.plan
  local left = 0
  for _, t in ipairs(standing(job)) do
    left = left + t.get_inventory(defines.inventory.turret_ammo).get_item_count()
    if e.mine_entity(t) then job.recovered = job.recovered + 1
    else left = left - t.get_inventory(defines.inventory.turret_ammo).get_item_count() end
  end
  job.ammo_used = job.ammo_used + job.loaded - left
  standing(job) -- (the ones picked up are gone from the list)
  job.lost = job.placed - job.recovered - #job.turrets
  if (job.stalled or 0) >= 2 then return finish(job, "the turrets stopped making headway with " .. plan.ammo) end
  next_stage(job, "pick")
end

function stages.board(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not v.valid then return finish(job, "the spidertron is gone") end
  if not walk(rec, job, v.position) then return end
  v.set_driver(e)
  if v.get_driver() ~= e then return finish(job, "couldn't get into the " .. v.name) end
  job.full = v.health
  next_stage(job, "ride")
end

function stages.ride(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not (v.valid and e.vehicle == v) then return finish(job, "the spidertron is gone") end
  local left = alive(job.group)
  local function out(why)
    e.shooting_state = {state = defines.shooting.not_shooting}
    v.autopilot_destination = nil
    v.set_driver(nil)
    return why and finish(job, why)
  end
  if #left == 0 then out(); next_stage(job, "pick") return end
  if v.health < job.full * 0.4 then return out("the " .. v.name .. " was getting wrecked") end
  if game.tick - job.since > GROUP_TICKS then return out("the " .. v.name .. " didn't finish them") end
  local target = left[1]
  for _, t in ipairs(left) do if util.distance(v.position, t.position) < util.distance(v.position, target.position) then target = t end end
  local d = util.distance(v.position, target.position)
  if d > job.plan.range * 0.85 then
    if game.tick % 30 == 0 then v.autopilot_destination = away(target.position, v.position, job.plan.range * 0.75) end
  else v.autopilot_destination = nil end
  if d <= job.plan.range then e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position} end
  if select(1, engineer.vehicle_range(v)) <= 0 then return out("the " .. v.name .. " ran out of ammo") end
end

jobs.kinds.clear = {
  start = function(_, args) return args end,
  tick = function(rec, job) return stages[job.stage](rec, job) end,
}

-- The `clear` tool.
function M.tool(rec, args)
  local e = rec.entity
  local named = args.x ~= nil or args.y ~= nil
  if named and (type(args.x) ~= "number" or type(args.y) ~= "number") then util.fail("x and y must both be numbers") end
  local center = named and {x = args.x, y = args.y} or home(rec)
  local radius = args.radius or (args.polluted and SCAN) or (named and POINT_RADIUS) or BASE_RADIUS
  local list = targets(e, center, math.min(radius, SCAN), not named, args.polluted)
  if #list == 0 then
    util.fail("No enemy nests or worms " .. (args.polluted and "that your pollution reaches " or "") .. "within " .. radius .. " tiles of " ..
      serpent.line(util.pos(center)) .. (named and "" or " (charted ground)"))
  end
  local found = groups(list, e.position)
  local spawners, worms = counts(list)
  local job = {groups = found, all = list, total = #list, stage = "pick", methods = {}, placed = 0, recovered = 0, lost = 0,
    ammo_used = 0, flares = 0}
  job.describe = "clearing " .. spawners .. " nests and " .. worms .. " worms"
  -- The loadout first (`arm`), with turrets and their ammo from the chests near or pinged, so what is in them counts.
  local arm_args = {more = {turrets = TURRET_CAP, turret_ammo = math.ceil(CHEST_ROUNDS / TURRET_CAP)}}
  local fetch = not (rec.starter or rec.held_order) and #defense.kit.fetch_plan(rec, arm_args.more) > 0
  if fetch then
    local arming = defense.arm_up(rec, arm_args)
    job.kind = "clear"
    rec.job.then_job = job
    return {started = job.describe .. " (arming from my chests first)", spawners = spawners, worms = worms, groups = #found,
      fetching = arming.fetching,
      note = "I fetch the gear first and only then judge the fight; job_done says what was cleared, job_failed what is missing."}
  end
  defense.arm_up(rec, arm_args)
  local plan, why = choose(rec, job, found[1])
  if not plan then
    util.fail("Not started, the nearest group (at " .. serpent.line(util.pos(found[1][1].position)) .. ", " .. #found[1] ..
      " nests and worms) can't be beaten with what I have: " .. why)
  end
  local started = jobs.start(rec, "clear", job)
  started.spawners, started.worms, started.groups = spawners, worms, #found
  started.first = {at = util.pos(found[1][1].position), method = plan.method, turrets = plan.n, ammo = plan.ammo}
  started.automation = "I fight it myself (turrets placed, loaded and picked up by hand); job_done says what was cleared and what it cost."
  return started
end

return M
