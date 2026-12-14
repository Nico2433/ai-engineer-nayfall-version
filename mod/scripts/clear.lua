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

local function damage_per_second(proto, resist)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return 0 end
  local sum = 0
  for kind, amount in pairs(threat.attack(proto).damage) do sum = sum + threat.after(amount, resist[kind]) end
  return sum * (ap.damage_modifier or 1) * 60 / math.max(ap.cooldown or 60, 1)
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
  local n = math.max(math.ceil(math.sqrt(incoming * seconds / proto.get_max_health()) * MARGIN), 2)
  -- (A spare half on the rounds, and no turret with less than 10 magazines.)
  local magazines = math.max(math.ceil(seconds * rate * 1.5 / math.max(prototypes.item[ammo].magazine_size or 1, 1)), n * 10)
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

-- A nest or worm not in the group whose reach covers the straight way there (walking or riding past it isn't in the estimate).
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
  local other = in_the_way(rec.entity, group)
  if other then
    why[#why + 1] = "the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. " is on the way: clear it first"
    return nil, table.concat(why, "; ")
  end
  local plan, no = turret_plan(rec, group)
  if plan then plan.method = "turrets"; return plan end
  why[#why + 1] = no
  plan, no = spider_plan(rec, group)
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
    stopped = stopped,
    note = job.flares > 0 and "Shelling draws the biters that are left to the guns and to me: fortify there (urgent) if they come." or nil}
end

local function finish(job, stopped)
  if stopped and job.total == #alive(job.all) and job.placed == 0 and job.flares == 0 then util.fail("Not cleared: " .. stopped) end
  return report(job, stopped)
end

-- (Under `current`: where jobs.path_finished looks for a job's walk.)
local function walk(rec, job, to)
  local sub = job.current
  if not sub or util.distance(sub.target, to) > 2 then sub = {target = {x = to.x, y = to.y}, radius = 2}; job.current = sub end
  if jobs.kinds.walk.tick(rec, sub) then job.current = nil; engineer.halt(rec); return true end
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

local function enemy_reach(group)
  local reach = 0
  for _, t in ipairs(group) do
    local ok, ap = pcall(function() return t.prototype.attack_parameters end)
    reach = math.max(reach, ok and ap and ap.range or 0)
  end
  return reach
end

-- Where the turrets go (just inside their range of the group's nearest), where the hands stand, and where to wait.
local function positions(e, group, range)
  local first = group[1]
  for _, t in ipairs(group) do
    if util.distance(e.position, t.position) < util.distance(e.position, first.position) then first = t end
  end
  local at = away(first.position, e.position, range - 3)
  local stand = ground(e, away(first.position, e.position, range + 2))
  local safe = ground(e, away(first.position, e.position, math.max(enemy_reach(group) + 12, util.NEST_CLEARANCE + 4)))
  return at, stand, safe, first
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

function stages.artillery(rec, job)
  local left = alive(job.group)
  if #left == 0 then next_stage(job, "pick") return end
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
  job.at, job.stand, job.safe, job.first = at, stand, safe, {x = first.position.x, y = first.position.y}
  next_stage(job, "approach")
end

function stages.approach(rec, job)
  if not walk(rec, job, job.stand) then return end
  if place(rec, job, job.plan) == 0 then return finish(job, "no turret could be placed near the nests") end
  job.progress, job.health = game.tick, nil
  next_stage(job, "wait")
end

function stages.wait(rec, job)
  local e = rec.entity
  local there = job.walked_off or walk(rec, job, job.safe)
  job.walked_off = there or nil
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
  if not walk(rec, job, job.stand) then return end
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
  local plan, why = choose(rec, job, found[1])
  if not plan then
    util.fail("Not started, the nearest group (at " .. serpent.line(util.pos(found[1][1].position)) .. ", " .. #found[1] ..
      " nests and worms) can't be beaten with what I have: " .. why)
  end
  job.describe = "clearing " .. spawners .. " nests and " .. worms .. " worms"
  local started = jobs.start(rec, "clear", job)
  started.spawners, started.worms, started.groups = spawners, worms, #found
  started.first = {at = util.pos(found[1][1].position), method = plan.method, turrets = plan.n, ammo = plan.ammo}
  started.automation = "I fight it myself (turrets placed, loaded and picked up by hand); job_done says what was cleared and what it cost."
  return started
end

return M
