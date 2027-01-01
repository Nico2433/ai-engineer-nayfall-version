-- Where a block stands beside its bus (docs/plans/bus-blocks.md, section 5): the side of the mark, the first place along the
-- flow from the mark where the taps' tiles are free on every line and the rectangle is clear, then the other side. Stepped:
-- one part of one place a step: its rectangle, its taps, a few of its entities against the ground.
--
-- The block's frame: x along the flow, y away from the bus, (0, 0) on the nearest line. A site: {m, o (core/frame.lua), x0
-- (the bus tile of block x = 0), side, lines = {y per branch}, at = {splitter x per branch}, taps (bus_taps.plan)}.
local util = require("scripts.core.util")
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local bus_read = require("scripts.production.bus_read")
local bus_taps = require("scripts.production.bus_taps")
local bus_planned = require("scripts.production.bus")
local goals = require("scripts.production.goals")
local site = require("scripts.knowledge.site")
local claims = require("scripts.production.claims")
local words = require("scripts.words.init")

local M = {}

local ALONG = 64 -- tiles past the mark tried on each side
local CHECKS = 7 -- entities checked against the ground a step

-- The entity a block element becomes.
function M.entity_name(e, names)
  if e.kind == "belt" then return names.belt end
  if e.kind == "chest" then return names.chest end
  if e.kind == "inserter" then return e.fact.name end
  return e.name
end

-- Where block element `e` stands on the map at site `at`, and its direction (0-3).
function M.place_of(at, e)
  local p = frame.at(at.m, at.o, e.x + (e.w or 1) / 2, e.y + (e.h or 1) / 2)
  return p, frame.dir(at.m, (e.kind == "belt" or e.kind == "inserter") and e.dir or 0)
end

-- Whether a branch puts this element down (the block's belt at the head of its column).
function M.tapped(block, e)
  if e.kind ~= "belt" or e.y ~= 1 then return false end
  for _, s in ipairs(block.sources) do
    if s.x == e.x then return true end
  end
  return false
end

-- The line each branch is taken from on side `side`, its splitter at tile `x0 + branch.x - 1`: of the item's lines that
-- carry nothing else and run there, the nearest to the side. A tap goes only into what was read: a belt past a line's end
-- (beyond a chest, or one still to be built) is another stretch, which the budget never looked at.
local function lines_for(bus, block, side, x0)
  local out = {}
  for k, branch in ipairs(block.branches) do
    local best, carries
    local x = x0 + branch.x - 1
    for _, l in ipairs(bus.lines) do
      local a, b = l.lanes.left, l.lanes.right
      if (a == branch.item or b == branch.item) and (not a or a == branch.item) and (not b or b == branch.item) then
        carries = true
        if l.from < x and l.to > x and (not best or side * l.y > side * best) then best = l.y end
      end
    end
    if not best then
      return nil, carries and {code = "bus_line_short", item = branch.item} or {code = "bus_no_line_alone", item = branch.item, bus = bus_read.describe(bus)}
    end
    out[k] = best
  end
  return out
end

-- Which side of the bus the compass side `want` is (1 or -1), or nil and why: a branch leaves a bus across it only.
function M.side_of(bus, want)
  for _, side in ipairs({1, -1}) do
    if bus_read.side_name(bus, side) == want then return side end
  end
  return nil, {code = "wrong_side", heading = bus_read.heading(bus), left = bus_read.side_name(bus, -1), right = bus_read.side_name(bus, 1), want = want}
end

-- The search for a site by `mark` (a map position), on the side `want` names when one was asked for. `before`: the splitter of ours furthest up these lines, if any. A tap
-- gets what passes the taps further down, so a block above ours takes nothing from them: it is looked for there first.
function M.start(bus, block, names, mark, before, want)
  local i, j = bus_read.tile_of(bus, mark)
  local first, last = bus.lines[1].y, bus.lines[#bus.lines].y
  -- A mark clearly beside the bus asks for that side; one on it (or a tile off) leaves the side to the room there is.
  local side, asked
  if want then side, asked = assert(M.side_of(bus, want)), true
  elseif j > last + 1 then side, asked = 1, true
  elseif j < first - 1 then side, asked = -1, true
  else
    local function room(list)
      local least = math.huge
      for _, c in ipairs(list) do
        if c.x1 >= i and c.x0 <= i + block.w then least = math.min(least, c.depth) end
      end
      return least
    end
    side = room(bus.clear.right) >= room(bus.clear.left) and 1 or -1
  end
  -- The places along the bus, in the order they are tried.
  local places = {}
  if before then
    local from = math.min(i, before - block.w - 1)
    for k = 0, ALONG do places[#places + 1] = from - k end
  end
  for k = 0, ALONG do places[#places + 1] = i + k end
  -- (Then up the bus from the mark: a line that ends not far past it is still tapped.)
  for k = 1, ALONG do places[#places + 1] = i - k end
  return {bus = bus, block = block, names = names, places = places, sides = {side, -side}, asked = asked, named = want, s = 1, k = 1}
end

local function frame_of(bus, side, x0)
  local edge = side == 1 and bus.lines[#bus.lines].y or bus.lines[1].y
  return {m = frame.make(bus.dir, side == -1), o = frame.at(bus.m, bus.o, x0, side == 1 and edge or edge + 1), x0 = x0, side = side}
end

-- Whether `bus` is the engineer's own planned one (keep-busy's: a line of it runs through the ground that bus holds). Its
-- area is where the columns on it go, so it isn't kept from a block hung from it; the plans and goals in there still are.
-- Another engineer's planned bus stays kept out, this one or not (claims.keep_out).
local function own_bus(rec, bus)
  local plan = rec.auto and rec.auto.ore_plan
  local g = plan and bus_planned.geometry(plan, true)
  if not g then return false end
  local area = bus_planned.area(g)
  for _, line in ipairs(bus.lines) do
    if site.overlaps(area, frame.box(bus.m, bus.o, line.from, line.y, line.to + 1, line.y + 1)) then return true end
  end
  return false
end

-- What a block on `bus` keeps out of within `near`: what every goal's search does, this engineer's own plant room and plans too.
function M.kept(rec, bus, near)
  return claims.site_keep_out(rec, {without_bus = own_bus(rec, bus), near = near})
end

-- What is wrong with the rectangle of the block at `at`, or nil: what stands there and what is planned there.
local function rectangle(search, rec, at)
  local block = search.block
  local e = rec.entity
  -- (One free tile on each long side and past the tail.)
  local box = frame.box(at.m, at.o, -1, 1, block.w + 1, block.h + 2)
  local inner = geometry.grow(box, -0.1)
  local found = e.surface.find_entities_filtered{area = inner, type = geometry.PASSABLE, invert = true, limit = 1}[1]
  if found then return found.name .. " at " .. geometry.short_text(found.position) end
  -- (Two free tiles to a neighbour: a walking player and a pole line.)
  local apart = frame.box(at.m, at.o, -2, 1, block.w + 2, block.h + 2)
  local kept = M.kept(rec, search.bus, apart)
  if not claims.free(kept, apart) then
    search.ghosts = search.ghosts or kept.ghosts
    return "ground another plan or goal holds"
  end
end

-- The next few elements against the ground: nil while there are more, true when all can stand, or why not.
local function ground(search, rec)
  local at, block = search.trying, search.block
  local e = rec.entity
  for n = at.checked + 1, math.min(#block.entities, at.checked + CHECKS) do
    local element = block.entities[n]
    local name = M.entity_name(element, search.names)
    local p, dir = M.place_of(at, element)
    if not M.tapped(block, element) then
      if not util.can_build(e.surface, e.force, name, p, dir) then return "the ground at " .. geometry.short_text(p) end
      local tower = site.tower_refusal(e.surface, e.force, name, p, dir)
      if tower then return tower end
    end
  end
  at.checked = at.checked + CHECKS
  if at.checked >= #block.entities then return true end
end

M.lines_for = lines_for -- (test bus)

local function taps(search, rec, at)
  local bus, block = search.bus, search.block
  local lines, why = lines_for(bus, block, at.side, at.x0)
  if not lines then return why end
  local splitters = {}
  for k, branch in ipairs(block.branches) do splitters[k] = at.x0 + branch.x - 1 end
  local plan, reason = bus_taps.plan(bus, {lines = lines, at = splitters, side = at.side == 1 and "right" or "left", depth = 1},
    bus_read.world(rec.entity.surface, rec.entity.force, bus))
  if not plan then return reason end
  -- (Before a machine stands: taps that can't all be laid make the whole block for nothing.)
  local groups, spread = bus_taps.groups(plan.steps, rec.entity.build_distance)
  if not groups then
    return string.format("the taps would spread over %d tiles at one line, more than one step there can be laid in with my reach of %d", spread, rec.entity.build_distance), true
  end
  at.lines, at.at, at.taps = lines, splitters, plan
end

local function side_text(search, n) return bus_read.side_name(search.bus, search.sides[n]) end

local function no_room(search)
  -- (Where the reason is the taps, room has nothing to do with it.)
  if search.far and search.far[1] then return nil, "TAPS_OUT_OF_REACH" end
  return {w = search.block.w, h = search.block.h}, "NO_ROOM"
end

-- `far`: the reason is the taps' spread, not room.
local function next_place(search, why, far)
  search.trying = nil
  search.why, search.far = search.why or {}, search.far or {}
  -- (The first place's reason is the side's, but a line that ends before it says nothing of the places where it runs.)
  local was = search.why[search.s]
  if not was or type(was) == "table" and was.code == "bus_line_short" and not (type(why) == "table" and why.code == "bus_line_short") then
    search.why[search.s], search.far[search.s] = why, far
  end
  search.k = search.k + 1
  if search.k <= #search.places then return false end
  search.k, search.s = 1, search.s + 1
  if search.s <= #search.sides then return false end
  search.done = true
  local room, code = no_room(search)
  search.code = code
  search.refusal = {code = "block_no_room", room = room, asked = search.asked, named = search.named, first = side_text(search, 1),
    second = side_text(search, 2), why_first = search.why[1], why_second = search.why[2]}
  if search.ghosts then search.refusal = words.wrap(search.refusal, {code = "player_ghosts"}) end
  return true
end

-- A step, in the engineer's turn and share of the tick's budget. True when over: search.site, or search.refusal. `clock`
-- (tests) stands in for game.tick.
function M.step(search, rec, clock)
  if search.done then return true end
  -- (The index of the goals' ground, on a cold cache a few goals a step: asked whole it would be built in one tick.)
  if not goals.layout_ready(rec.entity.surface.name) then return false end
  if not util.turn(rec.id .. ":block", clock, util.budget_left(clock) >= util.SEARCH_UNITS) then return false end
  util.take(util.SEARCH_UNITS, clock)
  local at = search.trying
  if at and not at.taps then
    local why, far = taps(search, rec, at)
    if why then return next_place(search, why, far) end
    at.checked = 0
    return false
  end
  if at then
    local got = ground(search, rec)
    if got == nil then return false end
    if got ~= true then return next_place(search, got) end
    -- (Another engineer's block may have taken the ground while this one was checked.)
    local since = rectangle(search, rec, at)
    if since then return next_place(search, since) end
    search.trying, search.done = nil, true
    -- (The side that was asked for has no room: the other one is told, not taken.)
    if search.asked and search.s > 1 then
      local room, code = no_room(search)
      search.code = code
      search.refusal = {code = "block_other_side", room = room, named = search.named, first = side_text(search, 1), why_first = search.why[1],
        far = search.far and search.far[1] and true or false, second = side_text(search, 2),
        ask_side = search.named and bus_read.side_name(search.bus, search.sides[2]) or nil}
      return true
    end
    search.site = at
    return true
  end
  at = frame_of(search.bus, search.sides[search.s], search.places[search.k])
  local why = rectangle(search, rec, at)
  if why then return next_place(search, why) end
  search.trying = at
  return false
end

return M
