-- Job part, machine probes: what a furnace or assembler is making, blocked outputs, drills feeding it, keep_waiting.
local rates = require("scripts.core.rates")
local drills = require("scripts.core.drills")
local smelter = require("scripts.core.smelter")
local status = require("scripts.core.status")
local containers = require("scripts.core.containers")
local jobs_find = require("scripts.job.jobs_find")
local feeders = require("scripts.core.feeders")
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local base_supply = require("scripts.job.base_supply")
local feed = require("scripts.job.feed")
local smelts_into = jobs_find.smelts_into

local P = {}

-- `recipe` when `item` is among its products.
local function makes(recipe, item)
  for _, p in ipairs(recipe and recipe.products or {}) do
    if p.name == item then return recipe end
  end
end

-- The recipe a furnace or assembler is making `item` with: crafting it now, or (a furnace just given ore
-- starts on its next update) fueled with its ore in.
local function making(machine, item)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine")) then return nil end
  if machine.is_crafting() then return makes(machine.get_recipe(), item) end
  if not smelter.is(machine) then return nil end
  -- Out of fuel: an empty slot with nothing burning (a single coal leaves the slot at once to burn).
  local fuel = machine.get_fuel_inventory()
  if fuel and fuel.is_empty() and not (machine.burner and machine.burner.remaining_burning_fuel > 0) then return nil end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  for _, stack in ipairs(input and input.get_contents() or {}) do
    for _, name in ipairs(smelter.by_input(stack.name)) do
      local r = machine.force.recipes[name]
      -- (The full amount of the ingredient, not just its name: one stone left over can't start a two-stone craft.)
      if r and r.enabled and stack.count >= (r.ingredients[1].amount or 1) and makes(r, item) then return r end
    end
  end
end

-- A furnace holding some of what `item` is smelted from, less than one craft needs ("1 stone left; insert 1 more for the
-- next brick"), or nil. The leftover isn't being worked on (`making` wants the full amount), and saying so tells what to do.
local function short_input(machine, item)
  if not (machine.valid and smelter.is(machine) and not machine.is_crafting()) then return nil end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  for _, stack in ipairs(input and input.get_contents() or {}) do
    for _, name in ipairs(smelter.by_input(stack.name)) do
      local r = machine.force.recipes[name]
      local ing = r and r.ingredients[1]
      if r and r.enabled and stack.count < (ing.amount or 1) then
        for _, p in ipairs(r.products or {}) do
          if p.name == item then
            return stack.count .. " " .. stack.name .. " left; insert " .. ((ing.amount or 1) - stack.count) .. " more for the next " .. item
          end
        end
      end
    end
  end
end

-- What fills a machine's output so the recipe making `item` can't finish ("12 peat"), or nil. Only when the
-- machine really makes `item`: an assembler's recipe, a furnace's current or previous recipe, or the smelting its
-- input is for (`making`); blocked when the output has no room for one of that recipe's products (a full
-- coproduct blocks too). A furnace that made peat from stromatolite remnants, then got gold ore, was reported
-- "still making the first one".
local function output_blocked(machine, item)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine")) then return nil end
  local output = machine.get_output_inventory()
  if not output or output.is_empty() then return nil end
  local recipe = makes(machine.get_recipe(), item)
  if not recipe and machine.type == "furnace" then
    local ok, prev = pcall(function() return machine.previous_recipe end)
    local name = ok and prev and prev.name
    if type(name) ~= "string" then name = name and name.name end
    recipe = name and makes(machine.force.recipes[name], item)
  end
  recipe = recipe or making(machine, item)
  if not recipe then return nil end
  local full = false
  for _, p in ipairs(recipe.products) do
    if p.type == "item" and not output.can_insert({name = p.name}) then full = true end
  end
  if not full then return nil end
  local parts = {}
  for _, stack in ipairs(output.get_contents()) do parts[#parts + 1] = stack.count .. " " .. stack.name end
  return #parts > 0 and table.concat(parts, ", ") or nil
end

-- What a machine or chest holds of `item` that can be taken: a machine's output, a chest's contents.
local function takeable(m, item)
  if containers.is_chest(m.type) then return m.get_item_count(item) end
  local output = m.get_output_inventory()
  return output and output.get_item_count(item) or 0
end

-- What drill `d` digs, as the item it gives; nil: none.
local function dug(d)
  local ore = d.mining_target
  if not (ore and ore.valid) then ore = drills.ore_under(d) end
  local drop = ore and ore.prototype.mineable_properties.products
  return drop and drop[1] and drop[1].name
end

-- Whether drill `d`, which feeds `machine` (a furnace or a chest), makes it a source of `item`: a chest of what the drill digs, a furnace
-- of what that smelts into and nothing else (the ore in it is never taken out). Counts before the first ore has arrived.
local function drill_gives(machine, d, item)
  local product = dug(d)
  if product and smelter.is(machine) then product = smelts_into(machine.force, product, machine) end
  return product ~= nil and product == item
end

local function fed_by_drill(machine, item)
  if not smelter.is(machine) and not containers.is_chest(machine.type) then return false end
  for _, d in ipairs(drills.feeders(machine)) do
    if drill_gives(machine, d, item) then return true end
  end
  return false
end

local BELTS = {"transport-belt", "underground-belt", "splitter"}
local SOURCES = {"container", "logistic-container", "linked-container", "infinity-container", table.unpack(BELTS)}

-- What is on its way into `machine`: what its drills dig, and what its inserters hold or pick up from.
local function coming(machine)
  local out = {}
  for _, d in ipairs(drills.feeders(machine)) do out[#out + 1] = dug(d) end
  for _, arm in ipairs((feeders.giving(machine, machine.force))) do
    if arm.type == "inserter" then
      if arm.held_stack.valid_for_read then out[#out + 1] = arm.held_stack.name end
      -- (By where it picks up: `pickup_target` isn't set for an arm that never had anywhere to drop into.)
      local from = util.standing_type(machine.surface, nil, SOURCES, arm.pickup_position, 0.1)
      if from and containers.is_chest(from.type) then
        for _, st in ipairs(from.get_inventory(defines.inventory.chest).get_contents()) do out[#out + 1] = st.name end
      elseif from then
        for i = 1, from.get_max_transport_line_index() do
          for _, st in ipairs(from.get_transport_line(i).get_contents()) do out[#out + 1] = st.name end
        end
      end
    end
  end
  return out
end

-- A furnace set by recipe with none set takes nothing, so what is on its way to it never gets in and nothing comes of waiting. One
-- `rec` may touch (its own, or pinged) is set to what makes `item` of that; nil then, and for any other machine. Else what to say.
local function unset(rec, machine, item)
  if not (machine.valid and smelter.by_recipe(machine) and not machine.get_recipe()) then return nil end
  for _, ore in ipairs(coming(machine)) do
    local name = smelter.recipe_for(machine.force, machine.prototype, ore)
    if name and makes(machine.force.recipes[name], item) then
      if base_supply.its_own(rec, machine) and feed.change_recipe(rec.entity, machine, name) then return nil end
      return "the " .. machine.name .. " at " .. geometry.short_text(machine.position) .. " has no recipe set: set it, or ping it"
    end
  end
end

-- A player waits at a furnace for the last plates instead of walking off with half. True while
-- `machine` is still making `item` toward `wanted` (or a drill keeps filling it) and keeps finishing
-- them (a furnace out of fuel or with a full output stops counting), for at most WAIT_TICKS.
local WAIT_TICKS = 30 * 60 * 60 -- a burner drill makes a plate every 4 s: 400 take 27 minutes

-- The expensive facts (is the output blocked, what is it making, does a drill feed it: recipe scans and a drill search) are read
-- again every KEEP_EVERY ticks and at once whenever the progress mark moves (a craft finishing is when an output fills, a drill's
-- ore arriving is when a chest does); what ends the wait (enough ready, a stall) is read every tick.
local KEEP_EVERY = 10

-- How much of `item` comes of what is in `machine` now: its input and the craft under way. Nil when a drill fills it: that
-- goes on for as long as it is waited on.
local function from_inside(machine, item, recipe)
  if fed_by_drill(machine, item) then return nil end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  local crafts
  for _, ing in ipairs(recipe.ingredients) do
    if ing.type == "item" then
      local n = math.floor(input.get_item_count(ing.name) / ing.amount)
      crafts = math.min(crafts or n, n)
    end
  end
  crafts = (crafts or 0) + (machine.is_crafting() and 1 or 0)
  -- (Productivity's extra ones too; the float's last place isn't one short.)
  return math.floor(crafts * rates.yield(recipe, item, rates.standing_bonus(machine, recipe)) + 0.001)
end

-- How many of `item`, `want` at most, waiting at `machine` brings: all of them where a drill goes on filling it, or arms that keep up with it (two
-- crafts' worth lies ready in it, and more is coming), else what comes of what is in it. (Three ore in a furnace were counted on for fifty plates.)
local function brings(machine, item, want)
  local recipe = making(machine, item)
  if not recipe then return fed_by_drill(machine, item) and want or 0 end
  local n = from_inside(machine, item, recipe)
  if not n or n >= want then return want end
  local input, takes = machine.get_inventory(defines.inventory.crafter_input), {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "item" and input.get_item_count(i.name) < 2 * i.amount then return n end
    takes[i.name] = true
  end
  for _, name in ipairs(coming(machine)) do
    if takes[name] then return want end
  end
  return n
end

-- The recipe for `item` of an assembler between crafts, when all it is short of for the next is on its way: in an arm's hand, or
-- where the arm picks up. Nil otherwise, and with nothing short (what stands then isn't waiting for more).
local function between_crafts(machine, item)
  local recipe = machine.type == "assembling-machine" and makes(machine.get_recipe(), item)
  if not recipe then return nil end
  local there, short = {}, false
  for _, name in ipairs(coming(machine)) do there[name] = true end
  for _, ing in ipairs(recipe.ingredients) do
    if ing.type == "fluid" then
      if machine.get_fluid_count(ing.name) < ing.amount then return nil end
    elseif machine.get_item_count(ing.name) < ing.amount then
      if not there[ing.name] then return nil end
      short = true
    end
  end
  return short and recipe or nil
end

-- The same by tick `till`, for who waits no longer (arming): as far as its crafts get by then at the speed its power allows, and nothing
-- of a machine that stands (no power, no fuel) or that an arm empties (each is gone before it can be taken). An assembler between crafts
-- with its next on the way gives that one.
local function brings_by(machine, item, want, till)
  local recipe, between = making(machine, item), nil
  if not recipe then
    between = between_crafts(machine, item)
    recipe = between
  end
  if not recipe or feeders.emptied(machine) then return 0 end
  -- (A brownout only slows it: `cause` says "has no power" of that too.)
  local pace = smelter.pace(machine)
  if pace <= 0 or smelter.stalled(machine) or smelter.cause(machine) and status.kind(machine.status) ~= "power" then return 0 end
  local crafts = math.floor((till - game.tick) / (recipe.energy / (machine.crafting_speed * pace) * 60) + machine.crafting_progress)
  if between then crafts = math.min(crafts, 1) end
  local n = math.floor(crafts * rates.yield(recipe, item, rates.standing_bonus(machine, recipe)) + 0.001)
  return math.min(between and want or brings(machine, item, want), n)
end

-- `inside` (take): wait only for what the machine can make of what was in it when the engineer got there. One an inserter
-- keeps fed never stops, and is somebody's production: what is ready is taken and the job goes on (`job.still_made`).
local function keep_waiting(rec, job, machine, item, wanted, inside)
  job.no_recipe = nil
  local ready = takeable(machine, item)
  if ready >= wanted then return false end
  job.no_recipe = unset(rec, machine, item)
  if job.no_recipe then return false end
  -- (products_finished exists on crafting machines only: a tower or a chest has none and reading it raises.)
  local crafts = machine.type == "furnace" or machine.type == "assembling-machine"
  local mark = ready + (crafts and machine.products_finished or 0)
  local kw = job.wait_facts
  if not (kw and kw.unit == machine.unit_number and kw.item == item and kw.mark == mark and game.tick - kw.tick < KEEP_EVERY) then
    kw = {unit = machine.unit_number, item = item, mark = mark, tick = game.tick, alive = false}
    if not output_blocked(machine, item) then
      local recipe = making(machine, item) or between_crafts(machine, item)
      if recipe or fed_by_drill(machine, item) then
        kw.alive = true
        if inside and recipe and not (job.most and job.most.unit == machine.unit_number and job.most.item == item) then
          local n = from_inside(machine, item, recipe)
          job.most = {unit = machine.unit_number, item = item, count = n and ready + n}
        end
        kw.stall = smelter.patience(machine, recipe)
      end
    end
    job.wait_facts = kw
  end
  if not kw.alive then return false end
  if job.most and job.most.count and ready >= job.most.count then
    job.still_made = true
    return false
  end
  -- Progress: crafts finishing, or more ready (a chest a drill fills).
  if mark ~= job.finished then
    if job.finished then job.gave_at = game.tick end
    job.finished, job.progress_at = mark, game.tick
  end
  job.wait_from = job.wait_from or game.tick
  return game.tick - job.progress_at < kw.stall and game.tick - job.wait_from < WAIT_TICKS
end

P.WAIT_TICKS = WAIT_TICKS
P.drill_gives = drill_gives
P.fed_by_drill = fed_by_drill
P.unset = unset
P.keep_waiting = keep_waiting
P.making = making
P.brings, P.brings_by, P.between_crafts = brings, brings_by, between_crafts
P.output_blocked = output_blocked
P.short_input = short_input
P.takeable = takeable

return P
