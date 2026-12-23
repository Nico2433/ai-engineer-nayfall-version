-- What is left on a bus's lines (docs/plans/bus-blocks.md, section 6). What the line does now decides: made (what the
-- force's machines give of the item, no more than the belts carrying it hold) less what the standing takers took over a
-- game minute (products_finished), less what our blocks not built yet will take, shared over the lines that stood backed up
-- at the mark (bus_meter): a line that isn't full has nothing to spare. A maker counts at what it really made over that
-- minute; only one that waited with its output full, was never short of anything and whose line is backed up counts at full
-- speed, so made is then "at least". What the takers could ask for at full speed is only told. The block's size comes from
-- this; its taps can't slow anyone whatever it says (bus_taps.lua). Stepped: a base has thousands of machines.
local sorted = require("scripts.core.sorted")
local bus_meter = require("scripts.production.bus_meter")

local M = {}

local AT_ONCE = 100 -- machines a step
M.TICKS = 3600 -- how long the takers are watched

-- The recipe a machine works on, or a furnace last worked on.
local function recipe_of(e)
  local r = e.get_recipe()
  if r then return r end
  if e.type ~= "furnace" then return nil end
  local last = e.previous_recipe
  local name = last and last.name
  if name and type(name) ~= "string" then name = name.name end
  return name and e.force.recipes[name]
end

-- `takes`: {item = items a second} our own planned blocks will take.
function M.start(surface, force, bus, takes)
  local on = {} -- item -> {capacity, lines = {index of bus.lines}}
  for n, l in ipairs(bus.lines) do
    local a, b = l.lanes.left, l.lanes.right
    for lane = 1, 2 do
      local item = lane == 1 and a or b
      if item then
        on[item] = on[item] or {capacity = 0, lines = {}}
        on[item].capacity = on[item].capacity + l.capacity_per_s / 2
        if lane == 1 or a ~= item then table.insert(on[item].lines, n) end
      end
    end
  end
  return {on = on, promised = takes or {}, made = {}, could = {}, asked = {}, taken = {}, smelted = {}, at = 1, pass = 1, watched = {},
    meter = bus_meter.start(surface, bus),
    machines = surface.find_entities_filtered{type = {"assembling-machine", "furnace"}, force = force}}
end

-- Whether a machine stands because what it made has nowhere to go: it could give more.
local function held(e)
  local s = e.status
  return s == defines.entity_status.full_output or s == defines.entity_status.waiting_for_space_in_destination
end

-- Whether a machine lacks what it needs to go on.
local function starved(e)
  local s = e.status
  return s == defines.entity_status.no_ingredients or s == defines.entity_status.item_ingredient_shortage or
    s == defines.entity_status.fluid_ingredient_shortage or s == defines.entity_status.no_fuel or s == defines.entity_status.no_power
end

-- First pass: what a machine could ask for, and where its count of crafts stands.
local function first(search, e)
  local recipe = recipe_of(e)
  if not recipe then return end
  local crafts = e.crafting_speed / recipe.energy
  local of_ours, maker = false, false
  for _, i in ipairs(recipe.ingredients) do
    if search.on[i.name] then
      search.asked[i.name] = (search.asked[i.name] or 0) + crafts * i.amount
      of_ours = true
    end
  end
  for _, p in ipairs(recipe.products) do
    if search.on[p.name] then
      maker = true
      if e.type == "furnace" or e.name:find("furnace", 1, true) then search.smelted[p.name] = true end
    end
  end
  if of_ours or maker then
    search.watched[#search.watched + 1] = {e = e, recipe = recipe.name, at = e.products_finished, tick = game.tick,
      held = maker and held(e) or nil, starved = maker and starved(e) or nil}
  end
end

-- Second pass, a minute on: what it really took and gave.
local function second(search, w)
  local e = w.e
  if not e.valid then return end
  local recipe = recipe_of(e)
  if not (recipe and recipe.name == w.recipe) then return end
  local done = (e.products_finished - w.at) * 60 / math.max(1, game.tick - w.tick) -- (productivity's extra crafts in)
  for _, i in ipairs(recipe.ingredients) do
    if search.on[i.name] then search.taken[i.name] = (search.taken[i.name] or 0) + done / (1 + e.productivity_bonus) * i.amount end
  end
  local could = done
  if (w.held or held(e)) and not (w.starved or starved(e)) then
    could = math.max(done, e.crafting_speed / recipe.energy * (1 + e.productivity_bonus))
  end
  for _, p in ipairs(recipe.products) do
    if search.on[p.name] then
      local n = p.amount or ((p.amount_min or 0) + (p.amount_max or 0)) / 2
      search.made[p.name] = (search.made[p.name] or 0) + done * n * (p.probability or 1)
      search.could[p.name] = (search.could[p.name] or 0) + could * n * (p.probability or 1)
    end
  end
end

-- Whether a line stood backed up at the mark (or couldn't be watched).
local function spare(result)
  if not (result and result.lanes) then return true end
  for _, lane in pairs(result.lanes) do
    if lane.state == "backed up" then return true end
  end
  return false
end

local function finish(search)
  local metered = bus_meter.result(search.meter)
  search.left, search.total = {}, {}
  for _, item in ipairs(sorted.keys(search.on)) do
    local on = search.on[item]
    local taken, full = search.taken[item] or 0, 0
    for _, n in ipairs(on.lines) do
      if spare(metered[n]) then full = full + 1 end
    end
    local made = math.min(on.capacity, (full > 0 and search.could or search.made)[item] or 0)
    local left = math.max(0, made - taken - (search.promised[item] or 0))
    search.total[item] = {made = made, taken = taken, asked = search.asked[item] or 0, smelted = search.smelted[item], full = full}
    search.left[item] = full > 0 and left / full or 0
  end
  search.machines, search.watched, search.meter = nil, nil, nil
end

-- A step, to be taken every tick. True when done: search.left = {item = items a second one of its lines can still give},
-- search.total = {item = {made, taken (measured), asked (at full speed), smelted, full (lines backed up)}}.
function M.step(search)
  if search.left then return true end
  local meter = search.meter
  if not search.metered and (not meter.last or game.tick - meter.last >= meter.every) then search.metered = bus_meter.step(meter) end
  if search.pass == 1 then
    local machines = search.machines
    for i = search.at, math.min(#machines, search.at + AT_ONCE - 1) do
      if machines[i].valid then first(search, machines[i]) end
    end
    search.at = search.at + AT_ONCE
    if search.at > #machines then search.pass, search.at, search.started = 2, 1, game.tick end
    return false
  end
  if game.tick - search.started < M.TICKS or not search.metered then return false end
  for i = search.at, math.min(#search.watched, search.at + AT_ONCE - 1) do second(search, search.watched[i]) end
  search.at = search.at + AT_ONCE
  if search.at <= #search.watched then return false end
  finish(search)
  return true
end

return M
