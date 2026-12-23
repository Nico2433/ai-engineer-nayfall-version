-- Taking belts off a read bus (bus_read.lua), as docs/main-bus.md does: a splitter on the line, its second half beside it, and
-- a belt that turns off to one side. It passes the lines in front by underground where the free tiles allow it, so they aren't
-- touched; else those lines dive for four tiles under the branch. This only plans: the steps to place, replace and remove, in
-- an order that keeps each line cut for one step at most, each with what it undoes to.
--
-- Worked out in the bus's frame, u across toward the side taken (u = j on the right, -j on the left), x along the flow.
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local bus_read = require("scripts.production.bus_read")

local M = {}

local STRIDE = 4 -- tiles between two taps of one plan

local BELTS = {["transport-belt"] = true, ["underground-belt"] = true, splitter = true}

-- What stands at tile (i, j), read from the surface for the planner: nil when a belt could go there, else {kind, name, dir,
-- under}. `under`: an underground pair of the flow's direction runs below it.
function M.world(surface, force, bus)
  local tunnels = {}
  for _, l in ipairs(bus.lines) do
    for _, e in ipairs(surface.find_entities_filtered{type = "underground-belt", force = force,
        area = frame.box(bus.m, bus.o, l.from, l.offset, l.to + 1, l.offset + 1)}) do
      if e.direction == bus.dir * 4 and e.belt_to_ground_type == "input" and e.underground_belt_neighbour then
        local i0, j = bus_read.tile_of(bus, e.position)
        local i1 = bus_read.tile_of(bus, e.underground_belt_neighbour.position)
        for i = i0 + 1, i1 - 1 do tunnels[i .. "," .. j] = true end
      end
    end
  end
  local belt = bus.lines[1].belt
  return function(i, j)
    local p = bus_read.center(bus, i, j)
    local under = tunnels[i .. "," .. j] or nil
    local e = surface.find_entities_filtered{area = {{p.x - 0.4, p.y - 0.4}, {p.x + 0.4, p.y + 0.4}}, type = geometry.PASSABLE,
      invert = true, limit = 1}[1]
    if e then
      return {kind = BELTS[e.type] and e.type or "other", name = e.name, dir = e.direction / 4, under = under}
    end
    if not surface.can_place_entity{name = belt, position = p, force = force} then return {kind = "other", name = "the ground", under = under} end
    if under then return {under = true} end
  end
end

-- The splitter of a belt: the one of its speed, by name (nil: none is placed by an item).
local function splitter_of(belt)
  local speed = prototypes.entity[belt].belt_speed
  local found = prototypes.get_entity_filtered{{filter = "type", type = "splitter"}}
  for _, name in ipairs(sorted.keys(found)) do
    local p = found[name]
    if p.belt_speed == speed and p.items_to_place_this then return name end
  end
end

local function underground_of(belt)
  local u = prototypes.entity[belt].related_underground_belt
  return u and u.name, u and u.max_underground_distance
end

-- What a tile holds, for a message.
local function named(t) return t.name or "a tunnel below" end

local function empty(t) return not t or t.kind == nil end

-- One tap of line `l` (with every line of the bus in `lines`, by u) at x; appends to `steps`. Returns the branch, or nil, why.
local function tap(ctx, l, x, steps)
  local bus, side = ctx.bus, ctx.side
  local u0 = side * l.offset
  local dir, across = bus.dir, frame.dir(bus.m, side == 1 and 2 or 0)
  local function at(i, u) return ctx.tile(i, side * u) end
  local function pos(i, u) return bus_read.center(bus, i, side * u) end
  local function step(op, name, i, u, d, extra)
    local s = {op = op, name = name, position = pos(i, u), dir = d}
    for k, v in pairs(extra or {}) do s[k] = v end
    steps[#steps + 1] = s
  end
  -- A plain belt of the line's row at i, with nothing below it.
  local function plain(i, u)
    local t = at(i, u)
    if not (t and t.kind == "transport-belt" and t.dir == dir and not t.under) then
      return nil, "no plain belt to work on at " .. serpent.line(pos(i, u)) .. ": " .. (t and named(t) or "nothing")
    end
    return t
  end
  local function free(i, u)
    local t = at(i, u)
    if empty(t) then return true end
    return nil, named(t) .. " is in the way at " .. serpent.line(pos(i, u))
  end

  -- The lines in front, nearest first.
  local front = {}
  for _, u in ipairs(ctx.rows) do
    if u > u0 then front[#front + 1] = u end
  end
  -- Line u dives four tiles under the branch: its exit first, then its entrance (the pair joins), then what lay between.
  local function dive(u)
    for i = x - 1, x + 2 do
      local t, why = plain(i, u)
      if not t then return nil, why end
    end
    local belt = at(x, u).name
    local under, reach = underground_of(belt)
    if not under or reach < 3 then return nil, belt .. " has no underground that reaches three tiles" end
    step("replace", under, x + 2, u, dir, {type = "output", old = {name = at(x + 2, u).name, dir = dir}})
    step("replace", under, x - 1, u, dir, {type = "input", old = {name = at(x - 1, u).name, dir = dir}})
    step("remove", belt, x, u, dir)
    step("remove", at(x + 1, u).name, x + 1, u, dir)
    return true
  end

  local t, why = plain(x, u0)
  if not t then return nil, why end
  local belt = t.name
  local splitter = splitter_of(belt)
  local under, reach = underground_of(belt)
  if not (splitter and under) then return nil, belt .. " has no splitter and underground to branch with" end
  if not plain(x - 1, u0) then return nil, "the line doesn't run straight into " .. serpent.line(pos(x, u0)) end

  -- Lines right beside the tapped one: the splitter's second half would lie on the first, so they dive.
  local n, r = 1, u0 + 1
  while front[n] == r do
    local ok, reason = dive(r)
    if not ok then return nil, reason end
    n, r = n + 1, r + 1
  end
  local beside = n > 1
  if not beside then
    local ok, reason = free(x, u0 + 1)
    if not ok then return nil, reason end
    ok, reason = free(x + 1, u0 + 1)
    if not ok then return nil, reason end
  end
  local out = {}
  -- The branch, row by row from the turn: `last` is its furthest row placed.
  local last = u0
  local function surface_to(u)
    for v = last + 1, u do
      local tunnelled = false
      for _, f in ipairs(front) do tunnelled = tunnelled or f == v end
      if not tunnelled then
        local ok, reason = free(x + 1, v)
        if not ok then return nil, reason end
      end
      out[#out + 1] = {op = "place", name = belt, position = pos(x + 1, v), dir = across}
    end
    last = math.max(last, u)
    return true
  end
  local ok, reason = surface_to(u0 + 1)
  if not ok then return nil, reason end
  while front[n] do
    -- A cluster: lines the branch can't surface between (under two free tiles apart).
    local a, m = front[n], n
    while front[m + 1] and front[m + 1] - front[m] <= 2 do m = m + 1 end
    local b = front[m]
    local enter, leave = a - 1, b + 1
    if a > last and enter > u0 + 1 and enter > last and leave - enter <= reach and free(x + 1, enter) and free(x + 1, leave)
        and not (at(x + 1, enter) or {}).under then
      ok, reason = surface_to(enter - 1)
      if not ok then return nil, reason end
      out[#out + 1] = {op = "place", name = under, position = pos(x + 1, enter), dir = across, type = "input"}
      out[#out + 1] = {op = "place", name = under, position = pos(x + 1, leave), dir = across, type = "output"}
      last = leave
    else
      for k = n, m do
        ok, reason = dive(front[k])
        if not ok then return nil, reason end
      end
      ok, reason = surface_to(b)
      if not ok then return nil, reason end
    end
    n = m + 1
  end
  local edge = ctx.rows[#ctx.rows]
  ok, reason = surface_to(math.max(edge + ctx.depth, last))
  if not ok then return nil, reason end

  -- The splitter over the line and the row beside it (free, or emptied by that line's dive), then the branch.
  steps[#steps + 1] = {op = "replace", name = splitter, dir = dir, old = {name = belt, dir = dir, position = pos(x, u0)},
    position = {x = (pos(x, u0).x + pos(x, u0 + 1).x) / 2, y = (pos(x, u0).y + pos(x, u0 + 1).y) / 2}}
  for _, s in ipairs(out) do steps[#steps + 1] = s end
  return {offset = l.offset, left_item = l.left_item, right_item = l.right_item, belt = belt, speed = l.speed,
    at = pos(x + 1, last), dir = across, splitter = x}
end

-- The plan to take `opts.offsets` (offsets of bus lines; or `opts.group`, a number of bus.groups, with `opts.count` belts, the
-- nearest to the side first) off to `opts.side` ("left" or "right" of the flow), the first splitter at tile `opts.at` along
-- the bus (bus_read.tile_of), the branches ending `opts.depth` (default 1) rows past the outer line. `tile` is M.world's, or
-- a stand-in. Returns {steps, branches, items = {[entity name] = n to have at hand}}, or nil and why it can't.
function M.plan(bus, opts, tile)
  local side = opts.side == "left" and -1 or 1
  local by_offset, rows = {}, {}
  for _, l in ipairs(bus.lines) do
    by_offset[l.offset] = l
    rows[#rows + 1] = side * l.offset
  end
  table.sort(rows)
  local offsets = opts.offsets
  if not offsets then
    local group = bus.groups[opts.group]
    if not group then return nil, "the bus has no group " .. tostring(opts.group) end
    local count = opts.count or 1
    if count > group.count then return nil, "group " .. opts.group .. " has " .. group.count .. " belts, not " .. count end
    offsets = {}
    for k = 0, count - 1 do offsets[#offsets + 1] = side == 1 and group.to - k or group.from + k end
  end
  local ctx = {bus = bus, side = side, rows = rows, tile = tile, depth = opts.depth or 1}
  local steps, branches = {}, {}
  for k, offset in ipairs(offsets) do
    local l = by_offset[offset]
    if not l then return nil, "the bus has no line " .. tostring(offset) .. " tiles across" end
    local branch, why = tap(ctx, l, opts.at + (k - 1) * STRIDE, steps)
    if not branch then return nil, why end
    branches[#branches + 1] = branch
  end
  local items = {}
  for _, s in ipairs(steps) do
    if s.op ~= "remove" then items[s.name] = (items[s.name] or 0) + 1 end
  end
  return {steps = steps, branches = branches, items = items}
end

-- The step that takes `s` back.
function M.inverse(s)
  if s.op == "place" then return {op = "remove", name = s.name, position = s.position, dir = s.dir} end
  if s.op == "remove" then return {op = "place", name = s.name, position = s.position, dir = s.dir} end
  return {op = "replace", name = s.old.name, position = s.old.position or s.position, dir = s.old.dir,
    old = {name = s.name, dir = s.dir, position = s.position}}
end

return M
