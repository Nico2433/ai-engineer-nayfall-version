-- Taking belts off a read bus (bus_read.lua), as docs/main-bus.md does: a splitter on the line, its second half beside it, and
-- a belt that turns off to one side. It passes the lines in front by underground where the free tiles allow it, so they aren't
-- touched; else those lines dive for four tiles under the branch. This only plans: the steps to place, replace and remove, in
-- an order that keeps each line cut for one step at most, each with what it undoes to. Entries that share `step` are done
-- in the same tick (a dive: its two ends and the belts between). Pure: what stands on a tile comes from the caller
-- (bus_read.world).
-- A tap's splitter gives the line that goes on priority: the branch gets only what that line can't take, so what is
-- downstream keeps all it had, whatever the block asks for.
--
-- Worked out in the bus's frame, u across toward the side taken (u = j on the right, -j on the left), x along the flow.
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local bus_read = require("scripts.production.bus_read")

local M = {}

local STRIDE = 4 -- tiles between two taps of one plan when only the first is placed

-- What a tile holds, for a message.
local function named(t) return t.name or "a tunnel below" end

local function empty(t) return not t or t.kind == nil end

-- One tap of line `l` (with every line of the bus in `lines`, by u) at x; appends to `steps`. Returns the branch, or nil, why.
local function tap(ctx, l, x, steps)
  local bus, side = ctx.bus, ctx.side
  local u0 = side * l.y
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
    local tier = ctx.tiers[u]
    local under, reach = tier.underground, tier.reach
    if not under or reach < 3 then return nil, belt .. " has no underground that reaches three tiles" end
    ctx.step = ctx.step + 1
    local one = ctx.step
    step("replace", under, x + 2, u, dir, {step = one, type = "output", old = {name = at(x + 2, u).name, dir = dir}})
    step("replace", under, x - 1, u, dir, {step = one, type = "input", old = {name = at(x - 1, u).name, dir = dir}})
    step("remove", belt, x, u, dir, {step = one})
    step("remove", at(x + 1, u).name, x + 1, u, dir, {step = one})
    for i = x - 1, x + 2 do ctx.put(i, side * u, (i == x - 1 or i == x + 2) and {kind = "underground-belt", name = under, dir = dir} or {under = true}) end
    return true
  end

  local t, why = plain(x, u0)
  if not t then return nil, why end
  local belt = t.name
  local splitter, under, reach = l.tier.splitter, l.tier.underground, l.tier.reach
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
    local function cluster(from)
      local m = from
      while front[m + 1] and front[m + 1] - front[m] <= 2 do m = m + 1 end
      return m
    end
    local a, m = front[n], cluster(n)
    local enter = a - 1
    -- (One dive passes the further clusters too while its exit stays within reach.)
    while front[m + 1] and front[cluster(m + 1)] + 1 - enter <= reach and free(x + 1, front[cluster(m + 1)] + 1) do
      m = cluster(m + 1)
    end
    local b = front[m]
    local leave = b + 1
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
    -- (The through line is the half away from the branch.)
    priority = across == (dir + 1) % 4 and "left" or "right",
    position = {x = (pos(x, u0).x + pos(x, u0 + 1).x) / 2, y = (pos(x, u0).y + pos(x, u0 + 1).y) / 2}}
  ctx.step = ctx.step + 1
  steps[#steps].step = ctx.step
  for _, s in ipairs(out) do
    ctx.step = ctx.step + 1
    s.step = ctx.step
    steps[#steps + 1] = s
    local i, j = bus_read.tile_of(bus, s.position)
    ctx.put(i, j, {kind = s.type and "underground-belt" or "transport-belt", name = s.name, dir = across})
  end
  for v = u0, u0 + 1 do ctx.put(x, side * v, {kind = "splitter", name = splitter, dir = dir}) end
  return {y = l.y, lanes = l.lanes, belt = belt, speed = l.speed,
    at = pos(x + 1, last), dir = across, splitter = x}
end

-- The plan to take `opts.lines` (their y; or `opts.group`, a number of bus.groups, with `opts.count` belts, the nearest to
-- the side first) off to `opts.side` ("left" or "right" of the flow). `opts.at`: the splitter's tile x for the first belt, the
-- others STRIDE further each, or a list with one for each. The branches end `opts.depth` (default 1) rows past the outer
-- line. `tile` is bus_read.world's, or a stand-in. Returns {steps, branches, items = {[entity name] = n to have at hand}}, or
-- nil and why it can't. steps[n] = {op = "place"|"replace"|"remove", name, position, dir, step, type (underground), priority (splitter), old}.
function M.plan(bus, opts, tile)
  local side = opts.side == "left" and -1 or 1
  local by_y, rows, tiers = {}, {}, {}
  for _, l in ipairs(bus.lines) do
    by_y[l.y] = l
    rows[#rows + 1] = side * l.y
    tiers[side * l.y] = l.tier
  end
  table.sort(rows)
  local wanted = opts.lines
  if not wanted then
    local group = bus.groups[opts.group]
    if not group then return nil, "the bus has no group " .. tostring(opts.group) end
    local count = opts.count or 1
    if count > group.count then return nil, "group " .. opts.group .. " has " .. group.count .. " belts, not " .. count end
    wanted = {}
    for k = 0, count - 1 do wanted[#wanted + 1] = side == 1 and group.to - k or group.from + k end
  end
  -- What the taps planned so far put on a tile stands there for the next one.
  local planned = {}
  local ctx = {bus = bus, side = side, rows = rows, tiers = tiers, depth = opts.depth or 1, step = 0,
    tile = function(i, j) return planned[i .. "," .. j] or tile(i, j) end,
    put = function(i, j, what) planned[i .. "," .. j] = what end}
  local steps, branches = {}, {}
  for k, y in ipairs(wanted) do
    local l = by_y[y]
    if not l then return nil, "the bus has no line " .. tostring(y) .. " tiles across" end
    local x
    if type(opts.at) == "table" then x = opts.at[k] else x = opts.at + (k - 1) * STRIDE end
    local before = #steps
    local branch, why = tap(ctx, l, x, steps)
    if not branch then return nil, why end
    for n = before + 1, #steps do steps[n].branch = k end
    branches[#branches + 1] = branch
  end
  local items = {}
  for _, s in ipairs(steps) do
    if s.op ~= "remove" then items[s.name] = (items[s.name] or 0) + 1 end
  end
  return {steps = steps, branches = branches, items = items}
end

-- The spot to stand at so that every one of `steps` is within `reach`, or nil and how many tiles they spread over: the taps
-- go in from one spot, so this decides whether they can at all (the site search asks, and the walk to them).
function M.spot(steps, reach)
  local lo, hi = {x = math.huge, y = math.huge}, {x = -math.huge, y = -math.huge}
  for _, s in ipairs(steps) do
    for _, k in ipairs({"x", "y"}) do lo[k], hi[k] = math.min(lo[k], s.position[k]), math.max(hi[k], s.position[k]) end
  end
  -- (The average first, where the walk has always gone; else the middle of what they spread over.)
  for _, spot in ipairs({geometry.middle(steps), {x = (lo.x + hi.x) / 2, y = (lo.y + hi.y) / 2}}) do
    local all = true
    for _, s in ipairs(steps) do all = all and util.distance(spot, s.position) <= reach - 0.5 end
    if all then return spot end
  end
  return nil, math.ceil(math.max(hi.x - lo.x, hi.y - lo.y)) + 1
end

-- A walk arrives this far short of where it was sent: a group is packed to be reached from there too.
M.SHORT = 1.5

-- `steps` in runs that each are reached from one spot, never splitting what is done in one tick (a dive). Nil and the
-- spread of the one that can't be reached at all.
local function pack(steps, reach)
  local groups, group, n = {}, {}, 1
  while n <= #steps do
    local unit, last = {}, n
    while last <= #steps and steps[last].step == steps[n].step do unit[#unit + 1], last = steps[last], last + 1 end
    local with = {table.unpack(group)}
    for _, s in ipairs(unit) do with[#with + 1] = s end
    if M.spot(with, reach) then group, n = with, last
    elseif group[1] then groups[#groups + 1], group = group, {}
    else return nil, select(2, M.spot(unit, reach)) end
  end
  if group[1] then groups[#groups + 1] = group end
  return groups
end

-- The steps of a plan as the engineer lays them: all from one spot as planned, or in groups that each leave every line
-- whole. Then each branch's dives come first, its belts from the block toward the line, its splitter last: nothing flows
-- into a branch that isn't finished.
function M.groups(steps, reach)
  if M.spot(steps, reach) then return {steps} end
  local order, k = {}, 1
  while steps[k] do
    local branch, dives, belts, splitter = steps[k].branch, {}, {}, nil
    while steps[k] and steps[k].branch == branch do
      local s, dive = steps[k], false
      for _, o in ipairs(steps) do dive = dive or o.step == s.step and o.op == "remove" end
      if dive then dives[#dives + 1] = s elseif s.priority then splitter = s else belts[#belts + 1] = s end
      k = k + 1
    end
    for _, s in ipairs(dives) do order[#order + 1] = s end
    for i = #belts, 1, -1 do order[#order + 1] = belts[i] end
    order[#order + 1] = splitter
  end
  return pack(order, reach - M.SHORT)
end

-- What to take back next of `undo` (in the order laid): the last laid that one spot reaches, in the order to take it.
function M.back(undo, reach)
  local reversed = {}
  for i = #undo, 1, -1 do reversed[#reversed + 1] = undo[i] end
  if M.spot(reversed, reach) then return reversed end
  local groups = pack(reversed, reach - M.SHORT)
  return groups and groups[1]
end

-- The step that takes `s` back.
function M.inverse(s)
  if s.op == "place" then return {op = "remove", name = s.name, position = s.position, dir = s.dir, step = s.step} end
  if s.op == "remove" then return {op = "place", name = s.name, position = s.position, dir = s.dir, step = s.step} end
  return {op = "replace", name = s.old.name, position = s.old.position or s.position, dir = s.old.dir, step = s.step,
    old = {name = s.name, dir = s.dir, position = s.position}}
end

return M
