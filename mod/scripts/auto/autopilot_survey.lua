-- What the engineer has built, by role: adopt (saves from before buildings were tracked), fuel/ore_under helpers and survey (rec.built -> counts, burners, furnaces, science units...).

local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local drills = require("scripts.core.drills")
local smelter = require("scripts.core.smelter")
require("scripts.job.jobs")
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local goals = require("scripts.production.goals")
local ap_core = require("scripts.auto.autopilot_core")
local by_type = require("scripts.core.built")
local barred = require("scripts.job.jobs_supply").barred
local DRILL = ap_core.DRILL
local PACK = ap_core.PACK
local GEAR = ap_core.GEAR
local state = ap_core.state
local P = {}

local TRACKED = {"mining-drill", "furnace", "container", "boiler", "generator", "lab", "offshore-pump", "electric-pole",
  "pipe", "assembling-machine", "inserter"}

-- Saves from before the engineer's buildings were tracked: adopt the buildings near it that no player
-- built. Only with a single engineer, since otherwise there's no telling whose they are.
local function adopt(rec)
  rec.adopted = true
  if table_size(storage.engineers) > 1 then return end
  local e = rec.entity
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = 128, force = e.force, type = TRACKED}) do
    if not entity.last_user and entity.unit_number and not entity.name:find("^crash%-site") then
      by_type.add(rec, entity)
    end
  end
end

local function fuel(entity)
  local inventory = entity.get_fuel_inventory()
  return inventory and inventory.get_item_count() or 0
end

-- The first ore in a drill's mining area (nil: none). Kept per drill with the resource it was read from, and read again when that
-- one is gone: the area's search is what a base with hundreds of drills paid for at every look.
local function ore_under(drill)
  storage.drill_ore = storage.drill_ore or {}
  local unit, p = drill.unit_number, drill.position
  local kept = storage.drill_ore[unit]
  if kept and kept.resource.valid and kept.x == p.x and kept.y == p.y then return kept.name end
  local found = drills.ore_under(drill)
  storage.drill_ore[unit] = found and {resource = found, name = found.name, x = p.x, y = p.y} or nil
  return found and found.name
end

local function add(w, k, entity)
  w.count[k] = (w.count[k] or 0) + 1
  w.first[k] = w.first[k] or entity
end

local function planned(name, t)
  local p = name and prototypes.entity[name]
  return p and p.type == t
end

-- The engineer's buildings by role. count["pair:iron-ore"] is the number of iron drills feeding a furnace,
-- count["loop:coal"] the coal drills in loops (drills feeding each other round in a circle),
-- count["ring:coal"] the loops of four, count["chest:stone"] stone drills into a chest, count.steam the
-- steam engines, count.lab the labs with power and count.science the assemblers making science for a lab.
-- Drills feeding drills that don't come round in a circle (a ring built wrong) are `broken`.
local function key_of(p) return math.floor(p.x) .. "," .. math.floor(p.y) end

-- Which of `burners` are refueled by hand. Not those still holding fuel that something else feeds: an inserter keeps only a few coal in
-- a boiler, always under BOILER_LOW, so a boiler on the belt (`belt_fed`: unit numbers) was topped up by hand over and over; a goal's
-- belt line (belt_line.lua) is the same, its furnaces get fuel off the belt by burner inserters, and burner inserters taking from or
-- onto a belt fuel themselves from what they carry; a farm's seed loop is fed by its own arms. Each only once it's empty (ran dry).
local function hand_fed(rec, burners, inserters, belt_fed)
  local loops -- (whether any farm has a seed loop: asked once, and only when needed)
  local function looped(b)
    if loops == nil then loops = goals.has_loops(rec) end
    return loops and goals.loop_tower(rec, b.name, b.position)
  end
  for _, inserter in ipairs(inserters) do
    if inserter.get_fuel_inventory() then
      local from, drop = inserter.pickup_target, inserter.drop_target
      if (from and from.type == "transport-belt") or (drop and drop.type == "transport-belt") then
        belt_fed[inserter.unit_number] = true
        if from and from.type == "transport-belt" and drop and (smelter.is(drop) or drop.type == "mining-drill") and drop.unit_number then belt_fed[drop.unit_number] = true end
      end
    end
  end
  local kept = {}
  for _, b in ipairs(burners) do
    if not ((belt_fed[b.unit_number] or looped(b)) and fuel(b) > 0) then kept[#kept + 1] = b end
  end
  return kept
end

-- The boilers a powered inserter feeds from a belt, by unit number.
local function belt_boilers(inserters)
  local out = {}
  for _, inserter in ipairs(inserters) do
    local from, drop = inserter.pickup_target, inserter.drop_target
    if from and from.type == "transport-belt" and drop and drop.type == "boiler" and inserter.is_connected_to_electric_network() then
      out[drop.unit_number] = true
    end
  end
  return out
end

-- What a prototype says of a building, by name (the same for every one of them).
local burners_by_name, recyclers = {}, {}
local function burns(name)
  local v = burners_by_name[name]
  if v == nil then v = prototypes.entity[name].burner_prototype ~= nil burners_by_name[name] = v end
  return v
end
local function recycles(name)
  local v = recyclers[name]
  if v == nil then v = prototypes.entity[name].crafting_categories.recycling == true recyclers[name] = v end
  return v
end

local SUPPLY = 2 * 60 * 60 -- (a science assembler that made nothing for this long, and isn't at work, gives nobody packs)

-- The labs the science assemblers `units` give packs now, by unit number: the one answer to "does this lab get its red science
-- by itself". An assembler merely standing there, out of plates, supplies nobody.
local function red_labs(rec, units)
  local was, now, out = state(rec).red_made or {}, {}, {}
  for _, unit in ipairs(units) do
    local asm = unit.asm
    local done, seen = asm.products_finished, was[asm.unit_number]
    if not seen then seen = {done = done} elseif seen.done ~= done then seen = {done = done, tick = game.tick} end
    now[asm.unit_number] = seen
    if asm.status == defines.entity_status.working or asm.status == defines.entity_status.low_power
        or seen.tick and game.tick - seen.tick < SUPPLY then
      for _, lab in ipairs(unit.labs) do out[lab] = true end
    end
  end
  state(rec).red_made = now
  return out
end

local function survey(rec)
  local w = {count = {}, first = {}, burners = {}, loop_drills = {}, loop_pairs = {}, furnaces = {}, chests = {}, unfed = {}, orphans = {},
    labs = {}, broken = {}, poles = {}, inserters = {}, burner_pairs = {}, dry_pairs = {}, turrets = {}, packs = {}, science = {},
    electric_pairs = {}, plate_chests = {}, line_furnaces = {}}
  local fed, links = {}, {}
  -- The ore lines' own parts (ore_lines below): their drills, furnaces and plate chests.
  local lines = (rec.auto and rec.auto.ore_plan) or {}
  local line_at = lines.parts or {}
  -- (And what stands of a layout being replaced, until the new one is built.)
  local old = rec.auto and rec.auto.old_lines
  if old then
    local both = {}
    for k, v in pairs(old.parts or {}) do both[k] = v end
    for k, v in pairs(line_at) do both[k] = v end
    line_at = both
  end
  local entities, kinds, names = by_type.surveyed(rec)
  local cells -- (goals.cell_lookup: made when a furnace is first asked about)
  local function cell_recipe(furnace)
    cells = cells or goals.cell_lookup(rec)
    return cells(furnace.position)
  end
  for id, entity in pairs(entities) do
    local t, name = kinds[id], names[id]
    -- (Its chest made a logistic one is fed and emptied like any.)
    if t == "logistic-container" then t = "container" end
    if not entity.valid then
      by_type.remove(rec, id)
    -- (By its type: a player's upgrade leaves it the lines' part.)
    elseif next(line_at) and planned(line_at[key_of(entity.position)], t) then
      if smelter.is_kind(t, name) then w.line_furnaces[#w.line_furnaces + 1] = entity
      elseif t == "container" then
        if not barred(rec, entity) then w.plate_chests[#w.plate_chests + 1] = entity end
      elseif t == "electric-pole" then w.poles[#w.poles + 1] = entity
      elseif t == "inserter" then w.inserters[#w.inserters + 1] = entity end
    elseif t == "mining-drill" and burns(name)
        and util.drop_belt(entity) then
      -- A burner drill onto a belt (a goal's belt line, belt_line.lua): only refueled, while it has ore.
      if ore_under(entity) then w.burners[#w.burners + 1] = entity end
    elseif t == "mining-drill" and name ~= DRILL then
      -- Electric drills feed a belt (the coal line) or a furnace (a pair that replaced a burner one, which
      -- counts toward the pairs the same way).
      local target = util.drill_target(entity)
      local belt = util.drop_belt(entity)
      if belt and entity.is_connected_to_electric_network() then
        w.belt_drills = (w.belt_drills or 0) + 1
      elseif target and smelter.is(target) then
        local ore = ore_under(entity)
        -- (One drill sets a furnace's recipe, the first; a goal's furnace has the goal's.)
        if not fed[target.unit_number] and not cell_recipe(target) then
          if smelter.by_recipe(target) then jobs_place_spot.set_furnace(entity, (rec.built or {})[target.unit_number] == target) end
        end
        fed[target.unit_number] = true
        if ore then add(w, "pair:" .. ore, entity) end
        w.electric_pairs[#w.electric_pairs + 1] = {drill = entity, furnace = target, ore = ore}
      elseif target and containers.is_chest(target.type) and ore_under(entity) == "coal" then
        -- The coal mine: electric drills filling chests the engineer takes coal from.
        w.mine_drills = (w.mine_drills or 0) + 1
        w.mine_chests = w.mine_chests or {}
        if not barred(rec, target) then w.mine_chests[#w.mine_chests + 1] = target end
        -- (And its parts, which the coal belt growing over the coal may move: mine_parts' pole beside it.)
        w.mine_parts = w.mine_parts or {}
        w.mine_parts[#w.mine_parts + 1] = entity
        w.mine_parts[#w.mine_parts + 1] = target
        local pole = util.standing_type(entity.surface, nil, "electric-pole", {entity.position.x + 2, entity.position.y}, 0.3)
        if pole then w.mine_parts[#w.mine_parts + 1] = pole end
      elseif target and containers.is_chest(target.type) and not barred(rec, target) then
        -- The stone drill's electric replacement.
        local ore = ore_under(entity)
        if ore then add(w, "chest:" .. ore, entity) end
      end
    elseif t == "mining-drill" and util.drill_target(entity) and smelter.is(util.drill_target(entity))
        and cell_recipe(util.drill_target(entity)) then
      -- A goal line's drill (lines.lua): only refueled, never counted as the build order's pairs.
      w.burners[#w.burners + 1] = entity
    elseif t == "mining-drill" then
      local ore = ore_under(entity)
      local target = util.drill_target(entity)
      local kind = target and ((smelter.is(target) and "pair") or (containers.is_chest(target.type) and "chest")) or nil
      local first = target and target.unit_number and not fed[target.unit_number]
      if target and target.unit_number then fed[target.unit_number] = true end
      if ore and target and target.type == "mining-drill" then
        links[entity.unit_number] = {drill = entity, target = target, ore = ore}
      elseif ore and kind == "chest" and barred(rec, target) then
        -- (What it digs is somebody else's: refueled, and no outlet of the engineer's.)
      elseif ore and kind then
        add(w, kind .. ":" .. ore, entity)
        if kind == "pair" and first and smelter.by_recipe(target) then jobs_place_spot.set_furnace(entity, (rec.built or {})[target.unit_number] == target) end
        if kind == "pair" then w.burner_pairs[#w.burner_pairs + 1] = {drill = entity, furnace = target, ore = ore, kind = "pair"}
        else w.burner_pairs[#w.burner_pairs + 1] = {drill = entity, chest = target, ore = ore, kind = "chest"} end
      elseif ore then
        w.unfed[#w.unfed + 1] = {drill = entity, ore = ore}
      elseif kind == "pair" then
        w.dry_pairs[#w.dry_pairs + 1] = {drill = entity, furnace = target}
      end
      -- Loop drills fuel each other (below); a drill with its ore used up needs nothing.
      if ore and not links[entity.unit_number] then w.burners[#w.burners + 1] = entity end
    elseif t == "electric-pole" then
      w.poles[#w.poles + 1] = entity
    elseif t == "ammo-turret" then
      w.turrets[#w.turrets + 1] = entity
    elseif t == "assembling-machine" and not smelter.is_kind(t, name) then
      local recipe = entity.get_recipe()
      if recipe and recipe.name == PACK then w.packs[#w.packs + 1] = entity end
      -- (A burner assembler, Lignumis's: refueled like the furnaces.)
      if burns(name) then w.burners[#w.burners + 1] = entity end
      -- A machine smelting by hand (hand_smelt: Obsidiax's foundry): collected from like a furnace.
      local at = recipe and state(rec).hand_spots and state(rec).hand_spots[recipe.name]
      if at and key_of(at) == key_of(entity.position) then w.furnaces[#w.furnaces + 1] = entity end
    elseif t == "inserter" then
      w.inserters[#w.inserters + 1] = entity
      -- A burner inserter (a burner goal's cells) is refueled like the furnaces it feeds.
      if burns(name) then w.burners[#w.burners + 1] = entity end
    elseif smelter.is_kind(t, name) and cell_recipe(entity) then
      -- A goal's furnace (steel, bricks): fueled here, fed and emptied by its goal, never given a drill.
      if burns(name) then w.burners[#w.burners + 1] = entity end
    elseif t == "furnace" and recycles(name) then
      -- (A recycler, salvage.lua's: no fuel, no ore, never given a drill.)
    elseif smelter.is_kind(t, name) then
      -- (An electric one burns nothing: it was offered coal three times, set aside, and that said.)
      if burns(name) then w.burners[#w.burners + 1] = entity end
      w.furnaces[#w.furnaces + 1] = entity
    elseif t == "container" then
      if not barred(rec, entity) then w.chests[#w.chests + 1] = entity end
    elseif t == "boiler" then
      w.burners[#w.burners + 1] = entity
    elseif t == "generator" then
      w.engine = w.engine or entity
      w.count.steam = (w.count.steam or 0) + 1
    elseif t == "lab" then
      if entity.is_connected_to_electric_network() then
        w.labs[#w.labs + 1] = entity
        w.count.lab = (w.count.lab or 0) + 1
      elseif burns(name) then
        -- A burner lab (Lignumis's wood lab): goals' research uses it (cells.lab_for), maintenance fuels it;
        -- the build order's lab steps still count only powered ones.
        w.burner_labs = w.burner_labs or {}
        w.burner_labs[#w.burner_labs + 1] = entity
        w.burners[#w.burners + 1] = entity
      end
    end
  end
  for _, furnace in ipairs(w.furnaces) do
    if not fed[furnace.unit_number] then w.orphans[#w.orphans + 1] = furnace end
  end
  -- Follow each drill's output round: back to itself means a loop (of that many drills).
  for _, link in pairs(links) do
    local cur, len = link.target, 1
    while cur and cur ~= link.drill and len <= 8 do
      local nxt = cur.unit_number and links[cur.unit_number]
      cur, len = nxt and nxt.target, len + 1
    end
    if cur == link.drill then
      add(w, "loop:" .. link.ore, link.drill)
      w.loop_drills[#w.loop_drills + 1] = link.drill
      -- A pair facing each other side by side (the first loop), by its west drill: a ring grows from it.
      local t = link.target
      if len == 2 and t.position.y == link.drill.position.y and t.position.x == link.drill.position.x + 2 then
        w.loop_pairs[#w.loop_pairs + 1] = {west = link.drill, east = t, ore = link.ore}
      end
      if len == 4 then
        w.ring_drills = (w.ring_drills or 0) + 1
        w.first["ring:" .. link.ore] = w.first["ring:" .. link.ore] or link.drill
        w.count["ring:" .. link.ore] = math.floor(w.ring_drills / 4)
      end
    else
      w.broken[#w.broken + 1] = link.drill
    end
  end
  -- Red science: each science assembler an inserter takes from into a lab, all on power, is a unit
  -- (w.science), with what feeds it: a gear assembler by inserter, and a chest of copper plates by inserter
  -- (the gear assembler has its own chest of iron plates). count.science once there's one, count.science_gears
  -- once the first gets gears from an assembler, and science_units how many there are.
  local by_unit = {}
  for _, inserter in ipairs(w.inserters) do
    local from, drop = inserter.pickup_target, inserter.drop_target
    if from and from.type == "assembling-machine" and drop and drop.type == "lab" and from.is_connected_to_electric_network() then
      local recipe = from.get_recipe()
      if recipe and recipe.name == PACK then
        local unit = by_unit[from.unit_number]
        if not unit then
          unit = {asm = from, labs = {}}
          by_unit[from.unit_number] = unit
          w.science[#w.science + 1] = unit
        end
        unit.labs[#unit.labs + 1] = drop.unit_number
      end
    end
  end
  local gear_chests = {}
  for _, inserter in ipairs(w.inserters) do
    local from, drop = inserter.pickup_target, inserter.drop_target
    local unit = drop and drop.unit_number and by_unit[drop.unit_number]
    if unit and from and containers.is_chest(from.type) then unit.chest = from end
    if unit and from and from.type == "assembling-machine" then
      local recipe = from.get_recipe()
      if recipe and recipe.name == GEAR and from.is_connected_to_electric_network() and inserter.is_connected_to_electric_network() then
        unit.gear = from
      end
    end
    if from and containers.is_chest(from.type) and drop and drop.type == "assembling-machine" then
      local recipe = drop.get_recipe()
      if recipe and recipe.name == GEAR then gear_chests[drop.unit_number] = from end
    end
  end
  for _, unit in ipairs(w.science) do
    unit.gear_chest = unit.gear and gear_chests[unit.gear.unit_number]
  end
  w.red_labs = red_labs(rec, w.science)
  local first = w.science[1]
  w.assembler = first and first.asm or w.packs[1]
  if first then w.count.science = 1 end
  if first and first.gear then w.count.science_gears = 1 end
  w.count.science_units = #w.science
  -- The coal belt counts once a powered inserter takes from a belt into a boiler, with powered electric
  -- drills feeding a belt; belt_boilers is how many boilers it feeds.
  local belt_fed = w.belt_drills and belt_boilers(w.inserters) or {}
  if next(belt_fed) then
    w.count.coal_belt, w.belt_boilers = 1, table_size(belt_fed)
  end
  w.burners = hand_fed(rec, w.burners, w.inserters, belt_fed)
  by_type.prune(rec)
  return w
end

P.adopt = adopt
P.fuel = fuel
P.ore_under = ore_under
P.add = add
P.key_of = key_of
P.survey = survey
P.hand_fed = hand_fed
P.belt_boilers = belt_boilers
return P
