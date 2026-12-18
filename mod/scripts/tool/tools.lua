-- Tools the helper app (and so the AI) can call for one owner's engineer. Their schemas are in
-- catalog.lua; the app validates argument types against them, and handlers still fail cleanly on bad values.
local catalog = require("scripts.net.catalog")
local tasks = require("scripts.job.tasks")
local util = require("scripts.core.util")
local danger = require("scripts.combat.danger")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local jobs = require("scripts.job.jobs")
local triggers = require("scripts.job.triggers")
local autopilot = require("scripts.auto.autopilot")
local power = require("scripts.knowledge.power")
local plan = require("scripts.knowledge.plan")
local goals = require("scripts.production.goals")
local outpost = require("scripts.production.outpost")
local imports = require("scripts.knowledge.imports")
local pollution = require("scripts.auto.pollution")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local salvage = require("scripts.production.salvage")
local site = require("scripts.production.site")
local marks = require("scripts.crew.marks")
local base_supply = require("scripts.production.base_supply")
local defense = require("scripts.combat.defense")
local clear = require("scripts.combat.clear")
local capsule = require("scripts.combat.capsule")
local vehicle = require("scripts.combat.vehicle")
local kit = require("scripts.combat.kit")
local memory = require("scripts.crew.memory")
local stash = require("scripts.auto.stash")
local M = {}
local tools = {}

local function number_arg(args, key)
  local value = args[key]
  if type(value) ~= "number" or value ~= value then util.fail(key .. " must be a number") end
  return value
end

---------------------------------------------------------------------------
-- Looking around

local nearest_water, shore_next_to, power_spot = power.nearest_water, power.shore_next_to, power.spot

local function machine_details(entity)
  local d = {name = entity.name, position = util.pos(entity.position), status = util.status_name(entity.status)}
  -- (Where machines freeze: what heats here and the nearest heat.)
  if d.status == "frozen" then d.hint = site.frozen_hint(entity.surface, entity.position) end
  if entity.type == "assembling-machine" or entity.type == "furnace" then
    local recipe = entity.get_recipe()
    d.recipe = recipe and recipe.name
    -- Small models wait for a furnace to smelt the ore in their own inventory.
    local input = entity.get_inventory(defines.inventory.crafter_input)
    if input and input.is_empty() and not entity.is_crafting() then
      d.input = entity.type == "furnace"
        and "empty: it smelts only what's inserted into it (insert ore; your inventory isn't shared with it)"
        or "empty: insert its ingredients into it (your inventory isn't shared with it)"
    end
  end
  local fuel = entity.get_fuel_inventory()
  if fuel then d.fuel = util.contents(fuel) end
  if entity.type == "mining-drill" then
    local target = util.drill_target(entity)
    d.feeds = target and (target.name .. " at " .. serpent.line(util.pos(target.position))) or "nothing (drops on the ground)"
    d.outlet = jobs.drill_outlet_state(entity, target)
  end
  if entity.type == "container" or entity.type == "logistic-container" then
    d.contents = util.contents(entity.get_inventory(defines.inventory.chest))
  elseif entity.type == "lab" then
    d.science = util.contents(entity.get_inventory(defines.inventory.lab_input))
  elseif entity.type ~= "mining-drill" then -- a burner drill's "output" is its fuel again
    local output = entity.get_output_inventory()
    if output then d.output = util.contents(output) end
  end
  return d
end

local OUTPUT_TYPES = {"furnace", "assembling-machine"}

-- Finished items waiting in machines' outputs near the engineer, by item: {item = {count, at = {positions}}}.
-- Small models smelt more plates while 100 sit in a furnace, so observe and craft point these out.
local function waiting_output(e, radius)
  local found = {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius, force = e.force, type = OUTPUT_TYPES}) do
    local output = entity.get_output_inventory()
    for _, stack in ipairs(output and util.contents(output) or {}) do
      local f = found[stack.name] or {count = 0, at = {}}
      f.count = f.count + stack.count
      if #f.at < 5 then f.at[#f.at + 1] = util.pos(entity.position) end
      found[stack.name] = f
    end
  end
  return found
end

-- Enemy-force entities that are a threat. Others on that force aren't: fire (the crash site's flames)
-- and projectiles are enemy-force too.
local ENEMY_KINDS = {["unit"] = "biters", ["spider-unit"] = "biters", ["segmented-unit"] = "biters",
  ["unit-spawner"] = "nests", ["turret"] = "worms"}

-- Guns with their loaded ammo ("pistol with 10 firearm-magazine"), or nil when unarmed.
local function weapons(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  if not (guns and ammo) then return nil end
  local out = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local a = ammo[i]
      out[#out + 1] = guns[i].name .. (a.valid_for_read and (" with " .. a.count .. " " .. a.name) or " (no ammo)")
    end
  end
  return #out > 0 and out or nil
end

-- Machines observe lists even when they're beyond its radius (the nearest 15).
local FURTHER_RADIUS = 256
local FURTHER_TYPES = {"mining-drill", "furnace", "assembling-machine", "lab", "boiler", "generator", "offshore-pump", "container",
  "inserter", "transport-belt", "electric-pole"}

-- Observe's ghosts of the engineer's force (planned buildings and tiles), compact: how many, by name with the
-- nearest of each (8 names at most), for how many the held items are enough (items_ready_for) and the items short
-- for the rest. Ghosts in goals' reserved areas take no items: they're counted by reservation under `reserved`
-- (5 at most). (A ghost too cold or in a tower's area still counts, build_ghosts finds those out.)
-- Ghosts placed by players who can't use this engineer are only counted.
local function ghost_summary(rec, found)
  if #found == 0 then return nil end
  local e = rec.entity
  local by, others, need, allowed = {}, 0, {}, {}
  local blocked, groups = {}, {}
  for _, g in ipairs(found) do
    -- (util.may_talk once per player: a blueprint's ghosts mostly share one.)
    local user = g.last_user
    local ok = user == nil
    if user then
      if allowed[user.index] == nil then allowed[user.index] = util.may_use(rec, user) end
      ok = allowed[user.index]
    end
    if ok then
      local k = by[g.ghost_name]
      if not k then
        k = {name = g.ghost_name, count = 0}
        by[g.ghost_name] = k
      end
      k.count = k.count + 1
      local d = util.distance(e.position, g.position)
      if not k.d or d < k.d then k.d, k.nearest = d, util.pos(g.position) end
      local item, n = jobs.ghost_item(g)
      local reserved = jobs.ghost_reserved(rec, g)
      if reserved then
        local b = blocked[reserved.key]
        if not b then
          b = {count = 0, goal = reserved.goal, engineer = reserved.engineer, item = reserved.item, area = reserved.area, key = reserved.key}
          blocked[reserved.key], groups[#groups + 1] = b, b
        elseif b.area then
          -- (A goal with several boxes: the region round those the ghosts are in.)
          local a, r = b.area, reserved.area
          a.x0, a.y0 = math.min(a.x0, r.x0), math.min(a.y0, r.y0)
          a.x1, a.y1 = math.max(a.x1, r.x1), math.max(a.y1, r.y1)
        end
        b.count = b.count + 1
      elseif item then
        local key = item .. "\0" .. g.quality.name
        need[key] = need[key] or {item = item, quality = g.quality.name, per = n, ghosts = 0}
        need[key].ghosts = need[key].ghosts + 1
      end
    else
      others = others + 1
    end
  end
  local kinds = {}
  for _, k in pairs(by) do kinds[#kinds + 1] = k end
  table.sort(kinds, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.name < b.name
  end)
  local total, out = 0, {}
  for i, k in ipairs(kinds) do
    total = total + k.count
    if i <= 8 then out[#out + 1] = {name = k.name, count = k.count, nearest = k.nearest} end
  end
  local now, missing = 0, {}
  for _, n in pairs(need) do
    local have = e.get_item_count({name = n.item, quality = n.quality})
    local can = math.min(n.ghosts, math.floor(have / n.per))
    now = now + can
    if can < n.ghosts then
      missing[#missing + 1] = {item = n.item, quality = n.quality ~= "normal" and n.quality or nil, short = (n.ghosts - can) * n.per}
    end
  end
  table.sort(missing, function(a, b)
    if a.item ~= b.item then return a.item < b.item end
    return (a.quality or "normal") < (b.quality or "normal")
  end)
  table.sort(groups, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.key < b.key
  end)
  local held_back, shown = 0, {}
  for i, b in ipairs(groups) do
    held_back = held_back + b.count
    b.key = nil
    if i <= 5 then shown[i] = b end
  end
  return {count = total, kinds = #out > 0 and out or nil, more_kinds = #kinds > 8 and (#kinds - 8) or nil,
    items_ready_for = now, missing_items = #missing > 0 and missing or nil,
    reserved_count = held_back > 0 and held_back or nil, reserved = #shown > 0 and shown or nil,
    not_yours = others > 0 and others or nil, hint = total > held_back and "build_ghosts builds them" or nil}
end

tools.observe = function(rec, args)
  local e = rec.entity
  local radius = math.min(math.max(args.radius or 24, 8), 64)
  local result = {
    engineer = {position = util.pos(e.position), health = math.floor(e.health), surface = e.surface.name,
      weapons = weapons(e), equipment = defense.equipment(rec), under_attack = defense.attack_state(rec), kit = kit.line(rec),
      driving = e.vehicle and e.vehicle.valid and e.vehicle.name or nil,
      inventory = util.contents(e.get_main_inventory()), free_slots = e.get_main_inventory().count_empty_stacks(),
      job = jobs.describe(rec),
      crafting_queue = e.crafting_queue_size > 0 and e.crafting_queue_size or nil,
      build_order = autopilot.describe(rec.id, rec), goals = goals.summary(rec.id)},
    radius = radius,
  }
  local owner = rec.owner > 0 and game.get_player(rec.owner) or nil
  if owner and owner.connected then
    local at = owner.character and owner.character.position or owner.position
    result.you = {position = util.pos(at), distance = math.floor(util.distance(at, e.position))}
  end
  -- Machines with something to report are listed in detail; belts, poles, pipes and other plain
  -- structures only as counts (observe results are resent with every later request, so size matters).
  local resources, nature, machines, structures, enemies, neutral, ghosts = {}, {}, {}, {}, {}, {}, {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius}) do
    local t = entity.type
    if t == "resource" then
      local r = resources[entity.name] or {name = entity.name, tiles = 0, amount = 0}
      r.tiles, r.amount = r.tiles + 1, r.amount + entity.amount
      local d = util.distance(e.position, entity.position)
      if not r.nearest_d or d < r.nearest_d then r.nearest, r.nearest_d = util.pos(entity.position), d end
      resources[entity.name] = r
    elseif t == "tree" or t == "simple-entity" then
      local key = t == "tree" and "trees" or entity.name
      local n = nature[key] or {name = key, count = 0}
      n.count = n.count + 1
      local d = util.distance(e.position, entity.position)
      if not n.nearest_d or d < n.nearest_d then n.nearest, n.nearest_d = util.pos(entity.position), d end
      nature[key] = n
    elseif t == "plant" then
      -- Plants by name (Obsidiax's rock plants, Gleba's fruit): how many are harvestable now (nearest: the
      -- nearest of those), how many still growing and when the first of those is ready (mined before that, a
      -- plant gives nothing and is gone). A local model kept waiting on an old estimate beside 25 grown ones,
      -- so ready ones are said outright and the wait is the headline only when none are.
      local n = nature[entity.name] or {name = entity.name, count = 0, harvestable = 0}
      n.count = n.count + 1
      local d = util.distance(e.position, entity.position)
      if sources.growing(entity) then
        n.growing = (n.growing or 0) + 1
        local s = math.ceil((entity.tick_grown - game.tick) / 60)
        if not n.ready_in_s or s < n.ready_in_s then n.ready_in_s = s end
        if not n.grow_d or d < n.grow_d then n.grow_at, n.grow_d = util.pos(entity.position), d end
      else
        n.harvestable = n.harvestable + 1
        if not n.nearest_d or d < n.nearest_d then n.nearest, n.nearest_d = util.pos(entity.position), d end
      end
      nature[entity.name] = n
    elseif t == "entity-ghost" or t == "tile-ghost" then
      if entity.force == e.force then ghosts[#ghosts + 1] = entity end
    elseif entity.force.name == "neutral" and (t == "container" or t == "logistic-container") then
      -- The map's own chests (Obsidiax's failed engineer, Nauvis's crash site), never another player's: take works on them.
      local inv = entity.get_inventory(defines.inventory.chest)
      if inv and not inv.is_empty() then
        neutral[#neutral + 1] = {name = entity.name, position = util.pos(entity.position), contents = util.contents(inv),
          hint = "take items from it", d = util.distance(e.position, entity.position)}
      end
    elseif entity.force == e.force and t ~= "character" and t ~= "character-corpse" and not entity.prototype.hidden then
      -- (Hidden ones are a mod's helpers, not buildings: Obsidiax's heaters under buildings by lava.)
      local d = machine_details(entity)
      if d.recipe or d.fuel or d.output or d.contents or d.science or (d.status and d.status ~= "working") then
        d.distance = util.distance(e.position, entity.position)
        machines[#machines + 1] = d
      else
        local s = structures[entity.name] or {name = entity.name, count = 0}
        s.count = s.count + 1
        local dist = util.distance(e.position, entity.position)
        if not s.nearest_d or dist < s.nearest_d then s.nearest, s.nearest_d = d.position, dist end
        structures[entity.name] = s
      end
    elseif entity.force.name == "enemy" and ENEMY_KINDS[t] then
      local kind = ENEMY_KINDS[t]
      enemies[kind] = (enemies[kind] or 0) + 1
      local d = util.distance(e.position, entity.position)
      if not enemies.distance or d < enemies.distance then enemies.nearest, enemies.distance = util.pos(entity.position), d end
    end
  end
  local function list(map)
    local out = {}
    for _, v in pairs(map) do v.nearest_d = nil; out[#out + 1] = v end
    table.sort(out, function(a, b) return a.name < b.name end)
    return #out > 0 and out or nil
  end
  for _, n in pairs(nature) do
    if n.harvestable == 0 then
      n.nearest, n.wait = n.grow_at, "none harvestable yet: the first is ready in " .. n.ready_in_s .. " s"
    end
    n.grow_at, n.grow_d = nil, nil
  end
  result.resources, result.nature, result.structures = list(resources), list(nature), list(structures)
  result.ghosts = ghost_summary(rec, ghosts)
  if #neutral > 0 then
    table.sort(neutral, function(a, b) return a.d < b.d end)
    local out = {}
    for i = 1, math.min(#neutral, 5) do neutral[i].d = nil; out[i] = neutral[i] end
    result.neutral_containers = out
  end
  table.sort(machines, function(a, b) return a.distance < b.distance end)
  local buildings = {}
  for i = 1, math.min(#machines, 30) do machines[i].distance = nil; buildings[i] = machines[i] end
  result.buildings = #buildings > 0 and buildings or nil
  if #machines > 30 then result.more_buildings = #machines - 30 end
  local ready = {}
  -- From every machine within reach of a short walk, not just the ones in view: the AI forgets the rest.
  for item, f in pairs(waiting_output(e, FURTHER_RADIUS)) do ready[#ready + 1] = {item = item, count = f.count, take_from = f.at} end
  table.sort(ready, function(a, b) return a.count > b.count end)
  result.ready_to_take = #ready > 0 and ready or nil
  -- What the force's production holds past its floors within 64 tiles, apart from what's carried (with
  -- base_supply's map setting on; left out while the base is still being looked through).
  if base_supply.on() then
    local surplus = base_supply.surplus(rec, 8)
    -- (nil: the view is being made after a move: said, not left out as if there were none.)
    result.base_surplus = surplus == nil and "still being looked through: ask again in a moment" or (#surplus > 0 and surplus or nil)
  end
  -- Machines out of sight, so the AI remembers what's already built instead of building it again: every
  -- kind, counted, with the nearest one (a list of the nearest few left a far power plant out).
  local kinds = {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = FURTHER_RADIUS,
      force = e.force, type = FURTHER_TYPES}) do
    local d = util.distance(e.position, entity.position)
    if d > radius and not entity.name:find("^crash%-site") then
      local k = kinds[entity.name]
      if not k then
        k = {name = entity.name, count = 0}
        kinds[entity.name] = k
      end
      k.count = k.count + 1
      if not k.distance or d < k.distance then
        k.distance, k.nearest, k.status = d, util.pos(entity.position), util.status_name(entity.status)
      end
    end
  end
  local further = {}
  for _, k in pairs(kinds) do
    k.distance = math.floor(k.distance)
    further[#further + 1] = k
  end
  table.sort(further, function(a, b) return a.distance < b.distance end)
  result.buildings_further_away = #further > 0 and further or nil
  -- The nearest enemy's distance from the engineer, so the AI doesn't have to work it out.
  if enemies.distance then
    enemies.distance = math.floor(enemies.distance)
    enemies.threat = util.threat(enemies.distance)
    result.enemies = enemies
  end
  -- Water-like tiles by what they hold (lava isn't water): fluids.water.nearest, fluids.lava.nearest, ...
  local fluids
  for label, t in pairs(power.nearest_fluids(e.surface, e.position, radius)) do
    fluids = fluids or {}
    fluids[label] = {nearest = util.pos(t.position), distance = math.floor(t.d)}
  end
  result.fluids = fluids
  -- How close the pollution cloud is to enemy nests (nests that soak it up send attacks).
  result.pollution = pollution.summary(rec, (rec.auto and rec.auto.home) or e.position)
  return result
end

-- For an item this surface can't give but another planet does: "X can't be made on P; ask your owner to bring
-- it (found on ...)", else nil (imports.away_text around home). Only on failure paths: the checker isn't cheap.
local function off_world(rec, item, chk, count)
  local e = rec.entity
  return imports.away_text(e.force, e.surface, (rec.auto and rec.auto.home) or e.position, item, chk, count)
end

local plant_note -- (below, with unlocked_by)

tools.find = function(rec, args)
  local e = rec.entity
  -- Water, or another fluid that some tile holds (lava): only tiles holding that fluid. Anything else
  -- (crude-oil, lithium-brine: resource entities) is searched for as entities below.
  if args.name == "water" or #power.tiles_of(args.name) > 0 then
    local water, d = nearest_water(e.surface, e.position, 512, args.name)
    if not water then util.fail("No " .. args.name .. " tiles found within 512 tiles") end
    local shore = shore_next_to(e.surface, water, e.position)
    local result = args.name == "water" and power_spot(e.surface, e.force, water, e.position) or {}
    result.name, result.position, result.distance = args.name, util.pos(water), math.floor(d)
    result.shore = shore and util.pos(shore)
    return {found = {result}}
  end
  -- Each kind of source is searched separately, so a stone patch isn't hidden behind nearer rocks.
  local kinds = {}
  local resolved, all = pcall(jobs.resolve, args.name)
  if not resolved then
    -- (Nothing drops it by hand: an import says who can bring it.)
    local away = off_world(rec, args.name)
    if away then util.fail(away) end
    error(all, 0)
  end
  for _, name in ipairs(all) do
    local t = prototypes.entity[name].type
    kinds[t] = kinds[t] or {}
    table.insert(kinds[t], name)
  end
  local found = {}
  -- (Once per call: the farming path for an item living things give, from reach's tables.)
  local note = plant_note(rec, args.name)
  for _, names in pairs(kinds) do
    local skip = {}
    for _ = 1, math.min(args.limit or 3, 10) do
      local entity, d = jobs.nearest(e.surface, names, e.position, skip, 512)
      if not entity then break end
      skip[entity.position.x .. "," .. entity.position.y] = true
      -- (jobs.nearest skips growing plants: a plant found is grown, said outright.)
      found[#found + 1] = {name = entity.name, position = util.pos(entity.position), distance = math.floor(d),
        threat = entity.force.name == "enemy" and util.threat(d) or nil,
        harvestable = entity.type == "plant" or nil,
        -- (A plant isn't an ore patch: harvested by mine, or farmed; never drilled.)
        kind = (entity.type == "plant" or entity.type == "tree")
          and (entity.type .. " (living: harvest by mine" .. (note and ", or farm it" or "") .. "; a mining drill can't mine it)") or nil}
    end
  end
  if #found == 0 then
    -- Only plants still growing (jobs.nearest skips them): say when they're ready, as mine does.
    local soon, plant = sources.grown_in(e.surface, all, (rec.auto and rec.auto.home) or e.position)
    if soon then
      util.fail(plant .. " near home, ready in " .. math.ceil(soon / 60) .. " s; use remind_me and come back")
    end
    -- An item this planet never gives (Lignumis's iron ore): who can bring it, not "none found".
    local away = off_world(rec, args.name)
    if away then util.fail(away) end
    util.fail("No " .. args.name .. " found within 512 tiles of explored land; explore further to look again")
  end
  table.sort(found, function(a, b) return a.distance < b.distance end)
  return {found = found, note = note}
end

-- The category of a recipe's machine (plan.recipe_machine's pick among its categories), for messages.
-- `ctx` is a plan context made on first use (it indexes every recipe).
-- Pings from players it listens to and the force's map tags near the engineer (marks.lua).
tools.marks = function(rec) return marks.list(rec) end

-- The engineer's memory (memory.lua). The app refuses what only the owner may set.
tools.memory = function(rec, args)
  local action = args.action or "list"
  local function spot()
    if args.x == nil and args.y == nil then return nil end
    return {x = number_arg(args, "x"), y = number_arg(args, "y")}
  end
  if action == "list" then return memory.list(rec) end
  if action == "get" then
    if args.name == nil and args.id == nil then util.fail("get needs name (or role, or id)") end
    return memory.get(rec, args.name or args.role, args.id)
  end
  if action == "chest" then
    local at = spot()
    if not at then util.fail("chest needs x, y: the chest your owner pointed at") end
    local chest = memory.chest_at(rec, at)
    local c = memory.designate(rec, chest, args.role)
    local out = {remembered = c.role .. " chest", id = c.id, chest = chest.name, position = util.pos(chest.position),
      contents = util.contents(chest.get_inventory(defines.inventory.chest))}
    if c.role == "storage" then
      local spare = {}
      for _, it in ipairs(stash.spare(rec)) do spare[#spare + 1] = {item = it[1], count = it[2]} end
      if #spare > 0 then
        out.spare_you_carry = spare
        out.next = "To store your spare items now, insert each into this x, y (one steps job)."
      end
    end
    return out
  end
  if action == "vehicle" then
    local v = memory.set_vehicle(rec, memory.vehicle_at(rec, spot()), args.name)
    return {remembered = v.label, id = v.id, vehicle = v.entity_name, position = util.pos(v.entity.position)}
  end
  if action == "place" then
    if type(args.name) ~= "string" then util.fail("place needs name") end
    local p = memory.set_place(rec, args.name, spot() or rec.entity.position, rec.entity.surface.name)
    return {remembered = p.name, id = p.id, position = util.pos(p), surface = p.surface}
  end
  if action == "order" or action == "note" then
    local e = memory.add(rec, action, args.text, args.name, args.replace)
    return {remembered = e.text, id = e.id}
  end
  if action == "forget" then
    if args.id == nil and args.name == nil then util.fail("forget needs id (from the list) or name (a place or vehicle)") end
    if not memory.forget(rec, args.id, args.name) then util.fail("Nothing remembered with that id or name; see memory action list") end
    return {forgotten = args.id or args.name}
  end
  util.fail("action must be list, get, chest, vehicle, place, order, note or forget")
end

local function machine_category(ctx, force, recipe, surface)
  ctx.plan = ctx.plan or plan.context(force, surface)
  local _, category = plan.recipe_machine(ctx.plan, recipe)
  return category
end

tools.recipes = function(rec, args)
  local e = rec.entity
  -- An item this planet can't give but another does is an import, not local work.
  local import = type(args.item) == "string" and off_world(rec, args.item, nil, tonumber(args.count))
  if import then return {item = args.item, import = import, say = "Tell your owner: " .. import} end
  local handcraft = e.prototype.crafting_categories or {}
  local ctx, chk = {}, nil
  -- One recipe's entry (`product` the one asked for; nil when the recipe itself was named) and its rank:
  -- enabled, every input found here, a machine for it here (or by hand).
  local function entry(name, recipe, product)
    local ingredients, not_here = {}, nil
    for _, i in ipairs(recipe.ingredients) do
      ingredients[#ingredients + 1] = {name = i.name, amount = i.amount}
      -- An ingredient this planet never gives (Obsidiax's iron ore): said, so it isn't sought here.
      if i.type == "item" then
        local text
        text, chk = off_world(rec, i.name, chk)
        if text or not chk.native(i.name) then
          not_here = not_here or {}
          not_here[#not_here + 1] = i.name
        end
      end
    end
    local hand = util.crafted_by(recipe, handcraft) ~= nil
    local machine
    if not hand then
      ctx.plan = ctx.plan or plan.context(e.force, e.surface)
      local m = plan.recipe_machine(ctx.plan, recipe)
      machine = m and m.built and reach.surface_ok(m.proto, e.surface) and m.proto.name or nil
    end
    local function amount(p)
      return p.amount or (p.amount_min and p.amount_max and (p.amount_min == p.amount_max and p.amount_min or
        (p.amount_min .. "-" .. p.amount_max))) or 1
    end
    local makes
    if product then makes = amount(product)
    else
      makes = {}
      for _, p in ipairs(recipe.products) do makes[#makes + 1] = {name = p.name, amount = amount(p)} end
    end
    local o = {recipe = name, enabled = recipe.enabled, time = recipe.energy, ingredients = ingredients,
      makes = makes, handcraftable = hand,
      machine_only = not hand and machine_category(ctx, e.force, recipe, e.surface) or nil, machine = machine,
      can_craft_now = recipe.enabled and hand and e.get_craftable_count(name) or 0,
      not_found_on_this_planet = not_here}
    -- (At hand: crafted by hand, or its machine held or one of the force's within 64 tiles: usable right now.)
    local places = machine and prototypes.entity[machine].items_to_place_this
    local at_hand = hand or (machine and ((places and places[1] and e.get_item_count(places[1].name) > 0) or e.surface.count_entities_filtered{name = machine,
      force = e.force, position = e.position, radius = 64, limit = 1} > 0))
    local rank = (recipe.enabled and 8 or 0) + (not_here and 0 or 4) + ((hand or machine) and 2 or 0) + (at_hand and 1 or 0)
    return o, rank
  end
  local found, elsewhere = {}, 0
  for name, recipe in pairs(e.force.recipes) do
    -- (Only recipes whose surface conditions this surface meets.)
    if not recipe.hidden then
      for _, product in ipairs(recipe.products) do
        if product.name == args.item then
          if reach.surface_ok(recipe.prototype, e.surface) then found[#found + 1] = {name = name, product = product}
          else elsewhere = elsewhere + 1 end
          break
        end
      end
    end
  end
  -- Every match ranked before the first five are kept (by name in a tie: the same in every game).
  local ranked = {}
  for _, f in ipairs(found) do
    local o, rank = entry(f.name, e.force.recipes[f.name], f.product)
    ranked[#ranked + 1] = {o = o, rank = rank}
  end
  table.sort(ranked, function(a, b)
    if a.rank ~= b.rank then return a.rank > b.rank end
    return a.o.recipe < b.o.recipe
  end)
  local out = {}
  for i = 1, math.min(#ranked, 5) do out[i] = ranked[i].o end
  -- Plant-sourced (gold-ore): the real path, whatever recipes there are.
  local plant = type(args.item) == "string" and plant_note(rec, args.item)
  if #out == 0 and plant then return {recipes = {}, note = plant} end
  if #out == 0 and elsewhere > 0 then
    util.fail("No recipe for " .. tostring(args.item) .. " works on " .. imports.planet_name(e.surface) ..
      " (its " .. elsewhere .. " need another planet's conditions)")
  end
  if #out == 0 then
    -- A recipe's own name (iron-bacteria-raw): what it makes, from what, in what.
    local named = type(args.item) == "string" and e.force.recipes[args.item]
    if named and not named.hidden then
      local o = entry(args.item, named)
      return {recipes = {o}, note = args.item .. " is a recipe, not an item; it makes " ..
        table.concat((function()
          local names = {}
          for _, p in ipairs(o.makes) do names[#names + 1] = p.name end
          return names
        end)(), ", ") .. (reach.surface_ok(named.prototype, e.surface) and "" or ", but not on this planet")}
    end
    util.fail("No recipe makes " .. tostring(args.item) .. "." .. util.did_you_mean(args.item))
  end
  return {recipes = out, more = #ranked > 5 and (#ranked - 5) or nil, note = plant}
end

-- What players call kinds of items, for search ("weapon" -> guns, ammo, grenades, armor).
local ITEM_WORDS = {weapon = {"gun", "ammo", "capsule", "armor"}, weapons = {"gun", "ammo", "capsule", "armor"},
  guns = {"gun"}, ammunition = {"ammo"}, bullets = {"ammo"}, grenade = {"grenade", "capsule"}, grenades = {"grenade", "capsule"},
  armour = {"armor"}, vehicle = {"car", "tank", "locomotive", "wagon", "spidertron"}, vehicles = {"car", "tank", "locomotive", "wagon", "spidertron"},
  turret = {"turret"}, turrets = {"turret"}, belts = {"belt"}, pipes = {"pipe"}, poles = {"pole"}, science = {"science-pack"}}

-- Items players can have: not hidden, and not the blueprint parameter placeholders.
local function listed_items()
  local out = {}
  for name, item in pairs(prototypes.item) do
    if not item.hidden and item.subgroup.name ~= "parameters" then out[#out + 1] = item end
  end
  table.sort(out, function(a, b)
    if a.group.order ~= b.group.order then return a.group.order < b.group.order end
    if a.subgroup.order ~= b.subgroup.order then return a.subgroup.order < b.subgroup.order end
    if a.order ~= b.order then return a.order < b.order end
    return a.name < b.name
  end)
  return out
end

local ITEMS_LIMIT = 150

-- Items listed by group or search: the ones this planet can't give but another does go apart, as imports
-- ({name, found_on}), so they aren't taken for local work. `chk` is one imports.checker for the call.
local ELSEWHERE_NOTE = "can't be made on this planet: ask your owner to bring them (found_on says where)"
local function sort_out(rec, names)
  local here, elsewhere, chk = {}, {}, nil
  local e = rec.entity
  for _, name in ipairs(names) do
    chk = chk or imports.checker(e.force, e.surface, (rec.auto and rec.auto.home) or e.position)
    local planets = chk.import(name)
    if planets then elsewhere[#elsewhere + 1] = {name = name, found_on = planets}
    else here[#here + 1] = name end
  end
  return here, #elsewhere > 0 and elsewhere or nil
end

tools.items = function(rec, args)
  local items = listed_items()
  if args.group then
    local names, count = {}, 0
    for _, item in ipairs(items) do
      if item.group.name == args.group and count < ITEMS_LIMIT then
        names[#names + 1] = item.name
        count = count + 1
      end
    end
    if count == 0 then util.fail("No item group called " .. tostring(args.group) .. "; call items with no arguments for the groups") end
    local here, elsewhere = sort_out(rec, names)
    local local_ok, by_subgroup, subgroups = {}, {}, {}
    for _, name in ipairs(here) do local_ok[name] = true end
    for _, name in ipairs(names) do
      if local_ok[name] then
        local sub = prototypes.item[name].subgroup.name
        if not by_subgroup[sub] then by_subgroup[sub] = {}; subgroups[#subgroups + 1] = sub end
        table.insert(by_subgroup[sub], name)
      end
    end
    local out = {}
    for _, sub in ipairs(subgroups) do out[#out + 1] = {subgroup = sub, items = by_subgroup[sub]} end
    return {group = args.group, subgroups = #out > 0 and out or nil, elsewhere = elsewhere, elsewhere_note = elsewhere and ELSEWHERE_NOTE or nil}
  end
  if args.search then
    local words = {}
    for word in tostring(args.search):lower():gmatch("[%w%-]+") do
      for _, w in ipairs(ITEM_WORDS[word] or {word}) do words[#words + 1] = w end
    end
    local found = {}
    for _, item in ipairs(items) do
      local text = item.name .. " " .. item.type .. " " .. item.subgroup.name .. " " .. item.group.name
      for _, w in ipairs(words) do
        if text:find(w, 1, true) then
          if #found < ITEMS_LIMIT then found[#found + 1] = {name = item.name, type = item.type, group = item.group.name} end
          break
        end
      end
    end
    if #found == 0 then util.fail("No item matches " .. tostring(args.search) .. "." .. util.did_you_mean(args.search)) end
    local names = {}
    for _, f in ipairs(found) do names[#names + 1] = f.name end
    local here, elsewhere = sort_out(rec, names)
    local keep, out = {}, {}
    for _, name in ipairs(here) do keep[name] = true end
    for _, f in ipairs(found) do if keep[f.name] then out[#out + 1] = f end end
    return {found = #out > 0 and out or nil, elsewhere = elsewhere, elsewhere_note = elsewhere and ELSEWHERE_NOTE or nil}
  end
  local groups, order = {}, {}
  for _, item in ipairs(items) do
    local name = item.group.name
    local g = groups[name]
    if not g then
      g = {name = name, count = 0, subgroups = {}, seen = {}}
      groups[name] = g
      order[#order + 1] = g
    end
    g.count = g.count + 1
    if not g.seen[item.subgroup.name] then g.seen[item.subgroup.name] = true; table.insert(g.subgroups, item.subgroup.name) end
  end
  for _, g in ipairs(order) do g.seen = nil end
  return {groups = order}
end

tools.inventory = function(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  local on = base_supply.on()
  local surplus = on and base_supply.surplus(rec, 8) or nil
  return {inventory = util.contents(main), free_slots = main.count_empty_stacks(), total_slots = #main,
    weapons = weapons(e), crafting_queue = e.crafting_queue_size,
    base_surplus = (on and surplus == nil) and "still being looked through: ask again in a moment" or (surplus and #surplus > 0 and surplus or nil)}
end

---------------------------------------------------------------------------
-- Instant actions

-- The technology that unlocks `recipe` (the first by name), or nil.
local function unlocked_by(force, recipe)
  local found
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched and not tech.prototype.hidden and (not found or name < found) then
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == recipe then found = name; break end
      end
    end
  end
  return found
end

-- The real path for an item that only comes from a plant here (reach.plant_hint), with the research that
-- unlocks the agricultural tower when it isn't unlocked yet; nil for anything else.
plant_note = function(rec, item, hint)
  local e = rec.entity
  hint = hint or (type(item) == "string" and reach.plant_hint(reach.context(e.force, e.surface, (rec.auto and rec.auto.home) or e.position), item))
  if not hint then return nil end
  local text = sources.plant_text(item, hint)
  if not hint.tower_unlocked then
    local tech = unlocked_by(e.force, hint.tower)
    if tech then text = text .. " (research " .. tech .. " first: it unlocks the " .. hint.tower .. ")" end
  end
  return text
end

-- How to get a missing ingredient, so the AI doesn't guess (small models think furnaces need bricks), from
-- what this planet really has (reach): a hand source near home, else a recipe that works here and whose
-- ingredients can be had here, else the research that unlocks one. Never an ore that isn't here.
-- `ctx` is shared across one call's ingredients.
local function how_to_get(rec, item, ctx)
  local e = rec.entity
  local home = (rec.auto and rec.auto.home) or e.position
  ctx.reach = ctx.reach or reach.context(e.force, e.surface, home, {fluids = true})
  local names = sources.hand(item)
  if #names > 0 and sources.hand_near(e.surface, item, home) then
    local ready = jobs.nearest(e.surface, names, home, nil, sources.REACH)
    if ready then return "mine it (" .. ready.name .. " near home)" end
    -- Only plants still growing: mined now they'd give nothing.
    local soon, plant = sources.grown_in(e.surface, names, home)
    if soon then return plant .. " near home gives it, ready in " .. math.ceil(soon / 60) .. " s: wait for it (remind_me)" end
  end
  local handcraft = e.prototype.crafting_categories or {}
  local machine, short, locked, locked_rank
  for _, recipe in pairs(e.force.recipes) do
    local product = recipe.prototype.main_product
    if not recipe.hidden and product and product.name == item and reach.surface_ok(recipe.prototype, e.surface) then
      local parts, lacking = {}, nil
      for _, i in ipairs(recipe.ingredients) do
        parts[#parts + 1] = i.amount .. " " .. i.name
        local got = i.type == "fluid" and reach.fluid_makeable(ctx.reach, i.name) or (i.type ~= "fluid" and reach.makeable(ctx.reach, i.name))
        if not lacking and not got then lacking = i.name end
      end
      local from = table.concat(parts, " + ")
      if not recipe.enabled then
        if not lacking then
          -- (Of those, one crafted by hand or in a machine the force can already build, then by name.)
          ctx.plan = ctx.plan or plan.context(e.force, e.surface)
          local m = util.crafted_by(recipe, handcraft) == nil and plan.recipe_machine(ctx.plan, recipe) or nil
          local rank = ((util.crafted_by(recipe, handcraft) or (m and m.built)) and "0" or "1") .. recipe.name
          local tech = (not locked_rank or rank < locked_rank) and unlocked_by(e.force, recipe.name)
          if tech then
            locked, locked_rank = "research " .. tech .. " for the recipe " .. recipe.name .. " (from " .. from .. ")", rank
          end
        end
      elseif lacking then
        short = short or (recipe.name .. " needs " .. lacking .. ", which can't be had here yet")
      else
        if util.crafted_by(recipe, handcraft) then return "craft it from " .. from end
        local smelted = util.crafted_by(recipe, {smelting = true})
        machine = machine or ((smelted and "smelt " or ("make it in a " .. machine_category(ctx, e.force, recipe, e.surface) .. " machine from ")) .. from ..
          (smelted and " in a furnace" or ""))
      end
    end
  end
  return machine or locked or (short and ("not yet: " .. short)) or "no recipe you can use here yet"
end
-- (Farms' "no more <seed>: <how>" and what farming lacks, said the same way.)
goals.how_to_get = function(rec, item) return how_to_get(rec, item, {}) end

-- For an item this surface can't give but another planet does: goals' NEEDS_IMPORT words ("needs X, which
-- can't be made on P: ask your owner to bring N (found on ...)"), else nil. `chk` reuses one checker.
local function import_note(rec, item, count, chk)
  local e = rec.entity
  chk = chk or imports.checker(e.force, e.surface, (rec.auto and rec.auto.home) or e.position)
  local planets = chk.import(item)
  return planets and imports.ask_text(item, chk.planet, math.max(1, count), planets) or nil, chk
end

tools.craft = function(rec, args)
  local e = rec.entity
  local recipe = e.force.recipes[args.recipe]
  if not recipe then util.fail("Unknown recipe " .. tostring(args.recipe) .. "." .. util.did_you_mean(args.recipe)) end
  -- The product as an import (Lignumis's iron plates): said only on a failure where the inventory can't cover
  -- the recipe either, so plates the owner brought are told research or craft into gears.
  local function away()
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" and e.get_item_count(i.name) < i.amount then
        local product = recipe.prototype.main_product
        return product and product.type == "item" and off_world(rec, product.name, nil, (args.count or 1) * (product.amount or 1)) or nil
      end
    end
    return nil
  end
  if not recipe.enabled then util.fail(away() or (args.recipe .. " isn't researched yet")) end
  if not util.crafted_by(recipe, e.prototype.crafting_categories) then
    local import = away()
    if import then util.fail(import) end
    util.fail(args.recipe .. " needs a machine (" .. table.concat(util.categories(recipe), " or ") .. "), it can't be crafted by hand" ..
      (util.crafted_by(recipe, {smelting = true}) and ". To get some for your owner, call give with the item and count: it smelts them in a furnace first" or ""))
  end
  local wanted = args.count or 1
  local can = e.get_craftable_count(args.recipe)
  if can == 0 then
    local import = away()
    if import then util.fail(import) end
    local missing = {}
    local waiting = waiting_output(e, FURTHER_RADIUS)
    local chk, ctx = nil, {}
    for _, i in ipairs(recipe.ingredients) do
      local have = e.get_item_count(i.name)
      if have < i.amount then
        local w = waiting[i.name]
        local how = w and (w.count .. " are ready in machines: take them from " .. serpent.line(w.at[1]) ..
          (#w.at > 1 and (" and " .. (#w.at - 1) .. " more") or "") .. " first")
        if not how and i.type == "item" then how, chk = import_note(rec, i.name, i.amount * wanted - have, chk) end
        how = how or how_to_get(rec, i.name, ctx)
        missing[#missing + 1] = i.name .. " (have " .. have .. ", need " .. i.amount .. " each; " .. how .. ")"
      end
    end
    util.fail("Can't craft " .. args.recipe .. ": missing " .. (#missing > 0 and table.concat(missing, ", ") or "intermediate items"))
  end
  triggers.update(rec)
  local started = e.begin_crafting{recipe = args.recipe, count = math.min(wanted, can), silent = true}
  triggers.update(rec)
  rec.crafting, rec.crafting_quiet = true, nil -- the AI's crafting always reports back
  return {crafting = started, recipe = args.recipe, asked = wanted,
    note = started < wanted and "Only had ingredients for " .. started or nil}
end

local trigger_text = plan.trigger_text

local function missing_prerequisites(tech)
  local missing = {}
  for name, pre in pairs(tech.prerequisites) do if not pre.researched then missing[#missing + 1] = name end end
  table.sort(missing)
  return missing
end

-- What an unknown technology name probably meant: small models asked for "red-science" and "lab" in circles.
local function not_a_technology(force, name)
  local recipe = force.recipes[name]
  if recipe and recipe.enabled then
    return name .. " isn't a technology: it's already unlocked, so craft it (or build it) instead"
  end
  if recipe then
    for tech_name, tech in pairs(force.technologies) do
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == name then
          return name .. " isn't a technology: research " .. tech_name .. " to unlock it"
        end
      end
    end
  end
  return "Unknown technology " .. name .. ". Technologies are named for what they unlock; science packs are items " ..
    "(red science is automation-science-pack, crafted by hand) that labs use up. Call research with no technology to list what's available"
end

-- Why research isn't moving, if it isn't: no lab, none powered or fueled, or none with science packs. A
-- burner lab (Lignumis's wood lab) is told the fuel this world gives it; an electric one steam power only
-- where water can be pumped here.
local function lab_note(rec)
  local e = rec.entity
  local labs = e.surface.find_entities_filtered{type = "lab", force = e.force, position = e.position, radius = 200}
  if #labs == 0 or util.labs_for(e.force, e.surface, e.force.current_research) == 0 then
    -- (The lab the force can make that takes the current research's packs, by name.)
    local lab, why = util.lab_to_make(e.force, e.surface, e.force.current_research)
    return (#labs == 0 and "There's no lab: research only runs in a lab (powered or fueled) with science packs in it"
      or "None of your labs takes the packs this research needs") .. (lab and ("; build a " .. lab) or ("; " .. why))
  end
  local status = defines.entity_status
  local no_power, no_fuel, no_packs = nil, nil, false
  for _, lab in ipairs(labs) do
    if lab.status == status.working then return nil end
    -- (A burner lab out of fuel says no_power too.)
    local burner = lab.prototype.burner_prototype ~= nil
    if lab.status == status.no_fuel or (burner and lab.status == status.no_power) then no_fuel = no_fuel or lab
    elseif lab.status == status.no_power then no_power = no_power or lab end
    no_packs = no_packs or lab.status == status.missing_science_packs
  end
  local home = (rec.auto and rec.auto.home) or e.position
  if no_fuel then
    local fuel = goals.burner_fuel(no_fuel.prototype, e.surface, e.force, home)
    if fuel then return "Your " .. no_fuel.name .. " has no fuel: insert " .. fuel .. " into it, with science packs" end
    local ask = goals.fuel_ask(no_fuel.prototype, e.surface, e.force, home)
    return "Your " .. no_fuel.name .. " has no fuel, and nothing here burns in it yet" .. (ask and ("; it " .. ask) or "")
  end
  if no_power then
    -- (Water tiles near home, as reach counts them: not Obsidiax's lava or Fulgora's oil.)
    local water = sources.tiles_present(e.surface, "tile-fluid:water", power.tiles_of("water"), home)
    return "Your lab has no power: research needs it on an electric network" ..
      (water and " (steam power, poles to the lab)" or " (poles to a power source)") .. " with science packs in it"
  end
  if no_packs then
    local current = e.force.current_research
    local packs = {}
    for _, i in ipairs(current and current.research_unit_ingredients or {}) do packs[#packs + 1] = i.name end
    return "Your lab has no science packs: insert " .. (#packs > 0 and table.concat(packs, " and ") or "the science packs research needs") .. " into it"
  end
  return nil
end
M.lab_note = lab_note -- (for test-planets)

-- A technology named for an item it unlocks: automating that item is a goal, which does the research itself.
local function automate_hint(tech)
  for _, effect in ipairs(tech.prototype.effects or {}) do
    local recipe = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
    for _, product in ipairs(recipe and recipe.products or {}) do
      if product.type == "item" and product.name == tech.name then
        return "To automate " .. product.name .. ", call goal with item " .. product.name .. "; it does this research itself."
      end
    end
  end
end

-- The science pack to name next: the first input of the first lab type that fits the surface (vanilla's first), skipping the
-- inputs whose goal here is already COMPLETE (the owner asking for "the next pack" after the first is automated gets the
-- second: Lignumis's steam-science-pack after wood-science-pack), or nil.
local function first_pack(rec)
  local surface = rec.entity.surface
  local names = {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names, function(a, b) if (a == "lab") ~= (b == "lab") then return a == "lab" end return a < b end)
  local done = {}
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.status == "COMPLETE" and goal.surface == surface.name then done[goal.item] = true end
  end
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    local fits = true
    for _, c in ipairs(proto.surface_conditions or {}) do
      local ok, value = pcall(surface.get_property, c.property)
      if ok and value and ((c.min and value < c.min) or (c.max and value > c.max)) then fits = false end
    end
    if fits then
      for _, pack in ipairs(proto.lab_inputs or {}) do
        if not done[pack] then return pack end
      end
    end
  end
end

-- What to do to automate `item` when it is a science pack no goal of this engineer makes here: call goal with it (said where
-- models look first: research, plan, goal's refusal of a technology). On a planet whose copper only a recycler gives it
-- says the goal runs the recycler prerequisites itself.
local function pack_goal_note(rec, item)
  local proto = prototypes.item[item or ""]
  local is_pack = false
  for _, lab in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do
    for _, pack in pairs(lab.lab_inputs or {}) do if pack == item then is_pack = true end end
  end
  if not (proto and is_pack) then return nil end
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.item == item and goal.status ~= "CANCELLED" and goal.surface == rec.entity.surface.name then return nil end
  end
  local e = rec.entity
  local text = "To automate " .. item .. ", call goal with item " .. item .. ": it researches and builds what it needs itself"
  local rctx = reach.context(e.force, e.surface, (rec.auto and rec.auto.home) or e.position, {fluids = true})
  if salvage.sort_route(reach.recycle_for(rctx, "copper-plate") or reach.recycle_for(rctx, "copper-plate", true), true) then
    text = text .. ", the recycler prerequisites too (mining the vault, a lightning-powered recycler, electronics, the lab, automation), " ..
      "then a sorting cell and an assembler"
  end
  return text .. "; don't mine, craft or research by hand first."
end

tools.research = function(rec, args)
  local hint
  local force = rec.entity.force
  if args.technology then
    local tech = force.technologies[args.technology]
    if not tech then util.fail(not_a_technology(force, args.technology)) end
    if tech.researched then util.fail(args.technology .. " is already researched") end
    hint = automate_hint(tech)
    local missing = missing_prerequisites(tech)
    if #missing > 0 then
      util.fail(args.technology .. " needs " .. table.concat(missing, ", ") .. " first" .. (hint and (". " .. hint) or ""))
    end
    local trigger = tech.prototype.research_trigger
    if trigger then
      util.fail(args.technology .. " isn't researched in labs; it unlocks when you " .. trigger_text(trigger) ..
        (hint and (". " .. hint) or ""))
    end
    if not force.add_research(tech) then util.fail("Can't start researching " .. args.technology) end
  end
  local current = force.current_research
  local available, by_doing = {}, {}
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched and #missing_prerequisites(tech) == 0 then
      local trigger = tech.prototype.research_trigger
      if trigger then by_doing[#by_doing + 1] = name .. ": " .. trigger_text(trigger)
      elseif #available < 15 then available[#available + 1] = name end
    end
  end
  table.sort(available)
  table.sort(by_doing)
  -- (The lab types makeable on this planet, by their own names: Lignumis's is the wood-lab, not the vanilla lab. And how many labs stand.)
  local e = rec.entity
  local types = util.makeable_labs(force, e.surface)
  local own = e.surface.count_entities_filtered{type = "lab", force = force}
  return {current = current and current.name or nil, progress = current and math.floor(force.research_progress * 100) or nil,
    available_in_labs = #available > 0 and available or nil, unlock_by_doing = #by_doing > 0 and by_doing or nil,
    lab_types_here = #types > 0 and types or nil, labs_built = own, automate = hint, first_pack_goal = pack_goal_note(rec, first_pack(rec)),
    note = current and lab_note(rec) or nil}
end

-- The plan for this planet: recipes that work here (and in a machine that does), ingredients this surface
-- gives first, and raw materials said as they are here: what's near home, or an import.
tools.plan = function(rec, args)
  local e = rec.entity
  local surface, home = e.surface, (rec.auto and rec.auto.home) or e.position
  local chk = imports.checker(e.force, surface, home)
  local rctx = reach.context(e.force, surface, home)
  local hand = e.prototype.crafting_categories or {}
  local machines_ok = {}
  local function category_ok(c)
    if machines_ok[c] == nil then
      machines_ok[c] = false
      for _, p in pairs(prototypes.get_entity_filtered({{filter = "crafting-category", crafting_category = c}})) do
        if p.type ~= "character" and reach.surface_ok(p, surface) then machines_ok[c] = true; break end
      end
    end
    return machines_ok[c]
  end
  local here = {}
  function here.recipe_ok(recipe)
    if not reach.surface_ok(recipe, surface) then return false end
    if util.crafted_by(recipe, hand) then return true end
    for _, c in ipairs(util.categories(recipe)) do if category_ok(c) then return true end end
    return false
  end
  local fctx = reach.context(e.force, surface, home, {fluids = true})
  function here.ready(i)
    if i.type == "fluid" then return reach.fluid_makeable(fctx, i.name) end
    return reach.makeable(fctx, i.name)
  end
  -- (The same rule as imports: what this surface can ever give.)
  function here.possible(i) return chk.native((i.type == "fluid" and "f:" or "") .. i.name) end
  -- Whether the engineer's surface gives `item` at home straight from the ground or from living things (a patch, trees, grown
  -- plants near home): plan.lua takes that route before a recipe that makes it from something else.
  function here.local_route(item)
    if not prototypes.item[item] then return false end
    local names = {}
    for _, s in ipairs(sources.of(item)) do names[#names + 1] = s.name end
    -- (Only good sources: a by-product by chance isn't a route, sources.by_yield.)
    local good = {}
    for _, name in ipairs(sources.by_yield(item, names) or names) do good[name] = true end
    for _, s in ipairs(sources.of(item)) do
      if good[s.name] and reach.present(rctx, s.name) then
        if s.hand then return true end -- (hand-minable: a patch, trees, grown plants)
        local proto = prototypes.entity[s.name]
        if s.resource and proto then
          -- (Not minable by hand: a drill the force can make that works here and mines it.)
          for _, d in ipairs(reach.drills(proto.resource_category)) do
            if reach.surface_ok(prototypes.entity[d.entity], surface) and reach.makeable(rctx, d.item) then return true end
          end
        end
      end
    end
    -- (Or a plant route: reach's farming path for what living things give.)
    return reach.plant_hint(rctx, item) ~= nil
  end
  function here.present(name) return reach.present(rctx, name) end
  function here.raw(item)
    if not prototypes.item[item] then
      -- (Fluids: water only from water tiles near home; others as the plan says.)
      if item == "water" and not sources.tiles_present(surface, "tile-fluid:water", power.tiles_of("water"), home) then
        return "no water near home"
      end
      return nil
    end
    local planets = chk.import(item)
    if planets then return "can't be made on " .. chk.planet .. ": ask your owner to bring it (found on " .. table.concat(planets, ", ") .. ")" end
    local other
    for _, s in ipairs(sources.of(item)) do
      -- (A patch near home: drills, as the plan says.)
      if s.resource and reach.present(rctx, s.name) then return nil end
      if not s.resource and not other and reach.present(rctx, s.name) then other = s end
    end
    if other then
      local t = prototypes.entity[other.name].type
      if t == "tree" then
        if item == "wood" then return nil end
        return "chop " .. other.name .. " near home"
      end
      if t == "plant" then return "harvest grown " .. other.name .. " near home" end
      return "gather from " .. other.name .. " near home"
    end
    return chk.native(item) and "none near home yet" or ("not found on " .. chk.planet)
  end
  local out = plan.run(rec, args, here)
  -- (With no goal asked, the plan's own default: a pack whose goal is COMPLETE already has none to add.)
  if type(out) == "table" and (type(args.goal) == "string" or type(out.goal) == "string") then
    out.automate_with = pack_goal_note(rec, args.goal or out.goal)
  end
  return out
end

-- goal's refusal for a technology named as the item (a small model sent "obsidiax-welcome"): how it unlocks, and
-- the items to ask for instead.
local function technology_not_item(tech)
  local unlocks, seen = {}, {}
  for _, effect in ipairs(tech.prototype.effects or {}) do
    local recipe = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
    for _, product in ipairs(recipe and recipe.products or {}) do
      if product.type == "item" and not seen[product.name] and #unlocks < 4 then
        seen[product.name] = true
        unlocks[#unlocks + 1] = product.name
      end
    end
  end
  local text = tech.name .. " is a technology, not an item: "
  local trigger = tech.prototype.research_trigger
  if tech.researched then
    text = text .. "it's already researched"
  elseif trigger then
    text = text .. "it unlocks when you " .. trigger_text(trigger) .. " (the research tool lists triggers)"
  else
    local packs = {}
    for _, i in ipairs(tech.research_unit_ingredients) do packs[#packs + 1] = i.name end
    text = text .. "labs research it with " .. table.concat(packs, " and ") ..
      " (to automate a science pack, call goal with that item; research with technology " .. tech.name .. " starts it)"
  end
  if #unlocks > 0 then
    text = text .. "; to automate what it unlocks (" .. table.concat(unlocks, ", ") .. "), call goal with that item"
  end
  return text
end

-- Goals the engineer works on by itself (goals.lua plans them, cells.lua builds and runs them).
local GOAL_ACTIONS = {add = true, status = true, pause = true, resume = true, cancel = true}
tools.goal = function(rec, args)
  local action = args.action or (args.item and "add" or "status")
  if not GOAL_ACTIONS[action] then util.fail("action must be add, status, pause, resume or cancel") end
  -- (A rate given with only an id: a goal's rate can't be changed, and answering with its status would look like it was.)
  if args.id and not args.item and (args.per_second or args.per_minute) then
    util.fail("A goal's rate can't be changed. Cancel " .. tostring(args.id) .. " (goal with action cancel and id " .. tostring(args.id) ..
      ") and add the goal again with the rate you want (item and per_second or per_minute)")
  end
  if action == "add" then
    if type(args.item) ~= "string" then util.fail("Say which item to automate (item)") end
    if args.item ~= "mall" and not (prototypes.item[args.item] or prototypes.fluid[args.item]) then
      local tech = rec.entity.force.technologies[args.item]
      if tech then
        local note = pack_goal_note(rec, first_pack(rec))
        util.fail(technology_not_item(tech) .. (note and (". " .. note) or ""))
      end
      util.fail("No item called " .. args.item .. "." .. util.did_you_mean(args.item))
    end
    if args.per_second and args.per_minute then util.fail("Give per_second or per_minute, not both") end
    local rate = args.per_minute and math.max(1, math.floor(tonumber(args.per_minute) or 0)) or nil
    -- (Items a second: kept as the minute rate it makes, fractions and all (0.02/s is 1.2/min), and reported as asked.)
    local asked = args.per_second and tonumber(args.per_second) or nil
    if asked then
      if not (asked > 0) then util.fail("per_second must be above 0") end
      rate = math.floor(asked * 60 * 1e9 + 0.5) / 1e9
    end
    local goal, existing
    -- (A pack whose goal here is COMPLETE already: asking again is more of it, not the next pack.)
    local done_before
    for _, g in ipairs(goals.list(rec.id)) do
      if g.item == args.item and g.status == "COMPLETE" and g.surface == rec.entity.surface.name then done_before = g.id end
    end
    if args.item == "mall" then goal, existing = goals.add_mall(rec, "PLAYER")
    elseif args.x ~= nil or args.y ~= nil then
      -- An agricultural tower standing at x,y farms it (goals.add_farm_at checks it's usable).
      goal, existing = goals.add_farm_at(rec, args.item, {x = number_arg(args, "x"), y = number_arg(args, "y")}, rate, "PLAYER")
    else goal, existing = goals.add(rec, args.item, rate, "PLAYER", args.recipe) end
    if asked and not existing and not goal.capped then goal.asked_per_second = asked end
    goals.evaluate(rec, goal)
    -- The next step and why it's blocked, not the whole plan (goal status has that): a small local model's
    -- context filled up with the plan and its repeat as tasks.
    local d = goals.describe(goal)
    local research = 0
    for _, t in ipairs(goal.tasks or {}) do if t.kind == "RESEARCH" and t.status ~= "COMPLETE" then research = research + 1 end end
    d.research_needed = research > 0 and research or nil
    d.already_planned = existing or nil
    -- (The app keeps an owner's "automate a science pack" open until such a goal; a mod's pack may not be named one.)
    for _, lab in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do
      for _, pack in pairs(lab.lab_inputs) do
        if pack == goal.item then d.lab_input = true end
      end
    end
    if d.lab_input and done_before and goal.id ~= done_before then
      local next_note = pack_goal_note(rec, first_pack(rec))
      d.already_automated = args.item .. " is already automated (" .. done_before .. " COMPLETE); this is a second goal for more of it" ..
        (next_note and (". For the next pack: " .. next_note) or "")
    end
    d.plant_path = (not goal.farm) and plant_note(rec, args.item) or nil
    d.note = goal.capped and ("Started, " .. goal.capped .. ". The engineer works on it by itself between your jobs; a goal_done event comes once it is done. Don't build it yourself.")
      or goal.status == "BLOCKED" and "It can't be done yet: tell your owner why, in a sentence."
      or existing and ("Already a goal for " .. args.item .. ": " .. goal.id .. " (" .. goal.status .. "); nothing new was started. It's being worked on: check it with goal status." ..
        (rate and goal.rate and rate > goal.rate and " Its rate stays as it was; a goal's rate can't be changed." or ""))
      or "Started: the engineer works on it by itself between your jobs (also with keep-busy off), and a goal_done event comes once its output is measured. Don't build it yourself."
    if goal.farm then d.farm_note = "A farm ends at its harvest chest: the engineer plants, fuels and seeds the tower and its inserter fills the chest. Nothing carries the harvest on to furnaces or machines; that is up to you or another goal." end
    if goal.farm and goal.farm.at and goal.status ~= "BLOCKED" then
      d.automated = "planting, the tower's fuel and seeds, and the harvest into a chest beside it"
      d.not_automated = "moving the harvest on to furnaces or anywhere else"
    end
    return d
  end
  if not args.id then
    if action ~= "status" then util.fail("Say which goal (id), e.g. g1") end
    return {goals = goals.summary(rec.id) or "none"}
  end
  local goal = goals.get(rec.id, args.id)
  if not goal then util.fail("No goal " .. tostring(args.id) .. "; status lists them") end
  if action == "pause" and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
    goal.paused_from, goal.status = goal.status, "PAUSED"
    if goal.farm then goals.farm_release(goal) end
  elseif action == "resume" and (goal.status == "PAUSED" or goal.status == "PAUSED_BY_OWNER") then
    -- (PAUSED_BY_OWNER, an outpost whose part the owner took away: only an explicit resume puts it back.)
    goal.status, goal.paused_from, goal.reason, goal.evaluated = goal.paused_from or "ACTIVE", nil, nil, nil
  elseif action == "cancel" then
    goal.status = "CANCELLED" goals.touch(goal, rec.id)
    if goal.farm then goals.farm_release(goal) end
  elseif action ~= "status" then
    util.fail("Goal " .. goal.id .. " is " .. goal.status:lower() .. ", so it can't " .. action)
  end
  if action ~= "status" and rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then jobs.cancel(rec) end
  return goals.describe(goal, action == "status")
end

-- A mining outpost (outpost.lua), a goal in the owner's ledger: the engineer plans, builds and measures it between
-- jobs. NO_PATCH is answered at once; NO_POWER_OR_FUEL, NO_ROOM and RATE_LIMIT come before anything is built.
tools.mine_patch = function(rec, args)
  if type(args.resource) ~= "string" then util.fail("Say which resource to mine (resource), e.g. iron-ore") end
  local given = (args.per_second and 1 or 0) + (args.per_minute and 1 or 0) + (args.drills and 1 or 0) + (args.whole and 1 or 0)
  if given > 1 then util.fail("Give one of per_second, per_minute, drills or whole") end
  if (args.x == nil) ~= (args.y == nil) then util.fail("Give both x and y, or neither") end
  local rate_s
  if args.per_second then rate_s = tonumber(args.per_second)
  elseif args.per_minute then rate_s = tonumber(args.per_minute) / 60
  elseif not (args.drills or args.whole) then rate_s = 1 end
  if rate_s and not (rate_s > 0) then util.fail("The rate must be more than 0") end
  local goal, existing = outpost.add(rec, {resource = args.resource, rate_s = rate_s, drills = args.drills and math.floor(args.drills) or nil,
    whole = args.whole == true or nil, x = args.x and number_arg(args, "x") or nil, y = args.y and number_arg(args, "y") or nil})
  goals.evaluate(rec, goal)
  local d = goals.describe(goal)
  d.already_planned = existing or nil
  d.note = goal.status == "BLOCKED" and "It can't be done: tell your owner why, in a sentence."
    or "Started: the engineer plans the field (patch, drills, power or fuel), builds it between your jobs and measures the ore a second delivered; a goal_done event comes with what was built, or goal_blocked with the reason before anything is built. Don't build it yourself."
  return d
end

tools.stop = function(rec, args)
  local stopped = jobs.cancel(rec)
  if rec.starter then
    stopped = "building the drills for the " .. rec.starter.order.kind .. " of " .. tostring(rec.starter.order.args.item)
    jobs.drop_starter(rec, true)
  end
  if rec.held_order then
    stopped = rec.held_order.describe
    rec.held_order = nil
  end
  local cancelled = 0
  if args.crafting then
    local e = rec.entity
    triggers.update(rec)
    while e.crafting_queue_size > 0 do
      local before = e.crafting_queue_size
      e.cancel_crafting{index = 1, count = e.crafting_queue[1].count}
      cancelled = cancelled + 1
      if e.crafting_queue_size >= before then break end
    end
    triggers.reset(rec)
    rec.crafting = false
  end
  return {stopped = stopped, crafting_cancelled = cancelled > 0 or nil}
end

-- One pending reminder per engineer; a new one replaces it. jobs.tick emits the `reminder` event.
tools.remind_me = function(rec, args)
  local seconds = math.min(math.max(tonumber(args.seconds) or 60, 10), 600)
  rec.remind = {tick = game.tick + math.floor(seconds * 60), note = type(args.note) == "string" and args.note:sub(1, 200) or nil}
  return {remind_in_seconds = seconds}
end

---------------------------------------------------------------------------
-- Jobs (finish later with a job_done / job_failed event)

tools.walk_to = function(rec, args)
  if args.x == nil and args.y == nil then util.fail("walk_to needs x and y, or place (a remembered name)") end
  number_arg(args, "x"); number_arg(args, "y")
  return jobs.start(rec, "walk", args)
end
tools.follow_me = function(rec) return jobs.start(rec, "follow", {}) end
tools.come_to_me = function(rec, args) return jobs.start(rec, "come", {player = args.player}) end
-- Small models hand-mine ore for plates that are already waiting in furnaces: say so when they do.
local function plates_waiting(e, ore)
  local waiting = waiting_output(e, FURTHER_RADIUS)
  for _, recipe in pairs(e.force.recipes) do
    local i, p = recipe.ingredients[1], recipe.prototype.main_product
    if util.crafted_by(recipe, {smelting = true}) and i and i.name == ore and p and waiting[p.name] then
      local w = waiting[p.name]
      return w.count .. " " .. p.name .. " are already smelted, waiting at " .. serpent.line(w.at[1]) ..
        ": if you need plates, stop this and take those instead"
    end
  end
end

-- The owner's rule: more than jobs.HAND_MAX (10) ore, coal or stone isn't mined by hand; drills make it.
-- Rocks and trees asked for by name are fine (no drill mines those), and so is anything this planet has no
-- patch near home of, or no drill it can make and fuel for (jobs.from_patch: Obsidiax's stone off rock plants).
local function hand_mining_check(rec, name, count)
  if type(name) ~= "string" or (count or 10) <= jobs.HAND_MAX then return end
  local proto = prototypes.entity[name]
  local item = (proto and proto.type == "resource" and name) or (prototypes.item[name] and name)
  if item and jobs.from_patch(item, rec) then
    util.fail("Not more than " .. jobs.HAND_MAX .. " " .. item .. " by hand: call give or insert with the item you " ..
      "want and its count instead. They take it from the base's drills, furnaces and chests, and if there are none, " ..
      "you build drills for it first, by themselves")
  end
end

tools.mine = function(rec, args)
  hand_mining_check(rec, args.name, args.count)
  -- The same mine job, asked again while it runs (a crafting_done wake asking for what is already being mined): not
  -- started over, which would drop what it has mined and walked to; it is said to be running.
  local running = rec.job
  if running and running.kind == "mine" and not running.auto and not args.targets and not running.targets and running.arg == args.name
      and running.wanted == (args.count or 10) then
    local item = running.item
    local got = item and (rec.entity.get_item_count(item) - (running.start_count or 0)) or running.mined
    return {already_running = true, running = running.describe, mined_so_far = got, wanted = running.wanted,
      note = "The same mine job is already running (" .. got .. " of " .. running.wanted .. " so far): it was not restarted. A job_done event comes when it ends."}
  end
  -- (Nothing drops it by hand: an import says who can bring it. The job says so too when none is in reach.)
  local started, result = pcall(jobs.start, rec, "mine", args)
  if not started then
    local away = off_world(rec, args.name, nil, tonumber(args.count))
    if away then util.fail(away) end
    error(result, 0)
  end
  local proto = prototypes.entity[tostring(args.name)]
  local ore = (proto and proto.type == "resource" and args.name) or (prototypes.item[tostring(args.name)] and args.name)
  local note = ore and type(result) == "table" and plates_waiting(rec.entity, ore)
  if note then result.note = result.note and (result.note .. ". " .. note) or note end
  return result
end
tools.place = function(rec, args)
  number_arg(args, "x"); number_arg(args, "y")
  -- (A chest near the engineer's own drill snaps onto its output only when asked for through this tool, never for a planner's own placements.)
  local copy = {}
  for k, v in pairs(args) do copy[k] = v end
  copy.snap = true
  return jobs.start(rec, "place", copy)
end
tools.pick_up = function(rec, args) return jobs.start(rec, "pickup", args) end
-- Science packs put into a lab while a goal makes them: the insert goes ahead (an explicit request for N is honoured) and the result carries an
-- advisory pointing to the goal, which feeds the labs by itself. Only here, at the tool boundary: the engineer's own feeding steps never get one.
local function lab_advisory(rec, args)
  if not (type(args.item) == "string" and type(args.x) == "number" and type(args.y) == "number") then return nil end
  local e = rec.entity
  -- (A pack is whatever the lab at that spot takes as input: the item's own type no longer says, 2.1 has no "tool" type.)
  local lab = e.surface.find_entities_filtered{type = "lab", position = {args.x, args.y}, radius = 0.5}[1]
  local takes = false
  for _, input in ipairs(lab and lab.prototype.lab_inputs or {}) do
    if input == args.item then takes = true end
  end
  if not takes then return nil end
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.item == args.item and goal.surface == e.surface.name and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
      return "Goal " .. goal.id .. " makes " .. args.item .. ": a science goal keeps labs supplied with packs, so there's no need to insert them by hand in bulk " ..
        "(if research is too slow, cancel it and add it again at a higher rate). This insert goes ahead because it was asked for"
    end
  end
end
-- A farm's seed loop (farm.lua) runs by itself: its assembler makes the seeds and its arm brings them back to the tower. Seeds taken out
-- of it, or things put into it, leave the loop with no seed to return ("crafted 40, returned 0"), so the owner's AI is turned away from
-- the assembler, and from taking out of the loop's own fuel chests; fuel put into those is welcome.
local function loop_part_refusal(rec, args, taking)
  if type(args.x) ~= "number" or type(args.y) ~= "number" then return end
  for _, entity in ipairs(rec.entity.surface.find_entities_filtered{position = {x = args.x, y = args.y}, radius = 0.5, force = rec.entity.force,
      type = {"assembling-machine", "container"}}) do
    if goals.fuel_chest(entity) and (entity.type == "assembling-machine" or taking) then
      util.fail("The " .. entity.name .. " at " .. serpent.line({args.x, args.y}) .. " is part of a farm goal's seed loop: it makes the seeds and " ..
        "returns them to the tower by itself, and " .. (taking and "taking from" or "putting into") .. " it by hand breaks the loop. " ..
        "Leave it alone; goal status says how the farm is doing" .. (taking and "" or ", and its fuel chests may be given fuel"))
    end
  end
end

tools.insert = function(rec, args)
  loop_part_refusal(rec, args, false)
  local result = jobs.start(rec, "insert", args)
  local advisory = lab_advisory(rec, args)
  if advisory and type(result) == "table" then result.advisory = advisory end
  return result
end
-- Calls from outside (the AI's, and queued tasks when their turn comes) name an item, or say all=true for
-- everything. The engineer's own jobs start kinds.take directly, where no item still means everything.
local function check_take(args, where)
  local why
  if args.all ~= nil and type(args.all) ~= "boolean" then
    why = "all must be true or false"
  elseif args.all then
    if args.item ~= nil or args.count ~= nil then why = "all=true takes everything: leave out item and count" end
  elseif type(args.item) ~= "string" then
    why = "take needs item (and count for a chest); observe shows what's there. all=true takes everything, " ..
      "only when the player explicitly asked for that"
  elseif args.count ~= nil and not (type(args.count) == "number" and args.count >= 1 and args.count <= 10000 and args.count % 1 == 0) then
    why = "count must be a positive whole number no greater than 10000"
  end
  if why then util.fail((where or "") .. why) end
end
-- (A copy marked `external`: kinds.take asks a count for a chest once it knows the target.)
local function external_take(args, where)
  check_take(args, where)
  local copy = {}
  for k, v in pairs(args) do copy[k] = v end
  copy.external = true
  return copy
end
tools.take = function(rec, args)
  loop_part_refusal(rec, args, true)
  -- Right after arm, what its plan uses is already on it: emptying a chest then takes armors, capsules and ammo it has no use for.
  local d = rec.defense
  if args.all and d and d.arm_done and game.tick - d.arm_done < 5 * 3600 then
    util.fail("defense arm just took what the plan uses; take with all=true would empty the chest of gear you don't need. Name the items with item and count, or ask your owner if they want everything.")
  end
  return jobs.start(rec, "take", external_take(args))
end
tools.give = function(rec, args) return jobs.start(rec, "give", args) end
-- give's "can't get or make it" failure (only that one) says who can bring it, as goals do: jobs.lua uses
-- this hook, so the wording lives in one place.
jobs.import_note = function(rec, item, count) return (import_note(rec, item, count)) end
tools.queue = function(rec, args)
  local action = args.action or (args.tool and "add") or "list"
  if action == "add" then
    if type(args.tool) ~= "string" then util.fail("add needs tool: the job tool to queue") end
    -- (Refused now rather than pausing the queue when its turn comes.)
    local queued = type(args.args) == "table" and args.args or {}
    if args.tool == "take" then check_take(queued) end
    if args.tool == "steps" and type(queued.steps) == "table" then
      for i, step in ipairs(queued.steps) do
        if type(step) == "table" and step.action == "take" then check_take(step, "Step " .. i .. ": ") end
      end
    end
    local added = tasks.add(rec.id, args.tool, args.args, args.title, "ai")
    return {queued = added, queue = tasks.list(rec.id)}
  end
  if action == "list" then return tasks.list(rec.id) end
  return tasks.act(rec.id, action, args.id)
end

-- Ghosts around a point, built one by one (jobs' kind "ghosts"): items got like the build order gets them.
tools.build_ghosts = function(rec, args)
  if args.x ~= nil or args.y ~= nil then number_arg(args, "x"); number_arg(args, "y") end
  return jobs.start(rec, "ghosts", args)
end
jobs.get_items = function(rec, list, label)
  return autopilot.nested(rec, function()
    return autopilot.H.get_items(rec, autopilot.survey(rec), list, label, {no_harvest = true})
  end)
end
-- While a goal saves plates up to build with (cells' saving_plates), other work doesn't fetch plates.
jobs.saving_plates = function(rec)
  local saving = rec.auto and rec.auto.saving_plates
  return saving ~= nil and game.tick < saving.till
end

-- Defense and vehicles (defense.lua, vehicle.lua).
tools.defense = function(rec, args) return defense.run(rec, args) end
tools.fortify = function(rec, args) return defense.fortify_tool(rec, args) end
-- A remembered vehicle (memory.lua) for the drive: `vehicle` may be the name the owner calls it. The job is
-- vehicle.lua's; its start is wrapped to take that very one, and to remember the one driven.
local drive_start = jobs.kinds.drive.start
jobs.kinds.drive.start = function(rec, args)
  local job = drive_start(rec, args)
  local known = args.remembered and memory.vehicle_by_id(rec, args.remembered)
  if known then
    job.vehicle = known.entity
    job.stage = rec.entity.vehicle == known.entity and "drive" or "approach"
    job.describe = "driving the " .. known.entity_name .. " to " .. serpent.line({args.x, args.y})
  end
  memory.drove(rec, job.vehicle)
  return job
end

tools.drive = function(rec, args)
  local going = args.x ~= nil or args.y ~= nil
  -- (Without a name it's vehicle.lua's choice, as before: the seat it's in, else the nearest. A name alone: get in.)
  local known = args.vehicle and (going or true) and memory.vehicle(rec, args.vehicle)
  if not known or (not going and args.leave) then return vehicle.drive(rec, args) end
  if not going then
    -- A vehicle of the owner's named and no place: get into it (walking there first when it stands away).
    local copy = {}
    for k, x in pairs(args) do copy[k] = x end
    copy.vehicle, copy.remembered = known.entity_name, known.id
    return vehicle.drive(rec, copy)
  end
  number_arg(args, "x"); number_arg(args, "y")
  local v, e = known.entity, rec.entity
  local far = math.floor(util.distance(v.position, e.position))
  local driver = v.get_driver()
  if v.surface ~= e.surface then util.fail("Your " .. known.entity_name .. " is on " .. v.surface.name .. "; you're on " .. e.surface.name) end
  if driver and driver ~= e and driver ~= v then util.fail("Someone else is driving your " .. known.entity_name) end
  -- A spidertron walks there by itself (its autopilot needs no driver), unless the engineer rides it.
  if v.type == "spider-vehicle" and e.vehicle ~= v and args.leave ~= false then
    local at = {x = args.x, y = args.y}
    local a = danger.assess(v.surface, at)
    if a.level == "deadly" then util.fail("That spot is too dangerous (" .. danger.describe(a) .. "); pick another") end
    v.autopilot_destination = at
    memory.drove(rec, v)
    return {sent = known.entity_name, to = util.pos(at), note = "It walks there by itself (no job_done comes): tell your owner it's on its way."}
  end
  if e.vehicle ~= v and far > 80 then
    util.fail("Your " .. known.entity_name .. " is at " .. serpent.line(util.pos(v.position)) .. ", " .. far .. " tiles away: walk_to it first")
  end
  if e.vehicle and e.vehicle ~= v then vehicle.leave_now(rec) end
  local copy = {}
  for k, x in pairs(args) do copy[k] = x end
  copy.vehicle, copy.remembered = known.entity_name, known.id
  return vehicle.drive(rec, copy)
end
tools.clear = function(rec, args) return clear.tool(rec, args) end

tools.recover_corpse = function(rec, args)
  if args.forget then
    local had = rec.corpse ~= nil
    rec.corpse = nil
    return {forgotten = had}
  end
  return jobs.start(rec, "recover", {force = args.force == true})
end

-- Cheats: only when the map setting allows them and the app offers them (its setup, sent with every poll).
local function require_cheats(rec)
  if not settings.global["ai-engineer-allow-cheats"].value then util.fail("Cheats are off in this map's settings") end
  if not ((storage.options or {})[rec.owner] or {}).cheats then util.fail("Cheats are off") end
end

tools.cheat_items = function(rec, args)
  require_cheats(rec)
  local item = type(args.item) == "string" and prototypes.item[args.item]
  if not item then util.fail("Unknown item " .. tostring(args.item)) end
  local added = rec.entity.insert({name = item.name, count = math.max(1, math.floor(tonumber(args.count) or 1))})
  if added == 0 then util.fail("Inventory full") end
  return {added = added, item = item.name}
end

-- Runs in its own environment over the game's globals: `engineer` and `owner` are set, print is
-- captured, and globals it assigns stay out of the mod's.
tools.run_lua = function(rec, args)
  require_cheats(rec)
  if type(args.code) ~= "string" then util.fail("code must be text") end
  local printed = {}
  local env = setmetatable({
    engineer = rec.entity,
    owner = rec.owner > 0 and game.get_player(rec.owner) or nil,
    print = function(...)
      local parts = {}
      for i = 1, select("#", ...) do parts[#parts + 1] = tostring((select(i, ...))) end
      if #printed < 20 then printed[#printed + 1] = table.concat(parts, " "):sub(1, 500) end
    end,
  }, {__index = _ENV})
  local chunk, err = load(args.code, "run_lua", "t", env)
  if not chunk then util.fail("Lua syntax error: " .. tostring(err)) end
  local ok, result = pcall(chunk)
  if not ok then util.fail("Lua error: " .. (type(result) == "table" and tostring(result.message) or tostring(result))) end
  local text = serpent.line(result, {comment = false, nocode = true, maxlevel = 4})
  if #text > 2000 then text = text:sub(1, 2000) .. "..." end
  return {returned = text, printed = #printed > 0 and printed or nil}
end

-- A remembered place's name (memory.lua) where x, y are taken: read as them, unless given too.
local PLACED = {walk_to = true, drive = true, fortify = true, clear = true}
local function at_place(rec, args)
  if type(args.place) ~= "string" or args.x ~= nil or args.y ~= nil then return args end
  local c = {}
  for k, v in pairs(args) do c[k] = v end
  local p = memory.resolve_place(rec, args.place)
  c.x, c.y, c.place = p.x, p.y, nil
  return c
end

local POSITIONED = {walk_to = true, place = true, pick_up = true, insert = true, take = true}
tools.steps = function(rec, args)
  local steps = args.steps
  if type(steps) ~= "table" or #steps == 0 or #steps > 20 then util.fail("steps must be a list of 1 to 20 steps") end
  local checked = {}
  for i, step in ipairs(steps) do
    if type(step) ~= "table" or not jobs.STEP_ACTIONS[step.action] then
      util.fail("Step " .. i .. ": action must be one of walk_to, mine, place, pick_up, insert, take, give")
    end
    step = step.action == "walk_to" and at_place(rec, step) or step
    if POSITIONED[step.action] then number_arg(step, "x"); number_arg(step, "y") end
    if step.action == "mine" then hand_mining_check(rec, step.name, step.count) end
    if step.action == "take" then loop_part_refusal(rec, step, true) end
    checked[i] = step.action == "take" and external_take(step, "Step " .. i .. ": ") or step
  end
  return jobs.start(rec, "steps", {steps = checked})
end

---------------------------------------------------------------------------

tasks.run_tool = function(id, name, args) return M.run(id, name, args) end

-- One handler per catalog entry: a tool the AI is offered but can't run, or one it can't see, stops the mod loading.
do
  local listed = {}
  for _, def in ipairs(catalog.list) do
    if not tools[def.name] then error("catalog.lua lists " .. def.name .. ", which tools.lua has no handler for") end
    listed[def.name] = true
  end
  for name in pairs(tools) do
    if not listed[name] then error("tools.lua has a handler for " .. name .. ", which catalog.lua doesn't list") end
  end
end

-- Tools that move the engineer, use its hands or its inventory: refused while it builds the drills for
-- an order (rec.starter). Small models went on placing drills and hand-smelting meanwhile, undoing it.
local BUSY_WITH_ORDER = {craft = true, walk_to = true, follow_me = true, come_to_me = true, mine = true, place = true, recover_corpse = true,
  pick_up = true, insert = true, take = true, give = true, steps = true, build_ghosts = true, fortify = true, drive = true, clear = true}

-- The arguments each tool (or steps action) documents as an item, entity or recipe name, with the prototype
-- kinds each takes: only these are read as natural names (never goal ids, player names, notes or search text),
-- and only as one of those kinds (craft's "iron gear wheels" a recipe, give's an item).
local ITEM, RECIPE, SOURCE = {"item"}, {"recipe"}, {"item", "entity", "fluid", "tile"}
local NAME_ARGS = {find = {name = SOURCE}, recipes = {item = {"item", "fluid"}}, craft = {recipe = RECIPE},
  goal = {item = {"item", "fluid"}, recipe = RECIPE}, mine = {name = {"item", "entity"}}, place = {item = ITEM, recipe = RECIPE},
  insert = {item = ITEM}, take = {item = ITEM}, give = {item = ITEM}, build_ghosts = {name = {"entity", "item", "tile"}},
  cheat_items = {item = ITEM}, mine_patch = {resource = {"item", "entity"}}, plan = {goal = {"item", "fluid", "technology"}}}

-- With game.tick_paused (the map editor's time pause, a mod's or a command's) tools still run over RCON but no tick ever
-- advances: a job is accepted and never moves. Every answer says so, and the owner is told once per pause.
local PAUSED = "The game's time is paused (tick paused, e.g. the map editor): nothing moves or progresses until it is " ..
  "unpaused. Your job waits and goes on then; don't repeat the order, tell your owner to unpause."

local function dispatch(id, name, args)
  local handler = tools[name]
  if not handler then util.fail("Unknown tool " .. tostring(name)) end
  local rec = engineer.require(id)
  local st = rec.starter
  if st and BUSY_WITH_ORDER[name] then
    util.fail("You're still building the drills for your " .. st.order.kind .. " of " .. tostring(st.order.args.count) ..
      " " .. tostring(st.order.args.item) .. ", and then you do it; you'll get its job_done. Don't help by hand: wait. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  if rec.held_order and BUSY_WITH_ORDER[name] then
    util.fail("You're refueling the drills and furnaces your order needs (" .. rec.held_order.describe ..
      "), then it carries on by itself; you'll get its job_done. Don't help by hand: wait. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  args = type(args) == "table" and args or {}
  -- Natural names ("stone bricks") read as the prototype they mean, and said so in the result or the failure.
  -- (The caller's tables are copied when changed, never changed.)
  local read = {}
  local function copy_of(t)
    local c = {}
    for k, v in pairs(t) do c[k] = v end
    return c
  end
  local function natural(t, tool)
    local keys, copy = NAME_ARGS[tool], nil
    if not keys then return t end
    -- (Sorted keys: the note reads the same every time.)
    local sorted = {}
    for key in pairs(keys) do sorted[#sorted + 1] = key end
    table.sort(sorted)
    for _, key in ipairs(sorted) do
      local n = util.natural_name(t[key], keys[key])
      if n then
        read[#read + 1] = "read '" .. t[key] .. "' as " .. n
        copy = copy or copy_of(t)
        copy[key] = n
      end
    end
    return copy or t
  end
  args = natural(args, name)
  if PLACED[name] then args = at_place(rec, args) end
  if name == "steps" and type(args.steps) == "table" then
    local steps
    for i, step in ipairs(args.steps) do
      local read_step = type(step) == "table" and natural(step, step.action) or step
      if read_step ~= step then
        steps = steps or {table.unpack(args.steps)}
        steps[i] = read_step
      end
    end
    if steps then
      args = copy_of(args)
      args.steps = steps
    end
  end
  if #read == 0 then return handler(rec, args) end
  local note = "(" .. table.concat(read, "; ") .. ")"
  local ok, result = pcall(handler, rec, args)
  if not ok then
    if type(result) == "table" and type(result.message) == "string" then result.message = result.message .. " " .. note end
    error(result, 0)
  end
  if type(result) == "table" then
    if result[1] == nil then result.read_as = note end -- (a list stays a list)
  elseif type(result) == "string" then result = result .. " " .. note end
  return result
end

function M.run(id, name, args)
  local result = dispatch(id, name, args)
  if game.tick_paused and type(result) == "table" and result[1] == nil then
    result.game_paused = PAUSED
    -- (Once per pause: the tick stands still while it lasts.)
    local rec = engineer.require(id)
    if BUSY_WITH_ORDER[name] and rec.paused_told ~= game.tick then
      rec.paused_told = game.tick
      gui.note(rec.id, "The game's time is paused (map editor?), so I can't move or work until you unpause it.")
    end
  end
  return result
end

return M
