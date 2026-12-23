-- Reading a standing main bus: parallel belts of one direction, no further apart than two free tiles, whoever built them
-- (docs/main-bus.md). Everything is in the bus's frame (core/frame.lua, unmirrored): tile (i, j) has i along the flow and j
-- across it, to the flow's right; its map center is frame.at(bus.m, bus.o, i + 0.5, j + 0.5). A belt alone, a feed with
-- machines' inserters along it and a mixed (sushi) lane aren't lines of a bus. What a line has to spare isn't in one look:
-- `meter` watches a few tiles of each line over some ticks (bus_meter below).
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")

local M = {}

local BELTS = {"transport-belt", "underground-belt", "splitter"}
local NEAR = 8 -- tiles from the point asked about to the bus
local ACROSS = 48 -- tiles looked at to each side of it
local WINDOW, WINDOWS = 64, 16 -- tiles a query covers along the flow, and the most each way
local MIN_RUN = 12 -- tiles a line runs at least
local GAP = 2 -- most free tiles between two lines of one bus
local FEED_EVERY = 4 -- more than one inserter every this many tiles is a machines' feed (a furnace row has one in 2; a bus, a few)
local SAMPLES = 32 -- belts of a line whose items are looked at
local FREE = 16 -- tiles looked at beside the bus for room

-- The frame tile of a map point.
function M.tile_of(bus, p)
  local x, y = frame.unvec(bus.m, p.x - bus.o.x, p.y - bus.o.y)
  return math.floor(x), math.floor(y)
end

function M.center(bus, i, j) return frame.at(bus.m, bus.o, i + 0.5, j + 0.5) end

-- Items a second a full belt of `speed` (tiles a tick) carries: four a tile on each of two lanes.
function M.capacity(speed) return speed * 60 * 4 * 2 end

-- The belts facing `dir` in the box of the frame between along i0 and i1, into grid[j][i] = entity, the tiles an underground
-- pair runs under into under[j][i].
local function gather(surface, force, bus, i0, i1, grid, under)
  local found = surface.find_entities_filtered{type = BELTS, force = force,
    area = frame.box(bus.m, bus.o, i0, -ACROSS, i1, ACROSS + 1)}
  for _, e in ipairs(found) do
    if e.direction == bus.dir * 4 then
      local p = e.position
      local x, y = frame.unvec(bus.m, p.x - bus.o.x, p.y - bus.o.y)
      local i = math.floor(x)
      if i >= i0 and i < i1 then
        -- (A splitter covers two rows: its center is on the line between them.)
        local wide = e.type == "splitter"
        for j = math.floor(wide and y - 0.5 or y), math.floor(wide and y + 0.5 or y) do
          grid[j] = grid[j] or {}
          grid[j][i] = e
        end
        if e.type == "underground-belt" and e.belt_to_ground_type == "input" then
          local out = e.underground_belt_neighbour
          if out then
            local oi = M.tile_of(bus, out.position)
            local j = math.floor(y)
            under[j] = under[j] or {}
            for k = i + 1, oi - 1 do under[j][k] = true end
          end
        end
      end
    end
  end
end

local function covered(grid, under, j, i)
  return (grid[j] and grid[j][i]) ~= nil or (under[j] and under[j][i]) or false
end

-- The unbroken run of row j through the tile nearest i = 0 it covers, within NEAR: from, to (nil: none).
local function run(grid, under, j)
  local start
  for d = 0, NEAR do
    if covered(grid, under, j, d) then start = d break end
    if covered(grid, under, j, -d) then start = -d break end
  end
  if not start then return nil end
  local from, to = start, start
  while covered(grid, under, j, from - 1) do from = from - 1 end
  while covered(grid, under, j, to + 1) do to = to + 1 end
  return from, to
end

-- The rows that run at least MIN_RUN through here, the windows widened while one reaches their edge.
local function rows(surface, force, bus)
  local grid, under = {}, {}
  local lo, hi = -WINDOW, WINDOW
  gather(surface, force, bus, lo, hi, grid, under)
  local found
  for _ = 1, 2 * WINDOWS do
    found = {}
    local more_lo, more_hi = false, false
    for j = -ACROSS, ACROSS do
      local from, to = run(grid, under, j)
      if from and to - from + 1 >= MIN_RUN then
        found[#found + 1] = {offset = j, from = from, to = to}
        -- (A tunnel may span the window's last tiles: a few short of the edge counts as reaching it.)
        more_lo, more_hi = more_lo or from <= lo + 12, more_hi or to >= hi - 13
      end
    end
    more_lo, more_hi = more_lo and lo > -WINDOW * WINDOWS, more_hi and hi < WINDOW * WINDOWS
    if not (more_lo or more_hi) then break end
    if more_lo then gather(surface, force, bus, lo - WINDOW, lo, grid, under) lo = lo - WINDOW end
    if more_hi then gather(surface, force, bus, hi, hi + WINDOW, grid, under) hi = hi + WINDOW end
  end
  return found, grid
end

-- Rows that machines' inserters take from or feed along their length, by offset.
local function feeds(surface, force, bus, lines)
  local lo, hi, a, b = 0, 0, 0, 0
  for _, l in ipairs(lines) do
    lo, hi = math.min(lo, l.from), math.max(hi, l.to)
    a, b = math.min(a, l.offset), math.max(b, l.offset)
  end
  local by_row, count = {}, {}
  for _, l in ipairs(lines) do by_row[l.offset] = l end
  -- (An inserter reaches two tiles, a long one; its own tile is beside the row.)
  for _, e in ipairs(surface.find_entities_filtered{type = "inserter", force = force,
      area = frame.box(bus.m, bus.o, lo, a - 2, hi + 1, b + 3)}) do
    for _, p in ipairs({e.pickup_position, e.drop_position}) do
      local i, j = M.tile_of(bus, p)
      local l = by_row[j]
      if l and i >= l.from and i <= l.to then count[j] = (count[j] or 0) + 1 end
    end
  end
  local out = {}
  for j, n in pairs(count) do
    local l = by_row[j]
    if n * FEED_EVERY > l.to - l.from + 1 then out[j] = true end
  end
  return out
end

-- What each lane of a line carries, from SAMPLES of its belts; its belt (the first plain one) and speed.
local function look(grid, line)
  local belts = {}
  for i = line.from, line.to do
    local e = grid[line.offset] and grid[line.offset][i]
    if e and e.type ~= "splitter" then
      belts[#belts + 1] = e
      if e.type == "transport-belt" and not line.belt then line.belt, line.speed = e.name, e.prototype.belt_speed end
    end
  end
  if not line.belt and belts[1] then line.belt, line.speed = belts[1].name, belts[1].prototype.belt_speed end
  local lanes = {{}, {}}
  local step = math.max(1, math.floor(#belts / SAMPLES))
  for k = 1, #belts, step do
    for lane = 1, 2 do
      for _, c in ipairs(belts[k].get_transport_line(lane).get_contents()) do lanes[lane][c.name] = true end
    end
  end
  local left, right = sorted.keys(lanes[1]), sorted.keys(lanes[2])
  line.left_item, line.right_item = left[1], right[1]
  line.mixed = (#left > 1 or #right > 1) or nil
  line.state = (left[1] or right[1]) and "carrying" or "empty"
end

-- The free tiles beside the outer lines, up to FREE: {left, right}.
local function free_sides(surface, bus)
  local first, last = bus.lines[1].offset, bus.lines[#bus.lines].offset
  local function room(j0, step)
    for d = 0, FREE - 1 do
      local j = j0 + step * d
      if surface.count_entities_filtered{area = frame.box(bus.m, bus.o, -4, j + 0.1, 13, j + 0.9), limit = 1,
          type = geometry.PASSABLE, invert = true} > 0 then return d end
    end
    return FREE
  end
  return {left = room(first - 1, -1), right = room(last + 1, 1)}
end

local function finish(surface, bus)
  local lines = bus.lines
  bus.extent = {from = lines[1].from, to = lines[1].to}
  bus.groups, bus.gaps = {}, {}
  local group
  for n, l in ipairs(lines) do
    bus.extent.from, bus.extent.to = math.min(bus.extent.from, l.from), math.max(bus.extent.to, l.to)
    local prev = lines[n - 1]
    if prev and l.offset == prev.offset + 1 then
      group.to, group.count = l.offset, group.count + 1
    else
      if prev then bus.gaps[#bus.gaps + 1] = {from = prev.offset + 1, to = l.offset - 1, free = l.offset - prev.offset - 1} end
      group = {from = l.offset, to = l.offset, count = 1}
      bus.groups[#bus.groups + 1] = group
    end
    l.start, l.stop = M.center(bus, l.from, l.offset), M.center(bus, l.to, l.offset)
    l.capacity_per_s = M.capacity(l.speed)
  end
  bus.free = free_sides(surface, bus)
  return bus
end

-- The bus heading `dir` by `at`, or nil and why not.
local function read_dir(surface, force, at, dir)
  local bus = {dir = dir, m = frame.make(dir), o = {x = math.floor(at.x), y = math.floor(at.y)}, at = at}
  -- (The origin is the frame's corner of the tile `at` is in, so that tile is (0, 0) whichever way the bus heads.)
  bus.o = frame.at(bus.m, bus.o, M.tile_of(bus, at))
  local found, grid = rows(surface, force, bus)
  if #found < 2 then return nil, "one belt alone isn't a bus" end
  local fed = feeds(surface, force, bus, found)
  local kept, out = {}, {}
  for _, l in ipairs(found) do
    if fed[l.offset] then out[#out + 1] = {offset = l.offset, why = "machines' inserters along it"}
    else
      look(grid, l)
      if l.mixed then out[#out + 1] = {offset = l.offset, why = "a lane carries more than one item"}
      else kept[#kept + 1] = l end
    end
  end
  -- The cluster of lines no more than GAP apart, the one nearest the point.
  local best, best_d
  local first = 1
  for n = 1, #kept do
    if not kept[n + 1] or kept[n + 1].offset - kept[n].offset > GAP + 1 then
      if n > first then
        local a, b = kept[first].offset, kept[n].offset
        local d = (a <= 0 and b >= 0) and 0 or math.min(math.abs(a), math.abs(b))
        if d <= NEAR and (not best_d or d < best_d) then best, best_d = {first, n}, d end
      end
      first = n + 1
    end
  end
  if not best then
    return nil, out[1] and ("no bus: " .. out[1].why) or "no two belts run side by side here"
  end
  bus.lines, bus.excluded = {}, out
  for n = best[1], best[2] do bus.lines[#bus.lines + 1] = kept[n] end
  return finish(surface, bus)
end

-- The bus near `at` for `force`, or nil and why there is none. Of the directions of the belts there, the one with most lines
-- wins (then the lowest).
function M.read(surface, force, at)
  local near = surface.find_entities_filtered{type = BELTS, force = force, position = at, radius = NEAR}
  if not near[1] then return nil, "no belt within " .. NEAR .. " tiles" end
  local dirs = {}
  for _, e in ipairs(near) do dirs[e.direction / 4] = true end
  local best, why
  for _, dir in ipairs(sorted.keys(dirs)) do
    local bus, reason = read_dir(surface, force, at, dir)
    if bus and (not best or #bus.lines > #best.lines) then best = bus end
    why = why or reason
  end
  if best then return best end
  return nil, why
end

return M
