-- Who feeds a bus's lines and who takes from them (docs/plans/bus-blocks.md, section 6): the belts that reach each item's lines
-- walked upstream (undergrounds, splitters, sideloads, inserters and drills dropping on them), and what hangs downstream of all
-- of those. A chest, a loader on one, a train or anything else that only holds items can't be seen past: the item is `unknown`.
-- Stepped; holds plain values and entities only, so it can live in the save.
local sorted = require("scripts.core.sorted")
local index = require("scripts.production.index")
local bus_read = require("scripts.production.bus_read")
local group = require("scripts.core.group")
local belts = require("scripts.knowledge.belts")
local geometry = require("scripts.core.geometry")

local M = {}

local ENTITIES, NODES = 200, 100 -- looked at a step
local SCREEN = 64 -- tiles past a line's end looked at for where its item goes on
local BELTS = {"transport-belt", "underground-belt", "splitter", "lane-splitter", "loader", "loader-1x1", "linked-belt"}
local IS_BELT = {} for _, t in ipairs(BELTS) do IS_BELT[t] = true end
local CRAFTS = {["assembling-machine"] = true, furnace = true, ["rocket-silo"] = true}

-- `on`: {item = {lines = {index of bus.lines}}}.
function M.start(surface, force, bus, on)
  return {surface = surface, bus = bus, on = on, items = sorted.keys(on), k = 0, at = 1, drop = {}, pick = {},
    hands = index.every(surface, force, {"inserter", "mining-drill", "assembling-machine", "furnace", "rocket-silo"}),
    list = {}, by = {}, unknown = {}, smelted = {}}
end

local function add(to, key, value)
  to[key] = to[key] or {}
  table.insert(to[key], value)
end

-- Which belt each thing puts on and picks from.
local function hand(f, e)
  -- (What is smelted anywhere: a property of the item, to say what to add, whether or not this furnace feeds these lines.)
  if e.type == "furnace" or e.type == "assembling-machine" and e.name:find("furnace", 1, true) then
    local recipe = group.recipe_of(e)
    for _, p in ipairs(recipe and recipe.products or {}) do f.smelted[p.name] = true end
  end
  local to = e.drop_target
  if to and IS_BELT[to.type] then add(f.drop, to.unit_number, e) end
  local from = e.type == "inserter" and e.pickup_target
  if from and IS_BELT[from.type] then add(f.pick, from.unit_number, e) end
end

local function machine(f, e, side, item)
  local m = f.by[e.unit_number]
  if not m then
    m = {e = e, gives = {}, takes = {}}
    f.by[e.unit_number] = m
    f.list[#f.list + 1] = m
  end
  m[side][item] = true
end

-- `level` 2: feeds the lines (its feeders and what else it goes to are looked at); 1: only takes from them.
local function push(walk, e, level)
  if e and e.valid and (walk.seen[e.unit_number] or 0) < level then
    walk.seen[e.unit_number] = level
    walk.queue[#walk.queue + 1] = {e = e, level = level}
  end
end

-- What a source or a taker beside a belt is: a belt walked on, a machine, or (for a source) something that can't be seen past.
local function source(f, walk, item, e)
  if e and IS_BELT[e.type] then push(walk, e, 2)
  elseif e and (CRAFTS[e.type] or e.type == "mining-drill") then machine(f, e, "gives", item)
  else f.unknown[item] = true end
end

local function taker(f, walk, item, e)
  if e and IS_BELT[e.type] then push(walk, e, 1)
  elseif e and CRAFTS[e.type] then machine(f, e, "takes", item) end
end

local function visit(f, walk, item, node)
  local e, up = node.e, node.level == 2
  if not e.valid then return end
  local t = e.type
  if up then for _, n in ipairs(belts.behind(e)) do push(walk, n, 2) end end
  for _, n in ipairs(belts.ahead(e)) do push(walk, n, 1) end
  if t == "linked-belt" then
    local out = e.linked_belt_type == "output"
    if up and out then push(walk, e.linked_belt_neighbour, 2) elseif not out then push(walk, e.linked_belt_neighbour, 1) end
  elseif t == "loader" or t == "loader-1x1" then
    if e.loader_type == "output" then
      if up then source(f, walk, item, e.loader_container) end
    else taker(f, walk, item, e.loader_container) end
  end
  if up then
    for _, by in ipairs(f.drop[e.unit_number] or {}) do
      if by.valid then
        if by.type == "inserter" then source(f, walk, item, by.pickup_target) else machine(f, by, "gives", item) end
      end
    end
  end
  for _, by in ipairs(f.pick[e.unit_number] or {}) do
    if by.valid then taker(f, walk, item, by.drop_target) end
  end
end

-- The walk of the next item, from the far end of each of its lines.
local function next_walk(f)
  f.k = f.k + 1
  local item = f.items[f.k]
  if not item then return end
  local walk = {item = item, seen = {}, queue = {}, head = 1}
  for _, n in ipairs(f.on[item].lines) do
    local l = f.bus.lines[n]
    push(walk, f.surface.find_entities_filtered{type = BELTS, position = bus_read.center(f.bus, l.to, l.y), limit = 1}[1], 2)
  end
  return walk
end

-- Where `item` goes on past the end of one of its lines: the first belt on the far side that carries it, and what holds
-- what a loader there gives out (nil when that isn't seen).
local function beyond(surface, bus, item)
  for _, l in ipairs(bus.lines) do
    if l.lanes.left == item or l.lanes.right == item then
      local holds -- (of the last loader passed that gives onto the line)
      for i = l.to + 1, l.to + SCREEN do
        local e = surface.find_entities_filtered{type = BELTS, position = bus_read.center(bus, i, l.y), limit = 1}[1]
        local loader = e and (e.type == "loader" or e.type == "loader-1x1")
        -- (A loader that takes from the line is its end, not its going on.)
        if e and e.direction == bus.dir * 4 and not (loader and e.loader_type == "input") then
          if loader then holds = e.loader_container end
          for k = 1, e.get_max_transport_line_index() do
            if e.get_transport_line(k).get_item_count(item) > 0 then
              return e.position, holds and not CRAFTS[holds.type] and holds or nil
            end
          end
        end
      end
    end
  end
end

-- The refusal for what the block takes that nothing feeds where the bus was read, with where to point instead if the item
-- is seen to go on; nil when every item of `needs` ({item = any}) has a source. `totals`: the budget's.
function M.dead_text(surface, bus, totals, needs)
  local dead = {}
  for _, item in ipairs(sorted.keys(needs)) do
    local t = totals[item]
    if t and t.made == 0 and t.makers == 0 and not t.unseen then dead[#dead + 1] = item end
  end
  if not dead[1] then return nil end
  local text = "nothing feeds the " .. table.concat(dead, " and the ") .. " here: what lies on the belts is left over. Nothing was built."
  local at, holds = beyond(surface, bus, dead[1])
  if not at then return text end
  local from = holds and " comes from the " .. holds.name .. " at " .. geometry.short_text(holds.position) or " goes on"
  return text .. " Past " .. geometry.short_text(at) .. " " .. dead[1] .. from .. ": ping there."
end

-- True when done: f.list = {{e, gives = {item = true}, takes = {item = true}}} and f.unknown = {item = true}.
function M.step(f)
  if f.done then return true end
  if f.at <= #f.hands then
    for i = f.at, math.min(#f.hands, f.at + ENTITIES - 1) do
      if f.hands[i].valid then hand(f, f.hands[i]) end
    end
    f.at = f.at + ENTITIES
    return false
  end
  f.walk = f.walk or next_walk(f)
  local walk = f.walk
  if not walk then
    f.done, f.hands, f.drop, f.pick, f.by = true, nil, nil, nil, nil
    return true
  end
  for _ = 1, NODES do
    local node = walk.queue[walk.head]
    if not node then f.walk = nil break end
    walk.head = walk.head + 1
    visit(f, walk, walk.item, node)
  end
  return false
end

return M
