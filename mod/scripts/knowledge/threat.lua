-- What things do and what they resist, read from prototypes only (any mod): the damage types and amounts of an ammo item, a
-- turret's or a unit's attack, whether an attack hits an area (and how far), what an enemy resists, and what armor resists.
-- Nothing is named here: an attack's effects are walked as plain data (`damage` effects, `area` triggers, `nested-result`,
-- the projectiles and explosions it creates), so a modded weapon or a Lignumis native is read the same way as vanilla's.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local sorted = require("scripts.core.sorted")
local gunproto = require("scripts.core.gun_proto")

local M = {}

-- A trigger whose `force` is one of these never reaches the shooter's own force.
local OWN_SAFE = {enemy = true, ["not-same"] = true, ["not-friend"] = true}
local DEPTH = 30
-- Effects that spread over an area without saying how far (flames, gas clouds, fire, stickers): treated as this wide.
M.SPREAD_RADIUS = 3
M.MIN_AREA = 1.5 -- a damaging area narrower than this hits what it is aimed at
M.BOMB_BLAST = 15 -- a blast wider than this is a bomb's: no hand gun is given it, and on foot only a plan fires it (`bomb`)
-- How far enemies are read for what is being asked (`enemies`, the radius):
M.AT_VEHICLE = 40     -- the group a vehicle is loaded for
M.AT_TURRET = 60      -- what comes at one turret, or at the engineer for what it throws
M.AROUND = 100        -- what a place being defended has round it: the wave, the turrets to build there
M.ARMING = 150        -- the place the engineer's own gear is chosen for
-- An enemy whose attack reaches less than this bites (it has to touch); from this on it shoots: a wall doesn't stop it.
M.MELEE_RANGE = 4

local walk

-- What the mod knows of a smoke cloud entity's own damaging action (data-final-fixes.lua: mod-data `ai-engineer-clouds`): {harm, radius,
-- duration}, or nil.
function M.cloud(name)
  local data = prototypes.mod_data["ai-engineer-clouds"]
  return data and data.data[name] or nil
end

local function blank() return {damage = {}, hits = {}, dot = {}, ground = {}, radius = 0, own = 0, scatter = 0, forces = {}, areas = {}, stickers = {}} end

-- A periodic damage (a fire, a cloud, a sticker): counted per second on what stays in it, not per shot.
local function over_time(acc, kind, amount, interval)
  if amount and amount > 0 then acc.dot[#acc.dot + 1] = {type = kind, amount = amount, interval = math.max(interval or 1, 1)} end
end

-- What a prototype an effect creates does when it hits.
local function created(name, acc, radius, scatter, safe, depth, seen, times)
  local proto = prototypes.entity[name]
  if not proto or seen[name] then return end
  seen[name] = true
  local function get(field)
    local ok, value = pcall(function() return proto[field] end)
    if ok then return value end
  end
  local function area()
    local r = M.SPREAD_RADIUS + scatter
    acc.radius = math.max(acc.radius, r)
    if not safe then acc.own = math.max(acc.own, r) end
    acc.spreads = true
  end
  if proto.type == "combat-robot" then
    acc.robots = (acc.robots or 0) + times
    acc.robot = name
    seen[name] = nil
    return
  end
  if proto.type == "fire" then
    local tick = get("damage_per_tick")
    if tick then over_time(acc, tick.type, tick.amount, 1) end
    local data = prototypes.mod_data["ai-engineer-fires"]
    if data and data.data[name] then acc.ground[#acc.ground + 1] = data.data[name] end
    area()
  elseif proto.type == "smoke-with-trigger" then
    -- (Its action repeats every action_cooldown while it lasts.)
    local inside = blank()
    walk({get("action")}, inside, 0, 0, false, depth + 1, {}, 1)
    for _, h in ipairs(inside.hits) do over_time(acc, h.type, h.amount * h.count, get("action_cooldown")) end
    for _, d in ipairs(inside.dot) do acc.dot[#acc.dot + 1] = d end
    for _, a in ipairs(inside.areas) do acc.areas[#acc.areas + 1] = a end
    for k in pairs(inside.stickers) do acc.stickers[k] = true end
    if inside.slow then acc.slow = math.min(acc.slow or 1, inside.slow) end
    acc.radius, acc.own = math.max(acc.radius, inside.radius), math.max(acc.own, inside.own)
    local cloud = M.cloud(name)
    local widest = 0
    for _, a in ipairs(inside.areas) do widest = math.max(widest, a.radius) end
    acc.cloud = {radius = widest, duration = cloud and cloud.duration or 1200}
    area()
  else
    -- (What it can hit of the shooter's own on its way: the layers it collides with, unless it spares its own force.)
    if proto.type == "projectile" then
      acc.flies = true
      local forces, through = prototypes.mod_data["ai-engineer-projectiles"], prototypes.mod_data["ai-engineer-piercing"]
      local force = forces and forces.data[name] or "all"
      local layers = (get("hit_collision_mask") or {}).layers or {}
      if not OWN_SAFE[force] then
        acc.strikes = acc.strikes or {}
        for layer in pairs(layers) do acc.strikes[layer] = true end
      end
      -- (Trees and rocks, nobody's: a round with a body that doesn't pierce ends in the first one, unless it hits enemies alone.)
      local box = get("collision_box")
      local width = box and box.right_bottom.x - box.left_top.x or 0
      if width > 0 and force ~= "enemy" and force ~= "not-friend" and not (through and through.data[name]) then
        acc.stopped = acc.stopped or {width = 0, layers = {}}
        acc.stopped.width = math.max(acc.stopped.width, width)
        for layer in pairs(layers) do acc.stopped.layers[layer] = true end
      end
    end
    -- (A stream, like a worm's spit, keeps its effects in initial_action.)
    for _, field in ipairs({"attack_result", "final_attack_result", "initial_action"}) do
      local results = get(field)
      if results then walk(results, acc, radius, scatter, safe, depth + 1, seen, times) end
    end
    if proto.type == "stream" then area() end
  end
  seen[name] = nil
end

-- Walks an attack's data into `acc`: {damage = {type = total a shot}, hits = {{type, amount, count}} (resistances apply to each
-- hit), dot = {{type, amount, interval}}, radius = widest area that damages, own = the same for areas that can reach the
-- shooter's own force, slow = the movement left to what it sticks to}. `radius`: the damaging area the node sits in; `scatter`:
-- how far the points it was made at may be spread (an `area` trigger with `target_entities = false` only picks points: a
-- shotgun's pellets are not an area, a cluster grenade's blasts are, spread that far); `safe`: inside an area that spares the
-- shooter's force; `times`: how often this is done per shot (pellets, cluster bombs, a beam's ticks).
walk = function(node, acc, radius, scatter, safe, depth, seen, times)
  if type(node) ~= "table" or depth > DEPTH then return end
  if type(node.repeat_count) == "number" then times = times * node.repeat_count end
  if type(node.cluster_count) == "number" then times = times * node.cluster_count end
  if type(node.probability) == "number" and node.probability < 1 then times = times * node.probability end
  if node.type == "area" and type(node.radius) == "number" then
    acc.forces[node.force or "all"] = true
    acc.areas[#acc.areas + 1] = {radius = node.radius, force = node.force or "all", flags = node.entity_flags, entities = node.target_entities ~= false}
    safe = safe or OWN_SAFE[node.force or "all"] == true
    if node.target_entities == false then
      scatter = scatter + node.radius
      acc.scatter = math.max(acc.scatter, node.radius)
    else radius = math.max(radius, node.radius) end
  end
  if node.type == "damage" and type(node.damage) == "table" and node.damage.type then
    local amount = node.damage.amount or 0
    acc.damage[node.damage.type] = (acc.damage[node.damage.type] or 0) + amount * times
    acc.hits[#acc.hits + 1] = {type = node.damage.type, amount = amount, count = times}
    if radius >= M.MIN_AREA then
      local r = radius + scatter
      acc.radius = math.max(acc.radius, r)
      if not safe then acc.own = math.max(acc.own, r) end
    end
  end
  if node.type == "create-fire" then
    local r = M.SPREAD_RADIUS + scatter
    acc.radius = math.max(acc.radius, r)
    if not safe then acc.own = math.max(acc.own, r) end
    acc.spreads = true
  end
  if node.type == "create-sticker" and type(node.sticker) == "string" then
    local proto = prototypes.entity[node.sticker]
    if proto then
      acc.stickers[node.sticker] = true
      local ok, damage, interval = pcall(function() return proto.damage, proto.damage_interval end)
      if ok and damage and damage.type then over_time(acc, damage.type, damage.amount, interval) end
      local moves, m = pcall(function() return proto.sticker_movement_modifiers end)
      if moves and m and m.target_movement_modifier_from then acc.slow = math.min(acc.slow or 1, m.target_movement_modifier_from) end
    end
  end
  -- A beam ticks every damage_interval while it lasts.
  if node.type == "beam" and type(node.beam) == "string" then
    local proto = prototypes.entity[node.beam]
    local ok, interval = pcall(function() return proto.damage_interval end)
    local ticks = ok and interval and interval > 0 and math.max(math.floor(((node.duration or interval) - 1) / interval), 1) or 1
    created(node.beam, acc, radius, scatter, safe, depth, seen, times * ticks)
  end
  if node.type == "chain" and type(node.chain) == "string" then
    local data = prototypes.mod_data["ai-engineer-chains"]
    local chain = data and data.data[node.chain]
    if chain then
      acc.jumps = math.max(acc.jumps or 0, chain.max_jumps or 0)
      -- (Its first strike is the hit on the target itself, which the beam beside it already counts.)
      local jumped = blank()
      walk({chain.action}, jumped, radius, scatter, safe, depth + 1, {}, times)
      acc.chain = jumped
    end
  end
  for _, key in ipairs({"entity_name", "projectile", "stream", "explosion"}) do
    if type(node[key]) == "string" then created(node[key], acc, radius, scatter, safe, depth, seen, times) end
  end
  for _, child in pairs(node) do
    if type(child) == "table" then walk(child, acc, radius, scatter, safe, depth + 1, seen, times) end
  end
end

local function analyse(action, hit_radius)
  local acc = blank()
  walk(action, acc, hit_radius or 0, 0, false, 0, {}, 1)
  if #acc.hits == 0 and acc.chain then acc.hits, acc.damage, acc.dot = acc.chain.hits, acc.chain.damage, acc.chain.dot end
  return acc
end

-- An ammo item's damage by type, and its area radius (0: it hits what it is aimed at only). Cached per load: prototypes only.
local ammo_cache = {}
function M.ammo(name)
  local cached = ammo_cache[name]
  if cached then return cached end
  local item = prototypes.item[name]
  local ok, ammo_type = pcall(function() return item and item.get_ammo_type("player") or nil end)
  local out = blank()
  if ok and ammo_type then
    out = analyse(ammo_type.action)
    -- (How far a gun or turret that fires it reaches: its own range times this.)
    out.range_mod = ammo_type.range_modifier or 1
    -- Fired in a direction (a shotgun's pellets), not at the target: what stands in the way is hit, if it collides with one of `strikes`
    -- (nil: anything). Projectiles that spare the shooter's force (a modpack's rifle rounds) fly past what is ours.
    out.line = ammo_type.target_type == "direction" and (out.strikes ~= nil or not out.flies)
    out.skips = ammo_type.target_type == "direction" and out.flies and #out.areas == 0 and M.skips(ammo_type.action) or nil
  end
  ammo_cache[name] = out
  return out
end

-- Whether a shot of `info` (M.ammo's) is pellets: fired in a direction (`line`), several hits a shot. (A single bullet or beam fired in
-- a direction is not.)
function M.pellets(info)
  if not info.line then return false end
  for _, h in ipairs(info.hits or {}) do
    if h.count > 1 then return true end
  end
  return false
end
-- Of a shot's pellets, the share that hits one target `d` tiles off (measured with the vanilla shotgun: all to 4 tiles, 0.6 at 8, 0.4 at
-- 10, 0.25 from 14). 1 for a shot that isn't pellets.
function M.landed(info, d)
  if d <= 4 or not M.pellets(info) then return 1 end
  if d <= 10 then return 1 - 0.1 * (d - 4) end
  if d <= 14 then return 0.4 - 0.0375 * (d - 10) end
  return 0.25
end

-- What an entity prototype's own attack does (a unit's bite, a worm's spit, a turret's gun with no ammo item).
function M.attack(proto)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  if not (ok and ap and ap.ammo_type) then return blank() end
  return analyse(ap.ammo_type.action)
end

-- What an entity prototype resists: {type = {decrease, percent}}.
function M.resistances(proto)
  local out = {}
  local ok, list = pcall(function() return proto.resistances end)
  if ok then
    for kind, r in pairs(list or {}) do out[kind] = {decrease = r.decrease or 0, percent = r.percent or 0} end
  end
  return out
end

-- Factorio's rule: flat decrease first (a decrease past the damage leaves a sliver), then the percentage.
function M.after(amount, resistance)
  if not resistance then return amount end
  local d, p = resistance.decrease or 0, resistance.percent or 0
  local left
  if amount > d then left = amount - d else left = 1 / (d - amount + 2) end
  return left * (1 - math.min(p, 1))
end

-- What one shot of `info` does to a body with `resist`, damage times `mult` (research, the gun's own modifier): each hit and each
-- damage type on its own, so a flat decrease bites every one of them.
function M.per_shot(info, resist, mult)
  local sum = 0
  if not info.hits then
    -- (Only totals by type known: each as one hit.)
    for kind, amount in pairs(info.damage or {}) do sum = sum + M.after(amount * (mult or 1), resist[kind]) end
    return sum
  end
  for _, h in ipairs(info.hits) do sum = sum + h.count * M.after(h.amount * (mult or 1), resist[h.type]) end
  return sum
end

-- What its fires, clouds and stickers do a second to one that stays in them.
function M.over_time(info, resist, mult)
  local sum = 0
  for _, d in ipairs(info.dot or {}) do sum = sum + M.after(d.amount * (mult or 1), resist[d.type]) * 60 / d.interval end
  return sum
end
-- The one reading of an enemy's own attack, as it lands (each rule measured on the game, `test defense` CASE=bites): the
-- prototype's damage_modifier goes into every hit before the resistances; a spit leaves ground that burns what stands in it every
-- FIRE_TICKS by the same modifier, more the more often it is spat on, up to the fire's maximum; a unit's spit comes every cooldown and
-- warmup, a worm's about every two seconds whatever its cooldown says (1.8 to 2.9 s measured).
local FIRE_TICKS, SPIT_TICKS, WHOLE_SPIT_TICKS = 10, 90, 130
local bites = {}
-- Why what `proto` deals can't be told from its prototype, or nil. A segmented unit hurts with its body and what its territory
-- does; a walker's feet may hurt (their triggers are there, how often they come down is not); what stands in a turret or a
-- character's hands is its ammunition's.
local function unread_of(proto, ap)
  if proto.type == "segmented-unit" then return "it hurts with its body and its territory, which no attack of its prototype tells" end
  local ok, engine = pcall(function() return proto.spider_engine end)
  for _, leg in ipairs(ok and engine and engine.legs or {}) do
    for _, trigger in ipairs({leg.leg_hit_the_ground_trigger or false, leg.leg_hit_the_ground_when_attacking_trigger or false}) do
      local feet = trigger and analyse(trigger)
      if feet and (#feet.hits > 0 or #feet.dot > 0) then return "its feet hurt, and how often they come down isn't in its prototype" end
    end
  end
  if enemies.is_gun(proto.type) and proto.type ~= "turret" and not (ap and ap.ammo_type) then
    return "what it deals is its ammunition's"
  end
end
function M.bite(proto)
  local known = bites[proto.name]
  if known then return known end
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  local unread = unread_of(proto, ok and ap or nil)
  if not (ok and ap) then
    bites[proto.name] = {hits = {}, dot = {}, ground = {}, period = 60, stream_floor = 60, unread = unread}
    return bites[proto.name]
  end
  local attack, mult = M.attack(proto), ap.damage_modifier or 1
  local stream = ap.type == "stream"
  local out = {hits = {}, dot = {}, ground = {}, unread = unread,
    period = stream and math.max((ap.cooldown or 60) + (ap.warmup or 0), WHOLE_SPIT_TICKS) or math.max(ap.cooldown or 60, 1),
    -- (The rate the estimates of a body on the move were tuned on: a spit no oftener than SPIT_TICKS.)
    stream_floor = math.max(ap.cooldown or 60, stream and SPIT_TICKS or 1)}
  for _, h in ipairs(attack.hits) do out.hits[#out.hits + 1] = {type = h.type, amount = h.amount * mult, count = h.count} end
  for _, d in ipairs(attack.dot) do out.dot[#out.dot + 1] = {type = d.type, amount = d.amount * mult, interval = d.interval} end
  for _, f in ipairs(attack.ground) do
    local piled = out.period * f.decay < f.step and math.max(f.max - f.decay * out.period / 2, 1) or 1
    for _, h in ipairs(f.hits) do
      out.ground[#out.ground + 1] = {type = h.type, amount = h.amount * mult * piled, units_only = f.units_only}
    end
  end
  bites[proto.name] = out
  return out
end

-- What one enemy deals a second to a body with `resist`. `standing`: all of it, to one who stays where it is spat at - the hits and the
-- ground they leave. Without it: the hits alone at the tuned rate, what the estimates charge a body that keeps moving (their margins
-- were measured with this figure; a walker was measured to take about twice it, mostly from the ground it crosses).
function M.unit_dps(proto, resist, standing)
  local bite = M.bite(proto)
  local sum = M.per_shot(bite, resist) * 60 / (standing and bite.period or bite.stream_floor) + M.over_time(bite, resist)
  for _, g in ipairs(standing and bite.ground or {}) do sum = sum + M.after(g.amount, resist[g.type]) * 60 / FIRE_TICKS end
  return sum
end

-- Damage per hit against `enemies` (a list of {resist = {...}, weight = n}): the mean over them by weight (a second of what
-- burns or sticks counted in).
function M.effective(info, enemies)
  local total, weights = 0, 0
  for _, enemy in ipairs(enemies) do
    total = total + (M.per_shot(info, enemy.resist) + M.over_time(info, enemy.resist)) * (enemy.weight or 1)
    weights = weights + (enemy.weight or 1)
  end
  return weights > 0 and (total / weights) or 0
end

-- What a unit, worm or spawner does as it dies (its dying explosion and trigger): the same shape as an attack.
function M.death(proto)
  local nodes = {}
  local ok, trigger = pcall(function() return proto.dying_trigger_effect end)
  if ok and trigger then nodes[#nodes + 1] = trigger end
  local out = analyse(nodes)
  local exploded, list = pcall(function() return proto.dying_explosion end)
  for _, x in ipairs(exploded and list or {}) do
    local name = type(x.name) == "string" and x.name or (x.name and x.name.name)
    if name then created(name, out, 0, 0, false, 0, {}, 1) end
  end
  return out
end

-- One enemy prototype as the estimates read it: {name, resist, attack, bite (M.bite), weight (how many), health, range (its attack's),
-- splash (the widest area it hurts)}.
-- (`health`: what one has, given by who sees it standing - a nest has more than its prototype (core/enemies.max_health).)
function M.entry(proto, n, health)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  local attack = M.attack(proto)
  -- (The widest area that one of its attacks, or its dying, hurts: a spitter's splash, a worm's, an explosive biter's death.)
  local okd, death = pcall(M.death, proto)
  if not okd then util.unexpected("death effect of " .. proto.name, death) end
  local splash = math.max(attack.radius or 0, okd and death and (death.radius or 0) or 0)
  return {name = proto.name, resist = M.resistances(proto), attack = attack, bite = M.bite(proto), weight = n or 1, health = health or proto.get_max_health(),
    range = ok and ap and ap.range or 0, splash = splash}
end

-- How many rounds of `info` (an ammo, damage times `mult`) kill everything in `entries` (M.entry's: resist, health, weight), whole
-- hits after each one's resistances. Who asks adds KILL_MARGIN for the shots that miss or go past the dead.
M.KILL_MARGIN = 1.5

-- What healing items add to the damage it can take over `seconds` (one use each half second, as engineer.care eats them).
function M.healing(e, seconds)
  local uses, total = math.floor(seconds * 2) + 1, 0
  for _, h in ipairs(M.heal_items()) do
    local n = math.min(e.get_item_count(h.name), uses)
    total, uses = total + n * h.heal, uses - n
  end
  return total
end
-- The shield it wears: its full charge (it recharges between fights, and may have been spent a moment ago), of the character's grid (the
-- armor stack's reads no shield).
function M.shield_of(e) return e.grid and e.grid.max_shield or 0 end
function M.rounds_to_kill(entries, info, mult)
  local sum = 0
  for _, en in ipairs(entries) do
    local per = M.per_shot(info, en.resist, mult) + M.over_time(info, en.resist, mult)
    sum = sum + en.weight * en.health / math.max(per, 0.1)
  end
  return sum
end

-- The widest splash among the enemies expected (0: all melee or single-target: turrets can stand tight).
function M.splash(enemies)
  local widest = 0
  for _, en in ipairs(enemies or {}) do
    if en.weight > 0 then widest = math.max(widest, en.splash or 0) end
  end
  return widest
end

-- What a weapon (`ap`) with `ammo` (or its own attack when it has none: an electric turret's) does a second to a mixed group `enemies`:
-- the damage after each family's resistances, taken together by time to kill - each one's health and count over what it takes from it.
function M.value_vs(force, ap, ammo, enemies, turret_name)
  local st = M.shot_stats(force, ap, ammo, turret_name)
  local info = ammo and M.ammo(ammo) or M.attack({attack_parameters = ap})
  if not enemies or #enemies == 0 then return M.per_shot(info, {}, st.mult) * st.rate + M.over_time(info, {}, st.mult) end
  local hp, time = 0, 0
  for _, en in ipairs(enemies) do
    local dps = math.max(M.per_shot(info, en.resist, st.mult) * st.rate + M.over_time(info, en.resist, st.mult), 0.01)
    local w = en.weight * (en.health or 1)
    hp, time = hp + w, time + w / dps
  end
  return hp / math.max(time, 1e-9)
end

-- How much punishment a body with `max_health` and `resist` takes from the group's attacks, as a multiple of its health (higher:
-- tougher). A building's: the ground a spit leaves doesn't burn it.
function M.toughness(max_health, resist, enemies)
  local sum, taken = 0, 0
  for _, h in ipairs(M.incoming(enemies or {}, true)) do
    sum = sum + h.weight * h.amount
    taken = taken + h.weight * M.after(h.amount, resist[h.type])
  end
  return max_health / math.max(sum > 0 and taken / sum or 1, 0.05)
end

-- The enemies near `center`: {name, resist, attack, weight}, units, worms and spawners (any prototype of an enemy force), by name.
local ENEMY_TYPES = enemies.HOSTILE_TYPES
function M.enemies(surface, force, center, radius)
  local by = {}
  local list = {}
  for _, e in ipairs(enemies.near(surface, force, center, radius or 120, ENEMY_TYPES)) do
    local entry = by[e.name]
    if not entry then
      entry = M.entry(e.prototype, 0, enemies.max_health(e.prototype, surface, e))
      by[e.name] = entry
      list[#list + 1] = entry
    end
    entry.weight = entry.weight + 1
  end
  table.sort(list, function(a, b) return a.name < b.name end)
  return list
end

-- The hits the enemies deal, as they land ({type, amount, weight: how many of them a second, all together}). `building`: without what
-- only burns units.
function M.incoming(enemies, building)
  local out = {}
  local function add(h, weight) out[#out + 1] = {type = h.type, amount = h.amount, weight = weight} end
  for _, enemy in ipairs(enemies) do
    local bite, n = enemy.bite, enemy.weight
    for _, h in ipairs(bite.hits) do add(h, h.count * n * 60 / bite.period) end
    for _, d in ipairs(bite.dot) do add(d, n * 60 / d.interval) end
    for _, g in ipairs(bite.ground) do
      if not (building and g.units_only) then add(g, n * 60 / FIRE_TICKS) end
    end
  end
  return out
end

-- How much of `incoming` an armor item takes off: what its resistances remove from each hit.
function M.armor_saves(armor_name, incoming)
  local resist = M.resistances(prototypes.item[armor_name])
  local saved = 0
  for _, h in ipairs(incoming) do saved = saved + h.weight * (h.amount - M.after(h.amount, resist[h.type])) end
  return saved
end

-- The farthest any weapon firing ammo of each category reaches (guns and ammo turrets): the reach a category's ammo is judged against.
local reach_cache
local function reach_of(category)
  if not reach_cache then
    reach_cache = {}
    local function note(ap)
      if not ap then return end
      local list = ap.ammo_categories or (ap.ammo_category and {ap.ammo_category}) or {}
      for _, c in pairs(list) do
        local name = type(c) == "string" and c or c.name
        if name then reach_cache[name] = math.max(reach_cache[name] or 0, ap.range or 0) end
      end
    end
    for _, p in pairs(prototypes.get_item_filtered{{filter = "type", type = "gun"}}) do pcall(function() note(gunproto.attack(p)) end) end
    for _, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "ammo-turret"}}) do pcall(function() note(gunproto.attack(p)) end) end
  end
  return reach_cache[category]
end
M.reach_of = reach_of

-- An ammo item's category name (nil: no such ammo). The one reader of it.
local categories = {} -- (prototype-only: a name's category, or false)
function M.category(ammo_name)
  local known = categories[ammo_name]
  if known == nil then
    local ok, c = pcall(function() return prototypes.item[ammo_name].ammo_category.name end)
    known = ok and c or false
    categories[ammo_name] = known
  end
  return known or nil
end

-- Ammo whose own blast is wider than half the reach of the weapons that fire it (the blast of a nuclear bomb dwarfs any safe
-- distance): never a loadout. Read from the blast radius and the weapons' ranges, never from a name.
function M.too_big(ammo_name)
  local cat = M.category(ammo_name)
  local reach = cat and reach_of(cat)
  local own = M.ammo(ammo_name).own or 0
  return own > 0 and reach ~= nil and reach > 0 and own * 2 > reach
end

-- Whether `name` is a bomb (BOMB_BLAST): too wide for a hand gun to be given by itself. The one answer for the choice of a hand
-- gun's ammo and for the trigger. (Not `too_big`: that is a blast against the reach of what fires it, and holds for turrets and
-- vehicles too.)
function M.bomb(name)
  return (M.ammo(name).own or 0) > M.BOMB_BLAST
end

-- Whether what `name` fires hits an area: a blast, or a chain.
function M.hits_area(name)
  return (M.ammo(name).own or 0) > 0 or M.ammo(name).chain ~= nil
end

-- The widest area an item's attack covers, 0 when it hits only its target; with the plain "how" for the result.
function M.blast(ammo_name)
  local info = M.ammo(ammo_name)
  return info.own, info.spreads
end

-- What the combat robots a capsule puts out do in all: damage a second times how long they live times how many (the damage over
-- their lifetime, from the robot's attack and `time_to_live`), the figure to rank robot capsules by. 0 for a capsule with none.
function M.robot_worth(cap, ctx)
  local proto = cap and cap.robot and prototypes.entity[cap.robot]
  if not proto then return 0, 0 end
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  local okt, ttl = pcall(function() return proto.time_to_live end)
  local life = ((okt and ttl or 600) / 60) * (ctx and ctx.lifetime or 1)
  -- (Robots past the number the force lets follow don't follow: only the room that is left counts.)
  local n = cap.robots or 1
  if ctx and ctx.room then n = math.min(n, math.max(ctx.room, 0)) end
  local dps
  if ctx and ctx.force and ok and ap then
    -- The robot's shot by the force's research on its ammo category (damage and shooting speed), against the enemies' resistances.
    dps = M.value_vs(ctx.force, ap, nil, ctx.enemies, nil)
  else
    local info = M.attack(proto)
    local cooldown = ok and ap and ap.cooldown or 60
    dps = M.per_shot(info, {}) * 60 / math.max(cooldown, 1) + M.over_time(info, {})
  end
  -- The second value: what the robots soak, as health they put between the enemies and the engineer, while they live.
  return n * dps * life, n * proto.get_max_health() * math.min(life / 20, 1)
end

-- What the robots' worth depends on, read for the character `e`: the enemies near, the force's research, how many more may follow.
function M.robot_context(e)
  local ctx = {force = e.force, enemies = M.enemies(e.surface, e.force, e.position, 60), lifetime = 1}
  local ok, maxn = pcall(function() return e.force.maximum_following_robot_count end)
  local okf, following = pcall(function() return #e.following_robots end)
  local okb, bonus = pcall(function() return e.character_maximum_following_robot_count_bonus end)
  local okl, lifetime = pcall(function() return e.following_robots_lifetime_modifier end)
  if ok and maxn then ctx.room = maxn + (okb and bonus or 0) - (okf and following or 0) end
  if okl and lifetime then ctx.lifetime = lifetime end
  return ctx
end

-- The first projectile an ammo's or a capsule's action throws: {projectile, speed (starting), acceleration, max_speed}; nil: none.
local function thrown(action)
  local projectile, speed
  local function find(node, depth)
    if type(node) ~= "table" or depth > 12 or projectile then return end
    if node.type == "projectile" and type(node.projectile) == "string" then projectile, speed = node.projectile, node.starting_speed or 0.3 return end
    for _, child in pairs(node) do find(child, depth + 1) end
  end
  find(action, 0)
  if not projectile then return nil end
  local pp = prototypes.entity[projectile]
  local okp, a = pcall(function() return pp.acceleration end)
  local okm, m = pcall(function() return pp.max_speed end)
  return {projectile = projectile, speed = speed, acceleration = okp and a or 0, max_speed = okm and m or nil}
end

-- How a round of `ammo_name` flies: {speed (starting), acceleration, max_speed, projectile} from its projectile prototype (nil: not a
-- projectile). The ticks it takes over a distance: M.flight_ticks.
function M.flight(ammo_name)
  local item = prototypes.item[ammo_name]
  local ok, at = pcall(function() return item and item.get_ammo_type("player") or nil end)
  if not (ok and at) then return nil end
  return thrown(at.action)
end

-- A round fired in a direction that hurts only what it meets where a tick's step ends (a hit that is no area; the game's own pellets
-- ask to hit where they collide): one that flies further in a tick than what it meets is long goes past it at most distances, and never
-- hurts anything nearer than its first step. Measured on a modpack's rifle rounds, 4.5 tiles a tick: nothing within 5.6 tiles, and
-- about one in four beyond. A turret aims at the enemy itself and always hits. {step (tiles a tick), share (of the shots that hurt)}.
local BODY = 0.3 -- half of a small enemy
local BITE = 1.5 -- how near what bites stands
function M.skips(action)
  local f = thrown(action)
  local proto = f and prototypes.entity[f.projectile]
  if not proto or proto.hit_at_collision_position or (proto.piercing_damage or 0) > 0 then return nil end
  local box = proto.collision_box
  local long = math.max(box and box.right_bottom.y or 0, 0) + BODY
  return {step = f.speed, share = math.min(1, long / f.speed)}
end
-- The rounds it takes for `hits` of them to hurt, from a gun in hand or a vehicle's.
function M.rounds_for(ammo_name, hits)
  local skips = M.ammo(ammo_name).skips
  return skips and hits / skips.share or hits
end

function M.flight_ticks(f, d)
  local v0, a, vmax = f.speed or 0.3, f.acceleration or 0, f.max_speed or math.huge
  local x, k = 0, 0
  while x < d and k < 3000 do
    k = k + 1
    x = x + math.min(v0 + a * k, vmax)
  end
  return k
end

-- What a shot of `ammo_name` from a weapon with `ap` (attack_parameters) is worth to `force`: the damage multiplier (the weapon's own
-- modifier and the force's research on the ammo's category, plus the turret research when `turret_name` is a turret) and the shots a
-- second that hurt (cooldown and the gun-speed research; M.skips), `fired`: all of them, the reach, `dead`: how near it hurts nothing (nil: it hits there too). The one place the research bonuses are read: everything that estimates
-- a shot (kit roles, target priority, the nest estimate, turret ammo) uses it.
-- (The force's research bonuses are read on every call: a script or a research can change them within a tick, and a memo would
-- answer the old value for the rest of that tick.)
local function bonuses(force, category, turret_name)
  return {damage = category and force.get_ammo_damage_modifier(category) or 0, speed = category and force.get_gun_speed_modifier(category) or 0,
    turret = turret_name and force.get_turret_attack_modifier(turret_name) or nil}
end
function M.shot_stats(force, ap, ammo_name, turret_name)
  local category = ammo_name and M.category(ammo_name)
  -- (An electric turret - laser, tesla - has no ammo item: its category is the one its attack names.)
  if not category and ap then
    local ok, c = pcall(function()
      local cat = ap.ammo_category or (ap.ammo_categories and ap.ammo_categories[1])
      return type(cat) == "string" and cat or (cat and cat.name)
    end)
    category = ok and c or nil
  end
  local b = bonuses(force, category, turret_name)
  local mult = (ap and ap.damage_modifier or 1) * (1 + b.damage)
  if turret_name then mult = mult * (1 + b.turret) end
  local rate = 60 / math.max(ap and ap.cooldown or 60, 1) * (1 + b.speed)
  local skips = not turret_name and ammo_name and M.ammo(ammo_name).skips or nil
  local dead = skips and skips.step + (ap and ap.projectile_creation_distance or 0) or 0
  return {mult = mult, rate = rate * (skips and skips.share or 1), fired = rate, range = ap and ap.range or 0, category = category,
    dead = dead > BITE and dead or nil}
end

-- A thrown capsule read whole: where it lands (the projectile), how far, how often, and what it does there, from the prototypes:
-- damage per hit and over time, a sticker (and how it slows), combat robots, the areas (radius, which force, which kinds of entity).
-- nil for a capsule that isn't thrown or does nothing to an enemy.
local capsule_cache = {}
function M.capsule(name)
  if capsule_cache[name] ~= nil then return capsule_cache[name] or nil end
  local item = prototypes.item[name]
  local ok, ca = pcall(function() return item and item.capsule_action or nil end)
  local out = false
  if ok and ca and ca.type == "throw" and ca.attack_parameters and ca.attack_parameters.ammo_type then
    local ap = ca.attack_parameters
    local shot = thrown(ap.ammo_type.action)
    local info = analyse(ap.ammo_type.action)
    if shot and (#info.hits > 0 or #info.dot > 0 or info.slow or info.robots) then
      local sticker, duration
      for st in pairs(info.stickers) do
        local sp = prototypes.entity[st]
        local d = sp and sp.get_duration() or 0
        if info.slow and (not duration or d > duration) then sticker, duration = st, d end
      end
      out = {name = name, info = info, projectile = shot.projectile, speed = shot.speed, acceleration = shot.acceleration, max_speed = shot.max_speed, range = ap.range or 20, cooldown = ap.cooldown or 30,
        sticker = sticker, sticker_ticks = duration, robots = info.robots, robot = info.robot, cloud = info.cloud}
    end
  end
  capsule_cache[name] = out
  return out or nil
end

-- What an item that is used on oneself heals (a `use-on-self` capsule's effects with negative damage, summed), 0 for anything else.
-- Prototypes only: fish, a mod's medkit, whatever the game says heals.
local heal_cache = {}
function M.heal(name)
  local cached = heal_cache[name]
  if cached ~= nil then return cached end
  local total = 0
  local item = prototypes.item[name]
  local ok, ca = pcall(function() return item and item.capsule_action or nil end)
  if ok and ca and ca.type == "use-on-self" and ca.attack_parameters and ca.attack_parameters.ammo_type then
    for _, amount in pairs(analyse(ca.attack_parameters.ammo_type.action).damage) do
      if amount < 0 then total = total - amount end
    end
  end
  heal_cache[name] = total
  return total
end

-- The healing items of the game, best first (name, heal), made once per load from the item prototypes in sorted order.
local heal_list
function M.heal_items()
  if not heal_list then
    heal_list = {}
    local names = sorted.keys(prototypes.get_item_filtered{{filter = "type", type = "capsule"}})
    for _, name in ipairs(names) do
      local h = M.heal(name)
      if h > 0 then heal_list[#heal_list + 1] = {name = name, heal = h} end
    end
    table.sort(heal_list, function(a, b) if a.heal ~= b.heal then return a.heal > b.heal end return a.name < b.name end)
  end
  return heal_list
end

-- A thrown capsule's damage and area (a grenade, a poison cloud): {damage = {type = amount}, radius}; nil when it isn't thrown.
local throw_cache = {}
function M.thrown(name)
  if throw_cache[name] ~= nil then return throw_cache[name] or nil end
  local item = prototypes.item[name]
  local ok, ca = pcall(function() return item and item.capsule_action or nil end)
  local out = false
  if ok and ca and ca.type == "throw" and ca.attack_parameters and ca.attack_parameters.ammo_type then
    out = analyse(ca.attack_parameters.ammo_type.action)
    if next(out.damage) == nil or out.radius <= 0 then out = false end
  end
  throw_cache[name] = out
  return out or nil
end

-- Whether two entity prototypes collide: their collision masks share a layer. A vehicle drives over what shares none with it
-- (a transport belt, not an underground belt's ends), so such things neither stop it nor get hurt by it.
function M.collides(a, b)
  local ma, mb = a.collision_mask, b.collision_mask
  if not (ma and mb and ma.layers and mb.layers) then return false end
  for layer in pairs(ma.layers) do
    if mb.layers[layer] then return true end
  end
  return false
end

---------------------------------------------------------------------------
-- Which roaming enemy comes first: the one owner of that score (on foot, from a vehicle's seat, while clearing).

local KEEP = 1.3        -- a new target or gun must be this much better than the one held
local KEEP_TICKS = 45   -- held at least this long
M.KEEP, M.KEEP_TICKS = KEEP, KEEP_TICKS

-- What `e` is hit through: the vehicle's own resistances from a seat, else those of the armor worn.
function M.worn(e)
  local v = e.vehicle
  if v then return M.resistances(v.prototype) end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  return armor.valid_for_read and M.resistances(armor.prototype) or {}
end

-- Of `list` (units), the one that matters most to a body with `resist` at `at`: what it deals it a second plus a share of its health
-- (a thing that takes long to kill), over how soon it is on it. `held` ({target, tick}: the one chosen, and when) is kept for
-- KEEP_TICKS unless another is clearly better. `range`: only those that near. Also returns the best one, held or not.
-- (What a unit deals is worked out once a kind a call: 200 biters are a handful of kinds.)
function M.priority(list, at, resist, held, range)
  local kinds = {}
  local holding = held and held.target and held.target.valid and game.tick - held.tick < KEEP_TICKS and held.target
  local best, best_score, kept
  for _, en in ipairs(list) do
    local p = en.position
    local dx, dy = p.x - at.x, p.y - at.y
    local d = math.sqrt(dx * dx + dy * dy)
    if not range or d <= range then
      local name = en.name
      local k = kinds[name]
      if not k then
        local proto = en.prototype
        local ok, ap = pcall(function() return gunproto.attack(proto) end)
        k = {dps = M.unit_dps(proto, resist, true), reach = ok and ap and ap.range or 1, speed = math.max(proto.speed or 0.2, 0.02)}
        kinds[name] = k
      end
      local score = (k.dps + 0.05 * en.health) / (1 + math.max(d - k.reach, 0) / k.speed / 60 / 4)
      if not best_score or score > best_score then best, best_score = en, score end
      if holding and en == holding then kept = score end
    end
  end
  if kept and kept * KEEP >= best_score then return holding, best end
  return best, best
end

function M.grid_cells(name)
  local grid = prototypes.item[name].equipment_grid
  return grid and grid.width * grid.height or 0
end
-- Whether armor `a` is at least as good as `b` in every resistance and in grid cells, and better somewhere. (No damage mix in it,
-- so it never takes off what `arm` chose against the enemies at hand.)
function M.outclasses(a, b)
  local ra, rb = M.resistances(prototypes.item[a]), M.resistances(prototypes.item[b])
  local better = M.grid_cells(a) > M.grid_cells(b)
  if M.grid_cells(a) < M.grid_cells(b) then return false end
  local kinds = {}
  for k in pairs(ra) do kinds[k] = true end
  for k in pairs(rb) do kinds[k] = true end
  for k in pairs(kinds) do
    for _, field in ipairs({"decrease", "percent"}) do
      local x, y = ra[k] and ra[k][field] or 0, rb[k] and rb[k][field] or 0
      if x < y then return false end
      better = better or x > y
    end
  end
  return better
end

return M
