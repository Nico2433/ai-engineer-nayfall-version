-- Defense helpers: ammo and gun prototype knowledge (ranks, categories, best ammo), owned buildings, hand-crafting.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local triggers = require("scripts.job.triggers")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")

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

return {AMMO_FILL = AMMO_FILL, AMMO_LOW = AMMO_LOW, AMMO_START = AMMO_START, ARTILLERY_TYPES = ARTILLERY_TYPES, ATTACK_TOLD = ATTACK_TOLD, RADIUS_MAX = RADIUS_MAX, RING_SLACK = RING_SLACK, SHELL_FILL = SHELL_FILL, SHELL_LOW = SHELL_LOW, SHORT_TOLD = SHORT_TOLD, SPACE_FOR_SPLASH = SPACE_FOR_SPLASH, TURRET_MAX = TURRET_MAX, TURRET_TYPES = TURRET_TYPES, UPKEEP_TICKS = UPKEEP_TICKS, WALL_GAP = WALL_GAP, WALL_MAX = WALL_MAX, ammo_count = ammo_count, ammo_for = ammo_for, ammo_inventory = ammo_inventory, ammo_names = ammo_names, ammo_rank = ammo_rank, best_ammo = best_ammo, can_craft = can_craft, categories_of = categories_of, craft = craft, craftable_ammo = craftable_ammo, gun_rank = gun_rank, items_of_type = items_of_type, makeable_ammo = makeable_ammo, owned = owned, proto_categories = proto_categories, surplus_ok = surplus_ok, turret_categories = turret_categories, why_not = why_not}
