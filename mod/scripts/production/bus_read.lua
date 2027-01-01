-- Reading a standing main bus: parallel belts of one direction, no further apart than two free tiles, whoever built them
-- (docs/plans/bus-blocks.md, section 6). Everything is in the bus's frame (core/frame.lua, unmirrored): tile (x, y) has x
-- along the flow and y across it, to the flow's right; its map center is frame.at(bus.m, bus.o, x + 0.5, y + 0.5). A belt
-- alone, a feed with machines' inserters along it and a mixed (sushi) lane aren't lines of a bus. What passes on a line
-- isn't in one look: bus_meter.lua watches it over some ticks.
--
-- {m, o, dir, extent = {from, to},
--  lines = {{y, from, to, lanes = {left, right} (item names), state = "carrying"|"empty", group, speed, belt,
--            tier = {belt, underground, splitter, reach}, capacity_per_s}},     by y
--  groups = {{from, to, count}} (rows), gaps = {{from, to, free}},
--  taps = {{line, kind = "splitter"|"dive", x0, x1, side = "left"|"right" (splitters)}},   standing on a line, anyone's
--  clear = {left = {{x0, x1, depth}}, right = {...}},   free rows beside the outer lines, along the extent (FREE at most)
--  excluded = {{y, why}}}
local words = require("scripts.words.init")
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local feeders = require("scripts.core.feeders")
local block_facts = require("scripts.production.block_facts")

local M = {}

local BELTS = {"transport-belt", "underground-belt", "splitter"}
local NEAR = 8 -- tiles from the point asked about to the bus
local ACROSS, WIDEST = 48, 240 -- tiles looked at to each side of it, as many more while the bus goes on, and the most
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
function M.capacity(speed) return 2 * block_facts.lane_rate(speed) end

-- The belts facing `dir` in the box of the frame between along i0 and i1 and on rows j0 to j1, into grid[j][i] = entity, the tiles
-- an underground pair runs under into under[j][i].
local function gather(surface, force, bus, i0, i1, j0, j1, grid, under, dives)
  local found = surface.find_entities_filtered{type = BELTS, force = force,
    area = frame.box(bus.m, bus.o, i0, j0, i1, j1 + 1)}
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
            dives[#dives + 1] = {y = j, x0 = i, x1 = oi}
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

-- Whether the rows `found`, from the one nearest the point on, go on side by side to the last that is looked at, `edge`.
local function goes_on(found, edge)
  local way = edge > 0 and 1 or -1
  local last
  for k = way > 0 and 1 or #found, way > 0 and #found or 1, way do
    local y = found[k].y
    if y * way >= -NEAR then
      if last and math.abs(y - last) > GAP + 1 then return false end
      last = y
    end
  end
  return last ~= nil and math.abs(edge - last) <= GAP
end

-- The rows that run at least MIN_RUN through here, the windows widened while one reaches their edge, and the rows looked at while
-- the bus goes on past them: {left, right}, the first and the last.
local function rows(surface, force, bus)
  local grid, under, dives = {}, {}, {}
  local lo, hi, left, right = -WINDOW, WINDOW, -ACROSS, ACROSS
  gather(surface, force, bus, lo, hi, left, right, grid, under, dives)
  local found
  for _ = 1, 2 * WINDOWS do
    found = {}
    local more_lo, more_hi = false, false
    for j = left, right do
      local from, to = run(grid, under, j)
      if from and to - from + 1 >= MIN_RUN then
        found[#found + 1] = {y = j, from = from, to = to}
        -- (A tunnel may span the window's last tiles: a few short of the edge counts as reaching it.)
        more_lo, more_hi = more_lo or from <= lo + 12, more_hi or to >= hi - 13
      end
    end
    more_lo, more_hi = more_lo and lo > -WINDOW * WINDOWS, more_hi and hi < WINDOW * WINDOWS
    local more_left, more_right = left > -WIDEST and goes_on(found, left), right < WIDEST and goes_on(found, right)
    if not (more_lo or more_hi or more_left or more_right) then break end
    if more_left then gather(surface, force, bus, lo, hi, left - ACROSS, left - 1, grid, under, dives) left = left - ACROSS end
    if more_right then gather(surface, force, bus, lo, hi, right + 1, right + ACROSS, grid, under, dives) right = right + ACROSS end
    if more_lo then gather(surface, force, bus, lo - WINDOW, lo, left, right, grid, under, dives) lo = lo - WINDOW end
    if more_hi then gather(surface, force, bus, hi, hi + WINDOW, left, right, grid, under, dives) hi = hi + WINDOW end
  end
  return found, grid, under, dives, {left, right}
end

-- Rows that machines' inserters take from or feed along their length, by y.
local function feeds(surface, force, bus, lines)
  local lo, hi, a, b = 0, 0, 0, 0
  for _, l in ipairs(lines) do
    lo, hi = math.min(lo, l.from), math.max(hi, l.to)
    a, b = math.min(a, l.y), math.max(b, l.y)
  end
  local by_row, count = {}, {}
  for _, l in ipairs(lines) do by_row[l.y] = l end
  local on = frame.box(bus.m, bus.o, lo, a, hi + 1, b + 1)
  for _, e in ipairs((feeders.around(surface, math.floor(on.left_top.x), math.floor(on.left_top.y), math.ceil(on.right_bottom.x) - 1,
      math.ceil(on.right_bottom.y) - 1, force))) do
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
    local e = grid[line.y] and grid[line.y][i]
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
  line.lanes = {left = left[1], right = right[1]}
  line.mixed = (#left > 1 or #right > 1) or nil
  line.state = (left[1] or right[1]) and "carrying" or "empty"
end

-- The underground and splitter that go with a belt: the splitter is the one of its speed that an item places, by name.
function M.tier(belt)
  local proto = prototypes.entity[belt]
  local under = proto.related_underground_belt
  local splitters = prototypes.get_entity_filtered{{filter = "type", type = "splitter"}}
  local splitter
  for _, name in ipairs(sorted.keys(splitters)) do
    local p = splitters[name]
    if not splitter and p.belt_speed == proto.belt_speed and p.items_to_place_this then splitter = name end
  end
  return {belt = belt, underground = under and under.name, reach = under and under.max_underground_distance, splitter = splitter}
end

-- What the rows beside the bus carry further along it, where none runs by the point asked about: {[item] = tiles from
-- there, down the flow (negative: against it)}. A bus being built has lines that start or end part way.
local function further(grid, under, lines, sides)
  local out, here, known = {}, {}, {}
  for _, l in ipairs(lines) do
    here[l.y] = true
    for _, name in pairs(l.lanes) do known[name] = true end
  end
  local a, b = lines[1].y, lines[#lines].y
  local function look_at(j)
    if here[j] then return false end
    local is = sorted.keys(grid[j] or {})
    local from
    for k, i in ipairs(is) do
      from = from or i
      local next_ = is[k + 1]
      if not (next_ and (next_ == i + 1 or (under[j] or {})[i + 1])) then
        if i - from + 1 >= MIN_RUN then
          local line = {y = j, from = from, to = i}
          look(grid, line)
          local away = from > 0 and from or i < 0 and i or nil
          for _, name in pairs(line.lanes) do
            if away and not known[name] and not line.mixed and (not out[name] or math.abs(away) < math.abs(out[name])) then
              out[name] = away
            end
          end
        end
        from = nil
      end
    end
    return next(grid[j] or {}) ~= nil
  end
  for _, step in ipairs({{a - 1, -1}, {b + 1, 1}}) do
    local j, free = step[1], 0
    while free <= GAP and j >= sides[1] and j <= sides[2] do
      free = look_at(j) and 0 or free + 1
      j = j + step[2]
    end
  end
  for j = a + 1, b - 1 do look_at(j) end
  return out
end

-- The free rows beside the outer line at `y0`, going `step`, as intervals along the bus: one look at the whole strip.
local function clear_side(surface, bus, y0, step)
  local from, to = bus.extent.from, bus.extent.to
  local a, b = y0 + step, y0 + step * FREE
  local depth = {}
  for _, e in ipairs(surface.find_entities_filtered{area = frame.box(bus.m, bus.o, from, math.min(a, b) + 0.1, to + 1, math.max(a, b) + 0.9),
      type = geometry.PASSABLE, invert = true}) do
    local box = e.bounding_box
    local x0, v0 = frame.unvec(bus.m, box.left_top.x - bus.o.x, box.left_top.y - bus.o.y)
    local x1, v1 = frame.unvec(bus.m, box.right_bottom.x - bus.o.x, box.right_bottom.y - bus.o.y)
    local near = step == 1 and math.floor(math.min(v0, v1) + 0.1) or math.floor(math.max(v0, v1) - 0.1)
    local d = math.max(0, (near - y0) * step - 1)
    for x = math.max(from, math.floor(math.min(x0, x1) + 0.1)), math.min(to, math.floor(math.max(x0, x1) - 0.1)) do
      depth[x] = math.min(depth[x] or FREE, d)
    end
  end
  local out = {}
  for x = from, to do
    local d, last = depth[x] or FREE, out[#out]
    if last and last.depth == d then last.x1 = x else out[#out + 1] = {x0 = x, x1 = x, depth = d} end
  end
  return out
end

-- The splitters and dives standing on the bus's lines. A splitter over a row that runs under it there isn't that row's: it
-- is the neighbour line's second half.
local function standing(grid, under, dives, lines)
  local out, row = {}, {}
  for n, l in ipairs(lines) do
    row[l.y] = n
    local seen = {}
    for x = l.from, l.to do
      local e = grid[l.y] and grid[l.y][x]
      if e and e.type == "splitter" and not (under[l.y] and under[l.y][x]) and not seen[e.unit_number] then
        seen[e.unit_number] = true
        local right = grid[l.y + 1] and grid[l.y + 1][x] == e
        out[#out + 1] = {line = n, kind = "splitter", x0 = x, x1 = x, side = right and "right" or "left"}
      end
    end
  end
  for _, d in ipairs(dives) do
    if row[d.y] then out[#out + 1] = {line = row[d.y], kind = "dive", x0 = d.x0, x1 = d.x1} end
  end
  table.sort(out, function(a, b)
    if a.line ~= b.line then return a.line < b.line end
    return a.x0 < b.x0
  end)
  return out
end

local function finish(surface, bus, grid, under, dives, sides)
  local lines = bus.lines
  bus.extent = {from = lines[1].from, to = lines[1].to}
  bus.groups, bus.gaps = {}, {}
  local group
  for n, l in ipairs(lines) do
    bus.extent.from, bus.extent.to = math.min(bus.extent.from, l.from), math.max(bus.extent.to, l.to)
    local prev = lines[n - 1]
    if prev and l.y == prev.y + 1 then
      group.to, group.count = l.y, group.count + 1
    else
      if prev then bus.gaps[#bus.gaps + 1] = {from = prev.y + 1, to = l.y - 1, free = l.y - prev.y - 1} end
      group = {from = l.y, to = l.y, count = 1}
      bus.groups[#bus.groups + 1] = group
    end
    l.group = #bus.groups
    l.tier = M.tier(l.belt)
    l.capacity_per_s = M.capacity(l.speed)
  end
  bus.taps = standing(grid, under, dives, lines)
  bus.further = further(grid, under, lines, sides)
  bus.clear = {left = clear_side(surface, bus, lines[1].y, -1), right = clear_side(surface, bus, lines[#lines].y, 1)}
  return bus
end

-- The bus heading `dir` by `at`, or nil and why not.
local function read_dir(surface, force, at, dir)
  local bus = {dir = dir, m = frame.make(dir), o = {x = math.floor(at.x), y = math.floor(at.y)}}
  -- (The origin is the frame's corner of the tile `at` is in, so that tile is (0, 0) whichever way the bus heads.)
  bus.o = frame.at(bus.m, bus.o, M.tile_of(bus, at))
  local found, grid, under, dives, sides = rows(surface, force, bus)
  if #found < 2 then return nil, {code = "bus_one_belt", gap = GAP, run = MIN_RUN} end
  local fed = feeds(surface, force, bus, found)
  local kept, out = {}, {}
  for _, l in ipairs(found) do
    if fed[l.y] then out[#out + 1] = {y = l.y, why = {code = "belt_feeds_machines"}}
    else
      look(grid, l)
      if l.mixed then out[#out + 1] = {y = l.y, why = {code = "belt_mixed"}}
      else kept[#kept + 1] = l end
    end
  end
  -- The cluster of lines no more than GAP apart, the one nearest the point.
  local best, best_d
  local first = 1
  for n = 1, #kept do
    if not kept[n + 1] or kept[n + 1].y - kept[n].y > GAP + 1 then
      if n > first then
        local a, b = kept[first].y, kept[n].y
        local d = (a <= 0 and b >= 0) and 0 or math.min(math.abs(a), math.abs(b))
        if d <= NEAR and (not best_d or d < best_d) then best, best_d = {first, n}, d end
      end
      first = n + 1
    end
  end
  if not best then
    local left = {}
    for _, x in ipairs(out) do
      local p = M.center(bus, 0, x.y)
      left[#left + 1] = {x = math.floor(p.x), y = math.floor(p.y), because = x.why}
    end
    return nil, {code = "bus_no_lines", left = left, gap = GAP, run = MIN_RUN}
  end
  bus.lines, bus.excluded = {}, out
  for n = best[1], best[2] do bus.lines[#bus.lines + 1] = kept[n] end
  return finish(surface, bus, grid, under, dives, sides)
end

-- The belt tiles of a bus's lines: what tells a bus from the branches taken off it, which can stand as close together.
local function length(bus)
  local n = 0
  for _, l in ipairs(bus.lines) do n = n + l.to - l.from + 1 end
  return n
end

local COMPASS = {"north", "east", "south", "west"}

-- Where side `side` of a bus lies on the map (1: right of the flow, -1: left).
function M.side_name(bus, side)
  return COMPASS[(bus.dir + (side == 1 and 1 or 3)) % 4 + 1]
end

function M.heading(bus) return COMPASS[bus.dir + 1] end

-- What was read, for a player: the lines from one side to the other, and the belts left out with why.
function M.describe(bus)
  local parts = {}
  for n, l in ipairs(bus.lines) do
    local prev = bus.lines[n - 1]
    if prev and l.y > prev.y + 1 then parts[#parts + 1] = (l.y - prev.y - 1) .. " free" end
    local a, b = l.lanes.left, l.lanes.right
    parts[#parts + 1] = not (a or b) and "a line with nothing on it" or (a == b or not (a and b)) and (a or b) or (a .. " and " .. b)
  end
  local out = "I read a bus heading " .. COMPASS[bus.dir + 1] .. ", from its " .. M.side_name(bus, -1) .. " side: " ..
    table.concat(parts, ", ")
  for _, x in ipairs(bus.excluded or {}) do
    local p = M.center(bus, bus.extent.from, x.y)
    out = out .. "; not counted: the belt by (" .. math.floor(p.x) .. "," .. math.floor(p.y) .. "), " .. words.say(x.why)
  end
  return out
end

-- " coal isn't on the bus here: ..." for each item of `further` that `why` (block_plan's bus_lacks) names.
function M.further_text(bus, why)
  local wanted = {[why.item] = true}
  for _, x in ipairs(why.lacks) do wanted[x.name] = true; if x.of then wanted[x.of] = true end end
  local out = ""
  for _, item in ipairs(sorted.keys(bus.further or {})) do
    local n = bus.further[item]
    if wanted[item] then
      out = out .. " " .. item .. " isn't on the bus here, but it is " .. math.abs(n) .. " tiles further " ..
        COMPASS[(bus.dir + (n > 0 and 0 or 2)) % 4 + 1] .. ": ping there."
    end
  end
  return out
end

-- The bus near `at` for `force`, or nil and why (a reason) there is none. Of the directions of the belts there, the one with most belt
-- in its lines wins (then the lowest).
function M.read(surface, force, at)
  local near = surface.find_entities_filtered{type = BELTS, force = force, position = at, radius = NEAR}
  if not near[1] then
    local ghost = surface.find_entities_filtered{type = "entity-ghost", ghost_type = BELTS, force = force, position = at,
      radius = NEAR, limit = 1}[1]
    return nil, ghost and {code = "bus_ghosts"} or {code = "no_belt_near", tiles = NEAR}
  end
  local dirs = {}
  for _, e in ipairs(near) do dirs[e.direction / 4] = true end
  local best, why
  for _, dir in ipairs(sorted.keys(dirs)) do
    local bus, reason = read_dir(surface, force, at, dir)
    if bus and (not best or length(bus) > length(best)) then best = bus end
    why = why or reason
  end
  if best then return best end
  return nil, why
end

local BELT_TYPES = {["transport-belt"] = true, ["underground-belt"] = true, splitter = true}

-- What stands at tile (i, j), read from the surface for the planner: nil when a belt could go there, else {kind, name, dir,
-- under}. `under`: an underground pair of the flow's direction runs below it.
function M.world(surface, force, bus)
  local tunnels = {}
  for _, l in ipairs(bus.lines) do
    for _, e in ipairs(surface.find_entities_filtered{type = "underground-belt", force = force,
        area = frame.box(bus.m, bus.o, l.from, l.y, l.to + 1, l.y + 1)}) do
      if e.direction == bus.dir * 4 and e.belt_to_ground_type == "input" and e.underground_belt_neighbour then
        local i0, j = M.tile_of(bus, e.position)
        local i1 = M.tile_of(bus, e.underground_belt_neighbour.position)
        for i = i0 + 1, i1 - 1 do tunnels[i .. "," .. j] = true end
      end
    end
  end
  local belt = bus.lines[1].belt
  return function(i, j)
    local p = M.center(bus, i, j)
    local under = tunnels[i .. "," .. j] or nil
    local e = surface.find_entities_filtered{area = geometry.box_around(p, 0.4), type = geometry.PASSABLE,
      invert = true, limit = 1}[1]
    if e then
      return {kind = BELT_TYPES[e.type] and e.type or "other", name = e.name, dir = e.direction / 4, under = under}
    end
    if not surface.can_place_entity{name = belt, position = p, force = force} then return {kind = "other", name = "the ground", under = under} end
    if under then return {under = true} end
  end
end

return M
