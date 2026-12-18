-- Extermination (the `clear` job): the enemy nests and worms round a point (or the ones the base's pollution reaches) are cleared
-- with what there is, in this order per group: artillery flares from range, turret creep (loaded turrets put just inside their range,
-- left to fire, picked up again, moved on), a spidertron, a car or tank, or on foot (one nest with at most the smallest worms). A group is only taken on when the estimate says it can be beaten (enemy
-- health and damage, read from the prototypes with their resistances, against the turrets and ammo there are); else it says what
-- is missing. Turrets are placed and loaded by the engineer's own hands.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local vehicle = require("scripts.combat.vehicle")
local memory = require("scripts.crew.memory")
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

-- The turret creep plan for a group, or nil and why not.
-- What a group is expected to bring, for weighing turrets and their ammo: its members and what the nests spawn, by family; the turrets
-- are put facing the nest, so their arcs count as facing the threat.
-- How far apart creeping turrets stand: close, unless the enemies splash (then a splash diameter between centers, within what the rows allow).
function M.gap_for(expect)
  local splash = threat.splash(expect.enemies)
  -- (Spacing them for the splash was measured to lose turrets, as in fortify: the gap stays close; the splash is reported.)
  return 2.2 + 0 * splash
end

local function expect_of(e, group, reach_first)
  local list = {}
  for _, f in ipairs(foes(e, group)) do list[#list + 1] = threat.entry(f.proto, f.n) end
  return {enemies = list, bearing = true, reach_first = reach_first}
end

-- Electric turrets (lasers, tesla) held, in the chests the engineer may take from, or makeable, that reach past `reach` - said when an ammo
-- turret is out-ranged, since they need a power supply at the nest and the engineer carries none that far ("nothing portable").
local function electric_note(rec, reach)
  local e = rec.entity
  local names = {}
  for name, item in pairs(prototypes.item) do
    local placed = item.place_result
    if placed and placed.type == "electric-turret" and not item.hidden then names[#names + 1] = name end
  end
  table.sort(names)
  local have = {}
  for _, c in ipairs(jobs.allowed_chests(rec)) do
    for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do have[st.name] = true end
  end
  local out = {}
  for _, n in ipairs(names) do
    local ok, ap = pcall(function() return prototypes.item[n].place_result.attack_parameters end)
    local recipe = e.force.recipes[n]
    if ok and ap and (ap.range or 0) > reach and (e.get_item_count(n) > 0 or have[n] or (recipe and recipe.enabled)) then
      out[#out + 1] = n .. " (reach " .. math.floor(ap.range) .. ")"
    end
  end
  if #out == 0 then return "" end
  return "; " .. table.concat(out, ", ") .. " would out-reach it, but electric turrets need a power supply on the spot and I carry none that far (a pole line or portable power to the nest first)"
end

local function turret_plan(rec, group)
  local e = rec.entity
  local held = function(n) return e.get_item_count(n) end
  local expect = expect_of(e, group, true)
  local turret, turret_why = H.item_for(e.force, "ammo-turret", held, e, nil, expect)
  if not turret then return nil, "no gun turret can be made yet" end
  local proto = prototypes.item[turret].place_result
  local cats = H.categories_of(proto.attack_parameters)
  local vs = {force = e.force, ap = proto.attack_parameters, enemies = expect.enemies, turret = proto.name}
  local ammo = H.best_ammo(e, cats, 10, vs) or H.craftable_ammo(e, cats) or H.best_ammo(e, cats, nil, vs) or H.makeable_ammo(e.force, cats)
  if not ammo then return nil, "no ammo for " .. turret .. " can be made yet" end
  local ap = proto.attack_parameters
  -- Out-ranged by a worm, trade damage for reach when an ammo held reaches past it: the range an ammo gives is the turret's times its
  -- range modifier.
  local reach_note
  local worm_reach = 0
  for _, t in ipairs(group) do worm_reach = math.max(worm_reach, worm_range(t)) end
  local function range_of(a) return ap.range * (threat.ammo(a).range_mod or 1) end
  if worm_reach > range_of(ammo) then
    local far, far_r
    for _, a in ipairs(H.ammo_names()) do
      if cats[a.category] and e.get_item_count(a.name) >= 10 and threat.blast(a.name) == 0 and range_of(a.name) > (far_r or range_of(ammo)) then
        far, far_r = a.name, range_of(a.name)
      end
    end
    if far then
      reach_note = ammo .. " reaches " .. math.floor(range_of(ammo)) .. ", " .. far .. " " .. math.floor(far_r) .. " (past the " .. math.floor(worm_reach) .. " of the worms)"
      ammo = far
    end
  end
  ap = setmetatable({range = range_of(ammo)}, {__index = ap})
  if (ap.min_range or 0) > ap.range - 8 then
    return nil, turret .. " can't hit closer than " .. math.floor(ap.min_range) .. " tiles: no good against a nest it has to creep up on"
  end
  local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
  local mult, rate = stats.mult, stats.rate
  local list = foes(e, group)
  local seconds, incoming, blasts = fight(list, ammo, rate, mult, threat.resistances(proto))
  if not seconds then return nil, incoming .. " resists " .. ammo .. ": better ammo is needed" end
  local busy = keeping_up(e, group, ammo, rate, mult)
  local n = math.max(math.ceil(math.sqrt(incoming * seconds / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 2)
  -- (What bites them blows up against them: spread over the turrets, a row of them taking each blast.)
  if blasts / n * 3 > proto.get_max_health() then
    n = math.ceil(blasts * 3 / proto.get_max_health())
  end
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
      " damage): artillery, a tank or a spidertron, or much better armor" .. electric_note(rec, r)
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
  return {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range, why = reach_note,
    seconds = seconds, cost = cost, depth = depth, choice = turret_why, gap = M.gap_for(expect), splash = threat.splash(expect.enemies)}
end

-- How far a vehicle stays from what it shoots at with this gun: well inside its range, past a worm's reach where the gun allows.
local function standoff(range, reach, min)
  return math.max(math.min(math.max(range * 0.8, reach + 2), range - 2), (min or 0) + 3, 8)
end

-- The loaded gun of a vehicle that takes the group soonest without wrecking it: {vehicle, range, ammo, gun}, or nil and why not.
local function vehicle_gun(rec, group, v)
  local e = rec.entity
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local guns = v.prototype.indexed_guns
  local best, why = nil, "the " .. v.name .. " has no ammo"
  for i = 1, inv and guns and #inv or 0 do
    local gun, slot = guns[i], inv[i]
    -- (An area gun only when its blast stays clear of the vehicle at the distance it fights from.)
    local blast = gun and slot.valid_for_read and threat.blast(slot.name) or 0
    if gun and slot.valid_for_read and (blast == 0 or standoff(gun.attack_parameters.range, 0, gun.attack_parameters.min_range) >= blast + 2) then
      local ap = gun.attack_parameters
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming = fight(foes(e, group), slot.name, rate, mult, threat.resistances(v.prototype))
      if not seconds then why = incoming .. " resists " .. slot.name
      elseif incoming * seconds / 2 > v.health * 0.6 then why = "the group would wreck the " .. v.name .. " with " .. slot.name
      elseif seconds * rate * 1.5 > (slot.count + e.get_item_count(slot.name)) * math.max(prototypes.item[slot.name].magazine_size or 1, 1) then
        why = "not enough " .. slot.name .. " for the " .. v.name
      elseif not best or seconds < best.seconds then
        best = {vehicle = v, range = ap.range, ammo = slot.name, gun = i, seconds = seconds, min = ap.min_range or 0, blast = blast,
          loss = incoming * seconds / 2 / v.health}
      end
    end
  end
  return best, why
end

-- The vehicle of ours (cars, tanks, spidertrons) that takes the group losing the least of its health (its guns against their
-- resistances, their damage against its own), or nil and why not.
-- `only`: the vehicle the owner named (its name, or what it called one of its own): no other is considered.
local function vehicle_plan(rec, group, only)
  local e = rec.entity
  local list = e.surface.find_entities_filtered{position = e.position, radius = only and 300 or 80, force = e.force, type = {"car", "spider-vehicle"}}
  if only then
    local known = memory.vehicle(rec, only)
    local key = only:lower()
    local keep = {}
    for _, v in ipairs(list) do
      if (known and known.entity == v) or v.name:lower():find(key, 1, true) then keep[#keep + 1] = v end
    end
    list = keep
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  local why, best, others = "no car, tank or spidertron of yours is near", nil, {}
  local enemies = threat.enemies(e.surface, e.force, group[1].position, 40)
  for _, v in ipairs(list) do
    local driver = v.get_driver()
    if not driver or driver == e then
      local fuel = v.get_fuel_inventory()
      local fuelled = not fuel or not fuel.is_empty()
      for _, stack in ipairs(e.get_main_inventory().get_contents()) do
        fuelled = fuelled or (fuel ~= nil and prototypes.item[stack.name].fuel_value > 0 and fuel.can_insert{name = stack.name})
      end
      if not fuelled then why = "the " .. v.name .. " has no fuel"
      else
        -- (Its guns are fed from the pack: where `arm` loaded every magazine of a kind, half comes out of its own gun.)
        local main, own = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)
        for i = 1, #own do
          if own[i].valid_for_read and own[i].count > 1 and main.get_item_count(own[i].name) == 0 then
            main.insert{name = own[i].name, count = math.floor(own[i].count / 2), quality = own[i].quality}
            own[i].count = own[i].count - math.floor(own[i].count / 2)
          end
        end
        defense.fill_vehicle(rec, v, enemies)
        local plan, no = vehicle_gun(rec, group, v)
        if not plan then why = no
        else
          others[#others + 1] = v.name .. " " .. string.format("%.1f s, %.1f%% of its health lost", plan.seconds, plan.loss * 100)
          if not best or plan.loss < best.loss or (plan.loss == best.loss and plan.seconds < best.seconds) then best = plan end
        end
      end
    end
  end
  if best and #others > 1 then best.why = best.vehicle.name .. " chosen (" .. table.concat(others, "; ") .. ")" end
  return best, why
end

-- The smallest worm there is (the shortest reach among turret-type enemies' prototypes).
local function smallest_worm()
  local least
  for _, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "turret"}}) do
    local ap = p.attack_parameters
    if ap and ap.range and (not least or ap.range < least) then least = ap.range end
  end
  return least or 0
end

-- On foot: only one nest, with at most two of the smallest worms, and only when what it wears, carries and can eat covers the damage.
local function foot_plan(rec, group)
  local e = rec.entity
  local spawners, worms = counts(group)
  local least = smallest_worm()
  for _, t in ipairs(group) do
    if worm_range(t) > least then return nil, "on foot: not against the " .. t.name .. " (small worms at most)" end
  end
  if spawners > 1 or worms > 2 then return nil, "on foot: only one nest with a small worm or two, this group is bigger" end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = armor.valid_for_read and armor.grid and armor.grid.shield or 0
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best, why = nil, "on foot: no loaded gun"
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gun.prototype.attack_parameters
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming, blasts = fight(foes(e, group), slot.name, rate, mult, resist, true)
      if seconds then
        -- (What the nest spawns meanwhile takes its share of the shots, as with turrets.)
        local busy = keeping_up(e, group, slot.name, rate, mult)
        seconds = seconds / math.max(1 - busy, 0.01)
        -- (On foot it shoots what comes before it bites: half their deaths happen by it.)
        local cost = incoming * seconds / 2 + blasts / 2
        local budget = e.health + shield + healing(e, seconds)
        local rounds = (slot.count + e.get_item_count(slot.name)) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        if busy >= 0.7 then why = "on foot: the nest spawns faster than " .. gun.name .. " kills"
        elseif cost * MARGIN > budget * 0.6 then
          why = "on foot: about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing"
        elseif rounds < seconds * rate * 1.5 then why = "on foot: not enough " .. slot.name
        elseif not best or seconds < best.seconds then best = {gun = i, range = ap.range, ammo = slot.name, seconds = seconds} end
      else why = "on foot: " .. incoming .. " resists " .. slot.name end
    end
  end
  return best, why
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
---------------------------------------------------------------------------
-- Enemies that roam: units, spider units and segmented units belong to no nest group, so nothing above counts them, and one big one
-- on the way killed an engineer that had planned 9 turrets for the nest it was going to.

local ROAMER_TYPES = {"unit", "spider-unit", "segmented-unit"}
local ROAMER_SEEN = 45   -- tiles from a point of the route that roaming enemies are looked for

-- The hostile mobile things within `radius` of `at`.
local function roamers(e, at, radius)
  local out = {}
  for _, u in ipairs(e.surface.find_entities_filtered{position = at, radius = radius, type = ROAMER_TYPES}) do
    if hostile(e.force, u) then out[#out + 1] = u end
  end
  return out
end

-- Whether the engineer on foot comes through meeting `units` (nothing spawns more): nil when it does, else why not. The guns it has
-- loaded against their resistances, what they deal to its armor, over the time it takes, against its health, shield and healing.
local function outmatched(rec, units)
  local e = rec.entity
  if #units == 0 or e.vehicle then return nil end
  local by, list = {}, {}
  for _, u in ipairs(units) do
    local f = by[u.name]
    if not f then f = {proto = u.prototype, n = 0}; by[u.name] = f; list[#list + 1] = f end
    f.n = f.n + 1
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = armor.valid_for_read and armor.grid and armor.grid.shield or 0
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local why = "no loaded gun against them"
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gun.prototype.attack_parameters
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming, blasts = fight(list, slot.name, rate, mult, resist, true)
      if seconds then
        local cost = incoming * seconds / 2 + blasts / 2
        local budget = e.health + shield + healing(e, seconds)
        local rounds = (slot.count + e.get_item_count(slot.name)) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        if cost * MARGIN <= budget * 0.6 and rounds >= seconds * rate * 1.5 then return nil end
        why = "about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing with " .. gun.name
      else why = incoming .. " resists " .. slot.name end
    end
  end
  return why
end

local function describe_units(units)
  local by, names = {}, {}
  for _, u in ipairs(units) do
    if not by[u.name] then by[u.name] = 0; names[#names + 1] = u.name end
    by[u.name] = by[u.name] + 1
  end
  table.sort(names)
  for i, n in ipairs(names) do names[i] = by[n] .. " " .. n end
  return table.concat(names, ", ")
end

-- The straight way from the engineer to `to`, roaming enemies within ROAMER_SEEN of it, group by group along it: why it isn't
-- safe on foot, or nil.
local function route_threat(rec, to, ignore)
  local e = rec.entity
  if e.vehicle then return nil end
  local from = e.position
  local d = util.distance(from, to)
  local steps = math.max(math.ceil(d / 25), 1)
  local seen = {}
  for i = 0, steps do
    local p = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    local near = {}
    for _, u in ipairs(roamers(e, p, ROAMER_SEEN)) do
      -- (What stands at the nest itself is part of the nest's own estimate.)
      if not seen[u.unit_number] and util.distance(u.position, to) > 40 and not (ignore and ignore(u)) then
        seen[u.unit_number] = true
        near[#near + 1] = u
      end
    end
    local why = outmatched(rec, near)
    if why then
      return "on foot, " .. describe_units(near) .. " roam near the way (about " .. serpent.line(util.pos(near[1].position)) .. "): " .. why
    end
  end
  return nil
end


-- A siege (the group is too strong, or out-ranges the turrets, to assault): a fortified position just outside every reach of the group
-- (turrets and walls in front, support turrets behind with target filters), and the engineer shooting from it with the gun that out-ranges
-- the worms - range times its ammo's range modifier - worms first, then the nests that feed the waves, the position moving up as they fall.
local SIEGE_MARGIN = 5       -- tiles outside the farthest reach, for the engineer
local SIEGE_FRONT = 2        -- the turrets stand this much nearer the nest than the engineer (still outside every reach)

local function structures(list)
  local out = {}
  for _, f in ipairs(list) do if f.proto.type ~= "unit" then out[#out + 1] = f end end
  return out
end

-- Where the siege stands for `group`: {first (the nearest member), stand, at (turrets), safe, depth (stand's distance to first)}.
local function from_toward(from, toward, distance)
  local x, y = toward.x - from.x, toward.y - from.y
  local len = math.sqrt(x * x + y * y)
  if len < 0.1 then x, y, len = -1, 0, 1 end
  return {x = from.x + x / len * distance, y = from.y + y / len * distance}
end

local function siege_positions(e, group)
  local first
  for _, t in ipairs(group) do
    if not first or util.distance(e.position, t.position) < util.distance(e.position, first.position) then first = t end
  end
  local dist = 0
  for _, t in ipairs(group) do dist = math.max(dist, reach_of(t) + util.distance(t.position, first.position)) end
  dist = dist + SIEGE_MARGIN
  return {first = first, stand = from_toward(first.position, e.position, dist), at = from_toward(first.position, e.position, dist - SIEGE_FRONT),
    safe = from_toward(first.position, e.position, dist + 14), depth = dist}
end

-- The loaded (or loadable) gun with the longest effective range: {gun slot, ammo, range, rate, mult, name}.
local function long_gun(e)
  local guns, slots, best = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), nil
  for i = 1, #guns do
    local gun = guns[i]
    if gun.valid_for_read then
      local ap = gun.prototype.attack_parameters
      local ammo = slots[i].valid_for_read and slots[i].name or H.best_ammo(e, H.categories_of(ap), 10)
      if ammo and threat.blast(ammo) == 0 then
        local range = (ap.range or 0) * (threat.ammo(ammo).range_mod or 1)
        local stats = threat.shot_stats(e.force, ap, ammo)
        if not best or range > best.range then best = {gun = i, ammo = ammo, range = range, rate = stats.rate, mult = stats.mult, name = gun.name} end
      end
    end
  end
  return best
end

-- Turrets of the pack that reach as far as the gun (mortars, artillery pieces of a turret kind), with ammo to match: they take the targets
-- the siege names and nothing else.
local function support_plan(e, reach, front)
  local best
  for _, st in ipairs(e.get_main_inventory().get_contents()) do
    local ok, placed = pcall(function() return prototypes.item[st.name].place_result end)
    if ok and placed and placed.type == "ammo-turret" and placed.name ~= front then
      local ap = placed.attack_parameters
      local ammo = H.best_ammo(e, H.categories_of(ap), 4)
      if ap and ammo and (ap.range or 0) * (threat.ammo(ammo).range_mod or 1) >= reach * 0.8 and (not best or ap.range > best.range) then
        best = {item = st.name, proto = placed.name, ammo = ammo, range = ap.range, n = math.min(st.count, 3),
          each = math.max(math.min(math.floor(e.get_item_count(ammo) / math.min(st.count, 3)), 20), 1)}
      end
    end
  end
  return best
end

-- The siege plan, or nil and why not. `waves`: the front turrets are sized for what the nests send over the whole siege.
local function siege_plan(rec, group)
  local e = rec.entity
  local gun = long_gun(e)
  if not gun then return nil, "siege: no loaded gun" end
  local pos = siege_positions(e, group)
  local worst = 0
  for _, t in ipairs(group) do worst = math.max(worst, reach_of(t)) end
  if gun.range < pos.depth + 1 then
    return nil, "siege: " .. gun.name .. " reaches " .. math.floor(gun.range) .. " tiles, the position out of every reach is " .. math.floor(pos.depth) ..
      " from the nest (the longest reach there is " .. math.floor(worst) .. ")"
  end
  local list = foes(e, group)
  local mine = structures(list)
  local seconds, _, _ = fight(mine, gun.ammo, gun.rate, gun.mult, {})
  if not seconds then return nil, "siege: " .. gun.name .. " can't hurt a " .. tostring(select(2, fight(mine, gun.ammo, gun.rate, gun.mult, {}))) end
  seconds = seconds * 1.3
  local rounds = seconds * gun.rate * 1.5
  local have = (e.get_inventory(defines.inventory.character_ammo)[gun.gun].valid_for_read and e.get_inventory(defines.inventory.character_ammo)[gun.gun].count or 0)
    + e.get_item_count(gun.ammo)
  if have * math.max(prototypes.item[gun.ammo].magazine_size or 1, 1) < rounds then
    return nil, "siege: " .. gun.ammo .. " for about " .. math.floor(rounds) .. " shots (have " .. have .. " magazines)"
  end
  -- Front turrets for the waves: the units the nests send over the siege (the units present now, the ones a spawn cooldown a nest brings,
  -- each by its damage and health), the same arithmetic as the assault's.
  local held = function(n) return e.get_item_count(n) end
  local expect = expect_of(e, group)
  local turret, turret_why = H.item_for(e.force, "ammo-turret", held, e, nil, expect)
  local front
  if turret then
    local proto = prototypes.item[turret].place_result
    local cats = H.categories_of(proto.attack_parameters)
    local vs = {force = e.force, ap = proto.attack_parameters, enemies = expect.enemies, turret = proto.name}
    local ammo = H.best_ammo(e, cats, 10, vs) or H.craftable_ammo(e, cats) or H.best_ammo(e, cats, nil, vs)
    if ammo then
      local ap = proto.attack_parameters
      local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
      local units = {}
      for _, f in ipairs(list) do if f.proto.type == "unit" then units[#units + 1] = f end end
      local usec, incoming = fight(units, ammo, stats.rate, stats.mult, threat.resistances(proto))
      local busy = keeping_up(e, group, ammo, stats.rate, stats.mult)
      local n = 3
      if usec then n = math.max(math.ceil(math.sqrt(incoming * usec / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 3) end
      -- (The nests keep sending for the whole siege: a turret's rounds cover what arrives in it.)
      local per_unit = 0
      for _, f in ipairs(units) do per_unit = per_unit + f.proto.get_max_health() end
      local magazines = math.max(math.ceil(math.max(busy, 0.3) * seconds * stats.rate * 1.5 / math.max(prototypes.item[ammo].magazine_size or 1, 1)), n * 10)
      if n > TURRET_CAP then return nil, "siege: the waves would take " .. n .. " " .. turret .. " (over " .. TURRET_CAP .. ")" end
      local have_t, have_a = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
      if have_t < n or have_a < magazines then
        return nil, "siege: " .. n .. " " .. turret .. " (have or can make " .. have_t .. ") and " .. magazines .. " " .. ammo .. " (" .. have_a .. ") for the waves"
      end
      front = {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range, choice = turret_why, gap = M.gap_for(expect)}
    end
  end
  if not front then return nil, "siege: no turret to hold the waves can be made yet" end
  local support = support_plan(e, gun.range, front.turret)
  return {gun = gun.gun, ammo = gun.ammo, range = gun.range, gun_name = gun.name, turret = front.turret, proto = front.proto, tammo = front.ammo,
    n = front.n, each = front.each, support = support, choice = front.choice, gap = front.gap, seconds = seconds, rounds = rounds, reach = worst, depth = pos.depth}
end

-- An atomic rocket, for a cluster nothing else here beats: allowed counting the engineer's own legs. It fires at the point that kills the
-- most spawners (worms next) and runs the tick it fires: the rocket takes a while to land, and what the engineer puts between itself and
-- the impact in that time has to pass the blast's radius with a margin (and a safety factor on the speed). Not with an own building or
-- vehicle inside the blast and its margin, nor with no way to run, nor a swarm outside the blast that would run it down.
local BIG_BLAST = 8          -- an ammo whose blast over what is its own is wider than this is this kind
local BLAST_MARGIN = 6
local ESCAPE_FACTOR = 1.3
local REACTION = 8           -- ticks before the legs carry it (the shot itself, turning)

-- How fast the engineer runs, tiles a tick: the game's own figure, which counts the research, the exoskeletons the grid runs, the ground
-- and stickers (LuaControl.character_running_speed).
local function run_speed(e) return e.character_running_speed end

local function atomic_plan(rec, group)
  local e = rec.entity
  if e.vehicle then return nil, "atomic rocket: not from a vehicle" end
  local guns = e.get_inventory(defines.inventory.character_guns)
  local gun, ammo, radius, range
  local held = e.get_main_inventory().get_contents()
  local slots = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #slots do if slots[i].valid_for_read then held[#held + 1] = {name = slots[i].name, count = slots[i].count} end end
  -- Not in the pack: the chests it may take from (jobs.allowed_chests) - fetched only if this plan is the one chosen.
  local from_chest
  for _, c in ipairs(jobs.allowed_chests(rec)) do
    for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
      local it = prototypes.item[st.name]
      if it.type == "ammo" and (threat.blast(st.name) or 0) > BIG_BLAST then
        held[#held + 1] = {name = st.name, count = st.count, chest = c}
      end
    end
  end
  for _, st in ipairs(held) do
    local item = prototypes.item[st.name]
    local own = item.type == "ammo" and threat.blast(st.name) or 0
    if own and own > BIG_BLAST and not (ammo and own >= radius) then
      local cat = item.ammo_category and item.ammo_category.name
      for i = 1, #guns do
        if guns[i].valid_for_read and H.categories_of(guns[i].prototype.attack_parameters)[cat] then
          gun, ammo, radius, from_chest = i, st.name, own, st.chest
          range = (guns[i].prototype.attack_parameters.range or 0) * (threat.ammo(st.name).range_mod or 1)
        end
      end
    end
  end
  if not ammo then return nil, "atomic rocket: none held, or no launcher for it" end
  local alive_group = alive(group)
  local info = threat.ammo(ammo)
  local mult = threat.shot_stats(e.force, guns[gun].prototype.attack_parameters, ammo).mult
  local best
  for _, c in ipairs(alive_group) do
    local score, spawners, worms = 0, 0, 0
    for _, t in ipairs(alive_group) do
      if util.distance(c.position, t.position) <= radius and threat.per_shot(info, threat.resistances(t.prototype), mult) >= t.health then
        if t.type == "unit-spawner" then score, spawners = score + 10, spawners + 1 else score, worms = score + 3, worms + 1 end
      end
    end
    if not best or score > best.score or (score == best.score and util.distance(e.position, c.position) < util.distance(e.position, best.at)) then
      best = {score = score, spawners = spawners, worms = worms, at = {x = c.position.x, y = c.position.y}}
    end
  end
  if not best or best.spawners + best.worms < 2 then return nil, "atomic rocket: no point where it kills at least two nests or worms" end
  -- Nothing of its own near the blast.
  for _, o in ipairs(e.surface.find_entities_filtered{position = best.at, radius = radius + BLAST_MARGIN, force = e.force}) do
    if o.type ~= "character" and o.type ~= "character-corpse" and o.type ~= "combat-robot" then
      return nil, "atomic rocket: my " .. o.name .. " at " .. serpent.line(util.pos(o.position)) .. " is inside the blast (" .. math.floor(radius) ..
        " tiles) and its margin"
    end
  end
  local fire_d = math.max(range - 1.5, 5)
  local fire = from_toward(best.at, e.position, fire_d)
  local flight = threat.flight(ammo)
  if not flight then return nil, "atomic rocket: how " .. ammo .. " flies can't be read" end
  local ticks = threat.flight_ticks(flight, fire_d)
  local speed = run_speed(e)
  local need = radius + BLAST_MARGIN - fire_d
  local gain = speed * math.max(ticks - REACTION, 0)
  if need > 0 and gain < need * ESCAPE_FACTOR then
    local wanted = need * ESCAPE_FACTOR / math.max(ticks - REACTION, 1)
    return nil, string.format("atomic rocket: from %d tiles (the launcher's reach) it lands in %.1f s and I run %.1f tiles in that time; the blast reaches %d tiles (+%d margin, x%.1f safety): " ..
      "short by %.1f tiles, I would need to run %.2f tiles a second instead of %.2f (exoskeletons, or a vehicle)", math.floor(fire_d), ticks / 60, gain,
      math.floor(radius), BLAST_MARGIN, ESCAPE_FACTOR, need * ESCAPE_FACTOR - gain, wanted * 60, speed * 60)
  end
  -- The way out: straight back, free ground.
  local out = from_toward(best.at, e.position, math.max(radius + BLAST_MARGIN + 12, fire_d + 10))
  local free = e.surface.find_non_colliding_position("character", out, 8, 1)
  if not free or util.distance(free, out) > 6 then return nil, "atomic rocket: no free way to run from the impact" end
  -- A swarm outside the blast that outruns the engineer would catch it on the way.
  for _, u in ipairs(e.surface.find_entities_filtered{position = best.at, radius = radius + 60, type = {"unit", "spider-unit"}}) do
    if not hostile(e.force, u) then goto skip end
    local ok, sp = pcall(function() return u.prototype.speed end)
    if util.distance(u.position, best.at) > radius and ok and sp and sp > speed then
      return nil, "atomic rocket: " .. u.name .. "s outside the blast are faster than me (" .. string.format("%.2f", sp * 60) .. " against " .. string.format("%.2f", speed * 60) .. " tiles a second)"
    end
    ::skip::
  end
  return {gun = gun, ammo = ammo, range = range, radius = radius, from_chest = from_chest, impact = best.at, fire = fire, escape = free, flight_ticks = ticks, gain = gain, need = need,
    spawners = best.spawners, worms = best.worms, n = 0, each = 0}
end

local function choose(rec, job, group)
  local why = {}
  -- A vehicle named (clear's `vehicle`): it is the way, or the job says why not.
  if job.vehicle_only then
    local plan, no = vehicle_plan(rec, group, job.vehicle_only)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    return nil, "with the " .. job.vehicle_only .. ": " .. no
  end
  -- (Getting there on foot: turrets and the gun both walk it. A vehicle drives past, or fights.)
  local blocked = route_threat(rec, group[1].position)
  if not job.no_artillery and loaded_artillery(rec.entity, group) then return {method = "artillery"} end
  why[#why + 1] = job.artillery_why or "no loaded artillery in range"
  local plan, no = turret_plan(rec, group)
  -- Assault or siege: the siege when the assault can't be done, would put someone inside a worm's reach (a dash in to place turrets) or
  -- takes a crowd of turrets; the estimate of both goes with the plan.
  local siege, siege_no = siege_plan(rec, group)
  if siege then
    local assault = plan and (plan.n .. " " .. plan.turret .. ", about " .. math.floor(plan.seconds) .. " s" ..
      ((plan.cost or 0) > 0 and (", standing in a worm's reach for a dash worth about " .. math.floor(plan.cost) .. " damage") or ", no reach crossed")) or
      ("not possible (" .. no .. ")")
    local sieging = siege.gun_name .. " (" .. math.floor(siege.range) .. " tiles) from " .. math.floor(siege.depth) .. " tiles, about " ..
      math.floor(siege.seconds) .. " s and " .. math.floor(siege.rounds) .. " shots, " .. siege.n .. " " .. siege.turret ..
      " for the waves" .. (siege.support and (" and " .. siege.support.n .. " " .. siege.support.item .. " in support") or "") .. ", nothing inside any reach"
    local pick_siege = not plan or blocked or (plan.cost or 0) > 0 or plan.n > 6
    siege.estimate = {assault = assault, siege = sieging,
      chosen = pick_siege and "siege" or "assault",
      why = pick_siege and (not plan and "the assault can't be done" or blocked and "the way to the assault's spot is not safe" or
        (plan.cost or 0) > 0 and "the assault stands in a worm's reach, the siege never does" or "the assault needs " .. plan.n .. " turrets at once") or
        "the assault crosses no reach and needs few turrets: it's quicker"}
    if pick_siege then siege.method = "siege"; return siege end
    if plan and not blocked then plan.method = "turrets"; plan.estimate = siege.estimate; return plan end
  end
  if siege_no then why[#why + 1] = siege_no end
  if plan and not blocked then plan.method = "turrets"; return plan end
  why[#why + 1] = plan and blocked or no
  local other = in_the_way(rec.entity, group)
  if other then
    why[#why + 1] = "the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. " is on a vehicle's straight way: clear it first"
  else
    plan, no = vehicle_plan(rec, group)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    why[#why + 1] = no
  end
  plan, no = foot_plan(rec, group)
  if plan and not blocked then plan.method = "on foot"; return plan end
  why[#why + 1] = plan and blocked or no
  -- The last resort: an atomic rocket, when the legs allow it.
  local atomic, atomic_no = atomic_plan(rec, group)
  if atomic and not blocked then atomic.method = "atomic"; atomic.others = table.concat(why, "; "); return atomic end
  why[#why + 1] = atomic and blocked or atomic_no
  return nil, table.concat(why, "; ")
end

---------------------------------------------------------------------------
-- The job

-- The magazines it has left for the group it is shooting at itself (on foot or from a car or tank).
local function stock(rec, job)
  local v = job.plan.vehicle
  return rec.entity.get_item_count(job.plan.ammo) + (v and v.valid and v.get_item_count(job.plan.ammo) or 0)
end

local function settle(rec, job)
  if job.stock then job.ammo_used = job.ammo_used + math.max(job.stock - stock(rec, job), 0) end
  job.stock = nil
end

-- Loose enemy units (any force that is an enemy's: types unit, spider-unit, segmented-unit) near `center`.
local function loose(e, center, radius)
  local out = {}
  for _, u in ipairs(e.surface.find_entities_filtered{position = center, radius = radius, type = {"unit", "spider-unit", "segmented-unit"}}) do
    if hostile(e.force, u) then out[#out + 1] = u end
  end
  return out
end

local HUNT_RADIUS = 80        -- from the site, how far loose units are looked for
local HUNT_TICKS = 4 * 60 * 60

local function report(job, stopped)
  local nests, worms = 0, 0
  for _, g in ipairs(job.groups) do
    local n, w = counts(alive(g))
    nests, worms = nests + n, worms + w
  end
  local standing = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then standing[#standing + 1] = util.pos(t.position) end end
  return {nests_destroyed = job.spawners - nests, worms_destroyed = job.total - job.spawners - worms, nests_left = nests, worms_left = worms,
    methods = job.methods, estimate = job.estimate, atomic = job.atomic,
    siege = job.siege and {gun = job.plan and job.plan.gun_name, targets_in_order = job.siege.order, walls = job.siege.walls,
      support_turrets = job.siege.support and #job.siege.support, position_moves = job.siege.moves, reloads = job.siege.reloads,
      units_that_came_near = job.siege.near},
    turrets_placed = job.placed, turrets_recovered = job.recovered, turrets_lost = job.lost,
    ammo_used = job.ammo_used, reloaded = job.reloaded, reload_gave_up = job.reload_gave_up, reload_why = job.reload_why, artillery_shells_aimed = job.flares, turrets_still_standing = #standing > 0 and standing or nil,
    stopped = stopped, survivors = job.survivors, armed = job.armed,
    units_killed = job.killed, units_left = job.units_left, followed = job.followed, fled_to = job.fled_to,
    left_behind = #standing > 0 and (#standing .. " of my turrets, loaded, stay where they are (listed) - not picked up: say so and I fetch them, or a new clear takes them back; their ammo is theirs") or nil,
    defending_there = #standing == 0 and "nothing: the spot is left undefended (fortify holds it)" or nil,
    note = job.flares > 0 and (job.survivors and ("Survivors came after the shelling: I " ..
      (job.survivors.turrets_put_down > 0 and "put turrets down round me and picked them up after" or "kept away from them") ..
      "; fortify (urgent) if more reach the base.") or "Shelling draws the biters that are left to the guns: none reached me.") or nil}
end

local function finish(job, stopped, rec)
  if rec then settle(rec, job) end
  if job.siege and job.siege.filtered then defense.clear_target_filter(job.siege.filtered) job.siege.filtered = nil end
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

-- Distance from `p` to the segment a-b.
local function seg_dist(p, a, b)
  local dx, dy = b.x - a.x, b.y - a.y
  local len2 = dx * dx + dy * dy
  local t = len2 > 0 and math.max(0, math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2)) or 0
  return util.distance(p, {x = a.x + dx * t, y = a.y + dy * t})
end

-- A waypoint that takes the way to `to` round the nests' and worms' reaches (each reach + 2 tiles + a margin) instead of through them:
-- the nearest of the points abreast of a blocking one, on either side, whose two legs (here to it, it to `to`) keep clear of every reach
-- the engineer isn't already inside; nil when no such point exists (then the way is refused as before). The pathfinder only avoids
-- terrain, so this is what routes it round a worm's circle.
-- (How far out, in reaches: abreast of the nest at once is no way round - the legs cut the circle - so farther out until both legs clear.)
local DETOUR_MARGINS = {1.0, 1.3, 1.7, 2.2, 3.0}
local DETOUR_PAD = 6
local function detour_via(rec, job, to, dashing)
  local e = rec.entity
  local mine = {}
  for _, t in ipairs(dashing and job.group or {}) do if t.valid then mine[t.unit_number] = true end end
  local from = e.position
  local circles = {}
  for _, t in ipairs(targets(e, from, util.distance(from, to) + 60)) do
    if not mine[t.unit_number] then
      local c = {x = t.position.x, y = t.position.y, r = reach_of(t) + 2}
      if util.distance(from, c) > c.r then circles[#circles + 1] = c end
    end
  end
  local function clear_of(a, b, margin)
    for _, c in ipairs(circles) do if seg_dist(c, a, b) < c.r + DETOUR_PAD * 0.5 then return false end end
    return true
  end
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  local px, py = -dy / len, dx / len
  local best, best_len
  for _, margin in ipairs(DETOUR_MARGINS) do
    for _, c in ipairs(circles) do
      if seg_dist(c, from, to) < c.r then
        for _, side in ipairs({1, -1}) do
          local off = c.r * margin + DETOUR_PAD
          local v = {x = c.x + px * side * off, y = c.y + py * side * off}
          local inside = false
          for _, o in ipairs(circles) do if util.distance(v, o) < o.r then inside = true end end
          if not inside and clear_of(from, v, margin) and clear_of(v, to, margin) then
            local total = util.distance(from, v) + util.distance(v, to)
            if not best_len or total < best_len then best, best_len = v, total end
          end
        end
      end
    end
    if best then return best end
  end
end
M.detour_via = detour_via

local DETOURS = 6

local walk_raw
-- Walks (under `current`: where jobs.path_finished looks for a job's walk): true when there; false and why when no safe way exists. The
-- path the pathfinder gave is checked (`check`); one through a reach is taken round it by a waypoint (detour_via), and only refused
-- when there is no way round.
local function walk(rec, job, to, check, dashing, radius, loose)
  local d = job.detour
  if d and util.distance(d.to, to) > 2 then d, job.detour = nil, nil end
  if d then
    if util.distance(rec.entity.position, d.via) < 4 then
      job.detour, job.current = nil, nil
      engineer.halt(rec)
      return false
    end
    local ok, why = walk_raw(rec, job, d.via, check, dashing, 3, loose)
    if ok then job.detour = nil; return false end
    if not why then return false end
    job.detour = nil
    return false, why
  end
  local ok, why = walk_raw(rec, job, to, check, dashing, radius, loose)
  if why and (job.detours or 0) < DETOURS then
    local via = detour_via(rec, job, to, dashing)
    if via then
      job.detours = (job.detours or 0) + 1
      job.detour = {via = via, to = {x = to.x, y = to.y}}
      job.current = nil
      return false
    end
  end
  return ok, why
end

-- (The plain walk under it.)
function walk_raw(rec, job, to, check, dashing, radius, loose)
  local sub = job.current
  if not sub or util.distance(sub.target, to) > 2 then sub = {target = {x = to.x, y = to.y}, radius = radius or 2, loose = loose}; job.current = sub end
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
    local gap = plan.gap or 2.2
    local side, row = (i % per_row - (per_row - 1) / 2) * gap, math.floor(i / per_row) * -gap
    local ideal = {x = at.x - uy * side + ux * row, y = at.y + ux * side + uy * row}
    -- (Not in a cloud a dying unit left, or burning ground: the turret would stand in it for the whole fight. Where the ideal spot is
    -- in one, the nearest ground outside it: a few tiles to each side.)
    local spot
    for _, o in ipairs({{0, 0}, {5, 0}, {-5, 0}, {0, 5}, {0, -5}, {7, 7}, {-7, 7}, {7, -7}, {-7, -7}}) do
      local p = e.surface.find_non_colliding_position(plan.proto, {x = ideal.x + o[1], y = ideal.y + o[2]}, 4, 0.5, true)
      if p and util.can_build(e.surface, e.force, plan.proto, p, 0) and H.burning(H.hazards_at(e.surface, p, 6), p, 2) == 0 then spot = p break end
    end
    if spot then
      -- (Facing what it is to shoot: a turret with a narrow arc can't turn round.)
      -- (The nearest of the 4, 8 or 16 directions the turret's prototype can face: a mod's diagonal turrets.)
      local t = e.surface.create_entity{name = plan.proto, position = spot, force = e.force, raise_built = true,
        direction = util.facing(prototypes.entity[plan.proto], toward.x - spot.x, toward.y - spot.y)}
      t = util.settled(t, e.surface, e.force, plan.proto, spot)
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
  settle(rec, job)
  local group
  for _, g in ipairs(job.groups) do
    local left = alive(g)
    if #left > 0 then group = left break end
  end
  if not group then
    job.stage = "hunt"
    job.since, job.current, job.hunt_from = game.tick, nil, job.site or rec.entity.position
    return
  end
  local plan, why = choose(rec, job, group)
  if not plan then return finish(job, why) end
  job.group, job.plan, job.since = group, plan, game.tick
  job.site = job.site or {x = group[1].position.x, y = group[1].position.y}
  job.safe, job.stand = nil, nil
  if plan.method == "on foot" or plan.method == "vehicle" then job.stock = stock(rec, job) end
  job.methods[plan.method] = true
  job.estimate = plan.estimate or job.estimate
  local d = util.pos(group[1].position)
  job.describe = "clearing the nests at " .. serpent.line(d) .. " with " .. plan.method
  if plan.method == "artillery" then next_stage(job, "artillery")
  elseif plan.method == "spidertron" then next_stage(job, "board")
  elseif plan.method == "vehicle" then next_stage(job, "drive")
  elseif plan.method == "on foot" then next_stage(job, "advance")
  elseif plan.method == "siege" then next_stage(job, "siege_prepare")
  elseif plan.method == "atomic" then next_stage(job, "atomic_go")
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
  -- A creep turret running low while the fight goes on is reloaded from the pack.
  if game.tick >= (job.reload_at or 0) and e.get_item_count(job.plan.ammo) >= 5 then
    for _, t in ipairs(turrets) do
      if t.get_inventory(defines.inventory.turret_ammo).get_item_count() < math.max(3, math.floor(job.plan.each / 5)) then
        job.reload_at = game.tick + 600
        next_stage(job, "reload")
        return
      end
    end
  end
  if not job.health or health < job.health - 1 then job.health, job.progress = health, game.tick end
  if game.tick - job.progress > NO_PROGRESS then
    job.stalled = (job.stalled or 0) + 1
    next_stage(job, "recover")
  end
  -- Badly hurt while waiting: further off.
  if e.health < e.max_health * 0.4 then job.safe, job.walked_off = ground(e, away(job.first, job.safe, 70)), nil end
end

-- To the low turrets (they stand just inside range of the nest: that is where the hands go) and magazines into them, then back.
function stages.reload(rec, job)
  local e, plan = rec.entity, job.plan
  local target
  for _, t in ipairs(standing(job)) do
    if t.get_inventory(defines.inventory.turret_ammo).get_item_count() < plan.each then target = t break end
  end
  if not target or e.get_item_count(plan.ammo) == 0 or game.tick - (job.reload_since or game.tick) > 20 * 60 then
    job.reload_since = nil
    job.progress, job.health = game.tick, nil
    next_stage(job, "wait")
    return
  end
  job.reload_since = job.reload_since or game.tick
  if hurt(rec, job) then return end
  -- (Close enough to put rounds in, not to the turret's side: a ring of other turrets round it left no path to it. And no path to a
  -- turret to reload is no reason to end the whole job: it is left for a while.)
  local ok, there = pcall(walk, rec, job, target.position, false, false, 4, true)
  if not ok then
    job.reload_why = tostring(type(there) == "table" and there.message or there):sub(1, 120)
    job.current, job.reload_since, job.reload_at = nil, nil, game.tick + 900
    job.reload_gave_up = (job.reload_gave_up or 0) + 1
    engineer.halt(rec)
    next_stage(job, "wait")
    return
  end
  if not there then return end
  local inv = target.get_inventory(defines.inventory.turret_ammo)
  local put = util.move_from(e, inv, plan.ammo, nil, plan.each - inv.get_item_count())
  job.loaded = job.loaded + put
  job.reloaded = (job.reloaded or 0) + put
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
  if job.after_recover then
    local to = job.after_recover
    job.after_recover = nil
    next_stage(job, to)
    return
  end
  next_stage(job, "pick")
end

function stages.board(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not v.valid then return finish(job, "the spidertron is gone", rec) end
  if not walk(rec, job, v.position) then return end
  v.set_driver(e)
  if v.get_driver() ~= e then return finish(job, "couldn't get into the " .. v.name, rec) end
  job.full = v.health
  job.since, job.orbit, job.engaged, job.clearing = game.tick, {}, nil, nil
  next_stage(job, "combat")
end

-- What to shoot at: the nearest biter in range, else the nearest of the group.
-- The hostile things within `range` of the engineer, scanned at most every SCAN_EVERY ticks (aim runs every tick; they move a few
-- tenths of a tile in that time, and what it picks from them is measured from their live positions).
local SCAN_EVERY = 4
local function nearby(e, job, range)
  local c = job.scan
  if c and c.range == range and game.tick >= c.tick and game.tick - c.tick < SCAN_EVERY then
    local out = {}
    for _, u in ipairs(c.list) do if u.valid then out[#out + 1] = u end end
    return out
  end
  local list = defense.hostile_near(e, range)
  job.scan = {tick = game.tick, range = range, list = list}
  return list
end

local function aim(e, job, from, range)
  local unit, ud
  for _, u in ipairs(nearby(e, job, range)) do
    local d = util.distance(from, u.position)
    if u.type ~= "turret" and u.type ~= "unit-spawner" and (not ud or d < ud) then unit, ud = u, d end
  end
  local target, td
  for _, t in ipairs(alive(job.group)) do
    local d = util.distance(from, t.position)
    if not td or d < td then target, td = t, d end
  end
  return (unit and ud <= range and unit) or target, target, td
end

local function shoot(e, target, from, range)
  if target and util.distance(from, target.position) <= range then
    e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
  else
    e.shooting_state = {state = defines.shooting.not_shooting}
  end
end

local function cease(e)
  e.shooting_state = {state = defines.shooting.not_shooting}
  e.walking_state = {walking = false}
end

-- On foot: to just inside the gun's range (the path checked against other nests).
function stages.advance(rec, job)
  local e = rec.entity
  if hurt(rec, job) then return end
  local _, target = aim(e, job, e.position, job.plan.range)
  if not target then next_stage(job, "pick") return end
  job.safe = job.safe or ground(e, away(target.position, e.position, math.max(reach_of(target) + 12, util.NEST_CLEARANCE)))
  job.stand = job.stand or ground(e, away(target.position, e.position, job.plan.range - 3))
  local there, why = walk(rec, job, job.stand, true, true)
  if why then return finish(job, why, rec) end
  if there or util.distance(e.position, target.position) <= job.plan.range - 2 then
    job.since = game.tick
    next_stage(job, "fight")
  end
end

-- Shooting while kiting what comes (defense.kite), closing in again when the nest is out of range.
function stages.fight(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then cease(e) return end
  local shot, target, td = aim(e, job, e.position, plan.range)
  if not target then
    cease(e)
    job.safe, job.stand = nil, nil
    next_stage(job, "pick")
    return
  end
  if game.tick - job.since > GROUP_TICKS then cease(e) return finish(job, "I couldn't finish the nest on foot with " .. plan.ammo, rec) end
  e.selected_gun_index = plan.gun
  local ammo = e.get_inventory(defines.inventory.character_ammo)[plan.gun]
  if not ammo.valid_for_read then
    util.move_items(e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo), plan.ammo, nil, 20)
    if not ammo.valid_for_read then cease(e) return finish(job, "I ran out of " .. plan.ammo, rec) end
  end
  if game.tick % 5 == 0 then
    local near = {}
    for _, u in ipairs(defense.hostile_near(e, 14)) do if u.type ~= "unit-spawner" then near[#near + 1] = u end end
    rec.defense = rec.defense or {}
    if #near > 0 then job.move = defense.kite(rec, near)
    elseif td > plan.range - 2 then
      job.move = H.step_toward(e, target.position.x - e.position.x, target.position.y - e.position.y)
    else job.move = nil end
  end
  if job.move then e.walking_state = {walking = true, direction = job.move} else e.walking_state = {walking = false} end
  shoot(e, shot, e.position, plan.range)
end


---------------------------------------------------------------------------
-- Siege stages

local function siege_names(job, first)
  local out, seen = {}, {}
  local function add(t) if t.valid and not seen[t.name] then seen[t.name] = true; out[#out + 1] = t.name end end
  if first then add(first) end
  for _, t in ipairs(alive(job.group)) do if t.type == "turret" then add(t) end end
  for _, t in ipairs(alive(job.group)) do add(t) end
  return out
end

local function siege_unfilter(job)
  if job.siege and job.siege.filtered then defense.clear_target_filter(job.siege.filtered) job.siege.filtered = nil end
end

function stages.siege_prepare(rec, job)
  local e, plan = rec.entity, job.plan
  if e.crafting_queue_size > 0 then return end
  for _, want in ipairs({{plan.turret, plan.n}, {plan.tammo, plan.n * plan.each}}) do
    local short = want[2] - e.get_item_count(want[1])
    if short > 0 and H.craft(rec, want[1], short, true) > 0 then return end
  end
  local pos = siege_positions(e, job.group)
  job.siege = job.siege or {moves = 0}
  job.siege.placed = false
  job.siege.at, job.siege.first = pos.at, {x = pos.first.position.x, y = pos.first.position.y}
  job.stand, job.safe, job.first, job.at = ground(e, pos.stand), ground(e, pos.safe), job.siege.first, pos.at
  job.siege.far = e.surface.find_non_colliding_position("character", pos.safe, 12, 0.5) and true
  next_stage(job, "siege_muster")
end

function stages.siege_muster(rec, job)
  local there, why = walk(rec, job, job.safe, true)
  if why then return finish(job, why, rec) end
  if there then next_stage(job, "siege_approach") end
end

-- Walls an arc in front of the turrets (as many as the pack has), then the front turrets and the support ones behind the engineer.
local function fortify_siege(rec, job)
  local e, plan = rec.entity, job.plan
  local at, first = job.at, job.siege.first
  local ux, uy = first.x - at.x, first.y - at.y
  local len = math.max(math.sqrt(ux * ux + uy * uy), 0.1)
  ux, uy = ux / len, uy / len
  local made = place(rec, job, {n = plan.n, turret = plan.turret, proto = plan.proto, ammo = plan.tammo, each = plan.each, gap = plan.gap})
  if made == 0 then return false end
  local walls = 0
  if prototypes.entity["stone-wall"] then
    for k = -4, 4 do
      if e.get_item_count("stone-wall") == 0 then break end
      local p = {x = at.x + ux * 4.5 - uy * k * 1.0, y = at.y + uy * 4.5 + ux * k * 1.0}
      if util.can_build(e.surface, e.force, "stone-wall", p, 0) and util.distance(p, first) > util.distance(at, first) - 6 then
        local w = e.surface.create_entity{name = "stone-wall", position = p, force = e.force, raise_built = true}
        if w then e.remove_item{name = "stone-wall", count = 1} walls = walls + 1 end
      end
    end
  end
  job.siege.walls = walls
  job.siege.support = {}
  local sup = plan.support
  if sup then
    for i = 1, sup.n do
      if e.get_item_count(sup.item) == 0 then break end
      local want = {x = job.stand.x - ux * 3 - uy * (i - 2) * 3, y = job.stand.y - uy * 3 + ux * (i - 2) * 3}
      local spot = e.surface.find_non_colliding_position(sup.proto, want, 5, 0.5, true)
      if spot then
        local t = e.surface.create_entity{name = sup.proto, position = spot, force = e.force, raise_built = true,
          direction = util.facing(prototypes.entity[sup.proto], ux, uy)}
        t = util.settled(t, e.surface, e.force, sup.proto, spot)
        if t then
          e.remove_item{name = sup.item, count = 1}
          job.placed = job.placed + 1
          job.turrets[#job.turrets + 1] = t
          job.siege.support[#job.siege.support + 1] = t
          util.move_from(e, t.get_inventory(defines.inventory.turret_ammo), sup.ammo, nil, sup.each)
        end
      end
    end
  end
  job.siege.placed = true
  return true
end

function stages.siege_approach(rec, job)
  if hurt(rec, job) then return end
  local there, why = walk(rec, job, job.stand, true)
  if why then return finish(job, why, rec) end
  if not there then return end
  if not fortify_siege(rec, job) then return finish(job, "no turret could be placed at the siege's position", rec) end
  job.since, job.progress = game.tick, game.tick
  job.siege.target = nil
  next_stage(job, "siege_fire")
end

-- The target now: a worm in the gun's reach first (they decide where the position can be), else the nest feeding the waves; the nearest.
local function siege_target(job, from, range)
  local best, bd, worm
  for _, t in ipairs(alive(job.group)) do
    local d = util.distance(from, t.position)
    if d <= range - 1 then
      local is_worm = t.type == "turret"
      if not best or (is_worm and not worm) or (is_worm == worm and d < bd) then best, bd, worm = t, d, is_worm end
    end
  end
  return best
end

local function siege_end(rec, job)
  siege_unfilter(job)
  engineer.halt(rec)
  rec.entity.shooting_state = {state = defines.shooting.not_shooting}
end

function stages.siege_fire(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then siege_end(rec, job) return end
  if game.tick - job.since > GROUP_TICKS then siege_end(rec, job) return finish(job, "the siege didn't finish the nest in time with " .. plan.gun_name, rec) end
  local left = alive(job.group)
  if #left == 0 then
    siege_end(rec, job)
    job.stand = job.stand or e.position
    next_stage(job, "recover")
    return
  end
  if #standing(job) == 0 then siege_end(rec, job) return finish(job, "the waves took every turret of the siege", rec) end
  local ammo_slot = e.get_inventory(defines.inventory.character_ammo)[plan.gun]
  if not ammo_slot.valid_for_read then
    util.move_items(e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo), plan.ammo, nil, 20)
    job.siege.reloads = (job.siege.reloads or 0) + 1
    if not ammo_slot.valid_for_read then siege_end(rec, job) return finish(job, "I ran out of " .. plan.ammo, rec) end
  end
  local target = siege_target(job, e.position, plan.range)
  if not target then
    -- None in reach from here: the position moves up, outside the reaches of what is left.
    local pos = siege_positions(e, left)
    if pos.depth + 1 > plan.range then siege_end(rec, job) return finish(job, "what is left of the nest can't be reached from outside its reach with " .. plan.gun_name, rec) end
    siege_unfilter(job)
    job.siege.moves = job.siege.moves + 1
    job.siege.target = nil
    next_stage(job, "recover")
    job.after_recover = "siege_prepare"
    return
  end
  if job.siege.target ~= target.unit_number then
    job.siege.target = target.unit_number
    siege_unfilter(job)
    if #job.siege.support > 0 then
      local names = siege_names(job, target)
      if defense.set_target_filter(job.siege.support, names) > 0 then job.siege.filtered = job.siege.support end
      job.siege.filter_names = names
    end
    job.siege.order = job.siege.order or {}
    job.siege.order[#job.siege.order + 1] = target.name
  end
  e.selected_gun_index = plan.gun
  if game.tick % 5 == 0 then
    local near = {}
    for _, u in ipairs(defense.hostile_near(e, 12)) do if u.type ~= "unit-spawner" and u.type ~= "turret" then near[#near + 1] = u end end
    rec.defense = rec.defense or {}
    -- (Kiting toward the turrets - back from the nest, never nearer to it.)
    job.move = #near > 0 and defense.kite(rec, near) or nil
    job.siege.near = (job.siege.near or 0) + #near
  end
  if job.move then e.walking_state = {walking = true, direction = job.move} else e.walking_state = {walking = false} end
  e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
end

---------------------------------------------------------------------------
-- The atomic rocket: to the firing place, load it, fire, run, wait for it to land.

function stages.atomic_go(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then return end
  -- The rocket is in a chest: fetched now, since this is the plan chosen.
  if plan.from_chest and e.get_item_count(plan.ammo) == 0 then
    local c = plan.from_chest
    if not c.valid or c.get_item_count(plan.ammo) == 0 then return finish(job, "the atomic rocket is no longer in the chest", rec) end
    local near = walk(rec, job, c.position, false, false, 3)
    if not near then return end
    util.move_items(c.get_inventory(defines.inventory.chest), e.get_main_inventory(), plan.ammo, nil, 1)
    job.atomic_fetched = {from = util.pos(c.position), item = plan.ammo}
    job.current = nil
  end
  local there, why = walk(rec, job, ground(e, plan.fire), true)
  if why then return finish(job, why, rec) end
  if not there then return end
  local slots = e.get_inventory(defines.inventory.character_ammo)
  local slot = slots[plan.gun]
  if slot.valid_for_read and slot.name ~= plan.ammo then util.move_stack(slot, e.get_main_inventory()) end
  if not slot.valid_for_read then util.move_items(e.get_main_inventory(), slots, plan.ammo, nil, 1) end
  if not (slot.valid_for_read and slot.name == plan.ammo) then return finish(job, "the atomic rocket couldn't be loaded", rec) end
  job.atomic_count, job.since = slot.count, game.tick
  next_stage(job, "atomic_fire")
end

function stages.atomic_fire(rec, job)
  local e, plan = rec.entity, job.plan
  local slot = e.get_inventory(defines.inventory.character_ammo)[plan.gun]
  if game.tick - job.since > 900 then cease(e) return finish(job, "the atomic rocket wasn't fired", rec) end
  local fired = not (slot.valid_for_read and slot.name == plan.ammo) or slot.count < job.atomic_count
  if fired then
    -- (Running this very tick.)
    job.fired_tick = game.tick
    job.fired_from = util.pos(e.position)
    job.atomic = {used = true, impact = util.pos(plan.impact), blast_radius = plan.radius, fired_from_tiles = math.floor(util.distance(e.position, plan.impact)),
      flight_seconds = plan.flight_ticks / 60, run_speed = (run_speed(e)) * 60, spawners_in_blast = plan.spawners, worms_in_blast = plan.worms,
      why = "no other way beat this group: " .. (plan.others or ""),
      health_before = e.health, fetched = job.atomic_fetched}
    e.shooting_state = {state = defines.shooting.not_shooting}
    e.walking_state = {walking = true, direction = H.step_toward(e, plan.escape.x - e.position.x, plan.escape.y - e.position.y)}
    next_stage(job, "atomic_flee")
    return
  end
  e.selected_gun_index = plan.gun
  e.walking_state = {walking = false}
  e.shooting_state = {state = defines.shooting.shooting_enemies, position = plan.impact}
end

function stages.atomic_flee(rec, job)
  local e, plan = rec.entity, job.plan
  local since = game.tick - job.fired_tick
  if game.tick % 3 == 0 and since < plan.flight_ticks + 30 then
    e.walking_state = {walking = true, direction = H.step_toward(e, e.position.x - plan.impact.x, e.position.y - plan.impact.y)}
  end
  if since == plan.flight_ticks then
    job.atomic.distance_at_landing = util.distance(e.position, plan.impact)
    job.atomic.margin_tiles = job.atomic.distance_at_landing - plan.radius
  end
  if since < plan.flight_ticks + 120 then return end
  e.walking_state = {walking = false}
  job.atomic.health_after = e.health
  job.atomic.hurt = math.max(job.atomic.health_before - e.health, 0)
  job.since = game.tick
  next_stage(job, "pick")
end

-- In a car or tank: driven (the drive job's own steering) until it is nearly in range, then it fights without stopping.
function stages.drive(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not v.valid then return finish(job, "the vehicle is gone", rec) end
  job.full = job.full or v.health
  local _, target, td = aim(e, job, v.position, job.plan.range)
  if not target then
    if e.vehicle == v then v.set_driver(nil) end
    cease(e)
    next_stage(job, "pick")
    return
  end
  if e.vehicle == v and td <= job.plan.range + 12 then
    job.since, job.orbit, job.engaged, job.clearing = game.tick, {}, nil, nil
    next_stage(job, "combat")
    return
  end
  if not job.current then
    job.current = {vehicle = v, target = away(target.position, v.position, job.plan.range * 0.8), leave = false,
      stage = e.vehicle == v and "drive" or "approach"}
  end
  if jobs.kinds.drive.tick(rec, job.current) then job.current = nil end
end

local function circle(plan, target)
  return standoff(plan.range, target and worm_range(target) or 0, plan.min)
end

-- From a vehicle, always on the move (vehicle.orbit): round one nest or worm after another, firing; what is left of the biters
-- after the last one too. Then (or to get out of it) off to a distance before stopping.
function stages.combat(rec, job)
  local e, v, plan = rec.entity, job.plan.vehicle, job.plan
  if not (v.valid and e.vehicle == v) then return finish(job, "the " .. (plan.method == "vehicle" and "vehicle" or "spidertron") .. " is gone", rec) end
  local function leave(why)
    job.leave_why, job.since = why, game.tick
    next_stage(job, "leave")
  end
  local engaged = job.engaged
  if not (engaged and engaged.valid) then
    engaged = nil
    for _, t in ipairs(alive(job.group)) do
      if not engaged or util.distance(v.position, t.position) < util.distance(v.position, engaged.position) then engaged = t end
    end
    job.engaged = engaged
  end
  if engaged then job.center = {x = engaged.position.x, y = engaged.position.y} end
  local shot = aim(e, job, v.position, plan.range)
  if not engaged then
    -- (Nothing left but biters: seen off from the seat, not stepped out among.)
    job.clearing = job.clearing or game.tick
    if not shot or util.distance(v.position, shot.position) > plan.range + 10 or game.tick - job.clearing > 20 * 60 then return leave() end
  end
  if v.health < job.full * 0.4 then return leave("the " .. v.name .. " was getting wrecked") end
  if game.tick - job.since > GROUP_TICKS then return leave("the " .. v.name .. " didn't finish them") end
  if plan.gun then
    v.selected_gun_index = plan.gun
    local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
    if not inv[plan.gun].valid_for_read then
      defense.fill_vehicle(rec, v, {})
      if not inv[plan.gun].valid_for_read then return leave("the " .. v.name .. " ran out of " .. plan.ammo) end
    end
  end
  vehicle.orbit(rec, job.orbit, v, job.center or e.position, circle(plan, engaged))
  -- (Never its own blast on itself: nothing explosive at what is right by it, a spidertron's own aim off with it.)
  local close = (plan.blast or 0) > 0 and shot and util.distance(v.position, shot.position) < plan.blast + 2
  if v.type == "spider-vehicle" and (plan.blast or 0) > 0 and game.tick % 15 == 0 then
    local near = false
    for _, u in ipairs(defense.hostile_near(e, plan.blast + 3)) do near = near or u.valid end
    pcall(function() v.vehicle_automatic_targeting_parameters = {auto_target_with_gunner = not near, auto_target_without_gunner = not near} end)
  end
  if close then e.shooting_state = {state = defines.shooting.not_shooting} else shoot(e, shot, v.position, plan.range) end
end

function stages.leave(rec, job)
  local e, v, plan = rec.entity, job.plan.vehicle, job.plan
  if not (v.valid and e.vehicle == v) then return finish(job, job.leave_why or "the vehicle is gone", rec) end
  local center = job.center or e.position
  local shot = aim(e, job, v.position, plan.range)
  local clear_of = util.distance(v.position, center) >= math.max(plan.range, 30) + 10 or #alive(job.group) == 0
  if (not clear_of or #defense.hostile_near(e, 20) > 0) and game.tick - job.since < 15 * 60 then
    vehicle.orbit(rec, job.orbit, v, center, math.max(plan.range, 30) + 10, true)
    shoot(e, shot, v.position, plan.range)
    return
  end
  cease(e)
  if v.type == "spider-vehicle" then v.autopilot_destination = nil
  elseif math.abs(v.speed) > 0.01 then
    v.riding_state = {acceleration = defines.riding.acceleration.braking, direction = defines.riding.direction.straight}
    return
  end
  v.set_driver(nil)
  if job.leave_why then return finish(job, job.leave_why, rec) end
  next_stage(job, "pick")
end

-- After the last nest: what is left of it runs loose and would found a new one, so the job isn't done until the units are dead. A
-- survivor that runs into another nest is followed there only when the same estimate says that nest can be beaten.
function stages.hunt(rec, job)
  local e = rec.entity
  local from = job.hunt_from
  local units = loose(e, from, HUNT_RADIUS)
  job.units_left = #units
  job.units_start = math.max(job.units_start or 0, #units)
  job.killed = job.units_start - #units
  if #units == 0 then
    cease(e)
    return finish(job, nil, rec)
  end
  -- A survivor beside a nest we haven't taken on: evaluate it.
  if game.tick % 60 == 0 then
    for _, u in ipairs(units) do
      local near = targets(e, u.position, 40, false)
      local fresh = {}
      for _, t in ipairs(near) do
        local known = false
        for _, g in ipairs(job.groups) do for _, m in ipairs(g) do if m == t then known = true end end end
        if not known then fresh[#fresh + 1] = t end
      end
      if #fresh > 0 then
        local group = groups(fresh, u.position)[1]
        local plan, why = choose(rec, job, group)
        if plan then
          job.groups[#job.groups + 1] = group
          for _, t in ipairs(group) do job.all[#job.all + 1] = t end
          job.total = job.total + #group
          job.followed = (job.followed or 0) + 1
          next_stage(job, "pick")
          return
        end
        job.fled_to = {at = util.pos(group[1].position), nests = #group, why = why}
        cease(e)
        return finish(job, "a survivor ran to the nest at " .. serpent.line(util.pos(group[1].position)) .. " that I can't take on: " .. why, rec)
      end
    end
  end
  if game.tick - job.since > HUNT_TICKS then cease(e) return finish(job, "units of that nest are still loose", rec) end
  local ammo = e.get_inventory(defines.inventory.character_ammo)
  local armed = false
  for i = 1, #ammo do armed = armed or ammo[i].valid_for_read end
  if not armed then cease(e) return finish(job, "no loaded gun to hunt the " .. #units .. " units left", rec) end
  if hurt(rec, job) then return end
  local gun = e.selected_gun_index or 1
  local ap = e.get_inventory(defines.inventory.character_guns)[gun]
  local range = ap.valid_for_read and ap.prototype.attack_parameters.range or 15
  local nearest, nd
  for _, u in ipairs(units) do
    local d = util.distance(e.position, u.position)
    if not nd or d < nd then nearest, nd = u, d end
  end
  if game.tick % 5 == 0 then
    local close = defense.hostile_near(e, 14)
    local list = {}
    for _, u in ipairs(close) do if u.type ~= "unit-spawner" and u.type ~= "turret" then list[#list + 1] = u end end
    rec.defense = rec.defense or {}
    if #list > 0 then job.move = defense.kite(rec, list)
    elseif nd > range - 2 then job.move = H.step_toward(e, nearest.position.x - e.position.x, nearest.position.y - e.position.y)
    else job.move = nil end
  end
  if job.move then e.walking_state = {walking = true, direction = job.move} else e.walking_state = {walking = false} end
  shoot(e, nearest, e.position, range)
end

-- While it walks or waits: a roaming enemy coming (outside what the nests there send, which the plan counted) that it would not come
-- through on foot ends the job at once and the engineer falls back from it (defense.lua), rather than walking on into it.
local function roamer_alarm(rec, job)
  local e = rec.entity
  if e.vehicle then return nil end
  local near = {}
  for _, u in ipairs(roamers(e, e.position, ROAMER_SEEN)) do
    local theirs = job.first ~= nil and util.distance(job.first, u.position) < 60
    for _, t in ipairs(job.all or {}) do
      if t.valid and util.distance(t.position, u.position) < 40 then theirs = true break end
    end
    if not theirs then near[#near + 1] = u end
  end
  local why = outmatched(rec, near)
  if why then return describe_units(near) .. " coming at " .. serpent.line(util.pos(near[1].position)) .. ", which I can't meet on foot (" .. why .. ")" end
end

jobs.kinds.clear = {
  start = function(_, args) return args end,
  tick = function(rec, job)
    if game.tick % 20 == 0 and job.stage ~= "hunt" then
      local why = roamer_alarm(rec, job)
      if why then
        rec.fall_back = {tick = game.tick, why = why}
        return finish(job, "falling back: " .. why, rec)
      end
    end
    return stages[job.stage](rec, job)
  end,
}

---------------------------------------------------------------------------
-- What the job needs fetched

local GUN_MARGIN = 1.75    -- on the rounds the engineer's own gun needs for all the enemies' health, after their resistances
local AMMO_MARGIN = 1.5    -- on the turrets' rounds
local PACK_MARGIN = 1.5    -- on the damage the turrets are expected to take, in repair durability
local PACKS_CAP, CAPSULES_CAP, ROBOTS_CAP = 30, 40, 20

-- The sizes of the supplies an extermination of `list` (spawners and worms) takes, from what the enemies are (their health, what they
-- resist, what the nests send) and what fires at them: `sizer.gun(gun, ammo)` the items of ammo for the engineer's own gun,
-- `sizer.turrets(turret_proto, ammo)` {turrets, each (items per turret), damage}, `sizer.packs(item, turrets, damage)`, `.capsules`, `.robots`.
-- Used by kit.fetch_plan (clear's arming, and arm when a nest is near the place it arms for). Transient: never stored.
function M.sizer(rec, list)
  local e = rec.entity
  local found = groups(list, e.position)
  local all, by = {}, {}
  local hp, units = 0, 0
  for _, g in ipairs(found) do
    for _, f in ipairs(foes(e, g)) do
      if not by[f.proto.name] then by[f.proto.name] = {proto = f.proto, n = 0}; all[#all + 1] = by[f.proto.name] end
      by[f.proto.name].n = by[f.proto.name].n + f.n
      hp = hp + f.n * f.proto.get_max_health()
      if f.proto.type ~= "unit-spawner" then units = units + f.n end
    end
  end
  local entries = {}
  for _, f in ipairs(all) do entries[#entries + 1] = threat.entry(f.proto, f.n) end
  local sizer = {foes = all, health = hp, units = units, groups = #found, expect = {enemies = entries, bearing = true, reach_first = true}}
  local function mag(ammo) return math.max(prototypes.item[ammo].magazine_size or 1, 1) end
  -- The engineer's own gun: the rounds for every enemy's health, as `fight` counts them (the nests' units included).
  function sizer.gun(gun, ammo)
    local ap = prototypes.item[gun].attack_parameters
    local st = threat.shot_stats(e.force, ap, ammo)
    local seconds = fight(all, ammo, st.rate, st.mult, {})
    if not seconds then return nil end
    return math.ceil(seconds * st.rate * GUN_MARGIN / mag(ammo)), seconds
  end
  -- Turrets: as turret_plan counts them, group by group (the most turrets any group takes, the rounds of all of them), so the ammo
  -- is the job's, not a fixed floor.
  function sizer.turrets(proto, ammo)
    local stats = threat.shot_stats(e.force, proto.attack_parameters, ammo, proto.name)
    local n, rounds, damage = 2, 0, 0
    for _, g in ipairs(found) do
      local seconds, incoming = fight(foes(e, g), ammo, stats.rate, stats.mult, threat.resistances(proto))
      if not seconds then return nil end
      local busy = keeping_up(e, g, ammo, stats.rate, stats.mult)
      local k = math.max(math.ceil(math.sqrt(incoming * seconds / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 2)
      k = math.min(k, TURRET_CAP)
      seconds = seconds * k / math.max(k - busy, 0.5)
      n = math.max(n, k)
      rounds = rounds + seconds * stats.rate * AMMO_MARGIN
      damage = damage + incoming * seconds / 2
    end
    return {turrets = n, each = math.max(math.ceil(rounds / mag(ammo) / n), H.AMMO_START), damage = damage}
  end
  function sizer.packs(item, turrets, damage)
    -- (The documented accessor, LuaItemPrototype.get_durability; with none readable the damage doesn't count, only the turrets: never a
    -- guessed durability that would inflate the count.)
    local ok, durability = pcall(function() return prototypes.item[item].get_durability() end)
    if not (ok and type(durability) == "number" and durability > 0) then
      sizer.durability_unknown = true
      return math.min(math.ceil(turrets / 2), PACKS_CAP)
    end
    return math.min(math.max(math.ceil(turrets / 2), math.ceil(damage * PACK_MARGIN / durability)), PACKS_CAP)
  end
  sizer.capsules = math.min(math.ceil(units / 3), CAPSULES_CAP)
  sizer.robots = math.min(math.ceil(hp / 2000), ROBOTS_CAP)
  return sizer
end
-- (arm, for a nest near the place it arms for: kit.fetch_plan.)
defense.job_sizer = function(rec, at)
  local list = targets(rec.entity, at, 60)
  return #list > 0 and M.sizer(rec, list) or nil
end

-- The `clear` tool.
function M.tool(rec, args)
  local e = rec.entity
  -- A vehicle named that is not there (destroyed, mined: the owner's tank was) is said before anything is fetched or started.
  if type(args.vehicle) == "string" then
    local key = args.vehicle:lower()
    local known = memory.vehicle(rec, args.vehicle)
    local have, names = false, {}
    for _, v in ipairs(e.surface.find_entities_filtered{force = e.force, type = {"car", "spider-vehicle"}}) do
      names[#names + 1] = v.name .. " at " .. serpent.line(util.pos(v.position))
      if (known and known.entity == v) or v.name:lower():find(key, 1, true) then have = true end
    end
    if not have then
      util.fail("No vehicle of yours called " .. args.vehicle .. " exists on this surface (it was destroyed or mined) - nothing was fetched or started. " ..
        (#names > 0 and ("Vehicles you have: " .. table.concat(names, "; ") .. ".") or "You have no car, tank or spidertron here."))
    end
  end
  local named = args.x ~= nil or args.y ~= nil
  if named and (type(args.x) ~= "number" or type(args.y) ~= "number") then util.fail("x and y must both be numbers") end
  local center = named and {x = args.x, y = args.y} or home(rec)
  local radius = args.radius or (args.polluted and SCAN) or (named and POINT_RADIUS) or BASE_RADIUS
  -- No point: the nearest group to the engineer, wherever it is (a radius alone doesn't centre the search on the base).
  local list = (named or args.polluted) and targets(e, center, math.min(radius, SCAN), not named, args.polluted) or {}
  -- "The nearest nest": with no point, no radius and nothing near the base, the nearest group of nests on charted ground at any
  -- distance (it was 451 tiles away and clear said there was nothing).
  local far
  if #list == 0 and not named and not args.polluted then
    local best, best_d
    for _, t in ipairs(e.surface.find_entities_filtered{type = enemies.BASE_TYPES}) do
      local p = t.position
      if hostile(e.force, t) and (util.distance(p, e.position) <= SIGHT
          or e.force.is_chunk_charted(e.surface, {math.floor(p.x / 32), math.floor(p.y / 32)})) then
        local d = util.distance(p, e.position)
        if not best_d or d < best_d then best, best_d = t, d end
      end
    end
    if best then
      center, far = best.position, math.floor(best_d)
      list = targets(e, center, 60)
    end
  end
  if #list == 0 then
    local units = args.polluted and {} or loose(e, center, math.min(radius, SCAN))
    if #units == 0 then
      if not named and not args.polluted then
        util.fail("No enemy nests or worms on charted ground or in sight, at any distance, and no loose units near the base")
      end
      util.fail("No enemy nests, worms or units " .. (args.polluted and "that your pollution reaches " or "") .. "within " .. radius .. " tiles of " ..
        serpent.line(util.pos(center)))
    end
    defense.arm_up(rec, {})
    local job = {groups = {}, all = {}, total = 0, spawners = 0, stage = "hunt", methods = {["on foot"] = true}, placed = 0, recovered = 0,
      lost = 0, ammo_used = 0, flares = 0, since = game.tick, hunt_from = center,
      describe = "hunting " .. #units .. " enemy units near " .. serpent.line(util.pos(center))}
    local started = jobs.start(rec, "clear", job)
    started.units = #units
    started.automation = "I hunt them with my own gun, kiting; job_done says how many are left."
    return started
  end
  local found = groups(list, e.position)
  -- (Where arm gets its threat from when it is asked for next: the nest this was sent to.)
  rec.defense = rec.defense or {}
  rec.defense.clear_target = {x = found[1][1].position.x, y = found[1][1].position.y, tick = game.tick}
  local spawners, worms = counts(list)
  local job = {groups = found, all = list, total = #list, spawners = spawners, stage = "pick", methods = {}, placed = 0, recovered = 0, lost = 0,
    ammo_used = 0, flares = 0, vehicle_only = type(args.vehicle) == "string" and args.vehicle or nil}
  job.describe = "clearing " .. spawners .. " nests and " .. worms .. " worms"
  -- The loadout first (`arm`), with turrets and their ammo from the chests near or pinged, so what is in them counts.
  -- (Sized to the job: the nests' health and what they send against gun, turrets, repair packs and capsules - kit.fetch_plan reads `sizer`.)
  local arm_args = {more = {turrets = TURRET_CAP, turret_ammo = math.ceil(CHEST_ROUNDS / TURRET_CAP), sizer = M.sizer(rec, list)}}
  local fetch = not (rec.starter or rec.held_order) and (#defense.kit.fetch_plan(rec, arm_args.more) > 0 or #defense.kit.swap_steps(rec) > 0)
  if fetch then
    local arming = defense.arm_up(rec, arm_args)
    job.kind = "clear"
    rec.job.then_job = job
    return {started = job.describe .. " (arming from my chests first)", spawners = spawners, worms = worms, groups = #found,
      fetching = arming.fetching, from_chests = arming.from_chests, fetched_for_the_job = arming.fetched_for_the_job, nearest_nest_tiles = far,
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
  if far then started.nearest_nest_tiles = far end
  -- (Everything the group has to be beaten with one loadout: a nest of one family and a nest of another side by side are both named.)
  local against = {}
  for _, f in ipairs(foes(e, found[1])) do against[#against + 1] = f.proto.name .. " x" .. f.n end
  started.first = {at = util.pos(found[1][1].position), method = plan.method, turrets = plan.n, ammo = plan.ammo,
    vehicle = plan.vehicle and plan.vehicle.name, why = plan.why, against = against, estimate = plan.estimate, turret_choice = plan.choice,
    spacing = plan.gap and (plan.gap > 2.3 and ("spaced " .. string.format("%.1f", plan.gap) .. " tiles apart: the enemies splash") or "tight: no splash expected") or nil}
  started.automation = "I fight it myself, no automation: " .. ({turrets = "turrets placed, loaded and picked up by hand", siege = "a fortified position outside every reach; I snipe with my long gun",
    atomic = "I fire an atomic rocket from the launcher's reach and run from the blast",
    artillery = "I aim the artillery", spidertron = "I ride the spidertron", vehicle = "I drive and shoot", ["on foot"] = "with my own gun"})[plan.method] ..
    "; job_done says what was cleared and what it cost."
  return started
end

return M
