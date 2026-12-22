-- Defense helpers: the ammo/turret numbers and timings, owned buildings, hand-crafting (the choices themselves are arms.lua's).
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local triggers = require("scripts.job.triggers")
local crafts = require("scripts.job.crafts")
local threat = require("scripts.combat.threat")
local arms = require("scripts.combat.arms")
local gunproto = require("scripts.core.gun_proto")

-- Gun turrets: below AMMO_LOW magazines the upkeep tops them up to AMMO_FILL; a new turret gets AMMO_START at once.
local AMMO_LOW, AMMO_FILL, AMMO_START = 10, 25, 10
-- Artillery: shells are one to a stack, so a handful.
local SHELL_LOW, SHELL_FILL = 1, 5
local UPKEEP_TICKS = 150 -- (not 120: the respawn check runs on that period; events_ticks gives each period its own slot)
local ATTACK_TOLD = 30 * 60      -- at most one base_attacked event per engineer in this long
local SHORT_TOLD = 5 * 60 * 60   -- and one ammo-short event
local WALL_MAX, RADIUS_MAX = 400, 40 -- (a wall that closes a ring of radius 40 is about 270 tiles)
-- Widening the ring against splash was measured to lose turrets (see M.fortify): off, the splash is only reported.
local SPACE_FOR_SPLASH = false
local RING_SLACK = 1.5           -- a turret stands within this many tiles of the asked radius, never further
local WALL_GAP = 3               -- tiles from the turrets out to the wall that closes them
local TURRET_TYPES = {["ammo-turret"] = true}
local ARTILLERY_TYPES = {["artillery-turret"] = true, ["artillery-wagon"] = true}

---------------------------------------------------------------------------
-- Prototype knowledge and ammo choices are combat/arms.lua's (the one owner); these are its names for the defense parts.
local ammo_names, items_of_type, categories_of = arms.ammo_list, arms.items_of_type, arms.categories
local proto_categories, turret_categories, ammo_rank, gun_rank = arms.proto_categories, arms.turret_categories, arms.rank, arms.gun_rank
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
-- `wave`: how many more enemies are expected than stand near now (the last attack's attackers over the ones seen): each of them takes
-- what the average one near takes (or a medium biter's worth of health when none is near).
local function ammo_for(e, ammo, turret_entity, center, n, wave)
  local item = prototypes.item[ammo]
  local floor_, cap = AMMO_START, math.max(math.floor(item.stack_size / 2), AMMO_START)
  local ap = gunproto.attack(prototypes.entity[turret_entity])
  local mult = threat.shot_stats(e.force, ap, ammo, turret_entity).mult
  local info, size = threat.ammo(ammo), math.max(item.magazine_size or 1, 1)
  local needed, count = 0, 0
  for _, u in ipairs(enemies.near(e.surface, e.force, center, 50, enemies.ROAMING_TYPES)) do
    count = count + 1
    local per_mag = threat.per_shot(info, threat.resistances(u.prototype), mult) * size
    needed = needed + u.prototype.get_max_health() / math.max(per_mag, 0.1)
  end
  if wave and wave > count then
    local avg = count > 0 and (needed / count) or (75 / math.max(threat.per_shot(info, {}, mult) * size, 0.1))
    needed = needed + (wave - count) * avg
  end
  local each = math.ceil(needed * 1.5 / math.max(n, 1))
  return math.min(math.max(each, floor_), cap), count
end
-- rec.built by entity type, so asking for its turrets doesn't walk every drill and pole it ever built (asked several times a
-- second in a fight; measured with 2000 buildings: 0.55 ms a walk, 0.15 ms from this, 4.7 ms the engine's own search of the
-- surface by type). Made again when something was built (build_site.lua and the adoption of old saves clear it) or when
-- rec.built holds another number of entries; what stopped being valid is skipped as it is read.
local function typed(rec)
  local built = rec.built or {}
  local n = table_size(built)
  local index = rec.built_index
  if not index or index.n ~= n then
    index = {n = n, types = {}}
    for unit, entity in pairs(built) do
      if entity.valid then
        local t = entity.type
        index.types[t] = index.types[t] or {}
        index.types[t][unit] = entity
      end
    end
    rec.built_index = index
  end
  return index.types
end
-- The engineer's own buildings of some types on its surface, by unit number.
local function owned(rec, types)
  local out, index = {}, typed(rec)
  for t in pairs(types) do
    for _, entity in pairs(index[t] or {}) do
      if entity.valid and entity.surface == rec.entity.surface then out[#out + 1] = entity end
    end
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
-- Queues hand-crafting like the craft tool does. `quiet`: its end doesn't wake the AI. `by`: upkeep (default) or kit.
local function craft(rec, name, count, quiet, by)
  local e = rec.entity
  local n = math.min(count, e.get_craftable_count(name))
  if n <= 0 then return 0 end
  triggers.update(rec)
  local started = crafts.start(rec, name, n, by or "upkeep")
  triggers.update(rec)
  if started > 0 then rec.crafting, rec.crafting_quiet = true, quiet or nil end
  return started
end

---------------------------------------------------------------------------
-- Equipment grids (armor and vehicles)

return {AMMO_FILL = AMMO_FILL, AMMO_LOW = AMMO_LOW, AMMO_START = AMMO_START, ARTILLERY_TYPES = ARTILLERY_TYPES, ATTACK_TOLD = ATTACK_TOLD, RADIUS_MAX = RADIUS_MAX, RING_SLACK = RING_SLACK, SHELL_FILL = SHELL_FILL, SHELL_LOW = SHELL_LOW, SHORT_TOLD = SHORT_TOLD, SPACE_FOR_SPLASH = SPACE_FOR_SPLASH, TURRET_TYPES = TURRET_TYPES, UPKEEP_TICKS = UPKEEP_TICKS, WALL_GAP = WALL_GAP, WALL_MAX = WALL_MAX, ammo_count = ammo_count, ammo_for = ammo_for, ammo_inventory = ammo_inventory, ammo_names = ammo_names, ammo_rank = ammo_rank, can_craft = can_craft, categories_of = categories_of, craft = craft, gun_rank = gun_rank, items_of_type = items_of_type, owned = owned, proto_categories = proto_categories, surplus_ok = surplus_ok, turret_categories = turret_categories, why_not = why_not}
