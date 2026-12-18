-- Defense (the `defense` tool): arming the engineer, fortifying a spot with turrets and walls, keeping owned turrets loaded,
-- artillery modes and manual fire, and telling the app when the base is attacked.
--
-- What is automated and what isn't (said the same way in every result): turrets and walls are placed by the engineer's hands
-- (a job), ammo is carried into turrets by it (from its inventory, its own chests, or magazines it crafts) while it is idle;
-- nothing feeds a turret by belt or inserter, so a turret the engineer can't reach or has no ammo for runs dry.
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local gui = require("scripts.gui")
local jobs = require("scripts.jobs")
local triggers = require("scripts.triggers")
local autopilot = require("scripts.autopilot")
local threat = require("scripts.threat")
local marks = require("scripts.marks")
local M = {}

-- Gun turrets: below AMMO_LOW magazines the upkeep tops them up to AMMO_FILL; a new turret gets AMMO_START at once.
local AMMO_LOW, AMMO_FILL, AMMO_START = 10, 25, 10
-- Artillery: shells are one to a stack, so a handful.
local SHELL_LOW, SHELL_FILL = 1, 5
local UPKEEP_TICKS = 150 -- (not 120: control.lua's respawn check holds that on_nth_tick)
local ATTACK_TOLD = 30 * 60      -- at most one base_attacked event per engineer in this long
local SHORT_TOLD = 5 * 60 * 60   -- and one ammo-short event
local TURRET_MAX, WALL_MAX, RADIUS_MAX = 8, 24, 40
-- Widening the ring against splash was measured to lose turrets (see M.fortify): off, the splash is only reported.
local SPACE_FOR_SPLASH = false
local RING_SLACK = 1.5           -- a turret stands within this many tiles of the asked radius, never further
local WALL_GAP = 3               -- tiles from the turret ring out to the wall arc

-- How good a gun is against nothing in particular, from its prototype: what its best ammo does a second (area and pellets counted),
-- with its reach for a tie. (Used where no enemy is at hand to weigh it against; with enemies the resistance math decides.)
local gun_ranks = {}
local function gun_rank(name)
  if gun_ranks[name] then return gun_ranks[name] end
  local ap = prototypes.item[name].attack_parameters
  local cats, best = {}, 0
  for _, c in ipairs(ap and ap.ammo_categories or {}) do cats[c] = true end
  if ap and ap.ammo_category then cats[ap.ammo_category] = true end
  for _, a in ipairs(M.ammo_list_ref()) do
    if cats[a.category] then best = math.max(best, threat.per_shot(threat.ammo(a.name), {}, ap.damage_modifier or 1)) end
  end
  gun_ranks[name] = best * 60 / math.max(ap and ap.cooldown or 1, 1) + (ap and ap.range or 0) * 1e-3
  return gun_ranks[name]
end
local TURRET_TYPES = {["ammo-turret"] = true}
local ARTILLERY_TYPES = {["artillery-turret"] = true, ["artillery-wagon"] = true}

---------------------------------------------------------------------------
-- Prototype knowledge (prototypes only, sorted: the same on every peer)

local ammo_list
local function ammo_names()
  if not ammo_list then
    ammo_list = {}
    for name, p in pairs(prototypes.get_item_filtered{{filter = "type", type = "ammo"}}) do
      -- (Not ammo whose blast no safe distance is far enough from: threat.too_big.)
      if not threat.too_big(name) then ammo_list[#ammo_list + 1] = {name = name, category = p.ammo_category and p.ammo_category.name} end
    end
    table.sort(ammo_list, function(a, b) return a.name < b.name end)
  end
  return ammo_list
end

M.ammo_list_ref = function() return ammo_names() end

local function items_of_type(kind)
  local out = {}
  for name in pairs(prototypes.get_item_filtered{{filter = "type", type = kind}}) do out[#out + 1] = name end
  table.sort(out)
  return out
end

-- The set of ammo categories an attack takes (a gun item's or a turret's attack parameters).
local function categories_of(ap)
  local set = {}
  if not ap then return set end
  for _, c in ipairs(ap.ammo_categories or {}) do set[c] = true end
  if ap.ammo_category then set[ap.ammo_category] = true end
  return set
end

local function proto_categories(proto)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  return categories_of(ok and ap or nil)
end

local function turret_categories(entity) return proto_categories(entity.prototype) end

-- How strong an ammo is, from its prototype's damage (any mod's), for choosing among what a gun or turret takes.
local function ammo_rank(name)
  local sum = 0
  for _, amount in pairs(threat.ammo(name).damage) do sum = sum + amount end
  return sum
end

-- The best ammo (by rank, then name) of `cats` that `holder` (anything with get_item_count) holds, and how many.
-- The strongest ammo held that fits; `least` leaves out what there is less of.
local function best_ammo(holder, cats, least, vs)
  local best, count, best_value
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] then
      local n = holder.get_item_count(a.name)
      if n >= (least or 1) then
        -- (`vs` = {force, ap, enemies, turret}: by the damage a second against those enemies, else by the ammo's raw damage.)
        local value = vs and threat.value_vs(vs.force, vs.ap, a.name, vs.enemies, vs.turret) or ammo_rank(a.name)
        if not best or value > best_value then best, count, best_value = a.name, n, value end
      end
    end
  end
  return best, count
end

-- The best ammo of `cats` that the force can make at all (enabled recipe), whatever is held.
local function makeable_ammo(force, cats)
  local best
  for _, a in ipairs(ammo_names()) do
    local recipe = force.recipes[a.name]
    if cats[a.category] and recipe and recipe.enabled and (not best or ammo_rank(a.name) > ammo_rank(best)) then best = a.name end
  end
  return best
end

-- The best ammo of `cats` the engineer can hand-craft from what it carries right now (else nil).
local function craftable_ammo(e, cats)
  local best
  for _, a in ipairs(ammo_names()) do
    local recipe = e.force.recipes[a.name]
    if cats[a.category] and recipe and recipe.enabled and e.get_craftable_count(a.name) > 0
      and (not best or ammo_rank(a.name) > ammo_rank(best)) then best = a.name end
  end
  return best
end

local function ammo_inventory(entity)
  return entity.get_inventory(defines.inventory.turret_ammo) or entity.get_inventory(defines.inventory.artillery_turret_ammo)
    or entity.get_inventory(defines.inventory.artillery_wagon_ammo)
end

local function ammo_count(entity)
  local inv = ammo_inventory(entity)
  return inv and inv.get_item_count() or 0
end

-- How many magazines each of `n` turrets at `center` gets: what the enemies there (units near it, the attack group) need to be killed
-- after their resistances, a half again over, shared out, never below the floor (AMMO_START) and never above half a stack (a turret
-- that is lost takes its stack with it). Returns it and how many enemies it was reckoned for.
local function ammo_for(e, ammo, turret_entity, center, n)
  local item = prototypes.item[ammo]
  local floor_, cap = AMMO_START, math.max(math.floor(item.stack_size / 2), AMMO_START)
  local ap = prototypes.entity[turret_entity].attack_parameters
  local mult = threat.shot_stats(e.force, ap, ammo, turret_entity).mult
  local info, size = threat.ammo(ammo), math.max(item.magazine_size or 1, 1)
  local needed, count = 0, 0
  for _, u in ipairs(e.surface.find_entities_filtered{position = center, radius = 50, type = {"unit", "spider-unit", "segmented-unit"}}) do
    if u.force ~= e.force and e.force.is_enemy(u.force) then
      count = count + 1
      local per_mag = threat.per_shot(info, threat.resistances(u.prototype), mult) * size
      needed = needed + u.prototype.get_max_health() / math.max(per_mag, 0.1)
    end
  end
  local each = math.ceil(needed * 1.5 / math.max(n, 1))
  return math.min(math.max(each, floor_), cap), count
end

-- The engineer's own buildings of some types, by unit number.
local function owned(rec, types)
  local out = {}
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and types[entity.type] and entity.surface == rec.entity.surface then out[#out + 1] = entity end
  end
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end

-- Why `name` can't be made now: not researched (and what unlocks it) or the ingredients short.
local function why_not(e, name)
  local recipe = e.force.recipes[name]
  if not recipe then return name .. " doesn't exist in this game" end
  if not recipe.enabled then
    local techs = {}
    for tname, tech in pairs(e.force.technologies) do
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == name then techs[#techs + 1] = tname end
      end
    end
    table.sort(techs)
    return name .. " isn't researched" .. (techs[1] and (": research " .. techs[1]) or "")
  end
  local short = {}
  for _, i in ipairs(recipe.ingredients) do
    local have = e.get_item_count(i.name)
    if have < i.amount then short[#short + 1] = i.amount .. " " .. i.name .. " (have " .. have .. ")" end
  end
  return name .. " needs " .. (#short > 0 and table.concat(short, ", ") or "ingredients made first")
end

local function can_craft(e, name)
  local recipe = e.force.recipes[name]
  return recipe and recipe.enabled and util.crafted_by(recipe, e.prototype.crafting_categories) and e.get_craftable_count(name) > 0
end

-- Whether making `name` now takes only what is spare: nothing is saved up for a goal, the turrets aren't short of ammo (ammo first),
-- and what is held covers two of it (so the last set of materials stays for whatever needs it).
local function surplus_ok(rec, name)
  local d = rec.defense or {}
  if d.low or d.short then return false end
  if jobs.saving_plates and jobs.saving_plates(rec) then return false end
  return rec.entity.get_craftable_count(name) >= 2
end

-- Queues hand-crafting like the craft tool does. `quiet`: its end doesn't wake the AI.
local function craft(rec, name, count, quiet)
  local e = rec.entity
  local n = math.min(count, e.get_craftable_count(name))
  if n <= 0 then return 0 end
  triggers.update(rec)
  local started = e.begin_crafting{recipe = name, count = n, silent = true}
  triggers.update(rec)
  if started > 0 then rec.crafting, rec.crafting_quiet = true, quiet or nil end
  return started
end

---------------------------------------------------------------------------
-- Equipment grids (armor and vehicles)

-- What each equipment type does for the plan. Belt immunity and night vision don't stack: one of each at most.
local KINDS = {["solar-panel-equipment"] = "power", ["generator-equipment"] = "power", ["battery-equipment"] = "battery",
  ["energy-shield-equipment"] = "shield", ["active-defense-equipment"] = "weapon", ["movement-bonus-equipment"] = "movement",
  ["roboport-equipment"] = "roboport", ["belt-immunity-equipment"] = "belt", ["night-vision-equipment"] = "vision",
  ["inventory-bonus-equipment"] = "inventory"}
local MAX_OF = {roboport = 1, belt = 1, vision = 1, inventory = 2, movement = 3, battery = 4}
local CONSUMERS = {"roboport", "movement", "shield", "weapon", "belt", "vision", "inventory"}
local EXTRAS = {"shield", "weapon", "movement"}
local SHIELD_SHARE = 0.1   -- of a shield's recharge flow, averaged over a fight
local HEADROOM = 1.1       -- generation over the sustained draw
local BURST_SECONDS = 10   -- how long batteries carry what bursts past the generation
local LAYOUT_TRIES = 400   -- positions backed out of before a set of equipment counts as not fitting

local function cells_of(eq)
  local shape = eq.shape
  return shape and (shape.width * shape.height) or 1
end

local function read(eq, field)
  local ok, v = pcall(function() return eq[field] end)
  if ok then return v end
  return nil
end

-- The construction robots an inventory holds (what a personal roboport has to charge).
local function robots_in(inv)
  local n = 0
  for _, s in ipairs(inv.get_contents()) do
    local placed = prototypes.item[s.name].place_result
    if placed and placed.type == "construction-robot" then n = n + s.count end
  end
  return n
end

-- What a prototype makes (`gen`, W), draws all through a fight (`use`: constant consumers, weapons at their rate of fire, a share of a
-- shield's recharge) and draws on top of that in bursts (`peak`: the rest of the recharge, the robots it really has to charge), and
-- how strong it is for its size.
local function facts(eq, robots)
  local kind = KINDS[eq.type]
  if not kind then return nil end
  local shape = eq.shape
  local f = {kind = kind, type = eq.type, w = shape and shape.width or 1, h = shape and shape.height or 1, gen = 0, use = 0, peak = 0, buffer = 0}
  local source = read(eq, "electric_energy_source_prototype")
  local flow = source and source.get_input_flow_limit() or 0
  flow = flow < 1e12 and flow * 60 or 0
  if kind == "power" then
    f.gen = (read(eq, "energy_production") or 0) * 60
    local burner = read(eq, "burner_prototype")
    f.fuel = burner and burner.fuel_categories or nil -- (a generator that burns something: it counts only while it can)
  elseif kind == "battery" then
    f.buffer = source and source.buffer_capacity or 0
  elseif kind == "shield" then
    f.use, f.peak = flow * SHIELD_SHARE, flow * (1 - SHIELD_SHARE)
  elseif kind == "roboport" then
    local lp = read(eq, "logistic_parameters") or {}
    local pads = lp.charging_station_count or 0
    if pads == 0 then pads = lp.charging_offsets and #lp.charging_offsets or 0 end
    f.peak = math.min(robots or 0, pads) * (lp.charging_energy or 0) * 60
  else
    local attack = read(eq, "attack_parameters")
    local shot = attack and attack.ammo_type and attack.ammo_type.energy_consumption
    if shot then f.use = shot * 60 / math.max(attack.cooldown or 1, 1)
      -- Equipment that fires only when told to (the discharge defense, by its remote) draws only when it is used: a burst, not a load.
      if read(eq, "automatic") == false then f.use, f.peak = 0, f.use end
    else
      local ok, used = pcall(function() return eq.get_energy_consumption() end)
      f.use = ok and used and used < 1e12 and used * 60 or 0
      -- (No draw of its own said: what it can take.)
      if f.use <= 0 then f.use = flow end
    end
    -- What a weapon is for is the damage it does (raw: before any resistance), not the power it draws: a shot's damage over its cooldown.
    local info = threat.attack(eq)
    f.dps = threat.per_shot(info, {}) * 60 / math.max(attack and attack.cooldown or 1, 1) + threat.over_time(info, {})
  end
  local worth = 0
  if kind == "power" then worth = f.gen
  elseif kind == "battery" then worth = f.buffer
  elseif kind == "shield" then worth = eq.get_shield()
  elseif kind == "movement" then worth = eq.get_movement_bonus()
  else worth = f.use + f.peak end
  f.worth = worth / (f.w * f.h)
  return f
end

local function power_of(grid_equipment, robots)
  local gen, use, peak, buffer = 0, 0, 0, 0
  for _, q in ipairs(grid_equipment) do
    local f = facts(q.prototype, robots)
    if f then
      -- A burner with nothing in it makes nothing.
      local b = f.fuel and read(q, "burner")
      if b and b.inventory.is_empty() and not b.currently_burning then f.gen = 0 end
      gen, use, peak, buffer = gen + f.gen, use + f.use, peak + f.peak, buffer + f.buffer
    end
  end
  return gen, use, peak, buffer
end

-- Where each of `items` ({w, h}) goes beside what `taken` already covers, or nil: the biggest first, each at the first free place,
-- backing up when a later one finds no room.
local function layout(width, height, taken, items)
  local order, area = {}, 0
  for i, c in ipairs(items) do order[i] = i; area = area + c.w * c.h end
  for y = 0, height - 1 do
    for x = 0, width - 1 do if taken[x + y * width] then area = area + 1 end end
  end
  if area > width * height then return nil end
  table.sort(order, function(a, b)
    local p, q = items[a], items[b]
    if p.w * p.h ~= q.w * q.h then return p.w * p.h > q.w * q.h end
    if p.h ~= q.h then return p.h > q.h end
    if p.w ~= q.w then return p.w > q.w end
    return a < b
  end)
  local used, at, tries = {}, {}, 0
  for k, v in pairs(taken) do used[k] = v end
  local function mark(x, y, w, h, v)
    for i = x, x + w - 1 do
      for j = y, y + h - 1 do used[i + j * width] = v end
    end
  end
  local function free(x, y, w, h)
    for i = x, x + w - 1 do
      for j = y, y + h - 1 do if used[i + j * width] then return false end end
    end
    return true
  end
  local function place(n, from)
    local i = order[n]
    if not i then return true end
    local c = items[i]
    local after = order[n + 1] and items[order[n + 1]]
    for pos = from, width * height - 1 do
      local x, y = pos % width, math.floor(pos / width)
      if x + c.w <= width and y + c.h <= height and free(x, y, c.w, c.h) then
        mark(x, y, c.w, c.h, true)
        at[i] = {x = x, y = y}
        -- (The same shape next goes further on: swapping the two is no new layout.)
        if place(n + 1, (after and after.w == c.w and after.h == c.h) and pos + 1 or 0) then return true end
        mark(x, y, c.w, c.h, nil)
        tries = tries + 1
        if tries > LAYOUT_TRIES then return false end
      end
    end
    return false
  end
  if place(1, 0) then return at end
end

-- One packing of `pool` (candidates, each with .left) into the grid, generators tried in the order `gens`. Virtual: nothing moves.
local function pack(width, height, fixed, by_kind, gens, robots)
  local taken_cells, picked, count, have, at = {}, {}, {}, {}, {}
  local gen, use, peak = 0, 0, 0
  for _, q in ipairs(fixed) do
    for i = q.position.x, q.position.x + q.shape.width - 1 do
      for j = q.position.y, q.position.y + q.shape.height - 1 do taken_cells[i + j * width] = true end
    end
    local f = facts(q.prototype, robots)
    if f then
      gen, use, peak = gen + f.gen, use + f.use, peak + f.peak
      have[f.kind] = (have[f.kind] or 0) + 1
    end
  end
  local function add(c, sign)
    count[c] = (count[c] or 0) + sign
    have[c.kind] = (have[c.kind] or 0) + sign
    gen, use, peak = gen + sign * c.gen, use + sign * c.use, peak + sign * c.peak
  end
  local function put(c)
    if (count[c] or 0) >= c.count or (have[c.kind] or 0) >= (MAX_OF[c.kind] or math.huge) then return false end
    picked[#picked + 1] = c
    local found = layout(width, height, taken_cells, picked)
    if not found then picked[#picked] = nil return false end
    at = found
    add(c, 1)
    return true
  end
  local function undo(n)
    while #picked > n do add(table.remove(picked), -1) end
    at = layout(width, height, taken_cells, picked) or at
  end
  local function one(list)
    for _, c in ipairs(list or {}) do if put(c) then return true end end
    return false
  end
  local function cover()
    while gen < use * HEADROOM do if not one(gens) then return false end end
    return true
  end
  -- Batteries for what bursts past the generation: one at least (two where the power is the sun's).
  local function buffer(only_least)
    while by_kind.battery do
      local cap = by_kind.battery[1].buffer
      local need = math.ceil(math.max(use + peak - gen, 0) * BURST_SECONDS / math.max(cap, 1))
      local least = gens[1] and gens[1].type == "solar-panel-equipment" and 2 or 1
      if (have.battery or 0) >= (only_least and least or math.max(need, least)) or not one(by_kind.battery) then return end
    end
  end
  local function solution(kinds)
    local plan, cells = {}, 0
    for i, c in ipairs(picked) do
      plan[#plan + 1] = {c = c, x = at[i].x, y = at[i].y}
      if c.kind ~= "power" and c.kind ~= "battery" then cells = cells + c.w * c.h end
    end
    return plan, {kinds = kinds, cells = cells, covered = math.min(gen, use)}
  end
  -- No power at all: no consumer and no buffer goes in.
  if gen <= 0 and not one(gens) then return solution(0) end
  -- One of each consumer, the biggest first so it still finds room.
  local first = {}
  for _, kind in ipairs(CONSUMERS) do if by_kind[kind] then first[#first + 1] = kind end end
  table.sort(first, function(a, b)
    local x, y = by_kind[a][1], by_kind[b][1]
    if x.w * x.h ~= y.w * y.h then return x.w * x.h > y.w * y.h end
    return a < b
  end)
  local kinds = 0
  for _, kind in ipairs(first) do if one(by_kind[kind]) then kinds = kinds + 1 end end
  -- (The batteries' place before small generators take every cell.)
  buffer(true)
  cover()
  buffer()
  -- More shields, lasers and movement in the room left, as long as the generators carry them.
  local open = {}
  for _, kind in ipairs(EXTRAS) do if by_kind[kind] then open[kind] = true end end
  repeat
    local grew = false
    for _, kind in ipairs(EXTRAS) do
      if open[kind] then
        local n = #picked
        if one(by_kind[kind]) and cover() then grew = true; buffer()
        else undo(n); open[kind] = nil end
      end
    end
  until not grew
  -- The holes left: small generators (solar panels).
  local small = {}
  for _, c in ipairs(gens) do if c.w * c.h <= 2 then small[#small + 1] = c end end
  while one(small) do end
  return solution(kinds)
end

-- The equipment to fit in a grid of this size from `pool` ({item, quality, eq, count}), beside `fixed` equipment staying where it
-- is: the plan ({c, x, y}) of the best generator order (most kinds of consumer, then most cells of them, then most draw covered).
-- `robots`: the construction robots there are for a roboport; with none it stays out.
-- The capsule item that fires equipment that fires only when told to (its "equipment-remote" action), by equipment name.
local remote_cache
local function remote_for(equipment_name)
  if not remote_cache then
    remote_cache = {}
    for name, p in pairs(prototypes.get_item_filtered{{filter = "type", type = "capsule"}}) do
      local ok, ca = pcall(function() return p.capsule_action end)
      if ok and ca and ca.type == "equipment-remote" and ca.equipment then remote_cache[ca.equipment] = name end
    end
  end
  return remote_cache[equipment_name]
end
M.remote_for = remote_for

-- `remote_ok(equipment name)`: whether the remote that fires an on-demand weapon is at hand (else it stays out).
local function plan_grid(width, height, categories, fixed, pool, robots, fuel, remote_ok)
  local accepts = {}
  for _, c in ipairs(categories) do accepts[c] = true end
  local by_kind = {}
  for _, p in ipairs(pool) do
    local eq = prototypes.equipment[p.eq]
    local f, fits = facts(eq, robots), false
    for _, cat in ipairs(eq.equipment_categories) do fits = fits or accepts[cat] end
    -- (A weapon that only fires when told to is no use to it; nor a roboport with nothing to charge.)
    if f and f.fuel and fuel and not fuel(f.fuel) then fits = false end
    if f and fits and not (f.kind == "weapon" and read(eq, "automatic") == false and not (remote_ok and remote_ok(eq.name))) and not (f.kind == "roboport" and (robots or 0) == 0) then
      for k, v in pairs(f) do p[k] = v end
      by_kind[p.kind] = by_kind[p.kind] or {}
      table.insert(by_kind[p.kind], p)
    end
  end
  -- A weapon is ranked by its damage a second per cell it takes, counting the power it draws as cells of the best generator there is
  -- to carry it (a laser that draws ten times the power for three times the damage needs a reactor more, and can lose to a plain one).
  local gen_cell = 0
  for _, p in ipairs(by_kind.power or {}) do gen_cell = math.max(gen_cell, p.gen / (p.w * p.h)) end
  for _, p in ipairs(by_kind.weapon or {}) do
    if p.dps and p.dps > 0 then
      p.cells_with_power = p.w * p.h + (gen_cell > 0 and p.use / gen_cell or 0)
      p.worth = p.dps / p.cells_with_power
    end
  end
  for _, list in pairs(by_kind) do
    table.sort(list, function(a, b)
      if a.worth ~= b.worth then return a.worth > b.worth end
      if a.item ~= b.item then return a.item < b.item end
      return a.quality < b.quality
    end)
  end
  local gens = by_kind.power or {}
  local best, score
  for start = 1, math.max(#gens, 1) do
    local order = {}
    for i = 0, #gens - 1 do order[#order + 1] = gens[(start - 1 + i) % #gens + 1] end
    local plan, s = pack(width, height, fixed, by_kind, order, robots)
    if not score or s.kinds > score.kinds or (s.kinds == score.kinds and (s.cells > score.cells
        or (s.cells == score.cells and s.covered > score.covered))) then
      best, score = plan, s
    end
  end
  if best then best.by_kind = by_kind end
  return best
end

-- One short line per kind of equipment chosen, saying what was chosen and, where another kind of the same job was passed over, why.
local function grid_why(plan)
  local lines = {}
  if not (plan and plan.by_kind) then return lines end
  local count, first = {}, {}
  for _, p in ipairs(plan) do
    local k = p.c.kind
    count[k] = count[k] or {}
    count[k][p.c.item] = (count[k][p.c.item] or 0) + 1
    first[k] = first[k] or p.c
  end
  local order = {}
  for k in pairs(count) do order[#order + 1] = k end
  table.sort(order)
  for _, k in ipairs(order) do
    if k ~= "power" and k ~= "battery" then
      local c = first[k]
      local n = 0
      for _, v in pairs(count[k]) do n = n + v end
      local line = k .. ": " .. c.item .. " x" .. n
      if c.dps and c.dps > 0 then line = line .. ", " .. math.floor(c.dps + 0.5) .. " damage a second and " .. math.floor(c.use / 1000 + 0.5) .. " kW while firing each" end
      for _, alt in ipairs(plan.by_kind[k] or {}) do
        if alt.item ~= c.item then
          if c.dps and alt.dps and alt.dps > 0 and alt.use > 0 and c.use > 0 then
            line = line .. "; over " .. alt.item .. " (" .. string.format("%.1f", alt.dps / c.dps) .. "x its damage for " .. string.format("%.1f", alt.use / c.use) .. "x its power)"
          else
            line = line .. "; over " .. alt.item
          end
          break
        end
      end
      lines[#lines + 1] = line
    end
  end
  return lines
end

-- Adds `count` of an equipment item to a pool (merged by name and quality); items that are no equipment are passed over.
local function pool_add(pool, item, quality, count)
  local proto = prototypes.item[item]
  local eq = proto and proto.place_as_equipment_result
  if not (eq and KINDS[eq.type] and count > 0) then return end
  for _, p in ipairs(pool) do
    if p.item == item and p.quality == quality then p.count = p.count + count return end
  end
  pool[#pool + 1] = {item = item, quality = quality, eq = eq.name, count = count}
end

local function quality_name(q) return type(q) == "string" and q or (q and q.name) or "normal" end

-- What a grid really holds: counts by name, cells left, shield, battery and solar power (read from the grid, never assumed).
local function grid_report(grid, robots)
  if not (grid and grid.valid) then return nil end
  local by, used = {}, 0
  for _, eq in ipairs(grid.equipment) do
    by[eq.name] = (by[eq.name] or 0) + 1
    used = used + cells_of(eq.prototype)
  end
  local list = {}
  for name, n in pairs(by) do list[#list + 1] = name .. " x" .. n end
  table.sort(list)
  local solar = grid.max_solar_energy * 60 / 1000
  local gen, use, peak = power_of(grid.equipment, robots)
  return {size = grid.width .. "x" .. grid.height, equipment = #list > 0 and list or nil, free_cells = grid.width * grid.height - used,
    shield = grid.max_shield > 0 and (math.floor(grid.shield) .. "/" .. math.floor(grid.max_shield)) or nil,
    battery_kj = grid.battery_capacity > 0 and (math.floor(grid.available_in_batteries / 1000) .. "/" .. math.floor(grid.battery_capacity / 1000)) or nil,
    solar_kw = solar > 0 and (math.floor(solar * 10 + 0.5) / 10) or nil,
    generation_kw = math.floor(gen / 1000), sustained_kw = math.floor(use / 1000), burst_kw = math.floor((use + peak) / 1000)}
end

-- What burns in `categories` (a set of fuel category names) and is held in `inv`: the best of it (most energy), or nil.
local function fuel_for(inv, categories)
  local best, value
  for _, s in ipairs(inv.get_contents()) do
    local it = prototypes.item[s.name]
    local power, burns = read(it, "fuel_value") or 0, false
    for k, v in pairs(read(it, "fuel_categories") or {}) do burns = burns or categories[type(k) == "string" and k or v] == true end
    if burns and power > 0 and (not value or power > value) then best, value = s.name, power end
  end
  return best
end

function M.fuel_in(inv) return function(categories) return fuel_for(inv, categories) ~= nil end end
M.fuel_for = fuel_for

-- Burners in a grid (a portable generator that burns something) kept fuelled from `inv`.
local function refuel(grid, inv)
  local put = {}
  for _, q in ipairs(grid.equipment) do
    local b = read(q, "burner")
    if b and b.inventory.is_empty() then
      local name = fuel_for(inv, b.fuel_categories)
      if name then
        local n = math.min(inv.get_item_count(name), 10)
        local got = b.inventory.insert{name = name, count = n}
        if got > 0 then inv.remove{name = name, count = got}; put[#put + 1] = name .. " x" .. got end
      end
    end
  end
  return put
end
M.refuel = refuel

-- Fits `grid` to the best plan of what it holds and what `inv` holds: what the plan doesn't want comes out into `inv` (`keep`: only
-- add, what is in stays put; a vehicle's grid is the owner's). Returns the names added, the ones left out of the grid though held,
-- and the ones taken out. Items leave the inventory only when they went in.
local function grid_fill(grid, inv, keep)
  local fixed, mine, pool = {}, {}, {}
  for _, q in ipairs(grid.equipment) do
    if keep or not KINDS[q.type] then fixed[#fixed + 1] = q
    else
      mine[#mine + 1] = q
      pool_add(pool, q.prototype.take_result and q.prototype.take_result.name or q.name, quality_name(q.quality), 1)
    end
  end
  for _, s in ipairs(inv.get_contents()) do pool_add(pool, s.name, s.quality, s.count) end
  local plan = plan_grid(grid.width, grid.height, grid.prototype.equipment_categories, fixed, pool, robots_in(inv), M.fuel_in(inv),
    function(name) local r = remote_for(name) return r ~= nil and inv.get_item_count(r) > 0 end)
  local before, after = {}, {}
  for _, q in ipairs(mine) do
    local item = q.prototype.take_result and q.prototype.take_result.name or q.name
    before[item] = (before[item] or 0) + 1
  end
  for _, p in ipairs(plan) do after[p.c.item] = (after[p.c.item] or 0) + 1 end
  local same = true
  for name, n in pairs(before) do same = same and after[name] == n end
  for name, n in pairs(after) do same = same and before[name] == n end
  local fitted, removed, nofit = {}, {}, {}
  if not same then
    -- (Room for all of it first: nothing is dropped.)
    if #mine > 0 and inv.count_empty_stacks() < #mine then return {}, {}, {} end
    -- What stays stays where it is, with the charge it has: only the surplus comes out (the least charged first) and only what is
    -- missing goes in (put where it fits). Taking everything out and putting it back left every piece empty - exoskeletons without a
    -- charge, no movement bonus - and moved what the plan kept. If the missing pieces don't fit round the kept ones, the whole grid is
    -- laid out as planned, each kind getting back the charges it had (the fullest first).
    local function item_of(q) return q.prototype.take_result and q.prototype.take_result.name or q.name end
    local charges = {}
    for _, q in ipairs(mine) do
      local k = item_of(q)
      charges[k] = charges[k] or {}
      table.insert(charges[k], q.energy)
    end
    for _, list in pairs(charges) do table.sort(list, function(a, b) return a > b end) end
    local order = {}
    for _, q in ipairs(mine) do order[#order + 1] = q end
    table.sort(order, function(a, b) return a.energy > b.energy end)
    local kept = {}
    for _, q in ipairs(order) do
      local k = item_of(q)
      if (kept[k] or 0) < (after[k] or 0) then kept[k] = (kept[k] or 0) + 1
      else
        local got = grid.take{equipment = q}
        if got then inv.insert{name = got.name, count = got.count or 1, quality = got.quality} end
      end
    end
    local used, fits = {}, true
    for _, p in ipairs(plan) do
      local k = p.c.item
      if (used[k] or 0) < (kept[k] or 0) then used[k] = (used[k] or 0) + 1
      elseif fits then
        if grid.put{name = p.c.eq, quality = p.c.quality} then inv.remove{name = k, count = 1, quality = p.c.quality} else fits = false end
      end
    end
    if not fits then
      for _, q in ipairs(grid.equipment) do
        if KINDS[q.type] then
          local got = grid.take{equipment = q}
          if got then inv.insert{name = got.name, count = got.count or 1, quality = got.quality} end
        end
      end
      for _, p in ipairs(plan) do
        local q = grid.put{name = p.c.eq, quality = p.c.quality, position = {p.x, p.y}}
        if q then
          inv.remove{name = p.c.item, count = 1, quality = p.c.quality}
          local list = charges[p.c.item]
          if list and #list > 0 then q.energy = math.min(table.remove(list, 1), q.max_energy) end
        end
      end
    end
    for name, n in pairs(after) do
      if n > (before[name] or 0) then fitted[#fitted + 1] = name .. " x" .. (n - (before[name] or 0)) end
    end
    for name, n in pairs(before) do
      if n > (after[name] or 0) then removed[#removed + 1] = name .. " x" .. (n - (after[name] or 0)) end
    end
  end
  for _, p in ipairs(pool) do
    if (after[p.item] or 0) < p.count then nofit[#nofit + 1] = p.item end
  end
  table.sort(fitted); table.sort(removed); table.sort(nofit)
  local fuelled = refuel(grid, inv)
  if #fuelled > 0 then fitted[#fitted + 1] = "fuel " .. table.concat(fuelled, ", ") end
  return fitted, nofit, removed, plan
end

-- The power note for a grid: what it makes against what it draws all the time and in bursts, and what covers those.
local function power_note(grid, robots)
  if not (grid and grid.valid) then return nil end
  local gen, use, peak, buffer = power_of(grid.equipment, robots)
  local burst = use + peak
  if burst <= 0 then return end
  if gen <= 0 then return "what draws power in the grid has no generator: it stops when the batteries are empty" end
  local function kw(v) return math.floor(v / 1000) end
  local text = "generation " .. kw(gen) .. " kW, sustained " .. kw(use) .. " kW, burst " .. kw(burst) .. " kW"
  if use > gen then text = text .. ": short even without bursts, the batteries drain"
  elseif burst > gen then text = text .. (buffer > 0 and (" covered by batteries for " .. math.floor(buffer / (burst - gen)) .. " s") or ": no battery for the bursts")
  else text = text .. " (all covered by generation)" end
  if grid.max_solar_energy * 60 >= 1 and grid.max_solar_energy * 60 >= gen - use then text = text .. "; solar panels give no power at night" end
  return text
end

-- Vehicles of the force that have an equipment grid, near `position`: where the engineer drives or stands beside.
local function vehicles_with_grid(e)
  local out = {}
  for _, v in ipairs(e.surface.find_entities_filtered{position = e.position, radius = 12, force = e.force,
    type = {"car", "spider-vehicle"}}) do
    if v.grid then out[#out + 1] = v end
  end
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end

-- What the engineer wears and what is in its grid (observe and arm report it from here).
function M.equipment(rec)
  local e = rec.entity
  if not (e and e.valid) then return nil end
  local armor = e.get_inventory(defines.inventory.character_armor)
  local worn = armor and armor[1]
  if not (worn and worn.valid_for_read) then return nil end
  return {armor = worn.name, grid = grid_report(worn.grid, robots_in(e.get_main_inventory()))}
end

---------------------------------------------------------------------------
-- arm

-- How far past a blast's edge own things must be before it is let off.
local BLAST_MARGIN = 2

-- The nearest thing of the force's (anything with health but the engineer and ghosts) within `radius` of `position`: it and how far.
local function own_near(e, position, radius, ignore)
  local best, best_d
  for _, ent in ipairs(e.surface.find_entities_filtered{position = position, radius = radius, force = e.force}) do
    if ent ~= e and ent ~= ignore and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local d = util.distance(position, ent.position)
      if not best_d or d < best_d or (d == best_d and ent.unit_number and best.unit_number and ent.unit_number < best.unit_number) then best, best_d = ent, d end
    end
  end
  return best, best_d
end

-- Damage per hit of an ammo item against the enemies (a plain sum of its damage with none known).
local function ammo_value(name, enemies)
  local info = threat.ammo(name)
  if #enemies > 0 then return threat.effective(info, enemies) end
  local sum = 0
  for _, amount in pairs(info.damage) do sum = sum + amount end
  return sum
end

-- The ammo of `cats` held by `holder` that does the most damage to `enemies`, never an area one while own things stand within its
-- blast (+margin) of `at`; the ammo, its value, and the area ammo that was kept off (name, what it would hit).
local function choose_ammo(e, holder, cats, enemies, at, ignore)
  local best, best_v, off
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] and holder.get_item_count(a.name) > 0 then
      local radius = threat.blast(a.name)
      local hit = radius > 0 and own_near(e, at, radius + BLAST_MARGIN, ignore) or nil
      if hit then
        off = off or {ammo = a.name, hits = hit.name}
      else
        local v = ammo_value(a.name, enemies)
        if not best or v > best_v or (v == best_v and ammo_rank(a.name) > ammo_rank(best)) then best, best_v = a.name, v end
      end
    end
  end
  return best, best_v, off
end

-- The one rule for swapping the ammo in a gun's slot, so every writer (arm, the kit's fill) agrees: what is loaded stays unless the ammo
-- `name` (worth `v` against `enemies`, as choose_ammo says) is clearly better, 15% more; with no enemies the plain damage decides alike.
local KEEP_LOADED = 1.15
local function keep_loaded(slot, cats, name, v, enemies)
  if not (name and v and slot.valid_for_read and slot.name ~= name) then return name end
  local ok, cat = pcall(function() return prototypes.item[slot.name].ammo_category.name end)
  if not (ok and cats[cat]) then return name end
  if v <= ammo_value(slot.name, enemies) * KEEP_LOADED then return slot.name end
  return name
end

local function armor_value(name, incoming)
  if next(incoming) == nil then
    local score = 0
    for _, r in pairs(prototypes.item[name].resistances or {}) do score = score + (r.decrease or 0) + (r.percent or 0) * 100 end
    return score + (prototypes.item[name].equipment_grid and 1 or 0)
  end
  return threat.armor_saves(name, incoming) + (prototypes.item[name].equipment_grid and 0.001 or 0)
end

-- The equipment of the armor coming off, into `main` (all of it, or nothing when there may not be room).
local function strip_grid(worn, main)
  if not (worn.valid_for_read and worn.grid and main.count_empty_stacks() > #worn.grid.equipment) then return end
  for _, q in ipairs(worn.grid.equipment) do
    local got = worn.grid.take{equipment = q}
    if got then main.insert{name = got.name, count = got.count or 1, quality = got.quality} end
  end
end

local function grid_cells(name)
  local grid = prototypes.item[name].equipment_grid
  return grid and grid.width * grid.height or 0
end

-- Whether armor `a` is at least as good as `b` in every resistance and in grid cells, and better somewhere. (No damage mix in it,
-- so it never takes off what `arm` chose against the enemies at hand.)
local function outclasses(a, b)
  local ra, rb = threat.resistances(prototypes.item[a]), threat.resistances(prototypes.item[b])
  local better = grid_cells(a) > grid_cells(b)
  if grid_cells(a) < grid_cells(b) then return false end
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

-- Puts on armor held that outclasses what's worn (taken from a chest, handed over), its grid's equipment moving across. Returns its
-- name, else nil. engineer.care calls it while idle, `take` when it ends.
function M.wear_best(rec)
  local e = rec.entity
  local armor, main = e.get_inventory(defines.inventory.character_armor), e.get_main_inventory()
  if not (armor and main) then return nil end
  local worn = armor[1]
  local best
  for i = 1, #main do
    local stack = main[i]
    if stack.valid_for_read and stack.is_armor and (not worn.valid_for_read or outclasses(stack.name, worn.name))
      and (not best or outclasses(stack.name, best.name)) then best = stack end
  end
  if not best then return nil end
  local equipped = worn.valid_for_read and worn.grid and #worn.grid.equipment > 0
  if equipped and (grid_cells(best.name) == 0 or main.count_empty_stacks() <= #worn.grid.equipment) then return nil end
  local name = best.name
  strip_grid(worn, main)
  if worn.valid_for_read then worn.swap_stack(best) else worn.transfer_stack(best) end
  if equipped and worn.grid then grid_fill(worn.grid, main) end
  local player = rec.owner > 0 and game.get_player(rec.owner)
  if player and player.connected then gui.note(rec.id, "Put on " .. name .. ".") end
  return name
end
engineer.wear_best = M.wear_best

-- Why a gun has no ammo loaded, said truthfully: ammo of its kind held in the pack (kept out of the gun next to own buildings when its blast
-- would reach them, loaded once away), or none at all.
local function unloaded_text(e, gun)
  local cats = categories_of(prototypes.item[gun].attack_parameters)
  local name, _, off = choose_ammo(e, e.get_main_inventory(), cats, {}, e.position)
  if off then
    return "no ammo loaded: " .. off.ammo .. " x" .. e.get_item_count(off.ammo) .. " held, kept out because your " .. off.hits ..
      " stands inside its blast; it is loaded once away from your buildings"
  end
  if name then return "no ammo loaded yet: " .. name .. " x" .. e.get_item_count(name) .. " held" end
  return "no ammo held for it"
end

local function weapons_text(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local out = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      out[#out + 1] = guns[i].name .. (ammo[i].valid_for_read and (" with " .. ammo[i].count .. " " .. ammo[i].name) or (" (" .. unloaded_text(e, guns[i].name) .. ")"))
    end
  end
  return #out > 0 and out or nil
end

-- One short line on why this gun, ammo and armor: the strongest enemy's resistance to what the ammo deals, and the choice.
local function reasoning(enemies, ammo, ammo_eff, alt, alt_eff, armor, off, priority)
  local parts = {}
  if priority then parts[#parts + 1] = priority end
  local top
  for _, en in ipairs(enemies) do if not top or en.weight > top.weight then top = en end end
  if top then
    local kinds = {}
    for kind in pairs(ammo and threat.ammo(ammo).damage or {}) do kinds[#kinds + 1] = kind end
    table.sort(kinds)
    local seen = {}
    for _, kind in ipairs(kinds) do
      local r = top.resist[kind]
      if r and (r.decrease > 0 or r.percent > 0) then seen[#seen + 1] = kind .. " " .. math.floor(r.percent * 100 + 0.5) .. "%/" .. r.decrease end
    end
    parts[#parts + 1] = top.name .. (#seen > 0 and (" resists " .. table.concat(seen, ", ")) or " resists nothing the ammo deals")
  else
    parts[#parts + 1] = "no enemies seen near the target"
  end
  if ammo then
    parts[#parts + 1] = ammo .. " best (" .. math.floor(ammo_eff * 10 + 0.5) / 10 .. " per hit" ..
      (alt and (", " .. alt .. " " .. math.floor(alt_eff * 10 + 0.5) / 10) or "") .. ")"
  end
  if armor then parts[#parts + 1] = armor .. " takes the most off what they deal" end
  if off then parts[#parts + 1] = off.ammo .. " kept off: its blast would hit your " .. off.hits end
  return table.concat(parts, "; ")
end

-- Equips the best gun, ammo and armor the engineer holds against the enemies near `args.x, args.y` (else where it stands): ammo and
-- guns by the damage they really do against what those enemies resist, armor by what it takes off what they deal, read from the
-- prototypes; never area ammo with own buildings in its blast. Fills the armor's grid, queues the crafting of what's better and
-- makeable, and says what is on it afterwards and what is missing. Everything reported is read back from the inventories.
-- Where the engineer is arming for: the point named; else the enemy-side ping of this request (the newest ping with hostile things
-- near it); else the point `clear` was last sent to; else the enemies near it; else the nearest hostile group on the surface, or where it
-- was last attacked. Returns the point and a few words on why that one.
local ARM_ENEMY_TYPES = {"unit", "spider-unit", "segmented-unit", "unit-spawner", "turret"}
function M.arm_target(rec, args)
  local e = rec.entity
  args = args or {}
  if type(args.x) == "number" and type(args.y) == "number" then return {x = args.x, y = args.y}, "the point named" end
  for _, p in ipairs(marks.current(rec.id)) do
    if p.surface == e.surface.name then
      for _, en in ipairs(e.surface.find_entities_filtered{position = {x = p.x, y = p.y}, radius = 60, type = ARM_ENEMY_TYPES}) do
        if en.force ~= e.force and e.force.is_enemy(en.force) then return {x = p.x, y = p.y}, "the enemies at your ping" end
      end
    end
  end
  local d = rec.defense
  if d and d.clear_target and game.tick - d.clear_target.tick < 20 * 3600 then
    return {x = d.clear_target.x, y = d.clear_target.y}, "the nest I was sent to"
  end
  if #e.surface.find_entities_filtered{position = e.position, radius = 150, type = ARM_ENEMY_TYPES, limit = 1} > 0 then return e.position, "the enemies near me" end
  local near = e.surface.find_nearest_enemy{position = e.position, max_distance = 800, force = e.force}
  if near then return {x = near.position.x, y = near.position.y}, "the nearest enemies" end
  if d and d.last and game.tick - d.last.tick < 20 * 3600 then return d.last.position, "where I was last attacked" end
  return e.position, "here"
end

function M.arm(rec, args)
  args = args or {}
  -- (args.surplus: the standing kit's own call: crafts only from spare materials, quietly. A call from the AI crafts what it can.)
  local function make(name, n) return (not args.surplus or surplus_ok(rec, name)) and craft(rec, name, n, args.quiet) or 0 end
  local make_ammo = make -- (the kit's own pass takes no plates a goal is saving for its gun's magazines either; `make` is shadowed below)
  local e = rec.entity
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local armor = e.get_inventory(defines.inventory.character_armor)
  local missing, crafting, grids = {}, {}, {}
  local at, why_there = M.arm_target(rec, args)
  local enemies = threat.enemies(e.surface, e.force, at, 150)
  local incoming = threat.incoming(enemies)
  if M.kit then M.kit.note_priority(e, enemies) end

  -- Gun: the most damage a second with what it can be fed (the pack's ammo and what is loaded).
  local held_gun, best_value
  local current = guns[1].valid_for_read and guns[1].name or nil
  for _, g in ipairs(items_of_type("gun")) do
    if g == current or main.get_item_count(g) > 0 then
      local ap = prototypes.item[g].attack_parameters
      local name, v = choose_ammo(e, e, categories_of(ap), enemies, e.position)
      local value = name and (v * (ap.damage_modifier or 1) * 60 / math.max(ap.cooldown or 1, 1)) or 0
      value = value + gun_rank(g) * 1e-6
      if not best_value or value > best_value then held_gun, best_value = g, value end
    end
  end
  if held_gun and held_gun ~= current then
    local stack = main.find_item_stack(held_gun)
    if stack then
      if guns[1].valid_for_read then guns[1].swap_stack(stack) else guns[1].transfer_stack(stack) end
    end
  end
  e.selected_gun_index = 1
  -- A better gun that can be crafted now.
  -- (A gun already in any slot counts as had: the standing kit keeps three.)
  local have_rank = held_gun and gun_rank(held_gun) or 0
  for i = 1, #guns do
    if guns[i].valid_for_read then have_rank = math.max(have_rank, gun_rank(guns[i].name)) end
  end
  local better
  for _, g in ipairs(items_of_type("gun")) do
    if gun_rank(g) > have_rank and (not better or gun_rank(g) > gun_rank(better)) and can_craft(e, g) then better = g end
  end
  if better and make(better, 1) > 0 then crafting[#crafting + 1] = better end
  if not held_gun and not better then
    local want = items_of_type("gun")
    local try = prototypes.item["submachine-gun"] and "submachine-gun" or want[1]
    if try then missing[#missing + 1] = "gun: " .. why_not(e, try) end
  end

  -- Ammo for the gun in slot 1.
  local gun = guns[1].valid_for_read and guns[1].name or nil
  local chosen, chosen_v, alt, alt_v, kept_off
  if gun then
    local cats = categories_of(prototypes.item[gun].attack_parameters)
    local name, v, off = choose_ammo(e, main, cats, enemies, e.position)
    name = keep_loaded(ammo[1], cats, name, v, enemies)
    chosen, chosen_v, kept_off = name, v, off
    -- (The runner-up, for the one-line reason.)
    for _, a in ipairs(ammo_names()) do
      if cats[a.category] and a.name ~= name and main.get_item_count(a.name) > 0 then
        local av = ammo_value(a.name, enemies)
        if not alt_v or av > alt_v then alt, alt_v = a.name, av end
      end
    end
    local slot = ammo[1]
    -- Area ammo already loaded comes out when its blast would reach own buildings around it (inserting rockets into a character
    -- loads them straight into the gun's slot).
    if slot.valid_for_read and slot.name ~= name then
      local radius = threat.blast(slot.name)
      local hit = radius > 0 and own_near(e, e.position, radius + BLAST_MARGIN) or nil
      if hit then
        kept_off = kept_off or {ammo = slot.name, hits = hit.name}
        util.move_stack(slot, main)
      end
    end
    if name and (not slot.valid_for_read or slot.name ~= name) then
      local stack = main.find_item_stack(name)
      if stack then
        if slot.valid_for_read then slot.swap_stack(stack) else slot.transfer_stack(stack) end
      end
    end
    if slot.valid_for_read and slot.name == name then
      local top = 40 - slot.count
      if top > 0 then util.move_items(main, ammo, slot.name, nil, top) end
    end
    local have = (slot.valid_for_read and slot.count or 0)
    if have < 20 then
      local make = craftable_ammo(e, cats)
      if make then
        if make_ammo(make, 10) > 0 then crafting[#crafting + 1] = make .. " x10" end
      elseif have == 0 then
        local named = makeable_ammo(e.force, cats)
        missing[#missing + 1] = "ammo: " .. (named and why_not(e, named) or "nothing this gun fires can be made")
      end
    end
    if kept_off and not name then missing[#missing + 1] = "ammo: only " .. kept_off.ammo .. " held, and its blast would hit your " .. kept_off.hits end
  end

  -- Armor: the one taking the most off what the enemies deal (their damage types and amounts), a better one crafted when makeable.
  local worn = armor[1]
  local best_armor, best = nil, worn.valid_for_read and armor_value(worn.name, incoming) or -1
  for _, a in ipairs(items_of_type("armor")) do
    local s = armor_value(a, incoming)
    if s > best and main.get_item_count(a) > 0 then best_armor, best = a, s end
  end
  if best_armor then
    local stack = main.find_item_stack(best_armor)
    if stack then
      -- (The equipment of the armor coming off goes into the new one's plan.)
      strip_grid(worn, main)
      if worn.valid_for_read then worn.swap_stack(stack) else worn.transfer_stack(stack) end
    end
  end
  local better_armor
  for _, a in ipairs(items_of_type("armor")) do
    if armor_value(a, incoming) > best and (not better_armor or armor_value(a, incoming) > armor_value(better_armor, incoming)) and can_craft(e, a) then better_armor = a end
  end
  if better_armor and make(better_armor, 1) > 0 then crafting[#crafting + 1] = better_armor end
  if not worn.valid_for_read and not better_armor then missing[#missing + 1] = "armor: " .. why_not(e, "light-armor") end

  -- Grids: the worn armor's, and the grid of a vehicle standing close.
  local notes = {}
  if worn.valid_for_read and worn.grid then
    local fitted, nofit, removed, plan = grid_fill(worn.grid, main)
    local why = grid_why(plan)
    grids[#grids + 1] = {of = worn.name, why = #why > 0 and why or nil, fitted = #fitted > 0 and fitted or nil, did_not_fit = #nofit > 0 and nofit or nil,
      taken_out = #removed > 0 and removed or nil, grid = grid_report(worn.grid, robots_in(main))}
    local gen = power_of(worn.grid.equipment)
    if gen <= 0 and #nofit > 0 then
      missing[#missing + 1] = "generator: no solar panel or reactor for the grid, so what draws power was left out"
    end
    notes[#notes + 1] = power_note(worn.grid, robots_in(main))
  end
  local vehicle_guns = {}
  for _, v in ipairs(e.surface.find_entities_filtered{position = e.position, radius = 12, force = e.force, type = {"car", "spider-vehicle"}}) do
    local filled = M.fill_vehicle(rec, v, enemies)
    if filled then vehicle_guns[#vehicle_guns + 1] = {vehicle = v.name .. " at " .. serpent.line(util.pos(v.position)), guns = filled.guns, note = filled.note} end
  end
  for _, v in ipairs(vehicles_with_grid(e)) do
    local fitted, nofit = grid_fill(v.grid, main, true)
    grids[#grids + 1] = {of = v.name .. " at " .. serpent.line(util.pos(v.position)), fitted = #fitted > 0 and fitted or nil,
      did_not_fit = #nofit > 0 and nofit or nil, grid = grid_report(v.grid, robots_in(main))}
    notes[#notes + 1] = power_note(v.grid, robots_in(main))
  end

  local now = M.equipment(rec)
  return {
    equipped = {weapons = weapons_text(e), armor = now and now.armor or nil},
    reasoning = reasoning(enemies, chosen, chosen_v or 0, alt, alt_v or 0, now and now.armor, kept_off,
      M.kit and M.kit.priority_line(e, enemies, why_there) or nil),
    grids = #grids > 0 and grids or nil,
    vehicles = #vehicle_guns > 0 and vehicle_guns or nil,
    crafting = #crafting > 0 and crafting or nil,
    missing = #missing > 0 and missing or nil,
    note = (#crafting > 0 and "Crafting started; call arm again when crafting_done arrives to equip it. " or "") ..
      table.concat(notes, "; "),
  }
end

---------------------------------------------------------------------------
-- Threats, attacks and the base_attacked event

local function nearest_enemy(e, position, distance)
  return e.surface.find_nearest_enemy{position = position, max_distance = distance or 400, force = e.force}
end

-- Biters hit something of the force's: remembered (where the engineer defends next) and told to the app, at most every 30 s.
function M.note_attack(entity)
  if not (entity and entity.valid and entity.force) then return end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.force == entity.force and e.surface == entity.surface and not (rec.job and rec.job.kind == "clear")
      and util.distance(entity.position, (rec.auto and rec.auto.home) or e.position) < 250 then
      local d = rec.defense or {}
      rec.defense = d
      if d.kit_on == nil then d.kit_on = true end
      d.last = {position = util.pos(entity.position), tick = game.tick, what = entity.name}
      if game.tick - (d.told or -ATTACK_TOLD) >= ATTACK_TOLD then
        d.told = game.tick
        local turrets = owned(rec, TURRET_TYPES)
        local loaded = 0
        for _, t in ipairs(turrets) do if ammo_count(t) > 0 then loaded = loaded + 1 end end
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "base_attacked", {position = util.pos(entity.position), what = entity.name,
          attackers = #entity.surface.find_enemy_units(entity.position, 40, entity.force),
          turrets = #turrets, turrets_loaded = loaded, armed = guns and not guns.is_empty() or false,
          note = "Call fortify (urgent true, x, y) to arm and put loaded turrets there, or without urgent for a bigger ring."})
      end
    end
  end
end

---------------------------------------------------------------------------
-- The engineer itself under attack: told to the app, the job set aside, fight or retreat, then the job goes on

local HIT_TOLD = 600       -- ticks between engineer_attacked events
local REACT_QUIET = 180    -- no hostile within range this long: it is over
local REACT_LIMIT = 3600   -- and never longer than a minute
local HOSTILE_TYPES = {"unit", "spider-unit", "segmented-unit", "turret", "unit-spawner"}

-- Hostile things within `radius` of the engineer: any force that is an enemy of its own (the `enemy` force, a mod's natives, a
-- player's), by type, never by name.
local function hostile_near(e, radius)
  local out = {}
  for _, en in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius, type = HOSTILE_TYPES}) do
    if en.force ~= e.force and e.force.is_enemy(en.force) then out[#out + 1] = en end
  end
  return out
end
M.hostile_near = hostile_near

local function armed(e)
  local i = e.selected_gun_index or 1
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  return guns[i] and guns[i].valid_for_read and ammo[i] and ammo[i].valid_for_read or false
end

-- Where it falls back to: its nearest loaded turret within 60 tiles, else home.
local function refuge(rec)
  local e = rec.entity
  local best, best_d
  for _, t in ipairs(owned(rec, TURRET_TYPES)) do
    if ammo_count(t) > 0 then
      local d = util.distance(e.position, t.position)
      if d < 60 and (not best_d or d < best_d) then best, best_d = t.position, d end
    end
  end
  if best then return best, "its loaded turrets" end
  return (rec.auto and rec.auto.home) or e.force.get_spawn_position(e.surface), "home"
end

-- An enemy that shoots from afar or doesn't move: keeping the distance works against it however fast it is.
local RANGED = 4
local function ranged(en)
  if en.type == "turret" then return true end
  local ok, ap = pcall(function() return en.prototype.attack_parameters end)
  return ok and ap ~= nil and (ap.range or 0) >= RANGED
end

-- A melee enemy that walks faster than the engineer does now (armor and exoskeletons count): it can't be kept away from.
local function outruns(e, en)
  if ranged(en) then return false end
  local ok, speed = pcall(function() return en.prototype.speed end)
  return ok and speed ~= nil and speed > e.character_running_speed + 0.005
end

local function attackers(hostile)
  local out = {}
  for _, en in ipairs(hostile) do if en.type ~= "unit-spawner" then out[#out + 1] = en end end
  return out
end

local function carried_turret(e)
  for _, stack in ipairs(e.get_main_inventory().get_contents()) do
    local placed = prototypes.item[stack.name].place_result
    if placed and placed.type == "ammo-turret" and best_ammo(e, proto_categories(placed)) then return stack.name, placed end
  end
end

local function loaded_turret(rec, within)
  local e = rec.entity
  local best, best_d
  for _, t in ipairs(owned(rec, TURRET_TYPES)) do
    if ammo_count(t) > 0 then
      local d = util.distance(e.position, t.position)
      if d < within and (not best_d or d < best_d) then best, best_d = t, d end
    end
  end
  return best, best_d
end

-- What to do about these attackers: "retreating" (unarmed, badly hurt or swamped), "to turrets" (melee enemies faster than it,
-- and turrets to fight by: standing loaded ones, or ones it carries), "standing" (the same with no turret to be had), else
-- "fighting" on the move.
-- Whether `en` can hit the engineer where it stands (its own reach plus a little).
local function reaches_me(e, en)
  local ok, ap = pcall(function() return en.prototype.attack_parameters end)
  return util.distance(e.position, en.position) <= (ok and ap and ap.range or 0) + 2
end

-- What the selected gun reaches.
local function gun_reach(e)
  local gun = e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index or 1]
  return gun and gun.valid_for_read and gun.prototype.attack_parameters.range or 15
end

local function stance(rec, hostile)
  local e = rec.entity
  local list = attackers(hostile)
  -- Out-ranged by a worm (it reaches farther than the gun), the engineer has to stand in its spit to fight: it gives up sooner.
  local hurt_at = 0.35
  for _, en in ipairs(list) do
    if en.type == "turret" then
      local ok, ap = pcall(function() return en.prototype.attack_parameters end)
      if ok and ap and (ap.range or 0) > gun_reach(e) then hurt_at = 0.6 end
    end
  end
  if not armed(e) or e.health < e.max_health * hurt_at or #list > 8 then return "retreating" end
  for _, en in ipairs(list) do
    if outruns(e, en) then
      if loaded_turret(rec, 60) or carried_turret(e) then return "to turrets" end
      return "standing"
    end
  end
  return "fighting"
end

local STEP_DIRS = {{0, "east"}, {45, "southeast"}, {90, "south"}, {135, "southwest"}, {180, "west"}, {225, "northwest"}, {270, "north"}, {315, "northeast"}}

-- Burning ground near the engineer (acid splashes, flames: the `fire` entities, any mod's): where not to walk.
-- And the clouds that hurt (a dying toxic biter leaves one, a poison capsule makes one): each as {position, radius}, read from the
-- cloud's own damaging action (data-final-fixes.lua).
local function hazards_at(surface, position, radius)
  local list = surface.find_entities_filtered{type = "fire", position = position, radius = radius}
  local data = prototypes.mod_data["ai-engineer-clouds"]
  if data then
    for _, c in ipairs(surface.find_entities_filtered{type = "smoke-with-trigger", position = position, radius = radius + 6}) do
      local info = data.data[c.name]
      if info and info.harm then list[#list + 1] = {position = c.position, radius = (info.radius or 3) + 1} end
    end
  end
  return list
end

local function hazards(e)
  return hazards_at(e.surface, e.position, 8)
end

-- How much of `list` is within `within` of `position`: a fire counts one; a cloud one to three, the deeper in, the more.
local function burning(list, position, within)
  local n = 0
  for _, f in ipairs(list) do
    local d = util.distance(f.position, position)
    -- (A cloud is a plain table with a radius; a fire is an entity, which has no such field to ask for.)
    if type(f) == "table" then
      if d <= math.max(within, f.radius) then n = n + 1 + 2 * math.max(0, 1 - d / f.radius) end
    elseif d <= within then
      n = n + 1
    end
  end
  return n
end

-- The best of the eight directions toward (dx, dy) whose next step is ground to stand on, keeping off burning ground (the
-- step ahead and the one after); standing in it already, the way out matters more than the way wanted.
local function step_toward(e, dx, dy, fires)
  fires = fires or hazards(e)
  local inside = burning(fires, e.position, 1.6) > 0
  local want_angle = math.atan2(dy, dx)
  local best, best_score
  for _, d in ipairs(STEP_DIRS) do
    local a = math.rad(d[1])
    local target = {x = e.position.x + math.cos(a) * 1.6, y = e.position.y + math.sin(a) * 1.6}
    local free = e.surface.find_non_colliding_position("character", target, 0.5, 0.25)
    if free and util.distance(free, target) < 0.5 then
      local on = burning(fires, target, 1.6)
      local beyond = burning(fires, {x = e.position.x + math.cos(a) * 3.6, y = e.position.y + math.sin(a) * 3.6}, 1.6)
      local score = math.cos(a - want_angle) - (inside and 2 or 1.5) * math.min(on, 3) - (inside and 1 or 0.5) * math.min(beyond, 3)
      if not best_score or score > best_score then best, best_score = defines.direction[d[2]], score end
    end
  end
  return best
end

local function nearest_of(e, list)
  local best, best_d
  for _, en in ipairs(list) do
    local d = util.distance(e.position, en.position)
    if not best_d or d < best_d then best, best_d = en, d end
  end
  return best, best_d
end

-- Where to walk while fighting on the move, as a direction: never standing still while something can shoot it. Spit and worm
-- acid is slow and aimed where one stands, so it goes across the line of fire, changing side now and then; it leans away when they
-- close in and toward them when they are out of the gun's reach, so it holds about 85% of that reach, and never walks into the
-- puddles the acid leaves.
function M.kite(rec, hostile)
  local e = rec.entity
  local list = attackers(hostile)
  local nearest, nd = nearest_of(e, list)
  if not nearest then return nil end
  local i = e.selected_gun_index or 1
  local gun = e.get_inventory(defines.inventory.character_guns)[i]
  local reach = gun and gun.valid_for_read and gun.prototype.attack_parameters.range or 14
  local want = math.max(math.min(reach * 0.85, 24), 6)
  -- A gun that reaches farther than what they spit: stay just past their reach, where nothing lands.
  local theirs = 0
  for _, en in ipairs(list) do
    if en.type ~= "turret" then
      local ok, ap = pcall(function() return en.prototype.attack_parameters end)
      if ok and ap and (ap.range or 0) >= RANGED then theirs = math.max(theirs, ap.range) end
    end
  end
  local outrange = theirs > 0 and theirs + 1.5 <= reach - 0.3
  if outrange then want = theirs + 1.5 end
  local ax, ay = e.position.x - nearest.position.x, e.position.y - nearest.position.y -- away from them
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.01 then ax, ay, len = 1, 0, 1 end
  ax, ay = ax / len, ay / len
  local fires = hazards(e)
  local side = (math.floor(game.tick / 100) % 2 == 0) and 1 or -1
  local radial = 0
  if nd < want - (outrange and 0.5 or 2) then radial = 1 elseif nd > reach - 0.5 then radial = -1 end
  local out = (outrange and radial > 0) and 1.6 or 0.9
  local dx, dy = -ay * side + ax * radial * out, ax * side + ay * radial * out
  if radial > 0 then
    -- (Backing off leans toward its loaded turrets or home.)
    local to = refuge(rec)
    local rx, ry = to.x - e.position.x, to.y - e.position.y
    local rl = math.sqrt(rx * rx + ry * ry)
    if rl > 8 then dx, dy = dx + 0.4 * rx / rl, dy + 0.4 * ry / rl end
  end
  rec.defense.kite = burning(fires, e.position, 1.6) > 0 and "leaving the puddle" or radial > 0 and "backing away" or
    radial < 0 and "closing to range" or "strafing"
  return step_toward(e, dx, dy, fires)
end

-- Places up to two of the turrets it carries beside itself, on the enemy's side, each loaded: what a player does from the cursor
-- (the item is used up, the spot is checked like any placement).
local function drop_turrets(rec, toward)
  local e = rec.entity
  local placed = 0
  while placed < 2 do
    local item, proto = carried_turret(e)
    if not item then break end
    local ammo = best_ammo(e, proto_categories(proto))
    local base = toward and math.atan2(toward.y - e.position.y, toward.x - e.position.x) or 0
    local spot
    for _, r in ipairs({2.5, 3.5, 4.5}) do
      for k = 0, 7 do
        local a = base + (k % 2 == 0 and 1 or -1) * math.ceil(k / 2) * math.pi / 4
        local p = {x = math.floor(e.position.x + r * math.cos(a) + 0.5), y = math.floor(e.position.y + r * math.sin(a) + 0.5)}
        if util.can_build(e.surface, e.force, proto.name, p, 0) and burning(hazards_at(e.surface, p, 6), p, 2) == 0 then spot = p break end
      end
      if spot then break end
    end
    if not spot then break end
    local turret = e.surface.create_entity{name = proto.name, position = spot, force = e.force, raise_built = true,
      direction = toward and util.facing(proto, toward.x - spot.x, toward.y - spot.y) or nil}
    if not turret then break end
    e.remove_item{name = item, count = 1}
    rec.built = rec.built or {}
    rec.built[turret.unit_number] = turret
    local inv = ammo_inventory(turret)
    -- (From the pack first, else out of its own gun's slot: a character keeps inserted magazines there.)
    if inv then util.move_from(e, inv, ammo, nil, (ammo_for(e, ammo, turret.name, e.position, 2))) end
    placed = placed + 1
  end
  return placed
end

jobs.kinds.evade = {
  start = function(_, args) return args end,
  tick = function(rec, job)
    local e = rec.entity
    -- In a vehicle: off, away from whatever is hitting it (the driver's fire is engineer.defend's).
    local v = e.vehicle
    if v and v.valid and M.combat_drive then
      local nearest = nearest_of(e, attackers(hostile_near(e, 40)))
      if nearest then job.last_seen, job.from = game.tick, {x = nearest.position.x, y = nearest.position.y} end
      if game.tick - (job.last_seen or job.started) > REACT_QUIET or game.tick - job.started > REACT_LIMIT then
        if v.type == "spider-vehicle" then v.autopilot_destination = nil
        else v.riding_state = {acceleration = defines.riding.acceleration.braking, direction = defines.riding.direction.straight} end
        return {survived = true, health = math.floor(e.health)}
      end
      job.orbit = job.orbit or {}
      if job.from then M.combat_drive(rec, job.orbit, v, job.from, 40, true) end
      return nil
    end
    -- Movement and fire are set every tick (a script character keeps neither by itself); what to do is decided every 10.
    if game.tick % 5 == 0 then
      local hostile = hostile_near(e, 40)
      local list = attackers(hostile)
      if #list > 0 then job.last_seen = game.tick end
      if game.tick - (job.last_seen or job.started) > REACT_QUIET or game.tick - job.started > REACT_LIMIT then
        return {survived = true, health = math.floor(e.health), turrets_dropped = job.dropped}
      end
      job.stance = job.keep or stance(rec, hostile)
      job.move, job.to = nil, nil
      if job.stance == "fighting" then
        job.move = M.kite(rec, hostile)
      elseif job.stance == "to turrets" or job.stance == "retreating" then
        local turret, d = loaded_turret(rec, 60)
        if not turret and job.stance == "to turrets" and not job.dropped then
          local nearest = nearest_of(e, list)
          job.dropped = drop_turrets(rec, nearest and nearest.position)
        elseif turret or job.stance == "retreating" then
          local at, where = refuge(rec)
          -- (Home or the turrets on the threat's own side are no way out: away from it, then.)
          local near = nearest_of(e, list)
          if near and (util.distance(at, near.position) < util.distance(e.position, near.position) or util.distance(at, near.position) < 30) then
            local dx, dy = e.position.x - near.position.x, e.position.y - near.position.y
            local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
            at, where = {x = e.position.x + dx / len * 40, y = e.position.y + dy / len * 40}, "away from them (home is on their side)"
          end
          job.to = where
          if util.distance(e.position, at) > (turret and 3.5 or 6) then
            job.move = step_toward(e, at.x - e.position.x, at.y - e.position.y)
          end
        end
        -- (Spit keeps coming where it stands: there too, it doesn't stand; but out of its reach there is nothing to dodge.)
        if not job.move then
          for _, en in ipairs(list) do
            if ranged(en) and reaches_me(e, en) then job.move = M.kite(rec, hostile) break end
          end
        end
      end
    end
    -- (The last one dead, its acid still burns: out of it all the same.)
    if not job.move and game.tick % 5 == 0 then
      local fires = hazards(e)
      if burning(fires, e.position, 1.6) > 0 then job.move = step_toward(e, 1, 0, fires) end
    end
    if job.move then e.walking_state = {walking = true, direction = job.move}
    else e.walking_state = {walking = false} end
    -- Firing slows the walk (the gun's own movement slow-down): in a puddle, or with acid stuck on it, getting out comes first.
    if game.tick % 5 == 0 then
      local stuck = e.stickers ~= nil and #e.stickers > 0
      job.escaping = stuck or burning(hazards(e), e.position, 1.6) > 0
    end
    if job.escaping and job.move then e.shooting_state = {state = defines.shooting.not_shooting}
    elseif rec.shooting and rec.aim then e.shooting_state = {state = defines.shooting.shooting_enemies, position = rec.aim} end
    return nil
  end,
}

-- The engineer's own gun holds fire when its ammo's blast would reach something of ours around the target.
-- Whether something of ours stands in the way of pellets fired from the engineer at `position` (`spread`: how wide they scatter
-- there): within a cone from half a tile wide at the muzzle.
local function in_line(e, position, spread)
  local ax, ay = position.x - e.position.x, position.y - e.position.y
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.5 then return false end
  local mid = {x = e.position.x + ax / 2, y = e.position.y + ay / 2}
  for _, ent in ipairs(e.surface.find_entities_filtered{position = mid, radius = len / 2 + spread + 4, force = e.force}) do
    if ent ~= e and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local bx, by = ent.position.x - e.position.x, ent.position.y - e.position.y
      local along = (bx * ax + by * ay) / len
      -- (Past the target too: pellets fly on.)
      if along > 0.5 and along < len + 4 then
        local off = math.abs(bx * ay - by * ax) / len
        local half = math.max((ent.tile_width or 1), (ent.tile_height or 1)) / 2
        if off < half + 0.2 + spread * math.min(along / len, 1) * 0.5 then return true end
      end
    end
  end
  return false
end

-- Whether a shot whose effect is `info` (threat.ammo / threat.capsule's info) landing at `position` could reach what stands at `from`
-- (the shooter, or the vehicle it sits in): `info.own` is the widest area that can hit the shooter's own force, characters included.
local function reaches_from(from, info, position)
  return (info.own or 0) > 0 and util.distance(from, position) <= info.own + BLAST_MARGIN
end
M.reaches_from = reaches_from

engineer.shoot_guard = function(rec, ammo_name, position)
  local e = rec.entity
  local info = threat.ammo(ammo_name)
  if info.line and in_line(e, position, info.scatter) then return false end
  if info.own <= 0 then return true end
  -- The engineer itself (own_near leaves it out): a target inside the blast is too close for the shot.
  if reaches_from(e.position, info, position) then return false end
  return own_near(e, position, info.own + BLAST_MARGIN) == nil
end

-- A hostile hit the vehicle it sits in: unless it is already driving or fighting from it, it drives off.
function M.ride_hit(vehicle, event)
  local driver = vehicle.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    local kind = rec.job and rec.job.kind
    if e and e.valid and driver == e and not (kind == "evade" or kind == "drive" or kind == "clear") then
      local aside = rec.job
      jobs.log(rec, "evade-vehicle", aside)
      rec.job = {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, aside = aside,
        describe = "the " .. vehicle.name .. " is under attack: driving off"}
      util.emit(rec.id, "engineer_attacked", {attacker = event.cause and event.cause.valid and event.cause.name or "something",
        health = math.floor(e.health), max_health = math.floor(e.max_health), reaction = "driving away",
        note = "The " .. vehicle.name .. " I sit in was hit: driving off. The current job waits and goes on afterwards."})
    end
  end
end

-- Whether damage to (or the death of) `entity` is a real attack: an enemy force's own attacker did it (`event.cause`, read by what it is: a
-- prototype with an attack, a spawner, a driven vehicle or a character - never by name), or, with no cause, an enemy military entity is near
-- enough to have done it. A script's explosion or projectile made with an enemy force and no attacker (a mod's crash-ship at the start) isn't.
local ATTACK_NEAR = 40
function M.real_attack(entity, event)
  if not (entity and entity.valid and entity.force) then return false end
  local cause = event.cause
  if cause and cause.valid then
    local force = cause.force
    if not (force and entity.force.is_enemy(force)) then return false end
    local ok, ap = pcall(function() return cause.prototype.attack_parameters end)
    local t = cause.type
    return (ok and ap ~= nil) or t == "unit-spawner" or t == "character" or t == "car" or t == "spider-vehicle" or t == "unit"
      or t == "spider-unit" or t == "segmented-unit" or t == "turret"
  end
  local attacker = event.force
  if not (attacker and entity.force.is_enemy(attacker)) then return false end
  return entity.surface.find_nearest_enemy{position = entity.position, max_distance = ATTACK_NEAR, force = entity.force} ~= nil
end

-- A hostile hit the engineer's character (control.lua's damage handler, filtered to ours by the enemy test `is_enemy`).
function M.engineer_hit(character, event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character then
      local d = rec.defense or {}
      rec.defense = d
      if d.kit_on == nil then d.kit_on = true end
      local source = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
      d.hit = {tick = game.tick, attacker = source and source.name or (event.force and event.force.name) or "something",
        position = source and util.pos(source.position) or nil}
      local hostile = hostile_near(e, 32)
      local now = stance(rec, hostile)
      -- (Driving, it keeps driving: the vehicle is its way out.)
      if rec.job and rec.job.kind == "clear" then return end
      if not (rec.job and rec.job.kind == "evade") and not e.vehicle then
        local aside = rec.job
        jobs.log(rec, "evade", aside)
        rec.job = {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, aside = aside, stance = now,
          describe = "under attack by " .. d.hit.attacker .. ": " .. now}
        engineer.halt(rec)
      end
      if game.tick - (d.hit_told or -HIT_TOLD) >= HIT_TOLD then
        d.hit_told = game.tick
        -- Outmatched and falling back: what would make the base hold (the owner or the AI can act on it).
        local needs
        if now == "retreating" then
          local want = {}
          if not armed(e) then want[#want + 1] = "arm (defense arm: a gun with ammo and armor)" end
          if not loaded_turret(rec, 60) then
            want[#want + 1] = "fortify the base (loaded turrets: " .. (carried_turret(e) and "I carry some" or "turrets and their ammo in the pack or in a chest I may take from") .. ")"
          end
          needs = #want > 0 and ("To hold here I need: " .. table.concat(want, "; ")) or "Turrets are loaded nearby: it is more than they and I hold; more turrets or better ammo."
        end
        util.emit(rec.id, "engineer_attacked", {attacker = d.hit.attacker, position = d.hit.position, health = math.floor(e.health),
          max_health = math.floor(e.max_health), attackers = #hostile, reaction = now, armed = armed(e), needs = needs,
          note = ({fighting = "Fighting back on the move.", standing = "They are faster than me and I have no turret: fighting where I stand.",
            ["to turrets"] = "They are faster than me: going to my turrets (or putting down the ones I carry) and fighting there.",
            retreating = "Too weak or outnumbered: falling back."})[now] .. " The current job waits and goes on afterwards. Call defense arm if unarmed."})
      end
    end
  end
end

-- Target filters for support turrets (a siege: long-range turrets that wear the worms and nests down while the front ones take the waves):
-- the turret shoots only the prototypes named - the first name first - and ignores the rest (LuaEntity.priority_targets and
-- ignore_unprioritised_targets). `names`: enemy prototype names, in the order to be shot. Returns how many turrets were set.
function M.set_target_filter(turrets, names)
  local n = 0
  for _, t in ipairs(turrets) do
    if t.valid and (t.type == "ammo-turret" or t.type == "electric-turret" or t.type == "fluid-turret" or t.type == "artillery-turret") then
      local ok = pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        for i, name in ipairs(names) do t.set_priority_target(i, name) end
        t.ignore_unprioritised_targets = #names > 0
      end)
      if ok then n = n + 1 end
    end
  end
  return n
end

-- Back to default targeting.
function M.clear_target_filter(turrets)
  for _, t in ipairs(turrets) do
    if t.valid then
      pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        t.ignore_unprioritised_targets = false
      end)
    end
  end
end

-- A job ended because something it can't meet is coming (clear's roaming-enemy alarm): the engineer falls back from it at once.
jobs.on_fall_back = function(rec)
  local why = rec.fall_back and rec.fall_back.why
  rec.fall_back = nil
  if rec.job or rec.entity.vehicle then return end
  rec.defense = rec.defense or {}
  rec.job = {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, stance = "retreating", keep = "retreating",
    describe = "falling back: " .. tostring(why)}
  engineer.halt(rec)
end

-- What observe says while it lasts.
function M.attack_state(rec)
  local job = rec.job
  if job and job.kind == "evade" then return job.stance .. (job.to and (" toward " .. job.to) or "") end
end

---------------------------------------------------------------------------
-- Collisions of its vehicle with its own buildings, and the repairs afterwards

local REPAIR_RANGE = 2.5

-- An impact hurt something of ours: when a vehicle the engineer drives did it, the building is remembered for repair.
function M.vehicle_hit(entity, event)
  local cause = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
  if not (cause and (cause.type == "car" or cause.type == "spider-vehicle")) or cause == entity then return end
  local driver = cause.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid and driver == rec.entity and entity.force == rec.entity.force and entity.unit_number then
      local d = rec.defense or {}
      rec.defense = d
      d.repairs = d.repairs or {}
      d.repairs[entity.unit_number] = entity
      d.hit_by_vehicle = (d.hit_by_vehicle or 0) + 1
    end
  end
end

local function repair_pack(e)
  for _, name in ipairs(items_of_type("repair-tool")) do
    local stack = e.get_main_inventory().find_item_stack(name)
    if stack then return stack, name end
  end
end

-- Walks to each damaged building, one at a time, and restores its health from a repair pack's durability. The game's own
-- repair (a player's mouse with the pack in hand) isn't driven by a script character, so this is done by script: health up and
-- the pack's durability drained for it, one for one; packs are crafted when none is held and the recipe allows.
jobs.kinds.repair = {
  start = function(rec, args)
    local d = rec.defense or {}
    local queue = {}
    for unit, ent in pairs(d.repairs or {}) do
      if ent.valid and ent.health < ent.max_health then queue[#queue + 1] = ent end
    end
    table.sort(queue, function(a, b) return a.unit_number < b.unit_number end)
    d.repairs = nil
    if #queue == 0 then util.fail("Nothing of yours is damaged that I know of") end
    return {queue = queue, restored = 0, used = 0, packs = 0, defense = "repair", describe = "repairing " .. #queue .. " damaged building(s)"}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local target = job.queue[1]
    if not target then
      return {repaired = job.fixed or 0, health_restored = math.floor(job.restored), durability_used = math.floor(job.used * 10) / 10,
        by = "script: health restored and pack durability drained one for one"}
    end
    if not target.valid or target.health >= target.max_health then
      table.remove(job.queue, 1)
      job.current, job.fixed = nil, (job.fixed or 0) + (target.valid and 1 or 0)
      return nil
    end
    local pack, name = repair_pack(e)
    if not pack then
      local make
      for _, n in ipairs(items_of_type("repair-tool")) do if can_craft(e, n) then make = n break end end
      if make and not job.crafting then
        job.crafting = craft(rec, make, 2, true) > 0
        return nil
      end
      if e.crafting_queue_size > 0 then return nil end
      util.fail("No repair pack to repair with and none can be crafted (" .. why_not(e, items_of_type("repair-tool")[1] or "repair-pack") .. ")")
    end
    job.crafting = nil
    if util.distance(e.position, target.position) > REPAIR_RANGE + 2 then
      job.current = job.current or jobs.kinds.walk.start(rec, {x = target.position.x, y = target.position.y})
      if not jobs.kinds.walk.tick(rec, job.current) then return nil end
      job.current = nil
    end
    local speed = prototypes.item[name].speed or 0.3
    local amount = math.min(target.max_health - target.health, math.max(speed * 3, 0.5))
    target.health = target.health + amount
    pack.drain_durability(amount)
    job.restored, job.used = job.restored + amount, job.used + amount
    return nil
  end,
}

-- Idle with damaged buildings of ours remembered: repairs them (ammo first: the upkeep goes before).
local function repairs(rec, e)
  local d = rec.defense
  if not (d and d.repairs and next(d.repairs)) then return end
  if rec.job or rec.starter or rec.held_order or rec.crafting or e.crafting_queue_size > 0 or e.vehicle then return end
  if d.low or game.tick < (d.next_repair or 0) then return end
  local ok = pcall(jobs.start, rec, "repair", {})
  if not ok then d.next_repair = game.tick + 1800 end
end

---------------------------------------------------------------------------
-- Vehicle weapons: every gun of a car, tank or spidertron gets the best matching ammo the engineer carries (the same damage logic as
-- arm), by the prototype's own gun list, so a modded vehicle of those types works too.

local VEHICLE_FILL = 20

-- Fills each gun's ammo slot (slot i belongs to gun i), unloads area ammo that would reach own buildings around the vehicle, and
-- turns a spidertron's own targeting on only when none of what it fires can reach them. Returns one line per gun, nil with no guns.
function M.fill_vehicle(rec, v, enemies)
  local e = rec.entity
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local ok, guns = pcall(function() return v.prototype.indexed_guns end)
  if not (inv and ok and guns) then return nil end
  local main = e.get_main_inventory()
  enemies = enemies or {}
  local lines, area_loaded = {}, 0
  for i = 1, #inv do
    local gun = guns[i]
    if gun then
      local slot = inv[i]
      local cats = categories_of(gun.attack_parameters)
      -- (Area ammo already in the slot goes back to the pack when its blast would reach something of ours near the vehicle.)
      if slot.valid_for_read then
        local radius = threat.blast(slot.name)
        if radius > 0 and own_near(e, v.position, radius + BLAST_MARGIN, v) then util.move_stack(slot, main) end
      end
      local name = choose_ammo(e, main, cats, enemies, v.position, v)
      if name and slot.valid_for_read and slot.name ~= name then util.move_stack(slot, main) end
      if name and not slot.valid_for_read then
        local stack = main.find_item_stack(name)
        if stack then slot.transfer_stack(stack, math.min(stack.count, VEHICLE_FILL)) end
      elseif name and slot.name == name and slot.count < VEHICLE_FILL then
        local stack = main.find_item_stack(name)
        if stack then slot.transfer_stack(stack, math.min(stack.count, VEHICLE_FILL - slot.count)) end
      end
      if slot.valid_for_read then
        lines[#lines + 1] = gun.name .. ": " .. slot.name .. " x" .. slot.count
        local r = threat.blast(slot.name)
        if r > 0 then area_loaded = math.max(area_loaded, r) end
      else
        lines[#lines + 1] = gun.name .. ": no ammo"
      end
    end
  end
  local note
  if v.type == "spider-vehicle" then
    local unsafe = area_loaded > 0 and own_near(e, v.position, area_loaded + BLAST_MARGIN + 6, v) ~= nil
    local set = pcall(function()
      v.vehicle_automatic_targeting_parameters = {auto_target_with_gunner = not unsafe, auto_target_without_gunner = not unsafe}
    end)
    note = set and (unsafe and "its own targeting is off: its rockets would reach buildings of yours" or "its own targeting is on (the game aims and fires)") or nil
  end
  return {guns = lines, note = note}
end

---------------------------------------------------------------------------
-- fortify

-- Candidate offsets around an ideal point, nearest first (so the spot chosen drifts as little as the ground allows).
local OFFSETS = {}
for dx = -3, 3 do
  for dy = -3, 3 do OFFSETS[#OFFSETS + 1] = {dx, dy} end
end
table.sort(OFFSETS, function(a, b)
  local da, db = a[1] ^ 2 + a[2] ^ 2, b[1] ^ 2 + b[2] ^ 2
  if da ~= db then return da < db end
  if a[1] ~= b[1] then return a[1] < b[1] end
  return a[2] < b[2]
end)

local function snap(proto, p)
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  return {x = (w % 2 == 1) and (math.floor(p.x) + 0.5) or math.floor(p.x + 0.5),
    y = (h % 2 == 1) and (math.floor(p.y) + 0.5) or math.floor(p.y + 0.5)}
end

local function overlaps(p, proto, planned)
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  for _, q in ipairs(planned) do
    if math.abs(p.x - q.x) < (w + q.w) / 2 and math.abs(p.y - q.y) < (h + q.h) / 2 then return true end
  end
  return false
end

-- A spot for `name` near `ideal`, within RING_SLACK of `radius` from `center`, clear of what is already planned; nil when none.
-- Whether an electric pole of the force supplies `p` (where a turret that needs power can work).
local function powered(e, p)
  for _, pole in ipairs(e.surface.find_entities_filtered{position = p, radius = 24, type = "electric-pole", force = e.force}) do
    local reach = pole.prototype.get_supply_area_distance(pole.quality) + 0.9
    if math.abs(pole.position.x - p.x) <= reach and math.abs(pole.position.y - p.y) <= reach then return true end
  end
  return false
end

local function needs_power(proto)
  local ok, source = pcall(function() return proto.electric_energy_source_prototype end)
  return ok and source ~= nil
end

local function find_spot(e, name, ideal, center, radius, planned, slack)
  local proto = prototypes.entity[name]
  for _, o in ipairs(OFFSETS) do
    local p = snap(proto, {x = ideal.x + o[1], y = ideal.y + o[2]})
    if math.abs(util.distance(p, center) - radius) <= slack and not overlaps(p, proto, planned)
      and util.can_build(e.surface, e.force, name, p, 0) and (not needs_power(proto) or powered(e, p))
      and burning(hazards_at(e.surface, p, 6), p, 2) == 0 then
      return p
    end
  end
end

-- The item placing a turret or wall, from the prototypes: one held, else one that can be crafted now, else one researched. A turret is
-- weighed by the threat (turret_value): its damage a second against the enemies expected - their resistances per family, taken
-- together by time to kill -, its reach against the worms' reach, its toughness against the damage they deal, and its arc and dead zone only
-- when it can't face the threat; walls by health. (Names never decide: a mod's early turret and the vanilla one are weighed the same way.)
-- A turret that needs power (electric ones, and ammo ones like lens lasers) only counts where `at` is supplied. `expect`: {enemies (the
-- list threat.enemies gives, or built from entries), bearing (the threat's direction, if known)}; without it the enemies near the
-- engineer are read. Second result: the reasoning for the choice (what each candidate was worth, the best first).
local function turret_value(force, e, proto, held_of, expect)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return nil end
  local enemies = expect.enemies or {}
  local best_v, best_ammo = 0, nil
  if proto.type == "electric-turret" then
    best_v = threat.value_vs(force, ap, nil, enemies, proto.name)
  else
    -- (Ammo in hand or that can be made now first; only without any, what is researched.)
    for pass = 1, 2 do
      for _, a in ipairs(ammo_names()) do
        -- (Not ammo that blows up over a radius round the turret's own ground: the turrets stand where the enemies come.)
        if proto_categories(proto)[a.category] and threat.blast(a.name) <= 8 then
          local r = force.recipes[a.name]
          local ready = held_of(a.name) > 0 or (e and r and r.enabled and e.get_craftable_count(a.name) > 0)
          if ready or (pass == 2 and r and r.enabled) then
            local v = threat.value_vs(force, ap, a.name, enemies, proto.name)
            if v > best_v then best_v, best_ammo = v, a.name end
          end
        end
      end
      if best_v > 0 then break end
    end
  end
  if best_v <= 0 then return nil end
  local range = (ap.range or 0) * (best_ammo and threat.ammo(best_ammo).range_mod or 1)
  local worm = 0
  for _, en in ipairs(enemies) do if (en.range or 0) > 5 and en.weight > 0 then worm = math.max(worm, en.range) end end
  -- (A turret that out-ranges the worms can be placed and left to fire; one they out-range can't, whatever it does in damage: the creep plan
  -- refuses it. So the reach outweighs the damage a second.)
  local reach = worm > 0 and (range > worm and 3 or 0.7) or 1
  local tough = threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies)
  local durable = 0.75 + 0.25 * math.min(tough / 800, 2)
  local narrow = (ap.turn_range or 1) < 1
  local dead = (ap.min_range or 0) > 0
  -- (Facing the threat, a narrow arc and a dead zone cost nothing: the enemies come at it from that side. Not knowing where from, they do.)
  local arc = (narrow and not expect.bearing) and 0.5 or 1
  local zone = (dead and not expect.bearing) and 0.6 or 1
  return {value = best_v * reach * durable * arc * zone, dps = best_v, ammo = best_ammo, range = range, tough = tough}
end

local function item_for(force, entity_type, held_of, e, at, expect)
  local names = {}
  for name, item in pairs(prototypes.item) do
    local placed = item.place_result
    if placed and not item.hidden and (placed.type == entity_type or (entity_type == "ammo-turret" and placed.type == "electric-turret"))
      and (not needs_power(placed) or (at and e and powered(e, at))) then names[#names + 1] = name end
  end
  table.sort(names)
  if entity_type == "ammo-turret" and not expect then
    expect = {enemies = e and threat.enemies(e.surface, e.force, at or e.position, 100) or {}}
  end
  local best, best_score, why = nil, nil, {}
  for _, n in ipairs(names) do
    local recipe = force.recipes[n]
    local held = held_of(n) > 0
    if held or (recipe and recipe.enabled) then
      local proto = prototypes.item[n].place_result
      local score = proto.get_max_health()
      if entity_type == "ammo-turret" then
        local v = turret_value(force, e, proto, held_of, expect)
        if v then
          -- (What is held beats what has to be made, which beats what is only researched.)
          -- (Held beats makeable now beats only researched, whatever the values: a turret that can't be had is no choice.)
          local tier = held and 3 or ((e and recipe and recipe.enabled and e.get_craftable_count(n) > 0) and 2 or 1)
          score = tier * 1e15 + v.value
          why[#why + 1] = {item = n, score = score, text = n .. ": " .. string.format("%.0f", v.dps) .. " damage a second against what is expected" ..
            (v.ammo and (" with " .. v.ammo) or "") .. ", reach " .. math.floor(v.range) .. ", toughness " .. math.floor(v.tough)}
        else
          score = -1
        end
      else
        if held then score = score + 1e7 end
        if e and recipe and recipe.enabled and e.get_craftable_count(n) > 0 then score = score + 1e6 end
      end
      if not best_score or score > best_score then best, best_score = n, score end
    end
  end
  table.sort(why, function(a, b) return a.score > b.score end)
  local lines = {}
  for i, w in ipairs(why) do if i <= 4 then lines[#lines + 1] = w.text end end
  return best, #lines > 0 and table.concat(lines, "; ") or nil
end

-- The center of the threat for facing the defences: the nearest enemy structure or unit, else where the last attack was.
local function bearing_to(rec, center)
  local e = rec.entity
  local enemy = nearest_enemy(e, center, 300)
  local at = enemy and enemy.position or (rec.defense and rec.defense.last and game.tick - rec.defense.last.tick < 10 * 3600
    and rec.defense.last.position) or nil
  if not at then return nil, nil end
  return math.atan2(at.y - center.y, at.x - center.x), enemy and enemy.name or "the last attack"
end

-- Plans and starts the job: N gun turrets on a ring of `radius` round (x, y), walls in an arc a little further out, ammo in every
-- turret. Never moves the center or the radius (a spot further than RING_SLACK from the ring is skipped, not taken).
function M.fortify(rec, args)
  local e = rec.entity
  local center = {x = args.x, y = args.y}
  local radius = math.floor(math.min(math.max(args.radius or args.default_radius or 8, 3), RADIUS_MAX))
  local want = math.floor(math.min(math.max(args.turrets or 4, 1), TURRET_MAX))
  local main = e.get_main_inventory()
  local held = function(n) return main.get_item_count(n) end

  local enemies = threat.enemies(e.surface, e.force, center, 100)
  local theta, threat_text = bearing_to(rec, center)
  local turret, turret_why = item_for(e.force, "ammo-turret", held, e, center, {enemies = enemies, bearing = theta})
  if not turret then
    util.fail("There is no turret I can build here (none held and no turret recipe is researched" ..
      (e.force.recipes["gun-turret"] and ": research gun-turret" or "") .. ")")
  end
  local turret_entity = prototypes.item[turret].place_result.name
  -- Spacing against splash: spitters' and worms' acid, explosive biters' death blasts, clouds - one splash must not take several turrets.
  -- The ring is widened (unless the owner fixed the radius) so the turrets stand at least a splash diameter apart, as far as their
  -- own reach lets the neighbours still cover each other's front; against melee-only enemies the ring stays tight.
  local splash = threat.splash(enemies)
  local spacing
  if splash > 0 and want > 1 then
    local need = 2 * splash + 2
    local ap_ok, tap = pcall(function() return prototypes.entity[turret_entity].attack_parameters end)
    local reach = ap_ok and tap and tap.range or 18
    local widest = math.min(RADIUS_MAX, math.max(radius, math.floor(reach * 0.6)))
    local wanted = math.ceil(want * need / (2 * math.pi))
    local fixed = args.radius ~= nil
    if not fixed and SPACE_FOR_SPLASH then radius = math.min(math.max(radius, wanted), widest) end
    local apart = 2 * math.pi * radius / want
    spacing = {splash_radius = math.floor(splash * 10) / 10, wanted_apart = math.floor(need * 10) / 10, apart = math.floor(apart * 10) / 10, radius = radius,
      why = apart >= need and ("the turrets stand " .. math.floor(apart) .. " tiles apart, a splash (radius " .. math.floor(splash) .. ") covers one") or
        ("the turrets stand " .. math.floor(apart) .. " tiles apart; a splash of radius " .. math.floor(splash) .. " would want " .. math.floor(need) ..
          ", but a wider ring was measured to lose turrets to spitters (the turrets stop covering each other), so the ring stays at the radius asked")}
  else
    spacing = {splash_radius = 0, why = "tight: the enemies expected have no splash (melee or single-target)"}
  end
  -- Every kind of ammo turret it holds (the primary one first): when there are several, the tougher stand in front, facing the threat,
  -- and the fragile (or long-ranged: the ones that need to live to shoot far) behind them, walls in front of all.
  local function toughness(proto) return threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies) end
  local kinds = {}
  local function add_kind(item, count)
    local ok, placed = pcall(function() return prototypes.item[item].place_result end)
    if not (ok and placed and placed.type == "ammo-turret") then return end
    for _, k in ipairs(kinds) do if k.item == item then return end end
    local okp, ap = pcall(function() return placed.attack_parameters end)
    kinds[#kinds + 1] = {item = item, entity = placed.name, count = count, tough = toughness(placed), range = okp and ap and ap.range or 0}
  end
  add_kind(turret, held(turret) + ((e.force.recipes[turret] and e.force.recipes[turret].enabled) and e.get_craftable_count(turret) or 0))
  for _, st in ipairs(main.get_contents()) do add_kind(st.name, st.count) end
  do
    local have = {}
    for _, k in ipairs(kinds) do if k.count > 0 then have[#have + 1] = k end end
    if #have > 0 then kinds = have end
  end
  table.sort(kinds, function(a, b) if a.tough ~= b.tough then return a.tough > b.tough end return a.item < b.item end)
  local existing = {}
  for _, t in ipairs(e.surface.find_entities_filtered{type = "ammo-turret", force = e.force, position = center, radius = radius + RING_SLACK + 1}) do
    existing[#existing + 1] = t
  end
  table.sort(existing, function(a, b) return a.unit_number < b.unit_number end)
  local to_place = math.max(want - #existing, 0)
  local can = 0
  for _, k in ipairs(kinds) do can = can + k.count end
  local notes = {}
  if to_place > can then
    notes[#notes + 1] = "only " .. can .. " of " .. to_place .. " new turret(s) can be afforded now (" .. why_not(e, turret) .. ")"
    to_place = can
  end

  local planned, steps, skipped_plan = {}, {}, {}
  for _, t in ipairs(existing) do planned[#planned + 1] = {x = t.position.x, y = t.position.y, w = 2, h = 2} end
  local cats = proto_categories(prototypes.entity[turret_entity])
  -- (A couple of strong magazines left over don't beat plenty of weaker ones: enough for every turret, then for one.)
  local electric = prototypes.entity[turret_entity].type == "electric-turret"
  local each, enemies_near = AMMO_START, 0
  -- (The ammo by what it does against the enemies expected, as the turret was chosen; one 10% better doesn't replace what is held.)
  local vs = {force = e.force, ap = prototypes.entity[turret_entity].attack_parameters, enemies = enemies, turret = turret_entity}
  local ammo = not electric and (best_ammo(e, cats, AMMO_START * math.max(to_place, 1), vs) or best_ammo(e, cats, AMMO_START, vs) or craftable_ammo(e, cats)
    or best_ammo(e, cats, nil, vs) or makeable_ammo(e.force, cats)) or nil
  if ammo then each, enemies_near = ammo_for(e, ammo, turret_entity, center, math.max(want, 1)) end
  if not ammo and not electric then notes[#notes + 1] = "no ammo for the turrets can be made yet: they will stand empty" end

  local first = theta or (-math.pi / 2)
  local spots, spot_kind = {}, {}
  -- Which kind stands where: the ring's places sorted from the one facing the threat round to the one farthest from it; the toughest kind
  -- takes the first of them, what is left the rest (one kind: as before, round from the threat).
  local layered = #kinds >= 2 and to_place >= 2
  local angles = {}
  for i = 1, to_place do angles[i] = first + (i - 1) * 2 * math.pi / math.max(want, 1) end
  if layered then
    local function away(a) return math.abs(((a - first + math.pi) % (2 * math.pi)) - math.pi) end
    table.sort(angles, function(x, y) return away(x) < away(y) end)
  end
  local left = {}
  for _, k in ipairs(kinds) do left[#left + 1] = {kind = k, n = k.count} end
  local function next_kind()
    for _, l in ipairs(left) do if l.n > 0 then l.n = l.n - 1 return l.kind end end
    return kinds[1]
  end
  for i = 1, to_place do
    local a = angles[i]
    local ideal = {x = center.x + radius * math.cos(a), y = center.y + radius * math.sin(a)}
    local kind = layered and next_kind() or kinds[1]
    local p = find_spot(e, kind.entity, ideal, center, radius, planned, RING_SLACK)
    if p then
      planned[#planned + 1] = {x = p.x, y = p.y, w = 2, h = 2}
      spots[#spots + 1] = p
      spot_kind[#spots] = kind
    else
      skipped_plan[#skipped_plan + 1] = {tag = "turret", near = util.pos(ideal), why = "no free spot within " .. RING_SLACK .. " tiles of the ring"}
    end
  end
  for si, p in ipairs(spots) do
    -- (One with a narrow arc looks outward.)
    local kind = spot_kind[si] or kinds[1]
    local ok, ap = pcall(function() return prototypes.entity[kind.entity].attack_parameters end)
    -- (Toward the threat when it is known - a turret behind the front ones faces the same way they do, its arc being all it has; else outward.)
    local facing
    if ok and ap and (ap.turn_range or 1) < 1 then
      local dx, dy
      if theta then dx, dy = math.cos(theta), math.sin(theta) else dx, dy = p.x - center.x, p.y - center.y end
      -- (The nearest of the 4, 8 or 16 directions its prototype can face: a mod's diagonal turrets.)
      facing = util.direction_name(util.facing(prototypes.entity[kind.entity], dx, dy))
    end
    steps[#steps + 1] = {action = "place", item = kind.item, x = p.x, y = p.y, direction = facing, tag = "turret", group = #steps + 1}
    local kind_ammo, kind_each = ammo, each
    if kind.item ~= turret then
      local kcats = proto_categories(prototypes.entity[kind.entity])
      kind_ammo = best_ammo(e, kcats, AMMO_START, {force = e.force, ap = prototypes.entity[kind.entity].attack_parameters, enemies = enemies, turret = kind.entity})
        or best_ammo(e, kcats)
      if kind_ammo then kind_each = ammo_for(e, kind_ammo, kind.entity, center, math.max(want, 1)) end
    end
    if kind_ammo then
      steps[#steps + 1] = {action = "insert", item = kind_ammo, count = kind_each, x = p.x, y = p.y, tag = "ammo", group = #steps}
    end
  end
  -- Turrets already standing are topped up.
  if ammo then
    for _, t in ipairs(existing) do
      local n = ammo_count(t)
      if n < each then
        steps[#steps + 1] = {action = "insert", item = ammo, count = each - n, x = t.position.x, y = t.position.y, tag = "ammo", group = #steps + 1}
      end
    end
  end

  -- Walls: an arc facing the threat a few tiles outside the turrets, only as many as can be had now.
  local wall_item = args.walls ~= false and item_for(e.force, "wall", held, e) or nil
  local wall_count, gates = 0, 0
  if wall_item then
    local wall_entity = prototypes.item[wall_item].place_result.name
    local afford = held(wall_item) + ((e.force.recipes[wall_item] and e.force.recipes[wall_item].enabled) and e.get_craftable_count(wall_item) or 0)
    local rw = radius + WALL_GAP
    local n = math.min(afford, WALL_MAX)
    if n > 0 then
      -- A run of wall one tile apart along the circle, centered on the threat (north when none is known), with a two-tile gate
      -- after every ten (so the engineer, the owner and vehicles can get through).
      local mid = theta or (-math.pi / 2)
      local total = n + 2 * math.floor(n / 10)
      local half = math.min(total / (2 * rw), math.pi)
      local proto = prototypes.entity[wall_entity]
      local seen = {}
      for t = 0, total - 1 do
        local a = mid - half + (t + 0.5) / rw
        local ideal = {x = center.x + rw * math.cos(a), y = center.y + rw * math.sin(a)}
        local p = snap(proto, ideal)
        local key = p.x .. "," .. p.y
        if t % 12 >= 10 then
          gates = gates + 1
        elseif wall_count < n and not seen[key] and math.abs(util.distance(p, center) - rw) <= 1.5 and not overlaps(p, proto, planned)
          and util.can_build(e.surface, e.force, wall_entity, p, 0) then
          seen[key] = true
          steps[#steps + 1] = {action = "place", item = wall_item, x = p.x, y = p.y, tag = "wall", group = #steps + 1}
          wall_count = wall_count + 1
        end
      end
      if not theta then notes[#notes + 1] = "no enemy nearby to face: the wall arc is on the north side" end
    elseif afford == 0 then
      notes[#notes + 1] = "no walls: none held and " .. why_not(e, wall_item)
    end
  end

  if #steps == 0 then
    util.fail("Nothing to build at " .. serpent.line(util.pos(center)) .. ": " ..
      (#existing >= want and (#existing .. " turret(s) are already within " .. radius .. " tiles and loaded") or
        (#skipped_plan > 0 and "no free spot on the ring" or "no turret can be afforded")) ..
      (#notes > 0 and ("; " .. table.concat(notes, "; ")) or ""))
  end
  local describe = "fortifying " .. serpent.line(util.pos(center)) .. " radius " .. radius .. ": " .. #spots .. " " .. turret ..
    (wall_count > 0 and (", " .. wall_count .. " " .. wall_item) or "")
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "fortify", describe = describe})
  rec.defense = rec.defense or {}
  rec.defense.fortify = {x = center.x, y = center.y, radius = radius, tick = game.tick, turrets = want}
  started.center, started.radius = util.pos(center), radius
  started.turrets = {item = turret, spots = (function() local o = {} for i, p in ipairs(spots) do o[i] = util.pos(p) end return o end)(),
    already = #existing > 0 and #existing or nil, ammo = ammo, ammo_each = ammo and each or nil,
    ammo_for = ammo and (enemies_near > 0 and ("about " .. enemies_near .. " enemies near") or "no enemy near: the floor") or nil}
  started.walls = wall_item and {item = wall_item, count = wall_count, gates = gates > 0 and gates or nil} or nil
  started.facing = theta and threat_text or nil
  started.turret_choice = turret_why
  started.spacing = spacing
  if layered then
    local by = {}
    for si, p in ipairs(spots) do
      local k = spot_kind[si]
      by[#by + 1] = k.item .. " at " .. serpent.line(util.pos(p))
    end
    started.layers = {order = (function() local o = {} for _, k in ipairs(kinds) do o[#o + 1] = k.item .. " (toughness " .. math.floor(k.tough) .. ")" end return o end)(), placed = by,
      note = "the tougher kinds in front, facing the threat; the rest behind them"}
  end
  started.skipped = #skipped_plan > 0 and skipped_plan or nil
  started.note = #notes > 0 and table.concat(notes, "; ") or nil
  started.automation = "Placed and loaded by hand by me; I top the turrets up from my inventory, chests or crafted magazines while idle. Nothing feeds them by belt."
  return started
end

local function short(text)
  text = tostring(text)
  return #text > 160 and (text:sub(1, 157) .. "...") or text
end

-- The result of a finished tolerant job: what stands and what was skipped (set as jobs.defense_result).
jobs.defense_result = function(rec, job)
  if job.defense == "arm" then
    local out = job.arm_report or {}
    local skipped = {}
    for i, s in ipairs(job.skipped or {}) do
      if i <= 6 then skipped[#skipped + 1] = (s.item or s.action) .. ": " .. tostring(s.why):sub(1, 160) end
    end
    out.skipped = #skipped > 0 and skipped or nil
    return out
  end
  local placed, loaded, magazines = {}, 0, 0
  for _, d in ipairs(job.done_steps or {}) do
    local step = job.steps[d.step]
    if step and step.action == "place" then placed[step.tag or "building"] = (placed[step.tag or "building"] or 0) + 1 end
    if step and step.action == "insert" then loaded = loaded + 1; magazines = magazines + (d.result.inserted or 0) end
  end
  local skipped = {}
  for i, s in ipairs(job.skipped or {}) do
    if i <= 6 then skipped[#skipped + 1] = {what = s.tag or s.action, at = s.x and {x = s.x, y = s.y} or nil, why = short(s.why)} end
  end
  local out = {placed = placed, turrets_loaded = loaded, ammo_put_in = magazines,
    skipped = #skipped > 0 and skipped or nil, skipped_total = #(job.skipped or {}) > 0 and #job.skipped or nil}
  -- Read back: the turrets of this force near the fortified spot and their ammo.
  local f = rec.defense and rec.defense.fortify
  if f and job.defense == "fortify" then
    local list = {}
    for _, t in ipairs(rec.entity.surface.find_entities_filtered{type = "ammo-turret", force = rec.entity.force,
      position = {x = f.x, y = f.y}, radius = f.radius + RING_SLACK + 1}) do
      list[#list + 1] = {at = util.pos(t.position), ammo = ammo_count(t)}
    end
    table.sort(list, function(a, b) if a.at.x ~= b.at.x then return a.at.x < b.at.x end return a.at.y < b.at.y end)
    out.turrets_standing = list
  end
  return out
end

jobs.on_defense_finished = function(rec, job, ok, result)
  local d = rec.defense or {}
  rec.defense = d
  if job.defense == "arm" then d.arm_done = game.tick end
  if job.defense == "arty" then
    local n = 0
    for _, a in ipairs(M.artillery_of(rec.entity)) do n = n + ammo_count(a) end
    local result = {shells_in_the_artillery = n}
    if ok and job.then_fire then
      local fired, res = pcall(M.artillery, rec, {mode = "fire", x = job.then_fire.x, y = job.then_fire.y, count = job.then_fire.count})
      result.fired = fired and res or nil
      result.not_fired = (not fired) and tostring(type(res) == "table" and res.message or res) or nil
    end
    util.emit(rec.id, ok and "job_done" or "job_failed", {job = job.describe, result = ok and result or nil, reason = (not ok) and result or nil})
    return true
  end
  if job.defense == "upkeep" then
    if job.skipped and #job.skipped > 0 then d.next_upkeep = game.tick + 600 end
    if job.aside_upkeep and rec.job == nil then jobs.resume(rec, job.aside_upkeep) end
    return true
  end
  -- The kit's restocking from chests: quiet; a failure waits a while.
  if job.defense == "kit" then
    d.kit_last = {tick = game.tick, done = #(job.done_steps or {}), skipped = job.skipped and job.skipped[1] and job.skipped[1].why or nil}
    if job.skipped and #job.skipped > 0 then d.kit_next = game.tick + 3600 end
    return true
  end
  -- A job that armed first (`clear`) goes on once the loadout is fetched.
  if job.defense == "arm" and job.then_job and ok then
    job.then_job.armed = job.arm_report and job.arm_report.equipped
    if rec.job == nil then jobs.resume(rec, job.then_job) end
    return true
  end
  -- Fended off (or given up on): what it was doing goes on from where it was.
  if job.defense == "evade" then
    if job.aside and rec.job == nil then jobs.resume(rec, job.aside) end
    return true
  end
  -- Repairs are quiet; what was done is in the status.
  if job.defense == "repair" then
    d.last_repair = {tick = game.tick, ok = ok, result = ok and result or nil, why = (not ok) and tostring(result) or nil}
    if not ok then d.next_repair = game.tick + 1800 end
    return true
  end
  return false
end

---------------------------------------------------------------------------
-- Ammo upkeep: owned turrets and artillery are kept loaded when the engineer is idle


-- The ammo a turret is reloaded with: by what it does against the enemies near it (threat.value_vs, their resistances per family), with
-- hysteresis - the kind already in it stays unless another does 15% more - from what `holder` carries (`need`: how many it must have).
local RELOAD_BETTER = 1.15
local function reload_ammo(holder, t, need)
  local cats = turret_categories(t)
  local ok, ap = pcall(function() return t.prototype.attack_parameters end)
  local enemies = threat.enemies(t.surface, t.force, t.position, 60)
  local vs = ok and ap and {force = t.force, ap = ap, enemies = enemies, turret = t.name} or nil
  local name, have = best_ammo(holder, cats, need, vs)
  local inv = t.get_inventory(defines.inventory.turret_ammo)
  local current = inv and inv[1] and inv[1].valid_for_read and inv[1].name or nil
  if vs and current and name and current ~= name and holder.get_item_count(current) >= (need or 1) then
    if threat.value_vs(vs.force, ap, name, enemies, t.name) < threat.value_vs(vs.force, ap, current, enemies, t.name) * RELOAD_BETTER then
      name, have = current, holder.get_item_count(current)
    end
  end
  return name, have, vs
end

local function upkeep(rec, e)
  local turrets = owned(rec, TURRET_TYPES)
  local arty = owned(rec, ARTILLERY_TYPES)
  local d = rec.defense or {}
  rec.defense = d
  if #turrets == 0 and #arty == 0 then d.short, d.low = nil, nil; return end
  local low = {}
  for _, t in ipairs(turrets) do
    local n = ammo_count(t)
    if n < AMMO_LOW then low[#low + 1] = {t = t, n = n, fill = AMMO_FILL} end
  end
  for _, t in ipairs(arty) do
    local n = ammo_count(t)
    if n < SHELL_LOW then low[#low + 1] = {t = t, n = n, fill = SHELL_FILL} end
  end
  d.low = #low > 0 or nil -- (engineer.care leaves the plates for magazines while this is set)
  if #low == 0 then d.short = nil; return end
  -- A turret that is under attack and nearly dry is topped up even in the middle of another job (as the evade reaction does): the job is
  -- set aside and goes on after. Not while it is fighting or clearing itself (those load their own).
  local job = rec.job
  if job and not (job.kind == "evade" or job.kind == "clear" or job.defense == "upkeep" or job.defense == "arm" or job.aside_upkeep) then
    for _, l in ipairs(low) do
      if l.n < AMMO_LOW / 2 and #hostile_near(l.t, 35) > 0 and game.tick >= (d.next_upkeep or 0) then
        local cats = turret_categories(l.t)
        local name, have = reload_ammo(e, l.t, 1)
        if name and have > 0 then
          local give = math.min(l.fill - l.n, have)
          local started = jobs.kinds.steps.start(rec, {steps = {{action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, tag = "ammo"}},
            tolerant = true, defense = "upkeep", describe = "reloading a turret under attack"})
          started.kind, started.aside_upkeep = "steps", job
          jobs.log(rec, "aside-for-reload", job)
          engineer.halt(rec)
          rec.job = started
          d.next_upkeep = game.tick + 300
          return
        end
      end
    end
    return
  end
  if rec.job or rec.starter or rec.held_order or rec.crafting or e.crafting_queue_size > 0 then return end
  if game.tick < (d.next_upkeep or 0) then return end
  -- Held ammo, then ammo in the engineer's own chests, then crafting.
  local steps, loaded_by, need_craft = {}, {}, {}
  local chests = {}
  for _, c in ipairs(owned(rec, {container = true})) do chests[#chests + 1] = c end
  local reserved = {}
  local function reserve(name, n) reserved[name] = (reserved[name] or 0) + n end
  local missing_kind
  for _, l in ipairs(low) do
    local cats = turret_categories(l.t)
    local name, have, vs = reload_ammo(e, l.t, 1)
    have = name and (have - (reserved[name] or 0)) or 0
    local give = math.min(l.fill - l.n, have)
    if give > 0 then
      reserve(name, give)
      steps[#steps + 1] = {action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, tag = "ammo", group = #steps + 1}
    else
      -- A chest of ours with some.
      local found
      for _, a in ipairs(ammo_names()) do
        if cats[a.category] then
          for _, c in ipairs(chests) do
            local n = c.get_item_count(a.name)
            local v = n > 0 and (vs and threat.value_vs(vs.force, vs.ap, a.name, vs.enemies, vs.turret) or ammo_rank(a.name))
            if n > 0 and (not found or v > found.v) then found = {name = a.name, chest = c, n = n, v = v} end
          end
        end
      end
      if found then
        local take = math.min(l.fill - l.n, found.n)
        steps[#steps + 1] = {action = "take", item = found.name, count = take, x = found.chest.position.x, y = found.chest.position.y, tag = "ammo", group = #steps + 1}
        steps[#steps + 1] = {action = "insert", item = found.name, count = take, x = l.t.position.x, y = l.t.position.y, tag = "ammo", group = #steps}
      else
        local make = craftable_ammo(e, cats)
        if make then need_craft[make] = (need_craft[make] or 0) + (l.fill - l.n)
        else
          local named = makeable_ammo(e.force, cats)
          missing_kind = missing_kind or (named and why_not(e, named) or ("nothing makes ammo for " .. l.t.name))
        end
      end
    end
  end
  if #steps > 0 then
    -- (Past 20 steps the rest waits for the next round.)
    while #steps > 20 do table.remove(steps) end
    jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "upkeep", describe = "loading ammo into " .. #low .. " turret(s)"})
    d.short = nil
    return
  end
  for make, n in pairs(need_craft) do
    if craft(rec, make, math.min(n, 20), true) > 0 then d.short = nil; return end
  end
  -- Nothing to load and nothing to make.
  d.short = {turrets_low = #low, why = missing_kind or "ammo for them can't be crafted from what I carry", since = (d.short and d.short.since) or game.tick}
  if game.tick - (d.short_told or -SHORT_TOLD) >= SHORT_TOLD then
    d.short_told = game.tick
    util.emit(rec.id, "defense_ammo_short", {turrets_low = #low, reason = d.short.why,
      note = "Bring or make ammo (firearm-magazine) and I load the turrets again by myself."})
  end
end

function M.tick()
  local keep = storage.keep_busy or {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    -- (Keep-busy on Nauvis already keeps its turrets loaded: autopilot's defend.)
    if e and e.valid and not (keep[id] and autopilot.route(rec) == "vanilla") then upkeep(rec, e) end
    if e and e.valid then repairs(rec, e) end
    if e and e.valid and M.kit then M.kit.tick(rec, e) end
  end
end
M.UPKEEP_TICKS = UPKEEP_TICKS

---------------------------------------------------------------------------
-- Artillery

local function artillery_of(e)
  local out = e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end

M.artillery_of = artillery_of

local function ranges(entity)
  local proto = entity.prototype
  local ok, ap = pcall(function() return proto.attack_parameters end)
  local base = ok and ap and ap.range or proto.turret_range or 0
  local modifier = entity.force.artillery_range_modifier or 0
  local auto = base * (1 + modifier)
  return auto, auto * (proto.manual_range_modifier or 1)
end

M.ranges = ranges -- (the eval's setup places a nest between the two)

local function flare_name()
  local names = {}
  for name in pairs(prototypes.get_entity_filtered{{filter = "type", type = "artillery-flare"}}) do names[#names + 1] = name end
  table.sort(names)
  return names[1]
end

-- Artillery that reaches `target` and has no shells: a steps job takes shells from the pack and the chests the owner gave (jobs.allowed_chests)
-- and puts them into each of those turrets, then fires (on_defense_finished). nil when there is nothing to load or no shells to be had.
local SHELLS_EACH = 10
local function load_artillery(rec, list, target, args)
  local e = rec.entity
  local want = {}
  for _, a in ipairs(list) do
    local _, manual = ranges(a)
    if util.distance(a.position, target) <= manual and ammo_count(a) == 0 then want[#want + 1] = a end
  end
  if #want == 0 then return nil end
  local chests = jobs.allowed_chests(rec)
  local function total(name)
    local n = e.get_item_count(name)
    for _, c in ipairs(chests) do n = n + c.get_item_count(name) end
    return n
  end
  local item = best_ammo({get_item_count = total}, proto_categories(want[1].prototype))
  if not item then return nil, "no artillery shells in the pack or in the chests you gave me" end
  local steps, need = {}, math.min(#want * SHELLS_EACH, total(item))
  local from_pack = math.min(e.get_item_count(item), need)
  local left = need - from_pack
  for _, c in ipairs(chests) do
    local n = math.min(c.get_item_count(item), left)
    if n > 0 then
      steps[#steps + 1] = {action = "take", item = item, count = n, x = c.position.x, y = c.position.y, tag = "shells", group = #steps + 1}
      left = left - n
    end
  end
  local each = math.max(math.floor(need / #want), 1)
  local given = 0
  for _, a in ipairs(want) do
    if given + each <= need then
      steps[#steps + 1] = {action = "insert", item = item, count = each, x = a.position.x, y = a.position.y, tag = "shells", group = #steps + 1}
      given = given + each
    end
  end
  if #steps == 0 then return nil end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "arty", describe = "loading " .. given .. " " .. item .. " into " .. #want .. " artillery turret(s)"})
  rec.job.then_fire = {x = target.x, y = target.y, count = args.count}
  return {loading = item, shells = given, into = #want}
end

function M.artillery(rec, args)
  local e = rec.entity
  local list = artillery_of(e)
  local mode = args.mode
  if mode ~= "auto" and mode ~= "manual" and mode ~= "fire" and mode ~= nil then util.fail("mode is auto, manual or fire") end
  local out = {artillery = #list}
  if #list == 0 then
    util.fail("There is no artillery on this surface (artillery turrets or wagons of your force). Place an artillery turret and load artillery shells (insert) first")
  end
  local shells, empty = 0, 0
  for _, a in ipairs(list) do
    local n = ammo_count(a)
    shells = shells + n
    if n == 0 then empty = empty + 1 end
  end
  out.shells = shells
  out.empty = empty > 0 and empty or nil
  local auto_range, manual_range = ranges(list[1])
  out.range = {auto = math.floor(auto_range), manual = math.floor(manual_range)}

  -- (manual with a target is both: switch, then fire there.)
  local fire_after = mode == "manual" and type(args.x) == "number" and type(args.y) == "number"
  if mode == "auto" or mode == "manual" then
    local changed = 0
    for _, a in ipairs(list) do
      local want = mode == "auto"
      if a.artillery_auto_targeting ~= want then a.artillery_auto_targeting = want; changed = changed + 1 end
    end
    out.mode = mode
    out.changed = changed
    out.note = mode == "auto" and "Artillery picks its own targets within the automatic range."
      or "Artillery only fires at targets I set (fire), within the longer manual range."
    if not fire_after then return out end
    mode = "fire"
  end

  if mode == "fire" then
    local x, y = args.x, args.y
    if type(x) ~= "number" or type(y) ~= "number" then util.fail("fire needs x and y: where the shells should land") end
    local target = {x = x, y = y}
    local flare = flare_name()
    if not flare then util.fail("This game has no artillery flare (the artillery targeting remote's target), so artillery can't be aimed by script") end
    -- Friendly fire: what the loaded guns would throw spreads as far as its prototype says (an unreadable one counts as 6 tiles) and
    -- a margin more; nothing of ours may stand inside, the engineer included.
    local widest = 0
    for _, a in ipairs(list) do
      local inv = ammo_inventory(a)
      for _, stack in ipairs(inv and inv.get_contents() or {}) do
        local info = threat.ammo(stack.name)
        widest = math.max(widest, next(info.damage) == nil and 6 or info.radius)
      end
    end
    local reach = widest + BLAST_MARGIN
    local own, own_d = own_near(e, target, reach)
    if util.distance(e.position, target) < reach and (not own_d or util.distance(e.position, target) < own_d) then
      own, own_d = nil, util.distance(e.position, target)
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from the engineer itself and the shells' blast reaches " ..
        math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN .. " margin)")
    end
    if own then
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from your " .. own.name .. " at " ..
        serpent.line(util.pos(own.position)) .. " and the shells' blast reaches " .. math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN ..
        " margin). Aim further from your own buildings")
    end
    local reaching, loaded_far = 0, nil
    for _, a in ipairs(list) do
      local _, manual = ranges(a)
      local d = util.distance(a.position, target)
      if d <= manual and ammo_count(a) > 0 then reaching = reaching + 1
      elseif ammo_count(a) > 0 then loaded_far = math.min(loaded_far or d, d) end
    end
    if reaching == 0 then
      -- (Shells first: from the pack, then the owner's chests; it fires when they are in.)
      local loading, why = load_artillery(rec, list, target, args)
      if loading then
        out.started = "loading the artillery first: " .. loading.shells .. " " .. loading.loading .. " into " .. loading.into .. " turret(s)"
        out.note = "It fires at " .. serpent.line(util.pos(target)) .. " once they are loaded; job_done says how many shells went in."
        return out
      end
      if why then util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. ": " .. why) end
      util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. " (manual range " .. math.floor(manual_range) .. " tiles" ..
        (loaded_far and (", the nearest loaded one is " .. math.floor(loaded_far) .. " away") or ", none has shells: insert artillery-shell into them") .. ")")
    end
    local count = math.floor(math.min(math.max(args.count or 1, 1), 10))
    local made = 0
    for _ = 1, count do
      local f = e.surface.create_entity{name = flare, position = target, force = e.force, movement = {0, 0}, height = 0,
        vertical_speed = 0, frame_speed = 1}
      if f then made = made + 1 end
    end
    local auto_guns = 0
    for _, a in ipairs(list) do if a.artillery_auto_targeting then auto_guns = auto_guns + 1 end end
    out.auto_targeting_guns = auto_guns
    out.mode_now = auto_guns == 0 and "manual" or (auto_guns == #list and "auto" or "mixed")
    out.fired_at = util.pos(target)
    out.flares = made
    out.in_range = reaching
    out.note = made > 0 and ("Targeting flare placed like the artillery remote does; the guns turn and fire if in range." ..
      (auto_guns > 0 and " The guns are still in automatic mode: call mode manual if you were asked to switch them." or ""))
      or "The game refused the flare."
    return out
  end

  -- No mode: the state.
  local auto, manual = 0, 0
  for _, a in ipairs(list) do if a.artillery_auto_targeting then auto = auto + 1 else manual = manual + 1 end end
  out.auto_targeting = auto
  out.manual_only = manual
  return out
end

---------------------------------------------------------------------------
-- The tool

function M.status(rec)
  local e = rec.entity
  local turrets = owned(rec, TURRET_TYPES)
  local loaded, low, total = 0, 0, 0
  for _, t in ipairs(turrets) do
    local n = ammo_count(t)
    total = total + n
    if n > 0 then loaded = loaded + 1 end
    if n < AMMO_LOW then low = low + 1 end
  end
  local d = rec.defense or {}
  local arty = artillery_of(e)
  local arty_auto = 0
  for _, a in ipairs(arty) do if a.artillery_auto_targeting then arty_auto = arty_auto + 1 end end
  return {
    weapons = weapons_text(e), worn = M.equipment(rec),
    nests = M.nests and M.nests(rec) or nil,
    turrets = {mine = #turrets, loaded = loaded, low = low, ammo_in_turrets = total},
    artillery = #arty > 0 and {count = #arty, auto_targeting = arty_auto, shells = (function() local n = 0 for _, a in ipairs(arty) do n = n + ammo_count(a) end return n end)()} or nil,
    last_attack = d.last and {position = d.last.position, seconds_ago = math.floor((game.tick - d.last.tick) / 60), what = d.last.what} or nil,
    under_attack = M.attack_state(rec),
    kit = M.kit and M.kit.summary(rec) or nil,
    repairs = (d.repairs and next(d.repairs)) and "buildings of yours are damaged and waiting for repair" or (d.last_repair and d.last_repair.ok and d.last_repair.result) or nil,
    ammo_shortage = d.short and {turrets_low = d.short.turrets_low, why = d.short.why} or nil,
    automation = "Turret ammo is carried by hand by me while idle; walls and turrets are hand-placed.",
  }
end

-- arm with everything in hand: the best armor, its grid, and a gun of each role with ammo (kit.lua's roles).
local function equip_all(rec, args)
  local result = M.arm(rec, args)
  local e = rec.entity
  M.kit.fill_guns(rec, e)
  local roles = {}
  for _, s in ipairs(M.kit.slot_roles(e)) do
    roles[#roles + 1] = {role = s.role, gun = s.gun, ammo = s.ammo and (s.ammo .. " x" .. s.count) or unloaded_text(e, s.gun)}
    if not s.ammo and s.area then
      result.note = result.note .. " " .. s.gun .. ": its ammo stays in the pack next to your buildings (the blast); it's loaded once away."
    end
  end
  result.equipped.weapons, result.equipped.roles = weapons_text(e), roles
  return result
end

-- The `arm` action: takes what the loadout lacks from the chests near the engineer and near the owner's recent pings (a job: it
-- walks there), equips, and puts back what it didn't use. With nothing to fetch it equips at once.
function M.arm_up(rec, args)
  local wants = not (rec.starter or rec.held_order) and M.kit.fetch_plan(rec, args.more) or {}
  local swap = not (rec.starter or rec.held_order) and M.kit.swap_steps(rec) or {}
  if #wants == 0 and #swap == 0 then
    local result = equip_all(rec, args)
    -- Nothing taken: said where it looked, when the owner pointed at places (a ping with no chest of theirs there is no source).
    local looked = {}
    local spots = marks.current(rec.id)
    for _, p in ipairs(marks.recalled(rec)) do spots[#spots + 1] = p end
    local chests = jobs.allowed_chests(rec)
    for _, c in ipairs(chests) do looked[#looked + 1] = c.name .. " at " .. serpent.line(util.pos(c.position)) .. ": nothing the loadout needs" end
    if #chests == 0 then
      for _, p in ipairs(spots) do looked[#looked + 1] = "(" .. util.pos(p).x .. ", " .. util.pos(p).y .. "): no chest of yours within 8 tiles" end
    end
    if #looked > 0 then result.chests_looked_at = looked end
    return result
  end
  local main = rec.entity.get_main_inventory()
  local steps, before, listed = {}, {}, {}
  -- (The building items go into their chest first, so the pack has room for the kit.)
  if #swap > 0 then
    rec.defense = rec.defense or {}
    local items = {}
    for _, st in ipairs(swap) do steps[#steps + 1] = st; items[st.item] = st.count end
    rec.defense.swapped = {items = items, tick = game.tick}
  end
  for _, w in ipairs(wants) do
    steps[#steps + 1] = {action = "take", item = w.item, count = w.count, x = w.x, y = w.y, tag = "arm", expect_unit = w.unit}
    before[w.item] = main.get_item_count(w.item)
    listed[#listed + 1] = w.item .. " x" .. w.count
  end
  steps[#steps + 1] = {action = "equip", tag = "arm", args = {x = args.x, y = args.y}, wants = wants, before = before}
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "arm", describe = "arming myself from my chests"})
  started.fetching = listed
  -- Which chests it draws from (the whole group at a ping or of the kit chest counts), by where it walks.
  local used, seen = {}, {}
  for _, w in ipairs(wants) do
    local key = w.x .. "," .. w.y
    if not seen[key] then seen[key] = true; used[#used + 1] = "(" .. w.x .. ", " .. w.y .. ")" end
  end
  started.from_chests = #used > 0 and used or nil
  started.fetched_for_the_job = wants.sized
  started.note = "I'm taking these from your chests and equipping them myself; job_done says what's equipped. Don't move items by hand."
  local remembered = M.kit.remember_kit_chest(rec, wants)
  if remembered then started.kit_chest = remembered end
  started.put_away = #swap > 0 and #swap .. " kinds of building items into the build chest" or nil
  return started
end

jobs.kinds.equip = {
  start = function(_, step) return {step = step, describe = "equipping"} end,
  tick = function(rec, sub)
    local step, job = sub.step, rec.job
    local report = equip_all(rec, step.args)
    job.arm_report = report
    -- Fetched guns, armor and equipment that ended up unused go back to the chest they came from.
    local main = rec.entity.get_main_inventory()
    local back = {}
    for _, w in ipairs(step.wants) do
      local proto = prototypes.item[w.item]
      if proto.place_as_equipment_result or proto.type == "gun" or proto.type == "armor" then
        local extra = math.min(w.count, main.get_item_count(w.item) - (step.before[w.item] or 0))
        if extra > 0 then
          job.steps[#job.steps + 1] = {action = "insert", item = w.item, count = extra, x = w.x, y = w.y, tag = "return"}
          step.before[w.item] = (step.before[w.item] or 0) + extra
          back[#back + 1] = w.item .. " x" .. extra
        end
      end
    end
    -- Guns taken out of the slots for better ones: into the kit chest when there is one remembered, else they stay in the pack.
    local displaced = rec.defense and rec.defense.displaced
    local kit_chest = M.kit.kit_chest(rec)
    if displaced and kit_chest then
      for name, n in pairs(displaced) do
        local have = math.min(n, main.get_item_count(name))
        if have > 0 then
          job.steps[#job.steps + 1] = {action = "insert", item = name, count = have, x = kit_chest.position.x, y = kit_chest.position.y, tag = "return"}
          back[#back + 1] = name .. " x" .. have
        end
      end
    end
    if rec.defense then rec.defense.displaced = nil end
    report.returned_unused = #back > 0 and back or nil
    return {equipped = true}
  end,
}

-- The `defense` tool: status, arm and artillery (answers at once, unless arm has to fetch). `fortify` below is the job.
function M.run(rec, args)
  local action = args.action or "status"
  rec.defense = rec.defense or {}
  if rec.defense.kit_on == nil then rec.defense.kit_on = true end
  if action == "status" then return M.status(rec) end
  if action == "arm" then return M.arm_up(rec, args) end
  if action == "artillery" then return M.artillery(rec, args) end
  if action == "stow" then return M.kit.stow(rec, args) end
  util.fail("action is status, arm, stow or artillery (fortify is its own tool)")
end

-- The `fortify` tool (a job): a ring of turrets and walls round x, y; `urgent` arms first and keeps it small and quick (the
-- reaction to an attack). With no x, y: where the base was last attacked, else where the engineer stands.
function M.fortify_tool(rec, args)
  rec.defense = rec.defense or {}
  if rec.defense.kit_on == nil then rec.defense.kit_on = true end
  local x, y = args.x, args.y
  if x == nil and y == nil then
    local d = rec.defense
    local at = (d and d.last and d.last.position) or rec.entity.position
    x, y = at.x, at.y
  end
  if type(x) ~= "number" or type(y) ~= "number" then util.fail("x and y must be numbers: the center to protect") end
  local copy = {}
  for k, v in pairs(args) do copy[k] = v end
  copy.x, copy.y = x, y
  if args.urgent then
    copy.default_radius, copy.walls = 6, args.walls == true
    local armed = M.arm(rec)
    local result = M.fortify(rec, copy)
    result.armed = armed.equipped
    result.arm_missing = armed.missing
    result.arm_note = armed.note ~= "" and armed.note or nil
    return result
  end
  return M.fortify(rec, copy)
end

-- What kit.lua (the standing kit) reuses from here.
M.h = {grid_why = grid_why, remote_for = remote_for, refuel = refuel, fuel_for = fuel_for, drop_turrets = drop_turrets, step_toward = step_toward, burning = burning, hazards = hazards, hazards_at = hazards_at, best_ammo = best_ammo, own_near = own_near, choose_ammo = choose_ammo, keep_loaded = keep_loaded, items_of_type = items_of_type, categories_of = categories_of, ammo_names = ammo_names,
  ammo_rank = ammo_rank, craft = craft, can_craft = can_craft, why_not = why_not, surplus_ok = surplus_ok, owned = owned,
  ammo_count = ammo_count, reload_ammo = reload_ammo, item_for = item_for, grid_fill = grid_fill, grid_report = grid_report, robots_in = robots_in, weapons_text = weapons_text,
  makeable_ammo = makeable_ammo, craftable_ammo = craftable_ammo,
  armor_value = armor_value, plan_grid = plan_grid, pool_add = pool_add, quality_name = quality_name, KINDS = KINDS, BLAST_MARGIN = BLAST_MARGIN, TURRET_TYPES = TURRET_TYPES, AMMO_START = AMMO_START}

return M
