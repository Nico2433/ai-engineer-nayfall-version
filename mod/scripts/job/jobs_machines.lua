-- Job part, machine probes: what a furnace or assembler is making, blocked outputs, drills feeding it, keep_waiting, take_out.
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local containers = require("scripts.core.containers")
local jobs_find = require("scripts.job.jobs_find")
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

-- Whether a drill feeds `machine` something that ends up as `item` there: a chest filled with that ore
-- (or coal, stone), or a furnace smelting it. Counts before the first ore has arrived.
-- Whether drill `d`, which feeds `machine`, gives it something that ends up as `item` there.
local function drill_gives(machine, d, item)
  local ore = d.mining_target
  if not (ore and ore.valid) then
    ore = machine.surface.find_entities_filtered{type = "resource", position = d.position, radius = 1}[1]
  end
  local drop = ore and ore.prototype.mineable_properties.products
  local product = drop and drop[1] and drop[1].name
  return product == item or (product and smelter.is(machine) and smelts_into(machine.force, product) == item)
end

local function fed_by_drill(machine, item)
  if not smelter.is(machine) and machine.type ~= "container" then return false end
  for _, d in ipairs(machine.surface.find_entities_filtered{type = "mining-drill", force = machine.force,
      position = machine.position, radius = 5}) do
    if util.drill_target(d) == machine and drill_gives(machine, d, item) then return true end
  end
  return false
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
  for _, p in ipairs(recipe.products) do
    if p.name == item then return crafts * (p.amount or p.amount_max or 1) end
  end
  return 0
end

-- `inside` (take): wait only for what the machine can make of what was in it when the engineer got there. One an inserter
-- keeps fed never stops, and is somebody's production: what is ready is taken and the job goes on (`job.still_made`).
local function keep_waiting(job, machine, item, wanted, inside)
  local ready = takeable(machine, item)
  if ready >= wanted then return false end
  -- (products_finished exists on crafting machines only: a tower or a chest has none and reading it raises.)
  local crafts = machine.type == "furnace" or machine.type == "assembling-machine"
  local mark = ready + (crafts and machine.products_finished or 0)
  local kw = job.wait_facts
  if not (kw and kw.unit == machine.unit_number and kw.item == item and kw.mark == mark and game.tick - kw.tick < KEEP_EVERY) then
    kw = {unit = machine.unit_number, item = item, mark = mark, tick = game.tick, alive = false}
    if not output_blocked(machine, item) then
      local recipe = making(machine, item)
      if recipe or fed_by_drill(machine, item) then
        kw.alive = true
        if inside and recipe and not (job.most and job.most.unit == machine.unit_number and job.most.item == item) then
          local n = from_inside(machine, item, recipe)
          job.most = {unit = machine.unit_number, item = item, count = n and ready + n}
        end
        -- Two crafts' time without one finishing counts as stalled (at least 20 s: a burner drill's ore comes
        -- every 4 s, and the first takes a moment).
        kw.stall = math.max(recipe and math.ceil(recipe.energy / machine.crafting_speed * 120) + 60 or 0, 20 * 60)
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
  if mark ~= job.finished then job.finished, job.progress_at = mark, game.tick end
  job.wait_from = job.wait_from or game.tick
  return game.tick - job.progress_at < kw.stall and game.tick - job.wait_from < WAIT_TICKS
end

-- Moves up to `count` of `item` from a building into the engineer's inventory, each item's state kept (a
-- machine's output first, util.move_from); returns how many.
local function take_out(e, target, item, count, quality)
  if count <= 0 then return 0 end
  storage.own_rev = (storage.own_rev or 0) + 1 -- (what the own tier's kept answers say is out of date)
  return util.move_from(target, e.get_main_inventory(), item, quality, count)
end

P.WAIT_TICKS = WAIT_TICKS
P.drill_gives = drill_gives
P.fed_by_drill = fed_by_drill
P.keep_waiting = keep_waiting
P.making = making
P.output_blocked = output_blocked
P.short_input = short_input
P.take_out = take_out
P.takeable = takeable

return P
