-- Clear: scanning for the groups to take on (nests, worms, forces), the fight estimate's inputs and the summary.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local M = require("scripts.combat.clear_shared")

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
local PUDDLE = 1.5              -- on spit damage to someone on the move: its puddles and stickers slow them down (a crude allowance)
local CALM = 10 * 60          -- no biter near this long after the shells: the survivors aren't coming
local function hostile(force, entity) return entity.force ~= force and force.is_enemy(entity.force) end
-- Spawners and worms (any mod's: enemy `unit-spawner` and `turret` entities) round `center`.
local function targets(e, center, radius, charted, polluted)
  local out = {}
  for _, t in ipairs(e.surface.find_entities_filtered{position = center, radius = radius, type = enemies.BASE_TYPES}) do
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
      local theirs = threat.resistances(unit)
      local per_shot = threat.per_shot(info, theirs, mult) + threat.over_time(info, theirs, mult) / per_second
      local interval = c.min + (c.max - c.min) * evolution -- (min: at evolution 0, the longer one)
      busy = busy + math.ceil(unit.get_max_health() / math.max(per_shot, 0.1)) / per_second * 60 / math.max(interval, 1)
    end
  end
  return busy
end
-- What healing items add to the damage it can take over `seconds` (one use each half second, as engineer.care eats them).
local function healing(e, seconds)
  local uses, total = math.floor(seconds * 2) + 1, 0
  for _, h in ipairs(threat.heal_items()) do
    local n = math.min(e.get_item_count(h.name), uses)
    total, uses = total + n * h.heal, uses - n
  end
  return total
end
local function damage_per_second(proto, resist, moving)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return 0 end
  local attack = threat.attack(proto)
  -- (A spit's cooldown says nothing of how often it lands: measured on the base worms, a hit every 1.5 to 3 seconds.)
  -- `moving`: what it costs someone who has to run through it.
  local stream = ap.type == "stream"
  local mult = ap.damage_modifier or 1
  return (threat.per_shot(attack, resist, mult) * 60 / math.max(ap.cooldown or 60, stream and SPIT_TICKS or 1)
    + threat.over_time(attack, resist, mult)) * (moving and stream and PUDDLE or 1)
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
    if worm_range(t) > util.distance(stand, t.position) then damage = damage + damage_per_second(t.prototype, resist, true) * seconds end
  end
  local shield = armor.valid_for_read and armor.grid and armor.grid.shield or 0
  return damage, e.health + shield + healing(e, seconds)
end
-- Seconds one gun takes for all of `list` (ammo's damage after resistances, at `per_second` shots, damage times `mult`), the
-- damage a second they deal to a body with `resist` and what their deaths do to one right by them; or nil and the enemy the
-- ammo can't hurt.
local function fight(list, ammo, per_second, mult, resist, moving)
  local info, seconds, incoming, blasts = threat.ammo(ammo), 0, 0, 0
  for _, f in ipairs(list) do
    local theirs = threat.resistances(f.proto)
    local dps = threat.per_shot(info, theirs, mult) * per_second + threat.over_time(info, theirs, mult)
    if dps < 0.5 * per_second then return nil, f.proto.name end
    seconds = seconds + f.n * f.proto.get_max_health() / dps
    incoming = incoming + f.n * damage_per_second(f.proto, resist, moving)
    -- (Only what bites is right by it when it dies.)
    local ok, ap = pcall(function() return f.proto.attack_parameters end)
    if f.proto.type == "unit" and ok and ap and ap.range < 4 then
      local death = threat.death(f.proto)
      if death.radius >= ap.range then
        blasts = blasts + f.n * (threat.per_shot(death, resist) + threat.over_time(death, resist))
      end
    end
  end
  return seconds, incoming, blasts
end
local function craftable(e, name)
  local recipe = e.force.recipes[name]
  return (recipe and recipe.enabled) and e.get_craftable_count(name) or 0
end

return {BASE_RADIUS = BASE_RADIUS, CALM = CALM, CHEST_ROUNDS = CHEST_ROUNDS, GROUP_TICKS = GROUP_TICKS, LINK = LINK, MARGIN = MARGIN, NO_PROGRESS = NO_PROGRESS, POINT_RADIUS = POINT_RADIUS, SCAN = SCAN, SIGHT = SIGHT, TURRET_CAP = TURRET_CAP, alive = alive, counts = counts, craftable = craftable, dash = dash, fight = fight, foes = foes, groups = groups, healing = healing, home = home, hostile = hostile, keeping_up = keeping_up, positions = positions, reach_of = reach_of, targets = targets, worm_range = worm_range}
