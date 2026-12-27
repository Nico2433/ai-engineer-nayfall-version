-- What is left on a bus's lines (docs/plans/bus-blocks.md, section 6). What the line does now decides: made (what the
-- machines and drills that feed it give of the item, bus_feed.lua, no more than the belts carrying it hold; a backed-up line
-- with a source that can't be seen counts as full) less what the takers hanging from it took over a game minute (products_finished), less what our blocks not built yet will take, shared over the lines that stood backed up
-- at the mark (bus_meter): a line that isn't full has nothing to spare. A maker counts at what it really made over that
-- minute; only one that waited with its output full, was never short of anything and whose line is backed up counts at full
-- speed whatever feeds it, so made, and what is left, is a ceiling (docs/roadmap.md). What the takers could ask for at full speed is only told. The block's size comes from
-- this; its taps can't slow anyone whatever it says (bus_taps.lua). Stepped: a base has thousands of machines.
local rates = require("scripts.core.rates")
local sorted = require("scripts.core.sorted")
local proto = require("scripts.core.proto")
local group = require("scripts.core.group")
local bus_meter = require("scripts.production.bus_meter")
local bus_feed = require("scripts.production.bus_feed")

local M = {}

local AT_ONCE = 100 -- machines a step
M.TICKS = 3600 -- how long the takers are watched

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
    meter = bus_meter.start(surface, bus), feed = bus_feed.start(surface, force, bus, on)}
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

-- First pass, a feeder or a taker of the lines: what it could ask for, and where its count of crafts stands.
local function first(search, m)
  local e = m.e
  -- (Drills count no crafts: what one digs is taken at its own speed, as it stands at both ends of the minute.)
  if e.type == "mining-drill" then
    for _, p in ipairs(group.digs(e)) do
      if m.gives[p.name] then
        search.watched[#search.watched + 1] = {e = e, drill = true, gives = m.gives, held = held(e), starved = starved(e)}
        return
      end
    end
    return
  end
  local recipe = group.recipe_of(e)
  if not recipe then return end
  local crafts = e.crafting_speed / recipe.energy
  local of_ours, maker = false, false
  for _, i in ipairs(recipe.ingredients) do
    if m.takes[i.name] then
      search.asked[i.name] = (search.asked[i.name] or 0) + crafts * i.amount
      of_ours = true
    end
  end
  for _, p in ipairs(recipe.products) do
    if m.gives[p.name] then
      maker = true
    end
  end
  if of_ours or maker then
    search.watched[#search.watched + 1] = {e = e, recipe = recipe.name, at = e.products_finished, tick = game.tick,
      gives = m.gives, takes = m.takes, held = maker and held(e) or nil, starved = maker and starved(e) or nil}
  end
end

-- Second pass, a minute on: what it really took and gave.
local function second(search, w)
  local e = w.e
  if not e.valid then return end
  if w.drill then
    local working = e.status == defines.entity_status.working
    if w.starved or starved(e) or not (working or w.held or held(e)) then return end
    for _, p in ipairs(group.digs(e)) do
      if w.gives[p.name] then
        search.made[p.name] = (search.made[p.name] or 0) + (working and p.rate or 0)
        search.could[p.name] = (search.could[p.name] or 0) + p.rate
      end
    end
    return
  end
  local recipe = group.recipe_of(e)
  if not (recipe and recipe.name == w.recipe) then return end
  local done = (e.products_finished - w.at) * 60 / math.max(1, game.tick - w.tick) -- (productivity's extra crafts in)
  for _, i in ipairs(recipe.ingredients) do
    if w.takes[i.name] then search.taken[i.name] = (search.taken[i.name] or 0) + done / (1 + rates.standing_bonus(e, recipe)) * i.amount end
  end
  local could = done
  if (w.held or held(e)) and not (w.starved or starved(e)) then
    could = math.max(done, e.crafting_speed / recipe.energy * (1 + rates.standing_bonus(e, recipe)))
  end
  for _, p in ipairs(recipe.products) do
    if w.gives[p.name] then
      local n = proto.average(p)
      search.made[p.name] = (search.made[p.name] or 0) + done * n
      search.could[p.name] = (search.could[p.name] or 0) + could * n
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
  local makers = {}
  for _, m in ipairs(search.machines or {}) do
    for item in pairs(m.gives) do makers[item] = (makers[item] or 0) + 1 end
  end
  search.left, search.total = {}, {}
  for _, item in ipairs(sorted.keys(search.on)) do
    local on = search.on[item]
    local taken, full, passed = search.taken[item] or 0, 0, 0
    for _, n in ipairs(on.lines) do
      if spare(metered[n]) then full = full + 1 end
      for _, lane in pairs(metered[n] and metered[n].lanes or {}) do passed = passed + lane.per_s / 2 end
    end
    local made = math.min(on.capacity, (full > 0 and search.could or search.made)[item] or 0)
    -- (A source out of sight: what stands backed up counts as fed in full, what moves as what passed.)
    local unseen = (search.unknown or {})[item]
    if unseen then made = math.max(made, full > 0 and on.capacity * full / #on.lines or math.min(on.capacity, passed)) end
    local left = math.max(0, made - taken - (search.promised[item] or 0))
    search.total[item] = {made = made, taken = taken, asked = search.asked[item] or 0, smelted = search.smelted[item], full = full, lines = #on.lines, unseen = unseen, makers = makers[item] or 0}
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
    if search.feed then
      if not bus_feed.step(search.feed) then return false end
      search.machines, search.unknown, search.smelted, search.feed = search.feed.list, search.feed.unknown, search.feed.smelted, nil
    end
    local machines = search.machines
    for i = search.at, math.min(#machines, search.at + AT_ONCE - 1) do
      if machines[i].e.valid then first(search, machines[i]) end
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
