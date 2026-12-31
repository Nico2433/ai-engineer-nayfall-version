-- Tools that look: observe (with its machine and ghost summaries), find, marks, memory, inventory.
local access = require("scripts.core.access")
local core_proto = require("scripts.core.proto")
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local route = require("scripts.crew.vehicle_route")
local smelter = require("scripts.core.smelter")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local built = require("scripts.core.built")
local arms = require("scripts.knowledge.arms")
local turret_posts = require("scripts.knowledge.turret_posts")
local hostility = require("scripts.core.enemies")
local danger = require("scripts.knowledge.danger")
require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local places = require("scripts.knowledge.guard_places")
local autopilot = require("scripts.auto.autopilot")
local crafts = require("scripts.crew.crafts")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local pollution = require("scripts.auto.pollution")
local sources = require("scripts.knowledge.sources")
local remnants = require("scripts.knowledge.remnants")
local imports = require("scripts.knowledge.imports")
local plan = require("scripts.knowledge.plan")
local ways = require("scripts.knowledge.ways")
local site = require("scripts.knowledge.site")
local marks = require("scripts.crew.marks")
local base_supply = require("scripts.job.base_supply")
local index_view = require("scripts.production.index_view")
local defense = require("scripts.combat.defense")
require("scripts.combat.vehicle")
local kit = require("scripts.combat.kit")
local put_away = require("scripts.core.put_away")
local memory = require("scripts.crew.memory")
local ship = require("scripts.crew.ship")
local deaths = require("scripts.crew.deaths")
local stash = require("scripts.production.stash")
local common = require("scripts.tool.tools_common")
local tools = common.tools
local number_arg = common.number_arg
local waiting_output = common.waiting_output

-- (nil from the look: the view is being made after a move: said, not left out as if there were none.)
local function base_surplus(rec)
  local surplus = base_supply.surplus(rec, 8)
  if not surplus then return "still being looked through: ask again in a moment" end
  return #surplus > 0 and surplus or nil
end
local FURTHER_RADIUS = common.FURTHER_RADIUS
local FURTHER_TYPES = common.FURTHER_TYPES
local off_world = common.off_world
local advice = require("scripts.tool.tools_advice")
local fluid_line = require("scripts.production.fluid_line")
local stopped = require("scripts.crew.stopped")
local plant_note = advice.plant_note
local nearest_water, shore_next_to, power_spot = power.nearest_water, power.shore_next_to, power.spot

-- Belts are most of a base (18,000 of 21,000 things on one save): counted by the game and their nearest looked for outward,
-- instead of each being read. `FURTHER_READ`: the other types, read one by one.
local FURTHER_READ = {}
for _, t in ipairs(FURTHER_TYPES) do if t ~= "transport-belt" then FURTHER_READ[#FURTHER_READ + 1] = t end end

local function further_belts(e, radius, kinds)
  local function filter(name, r) return {position = e.position, radius = r, force = e.force, name = name} end
  for name in pairs(prototypes.get_entity_filtered{{filter = "type", type = "transport-belt"}}) do
    local count = e.force.get_entity_count(name) > 0 and e.surface.count_entities_filtered(filter(name, FURTHER_RADIUS)) or 0
    if count > 0 then
      for _, x in ipairs(e.surface.find_entities_filtered(filter(name, radius))) do
        if util.distance(e.position, x.position) <= radius then count = count - 1 end
      end
    end
    local r, step, best, least = radius, 8, nil, nil
    while count > 0 and not best and r < FURTHER_RADIUS do
      r, step = math.min(r + step, FURTHER_RADIUS), step * 4
      for _, x in ipairs(e.surface.find_entities_filtered(filter(name, r))) do
        local d = util.distance(e.position, x.position)
        if d > radius and (not least or d < least) then best, least = x, d end
      end
    end
    if best then
      kinds[name] = {name = name, count = count, distance = least, nearest = util.pos(best.position), status = util.status_name(best.status)}
    end
  end
end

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
      d.input = smelter.is(entity)
        and "empty: it smelts only what's inserted into it (insert ore; your inventory isn't shared with it)"
        or "empty: insert its ingredients into it (your inventory isn't shared with it)"
    end
  end
  local fuel = entity.get_fuel_inventory()
  if fuel then d.fuel = util.contents(fuel) end
  if entity.type == "mining-drill" and not util.gives_fluid(entity) then
    local target = util.drill_target(entity)
    d.feeds = target and (target.name .. " at " .. geometry.short_text(target.position)) or "nothing (drops on the ground)"
    d.outlet = jobs.drill_outlet_state(entity, target)
  end
  if containers.is_chest(entity.type) then
    d.contents = util.contents(entity.get_inventory(defines.inventory.chest))
  elseif entity.type == "lab" then
    d.science = util.contents(entity.get_inventory(defines.inventory.lab_input))
  elseif entity.type ~= "mining-drill" then -- a burner drill's "output" is its fuel again
    local output = entity.get_output_inventory()
    if output then d.output = util.contents(output) end
  end
  return d
end

-- Hostile entities that are a threat, a rival's turrets and characters among them. Others on those forces aren't: fire (the
-- crash site's flames) and projectiles are enemy-force too.
local ENEMY_KINDS = {["unit"] = "biters", ["spider-unit"] = "biters", ["segmented-unit"] = "biters",
  ["unit-spawner"] = "nests", ["turret"] = "worms", ["ammo-turret"] = "turrets", ["electric-turret"] = "turrets",
  ["fluid-turret"] = "turrets", ["artillery-turret"] = "turrets", ["character"] = "characters"}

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
    -- (access.may_talk once per player: a blueprint's ghosts mostly share one.)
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
      local item, n = core_proto.ghost_item(g)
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
  local now, missing, looking = 0, {}, nil
  local of -- (what the ghosts job would take, as a blueprint's bill counts it; asked only of what the pack is short of)
  for _, n in pairs(need) do
    local id = {name = n.item, quality = n.quality}
    local have = e.get_item_count(id)
    if have < n.ghosts * n.per then
      of = of or jobs.have(rec, "build", {by = rec.owner})
      local more, unread = of(n.item, n.ghosts * n.per - have, n.quality)
      have, looking = have + more, looking or unread
    end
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
    items_ready_for = now, missing_items = #missing > 0 and missing or nil, still_looking = missing[1] and looking or nil,
    reserved_count = held_back > 0 and held_back or nil, reserved = #shown > 0 and shown or nil,
    not_yours = others > 0 and others or nil, hint = total > held_back and "build_ghosts builds them" or nil}
end

-- Said once, in the first observe: the starting items came from the script at creation (as freeplay's do), not from the world.
local function start_kit_note(rec)
  if not rec.kit_given or rec.kit_told then return nil end
  rec.kit_told = true
  return util.by_script({}, "the starting items were given at creation, not found or crafted")
end
-- The other players and engineers of this force within `radius` (not the owner: `you` is them): name, kind, an engineer's id and owner,
-- position, distance. Never what they hold, say or do. From the connected players and the roster: no search of the map.
local function people_near(rec, radius)
  local e, out = rec.entity, {}
  local function add(entry, position)
    local d = util.distance(e.position, position)
    if d > radius then return end
    entry.position, entry.distance = util.pos(position), math.floor(d)
    out[#out + 1] = entry
  end
  local seen = {[rec.owner] = true}
  for _, p in ipairs(game.connected_players) do
    seen[p.index] = true
    if p.index ~= rec.owner and p.surface == e.surface and p.force == e.force then add({name = p.name, kind = "player"}, p.position) end
  end
  for index, p in pairs(storage.test_players or {}) do -- (made-up players of the tests that stand somewhere)
    if not seen[index] and p.connected and p.position and p.surface == e.surface then add({name = p.name, kind = "player"}, p.position) end
  end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local body = other.entity
    if other ~= rec and body and body.valid and body.surface == e.surface and body.force == e.force then
      add({name = other.name, kind = "engineer", id = id, owner = access.name_of(other.owner, other.owner)}, body.position)
    end
  end
  table.sort(out, function(a, b)
    if a.distance ~= b.distance then return a.distance < b.distance end
    return (a.name .. (a.id or "")) < (b.name .. (b.id or ""))
  end)
  return #out > 0 and out or nil
end

-- What a Stop still holds back, in words, or nil: mending, the standing orders, the walk back to a corpse, and the kit's walks.
-- (`lacking`: whether the kit lacks something, which only a look over the whole loadout tells, most of a tick under Space Age.
-- `observe` has looked for its kit line and passes it; no answer looks for this alone, and the kit is named while its walks are on.)
local function stop_holds(rec, lacking)
  if lacking == nil then lacking = (rec.defense or {}).kit_on ~= false end
  local held = {}
  if stopped.holds(rec, "mending") and places.broken(rec, true)[1] then held[#held + 1] = "mending what is damaged" end
  if stopped.holds(rec, "goals") and goals.any_player_goal(rec) then held[#held + 1] = "work on your goals" end
  if stopped.holds(rec, "orders") and (memory.keeping(rec)[1] or memory.replacing(rec)) then held[#held + 1] = "standing orders" end
  if stopped.holds(rec, "corpse") and deaths.any(rec) then held[#held + 1] = "the walk back to your corpse" end
  if stopped.holds(rec, "kit") and lacking then held[#held + 1] = "going to your chests for ammo and the rest of your kit" end
  if held[1] then return table.concat(held, " and ") .. ": " .. deaths.HELD end
end

common.stop_holds = stop_holds -- (the `stop` tool's answer says the same: tool/tools_action.lua)

-- Where the base is and how far, while the engineer is away from it (no ground, no base: a ship's hub).
local AWAY = 50
local function base_far(rec)
  local e = rec.entity
  if e.surface.platform then return nil end
  local base = locate.base(rec, (util.asking(rec)))
  if not base then return nil end
  local p = e.position
  if p.x > base.left - AWAY and p.x < base.right + AWAY and p.y > base.top - AWAY and p.y < base.bottom + AWAY then return nil end
  return {at = geometry.pos(base), distance = math.floor(geometry.distance(p, base))}
end

tools.observe = function(rec, args)
  local e = rec.entity
  local radius = args.radius or 24
  local kit_line = kit.line(rec)
  local result = {
    engineer = {position = util.pos(e.position), health = math.floor(e.health), surface = e.surface.name,
      weapons = defense.h.weapons_text(e), equipment = defense.equipment(rec), under_attack = defense.attack_state(rec), kit = kit_line,
      driving = e.vehicle and e.vehicle.valid and route.name(e.vehicle) or nil,
      start_kit = start_kit_note(rec),
      inventory = util.contents(e.get_main_inventory()), free_slots = e.get_main_inventory().count_empty_stacks(),
      job = jobs.describe(rec), held = stop_holds(rec, kit_line ~= nil and kit_line.missing ~= nil),
      crafting_queue = crafts.busy(rec) and crafts.size(rec) or nil,
      automatic_crafting = crafts.held(rec) and "stopped (a new request or the autopilot turned on resumes it)" or nil,
      build_order = autopilot.describe(rec.id, rec), goals = goals.summary(rec.id)},
    radius = radius,
  }
  local owner = locate.owner_player(rec)
  if owner and owner.connected then
    local at = owner.character and owner.character.position or owner.position
    result.you = {position = util.pos(at), distance = math.floor(util.distance(at, e.position))}
  end
  result.people = people_near(rec, radius)
  -- Its own corpses still standing (best first, 5 at most): where, items, gear, seconds left before the game removes them.
  result.corpses = deaths.summary(rec, e.surface, e.position)
  -- Machines with something to report are listed in detail; belts, poles, pipes and other plain
  -- structures only as counts (observe results are resent with every later request, so size matters).
  local resources, nature, machines, structures, enemies, neutral, ghosts, left = {}, {}, {}, {}, {}, {}, {}, {}
  local marked, worst = 0, 0
  local worry = danger.worry(e.surface, e.force)
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius}) do
    local t = entity.type
    if t ~= "resource" and t ~= "character" and entity.to_be_deconstructed() then marked = marked + 1 end
    if t == "resource" then
      local r = resources[entity.name] or {name = entity.name, tiles = 0, amount = 0}
      r.tiles, r.amount = r.tiles + 1, r.amount + entity.amount
      local d = util.distance(e.position, entity.position)
      if not r.nearest_d or d < r.nearest_d then r.nearest, r.nearest_d = util.pos(entity.position), d end
      resources[entity.name] = r
    elseif t == "corpse" and remnants.minable(entity.prototype) then
      -- (Only those a character can mine, a nest's with some mods: by name, with the nearest and what one gives.)
      local n = left[entity.name] or {name = entity.name, count = 0, gives = remnants.gives(entity.prototype)}
      n.count = n.count + 1
      local d = util.distance(e.position, entity.position)
      if not n.nearest_d or d < n.nearest_d then n.nearest, n.nearest_d = util.pos(entity.position), d end
      left[entity.name] = n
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
    elseif entity.force.name == "neutral" and containers.is_chest(t) then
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
    elseif ENEMY_KINDS[t] and hostility.hostile(e.force, entity) then
      local kind = ENEMY_KINDS[t]
      enemies[kind] = (enemies[kind] or 0) + 1
      local d = util.distance(e.position, entity.position)
      if not enemies.distance or d < enemies.distance then enemies.nearest, enemies.distance = util.pos(entity.position), d end
      local rank, words = worry(entity, d)
      if rank > worst then worst, enemies.threat = rank, words end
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
  result.remnants = list(left)
  result.ghosts = ghost_summary(rec, ghosts)
  result.marked_for_deconstruction = marked > 0 and marked or nil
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
  for item, f in pairs(waiting_output(rec, FURTHER_RADIUS)) do ready[#ready + 1] = {item = item, count = f.count, take_from = f.at} end
  table.sort(ready, function(a, b) return a.count > b.count end)
  result.ready_to_take = #ready > 0 and ready or nil
  -- What the force's production holds past its floors within 64 tiles, apart from what's carried (with
  -- base_supply's map setting on; left out while the base is still being looked through).
  result.base_surplus = base_surplus(rec)
  -- Machines out of sight, so the AI remembers what's already built instead of building it again: every
  -- kind, counted, with the nearest one (a list of the nearest few left a far power plant out).
  local kinds = {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = FURTHER_RADIUS,
      force = e.force, type = FURTHER_READ}) do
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
  further_belts(e, radius, kinds)
  local further = {}
  for _, k in pairs(kinds) do
    k.distance = math.floor(k.distance)
    further[#further + 1] = k
  end
  table.sort(further, function(a, b) if a.distance ~= b.distance then return a.distance < b.distance end return a.name < b.name end)
  result.buildings_further_away = #further > 0 and further or nil
  -- The nearest enemy's distance from the engineer, so the AI doesn't have to work it out.
  if enemies.distance then
    enemies.distance = math.floor(enemies.distance)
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
  result.pollution = pollution.summary(rec, locate.home(rec))
  result.base = base_far(rec)
  return result
end

-- What the ground gives: entities that drop `args.name`, the nearest of each kind.
-- Why exploring won't find `name` (dropped by the entities `all`): the planet's map places none, and what brings it then. Nil
-- when it does place some.
local function none_here(rec, name, all)
  local e = rec.entity
  local mgs = e.surface.map_gen_settings
  for _, entity in ipairs(all) do
    if imports.placed(mgs, entity) then return nil end
  end
  local planet = imports.planet_name(e.surface)
  local text = planet .. " has no " .. name .. " in its ground, so exploring won't find any"
  local out = prototypes.item[name] and ways.recycled(e.force, e.surface, name, function(from)
    for _, source in ipairs(sources.of(from)) do
      if imports.placed(mgs, source.name) then return true end
    end
    return false
  end)
  if out then return text .. "; recycling " .. out.from .. " gives it (recipe " .. out.name .. ")" end
  if prototypes.item[name] then
    local how = ways.recipe(e, name, plan)
    if how and not how.locked then return text .. "; the recipe " .. how.name .. " makes it here" end
    local planets = imports.origins(name, imports.others(e.surface), plan.context(e.force).index)
    if planets[1] then return text .. "; ask your owner to bring it (found on " .. table.concat(planets, ", ") .. ")" end
  end
  return text
end

local function natural(rec, args)
  local e = rec.entity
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
  -- (Remnants that give the item asked for are named beside whatever else gives it.)
  local left = prototypes.item[args.name] and remnants.giving(args.name) or {}
  if left[1] then kinds.corpse = left end
  local function nothing(why)
    if not left[1] then util.fail(why) end
    util.fail({code = "nor_remnants", because = why, other = remnants.none(left)})
  end
  local found = {}
  -- (Once per call: the farming path for an item living things give, from reach's tables.)
  local note = plant_note(rec, args.name)
  local worry = danger.worry(e.surface, e.force)
  -- (Plants in a tower's field are its crop, never offered: the boxes jobs.nearest skips, as mine does.)
  local towers = site.tower_areas(e.surface, e.position, 512)
  -- (An ore is listed a patch at a time: the other tiles of one aren't more places to go.)
  for _, name in ipairs(kinds.resource or {}) do
    for _, p in ipairs(jobs.patches(e.surface, name, e.position, args.limit or 3, 512)) do
      found[#found + 1] = {name = name, position = util.pos(p.entity.position), distance = math.floor(p.distance),
        threat = hostility.hostile(e.force, p.entity) and select(2, worry(p.entity, p.distance)) or nil}
    end
  end
  kinds.resource = nil
  -- (Remnants are few and lie where their nests stood: looked for wherever they are, as mine does.)
  for i, c in ipairs(kinds.corpse and remnants.nearest_first(e.surface, kinds.corpse, e.position) or {}) do
    if i > (args.limit or 3) then break end
    found[#found + 1] = {name = c.name, position = util.pos(c.position), distance = math.floor(util.distance(e.position, c.position))}
  end
  local only_left = kinds.corpse and remnants.minable(prototypes.entity[all[1]])
  kinds.corpse = nil
  for _, names in pairs(kinds) do
    local skip = {}
    for _ = 1, args.limit or 3 do
      local entity, d = jobs.nearest(e.surface, names, e.position, skip, 512, nil, nil, nil, towers)
      if not entity then break end
      skip[entity.position.x .. "," .. entity.position.y] = true
      -- (jobs.nearest skips growing plants: a plant found is grown, said outright.)
      found[#found + 1] = {name = entity.name, position = util.pos(entity.position), distance = math.floor(d),
        threat = hostility.hostile(rec.entity.force, entity) and select(2, worry(entity, d)) or nil,
        harvestable = entity.type == "plant" or nil,
        -- (A plant isn't an ore patch: harvested by mine, or farmed; never drilled.)
        kind = (entity.type == "plant" or entity.type == "tree")
          and (entity.type .. " (living: harvest by mine" .. (note and ", or farm it" or "") .. "; a mining drill can't mine it)") or nil}
    end
  end
  if #found == 0 then
    if only_left then util.fail(remnants.none(all)) end
    -- Only plants still growing (jobs.nearest skips them): say when they're ready, as mine does.
    local soon, plant = sources.grown_in(e.surface, all, locate.home(rec))
    if soon then
      util.fail(plant .. " near home, ready in " .. math.ceil(soon / 60) .. " s; use remind_me and come back")
    end
    -- An item this planet never gives (Lignumis's iron ore): who can bring it, not "none found".
    local away = off_world(rec, args.name)
    if away then nothing(away) end
    -- (What this planet's map never places won't be found by exploring.)
    local never = none_here(rec, args.name, all)
    if never then nothing(never) end
    nothing("No " .. args.name .. " found within 512 tiles of explored land; explore further to look again")
  end
  table.sort(found, function(a, b) return a.distance < b.distance end)
  return {found = found, note = note}
end

-- How `name` is had when the ground doesn't give it and the base has none: nil when it is the ground's, or nothing
-- makes it.
local function how_made(rec, name)
  if not prototypes.item[name] then return nil end
  -- (What nobody builds is the ground's: an ore, a tree, a rock.)
  for _, source in ipairs(sources.of(name)) do
    if not prototypes.entity[source.name].items_to_place_this then return nil end
  end
  local how = ways.recipe(rec.entity, name, plan)
  if not how then return nil end
  if how.locked then return "its recipe isn't researched yet (recipes item=" .. name .. ")" end
  if how.by_hand then return "craft it (craft recipe=" .. how.name .. ")" end
  return "a machine makes it (recipes item=" .. name .. " says which)"
end

-- What a starter chest round home holds of `name`, said with where to take it from; nil: none does.
local function in_starter(rec, name)
  local e = rec.entity
  if not prototypes.item[name] then return nil end
  for _, chest in ipairs(containers.starters(e.surface, locate.home(rec))) do
    local n = chest.get_item_count(name)
    if n > 0 then
      local at = util.pos(chest.position)
      return "the starter chest at (" .. at.x .. "," .. at.y .. ") holds " .. n .. ": take item " .. name .. ", with a count and that x, y"
    end
  end
end

-- Asked about a turret: which of all its own guard what, and which were left out in the open. (Any kind of turret asked
-- about: a mod pack has several, and the question is rarely about one.)
local function turrets_said(rec, name)
  local placed = prototypes.item[name] and prototypes.item[name].place_result or prototypes.entity[name]
  if not (placed and arms.DEFENDER_SET[placed.type]) then return nil end
  local mine = {}
  for _, kind in ipairs(arms.DEFENDER_TYPES) do
    for _, t in pairs(built.of(rec, kind)) do if t.valid then mine[#mine + 1] = t end end
  end
  table.sort(mine, function(a, b) return a.unit_number < b.unit_number end)
  local words = turret_posts.words(mine, rec.entity)
  return next(words) and words or nil
end

tools.find = function(rec, args)
  local e = rec.entity
  -- Water, or another fluid that some tile holds (lava): only tiles holding that fluid. Anything else
  -- (crude-oil, lithium-brine: resource entities) is searched for as entities below.
  if args.name == "water" or #power.tiles_of(args.name) > 0 then
    local water, d = nearest_water(e.surface, e.position, 512, args.name)
    if not water then util.fail("No " .. args.name .. " tiles found within 512 tiles") end
    local shore = shore_next_to(e.surface, water, e.position)
    local result = {}
    if args.name == "water" then
      -- (The shore round that water, to its end at once: one near ring.)
      local holder, pumps = {}, nil
      repeat pumps = fluid_line.pump_step(holder, "pumps", e.surface, e.force, {pump = "offshore-pump", fluid = "water", home = water, shore_reach = 16}) until pumps
      result = power_spot(e.surface, e.force, pumps, e.position) or result
    end
    result.name, result.position, result.distance = args.name, util.pos(water), math.floor(d)
    result.shore = shore and util.pos(shore)
    return {found = {result}}
  end
  -- What it has itself, then the base's own makers, stores and ghosts; an item the ground never gives may still be answered by them.
  local held, base = index_view.held(rec, args.name), index_view.report(rec, args.name)
  local turrets = turrets_said(rec, args.name)
  local ok, result = pcall(natural, rec, args)
  if not ok then
    if not (base and type(result) == "table" and result.expected) then
      local failed = not base and type(result) == "table" and result.expected
      local how = failed and in_starter(rec, args.name)
      local launch = failed and not how and sources.launch_text(args.name)
      if failed and not how and not launch then how = not off_world(rec, args.name) and how_made(rec, args.name) end
      local text = launch and (args.name .. ": " .. launch)
        or how and ("No " .. args.name .. " around, and nothing of the base's makes or stores it: " .. how)
      if (held or turrets) and failed then return {held = held, note = text or result.message, turrets = turrets} end
      if text then util.fail(text) end
      error(result, 0)
    end
    base.held, base.turrets = held, turrets
    return base
  end
  for k, v in pairs(base or {}) do result[k] = v end
  result.held = held
  result.turrets = turrets
  return result
end

-- Pings from players it listens to and the force's map tags near the engineer; action ping, tag, untag place its own (marks.lua).
tools.marks = function(rec, args)
  if args.action == nil or args.action == "list" then return marks.list(rec) end
  return marks.put(rec, args)
end

-- The engineer's memory (memory.lua). Whoever may talk to it may set, change and forget what it remembers (chests, vehicles, places, ships, orders):
-- the remedy for misuse is taking the permission away, so the owner is told in one line who did what (memory.told) and every entry keeps `by`. The
-- app only makes sure an order or a forget follows somebody's message in the same turn. A note of its own is free. When nobody who can be
-- answered is asking ("lapsed": the guest left, or isn't allowed any more) it sets nothing.
tools.memory = function(rec, args)
  local action = args.action or "list"
  local function spot()
    if args.x == nil and args.y == nil then return nil end
    return {x = number_arg(args, "x"), y = number_arg(args, "y")}
  end
  if action == "list" then
    local out = memory.list(rec)
    out.held = stop_holds(rec)
    return out
  end
  if action == "get" then
    if args.name == nil and args.role == nil and args.id == nil then util.fail("get needs name (or role, or id)") end
    return memory.get(rec, args.name or args.role, args.id)
  end
  local sets = action == "chest" or action == "vehicle" or action == "place" or action == "order" or action == "note" or action == "forget"
    or (action == "ship" and type(args.name) == "string")
  local by, state = util.asker_name(rec)
  if sets and state == "lapsed" then
    util.fail("Nobody I can answer is asking me now (the one who asked left, or may not talk to me any more): wait for their next message")
  end
  if action == "chest" then
    local at = spot()
    if not at then util.fail("chest needs x, y: the chest that was pointed at") end
    -- (Every chest the point covers, as the ping's "N of your chests" counts them: a ping is never exactly on one.)
    local done, left = memory.designate_at(rec, at, args.role, {name = args.name, instead = args.instead == true, by = by})
    local chest, c = done[1].entity, done[1].entry
    local what = #done > 1 and (#done .. " chests round " .. geometry.short_text(at)) or ("the " .. chest.name .. " at " .. geometry.short_text(chest.position))
    memory.told(rec, by, "gave me " .. what .. " as my " .. c.role .. " chest" .. (#done > 1 and "s" or ""))
    local same = memory.count(rec, c.role)
    local out = {remembered = c.role .. " chest", id = c.id, name = c.name, chest = chest.name, position = util.pos(chest.position),
      chests = #done > 1 and #done or nil, named = #done > 1 and c.name and "the name is the nearest chest's" or nil,
      contents = util.contents(chest.get_inventory(defines.inventory.chest)),
      same_role = same > 1 and (same .. " " .. c.role .. " chests now: all are used") or nil}
    if #left > 0 then
      local where = {}
      for i, x in ipairs(left) do where[i] = geometry.short_text(x.position) end
      out.left_out = #left .. " of the " .. (#done + #left) .. " chests there are NOT remembered, no room (at most " .. memory.MAX_CHESTS ..
        " a planet): " .. table.concat(where, ", ") .. ". For those, have others forgotten (memory action=forget id=N), then call this again."
    end
    local worked = 0
    for _, x in ipairs(done) do if put_away.worked(x.entity) then worked = worked + 1 end end
    if worked > 0 then
      out.note = (worked == #done and "A loader or arm works on it" or ("A loader or arm works on " .. worked .. " of them")) ..
        ": I take from there but won't put things in."
    end
    if c.role == "storage" and worked == 0 then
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
    local v = memory.set_vehicle(rec, memory.vehicle_at(rec, spot()), args.name, by)
    memory.told(rec, by, "gave me the " .. v.entity_name .. " \"" .. v.label .. "\"")
    return {remembered = v.label, id = v.id, vehicle = v.entity_name, position = util.pos(v.entity.position)}
  end
  if action == "ship" then
    -- The ship it travels on. With no name, the ships there are and which is remembered.
    if type(args.name) ~= "string" then
      local mine = ship.remembered(rec)
      return {remembered = mine and mine.name or nil, ships = ship.list(rec),
        note = "Many ships can't carry a passenger (no hub to land in, no thrusters): never pick one yourself; the one who asks says which is yours."}
    end
    local p, why = ship.find(rec, args.name)
    if not p then util.fail(why) end
    memory.set_ship(rec, p, by)
    memory.told(rec, by, "named " .. p.name .. " as the ship I travel on")
    return {remembered = "ship " .. p.name, where = ship.where(p)}
  end
  if action == "place" then
    if type(args.name) ~= "string" then util.fail("place needs name") end
    local p = memory.set_place(rec, args.name, spot() or rec.entity.position, rec.entity.surface.name, by, tonumber(args.radius), args.take == false)
    memory.told(rec, by, (p.no and "told me not to take from \"" or "named a place \"") .. p.name .. "\" at " .. geometry.short_text(p))
    local n = #memory.place_chests(rec, p)
    return {remembered = p.name, id = p.id, position = util.pos(p), surface = p.surface,
      chests = p.no and "not to take from, nor to ask about again: until you forget this place, or give it without take false"
        or n > 0 and n .. " of your force's stand there: you take from them from now on without asking" or nil}
  end
  if action == "order" or action == "note" then
    -- (An order and a note keep who asked: a guest's words stay theirs in later turns.)
    -- (`keep`: a standing order to keep the labs and/or burners round x, y (home by default) fed: auto/autopilot_keep.lua.)
    local keep, text = nil, args.text
    if action == "order" and args.keep then
      local at = spot() or locate.base(rec, (util.asking(rec))) or locate.home_or_spawn(rec)
      keep = {what = args.keep, x = at.x, y = at.y, r = math.max(args.radius or 60, 5)}
      text = text or ("keep the " .. (args.keep == "both" and "labs and burners" or args.keep) .. " fed within " .. keep.r .. " tiles of " .. geometry.short_text(at))
    end
    local e, took = memory.add(rec, action, text, args.name, args.replace, by, keep)
    if action == "order" then memory.told(rec, by, "gave me a standing order: " .. e.text) end
    return {remembered = e.text, id = e.id, note = took}
  end
  if action == "forget" then
    local at = spot()
    if args.id == nil and args.name == nil and not at then util.fail("forget needs id (from the list), name, or x, y (a chest)") end
    if not memory.forget(rec, args.id, args.name, at) then util.fail("Nothing remembered with that id, name or position; see memory action list") end
    memory.told(rec, by, "made me forget " .. (args.name and ("\"" .. args.name .. "\"") or (args.id and ("entry #" .. args.id)) or ("the chest at " .. geometry.short_text(at))))
    return {forgotten = args.id or args.name or at}
  end
  util.fail("action must be list, get, chest, vehicle, place, order, note, ship or forget")
end

tools.inventory = function(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  return {inventory = util.contents(main), free_slots = main.count_empty_stacks(), total_slots = #main,
    weapons = defense.h.weapons_text(e), crafting_queue = crafts.size(rec),
    base_surplus = base_surplus(rec)}
end
