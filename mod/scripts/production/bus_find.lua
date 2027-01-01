-- The main buses around a place, for a request that names none: long runs of belts side by side, each such place read by
-- bus_read.lua. Stepped, in plain data: the belts are sorted into rows a thousand a step, then the runs are grouped, then
-- one place is read a step.
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local bus_read = require("scripts.production.bus_read")

local M = {}

M.RADIUS = 96 -- tiles around home looked at
local AT_ONCE = 1000 -- belts sorted a step
local LONG = 12 -- tiles a line of a bus runs at least
local BROKEN = 6 -- tiles a run may miss belts (a dive, a splitter) and go on
local APART = 3 -- rows between two neighbouring lines, at most (two free tiles)
local READS = 48 -- places read at most, nearest first

local function belts(surface, force, center, limit, radius)
  return {type = "transport-belt", force = force, position = center, radius = radius or M.RADIUS, limit = limit}
end

-- How many belts, undergrounds and splitters `force` has within RADIUS of `center`: whether what was read there has changed.
function M.belt_count(surface, force, center)
  return surface.count_entities_filtered{force = force, type = {"transport-belt", "underground-belt", "splitter"}, position = center, radius = M.RADIUS}
end

-- Whether there are belts enough for a bus at all: what a request that named no place pays at once.
function M.possible(surface, force, center)
  return surface.count_entities_filtered(belts(surface, force, center, 2 * LONG)) >= 2 * LONG
end

function M.start(surface, force, center)
  return {surface = surface, force = force, center = {x = center.x, y = center.y}, rows = {}, at = 1}
end

local function sort(s, e)
  local p, dir = e.position, e.direction
  -- (North and south run along y: the row is the x.)
  local upright = dir == 0 or dir == 8
  local across, along = math.floor(upright and p.x or p.y), math.floor(upright and p.y or p.x)
  local rows = s.rows[dir] or {}
  s.rows[dir] = rows
  rows[across] = rows[across] or {}
  table.insert(rows[across], along)
end

-- The long unbroken stretches of the rows of one direction, by row.
local function runs(rows)
  local out = {}
  for _, across in ipairs(sorted.keys(rows)) do
    local list = rows[across]
    table.sort(list)
    local from = list[1]
    for k, at in ipairs(list) do
      local next = list[k + 1]
      if not next or next - at > BROKEN then
        if at - from + 1 >= LONG then out[#out + 1] = {across = across, from = from, to = at} end
        from = next
      end
    end
  end
  return out
end

-- The places to read: one for each group of runs side by side, where two of them are both, nearest home. (Where one line
-- alone runs, at a bus's end or a turn, the reader would find no second one.)
local function places(s)
  local out = {}
  for _, dir in ipairs(sorted.keys(s.rows)) do
    local upright = dir == 0 or dir == 8
    local home_across = math.floor(upright and s.center.x or s.center.y)
    local home_along = math.floor(upright and s.center.y or s.center.x)
    local list, pairs_, groups = runs(s.rows[dir]), {}, {}
    for k, r in ipairs(list) do
      r.group = k
      for n = k - 1, 1, -1 do
        local o = list[n]
        if r.across - o.across > APART then break end
        local from, to = math.max(r.from, o.from), math.min(r.to, o.to)
        if r.across > o.across and to - from + 1 >= LONG then
          pairs_[#pairs_ + 1] = {run = r, from = from, to = to}
          local old, new = r.group, o.group
          if old ~= new then
            for m = 1, k do
              if list[m].group == old then list[m].group = new end
            end
          end
        end
      end
    end
    for _, pair in ipairs(pairs_) do
      local across = pair.run.across
      local along = math.min(math.max(home_along, pair.from + LONG / 2), pair.to - LONG / 2)
      local d = (along - home_along) ^ 2 + (across - home_across) ^ 2
      local g = groups[pair.run.group]
      local rows = g and g.rows or {}
      rows[across] = true
      if not g or d < g.d then
        groups[pair.run.group] = {d = d, rows = rows, x = (upright and across or along) + 0.5, y = (upright and along or across) + 0.5}
      end
    end
    for _, k in ipairs(sorted.keys(groups)) do out[#out + 1] = groups[k] end
  end
  table.sort(out, geometry.by_d)
  return out
end

-- The bus at `place` and the items on it; nil when there is none or it carries nothing.
local function carrying(s, place)
  local bus, items = bus_read.read(s.surface, s.force, place), {}
  for _, l in ipairs(bus and bus.lines or {}) do
    for _, name in pairs(l.lanes) do items[name] = true end
  end
  if next(items) then return bus, items end
end

-- The bus that runs beside `at`, within `tiles` of it, and the place on it nearest `at`: where most lines run side by side, then the
-- nearest; or nil. In one go: so few belts lie that near.
function M.beside(surface, force, at, tiles)
  local s = M.start(surface, force, at)
  for _, belt in ipairs(surface.find_entities_filtered(belts(surface, force, at, nil, tiles))) do sort(s, belt) end
  local found = places(s)
  for _, place in ipairs(found) do place.n = table_size(place.rows) end
  table.sort(found, function(a, b)
    if a.n ~= b.n then return a.n > b.n end
    return geometry.by_d(a, b)
  end)
  for _, place in ipairs(found) do
    local bus = carrying(s, place)
    if bus then return bus, {x = place.x, y = place.y} end
  end
end

-- One place: the bus there, kept when it isn't one already found.
local function read(s, place)
  local bus, items = carrying(s, place)
  if not bus then return end
  local first = bus_read.center(bus, bus.extent.from, bus.lines[1].y)
  local key = bus.dir .. ":" .. first.x .. ":" .. first.y
  if s.seen[key] then return end
  s.seen[key] = true
  -- (On the bus where it was read, the nearest to home it is known to read from: the block's place is looked for from there.)
  local at = bus_read.center(bus, (bus_read.tile_of(bus, place)), bus.lines[1].y)
  s.found[#s.found + 1] = {x = at.x, y = at.y, side = bus_read.side_name(bus, -1), items = sorted.keys(items)}
end

-- A step. Nil while it goes on, then the buses: {{x, y, items}}, nearest first.
function M.step(s)
  if not s.places then
    s.belts = s.belts or s.surface.find_entities_filtered(belts(s.surface, s.force, s.center))
    for k = s.at, math.min(#s.belts, s.at + AT_ONCE - 1) do
      if s.belts[k].valid then sort(s, s.belts[k]) end
    end
    s.at = s.at + AT_ONCE
    if s.at > #s.belts then
      s.belts, s.places, s.rows = nil, places(s), nil
      s.at, s.found, s.seen = 1, {}, {}
    end
    return nil
  end
  local place = s.places[s.at]
  if place and s.at <= READS then
    s.at = s.at + 1
    read(s, place)
    return nil
  end
  return s.found
end

return M
