-- Where the build order places things: can_place, drill_fits, chest_spot, owner_clear, fits, offsets (the ring), find_spot.

local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local ap_core = require("scripts.auto.autopilot_core")
local how_near = require("scripts.knowledge.calm")
local DRILL = ap_core.DRILL
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local EAST = ap_core.EAST
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local WEST = ap_core.WEST
local key = ap_core.key
local state = ap_core.state
local P = {}

-- Where to build

-- Every spot check counts trees and rocks as cleared (placing chops them): a power plant row or a pole that
-- only trees are in the way of still fits.
local PASSABLE = util.PASSABLE
local can_place = util.can_build

-- A drill at `p` covers only `ore` on every tile and can be placed.
local function drill_fits(surface, force, ore, p, dir)
  local proto = prototypes.entity[DRILL]
  local counts = jobs.drill_resources(surface, proto, p)
  local size = math.floor(proto.mining_drill_radius * 2 + 0.5)
  local name, n = next(counts)
  return name == ore and n == size * size and next(counts, name) == nil and can_place(surface, force, DRILL, p, dir)
end

-- Where a drill at `p` facing south drops its output, as the center of a 1x1 chest.
local function chest_spot(p)
  local v = prototypes.entity[DRILL].vector_to_place_result or {0.5, -1.3}
  local vx, vy = v.x or v[1], v.y or v[2]
  return geometry.tile_center(p.x - vx, p.y - vy)
end

-- No player-built entity close by: the owner's space is left alone.
local function owner_clear(surface, force, p)
  for _, entity in ipairs(surface.find_entities_filtered{area = {{p.x - 3, p.y - 3}, {p.x + 5, p.y + 5}}, force = force}) do
    if entity.last_user then return false end
  end
  return true
end

-- A ring of four coal drills, each feeding the next: offsets and directions from the first.
local RING = {{0, 0, EAST}, {2, 0, SOUTH}, {2, 2, WEST}, {0, 2, NORTH}}

local function fits(surface, force, goal, p)
  if goal.kind == "pair" then
    return drill_fits(surface, force, goal.ore, p, SOUTH) and can_place(surface, force, FURNACE, {x = p.x, y = p.y + 2}, NORTH)
  elseif goal.kind == "loop" then
    return drill_fits(surface, force, goal.ore, p, EAST) and drill_fits(surface, force, goal.ore, {x = p.x + 2, y = p.y}, WEST)
  elseif goal.kind == "ring" then
    for _, r in ipairs(RING) do
      if not drill_fits(surface, force, goal.ore, {x = p.x + r[1], y = p.y + r[2]}, r[3]) then return false end
    end
    return true
  end
  return drill_fits(surface, force, goal.ore, p, SOUTH) and can_place(surface, force, CHEST, chest_spot(p), NORTH)
end

-- Offsets around an anchor, nearest first, preferring the same row so buildings line up.
local OFFSETS
local function offsets()
  if OFFSETS then return OFFSETS end
  OFFSETS = {}
  for dx = -20, 20 do
    for dy = -20, 20 do OFFSETS[#OFFSETS + 1] = {dx, dy} end
  end
  local function cost(o) return math.abs(o[1]) + 2 * math.abs(o[2]) end
  table.sort(OFFSETS, function(a, b)
    if cost(a) ~= cost(b) then return cost(a) < cost(b) end
    if a[2] ~= b[2] then return a[2] < b[2] end
    return a[1] < b[1]
  end)
  return OFFSETS
end

-- What a search asks the game a decision, at most (a question is some 10 microseconds), and how long one left off is still gone on with.
local LOOK, LOOK_STALE = 300, 3600
local SPOT, WAY = 4, 12 -- what a spot looked at counts as, and the arithmetic of a pole run besides what it asks

-- Goes through a search's spots: `try(i, asked)` for i = 1 to `n` gives what is found there and adds to `asked.n` what it asked.
-- After LOOK questions it stops, and the next decision goes on from the next spot (`looks`, by `what`: the search and where it
-- is). Returns what it found, or nil and whether it is still looking.
local function look(rec, what, n, try)
  local looks = state(rec).looks or {}
  state(rec).looks = looks
  for k, left in pairs(looks) do
    if game.tick - left.tick >= LOOK_STALE then looks[k] = nil end
  end
  local asked = {n = 0}
  for i = looks[what] and looks[what].i or 1, n do
    local found = try(i, asked)
    if found or asked.n >= LOOK and i < n then
      looks[what] = not found and {i = i + 1, tick = game.tick} or nil
      return found, not found
    end
  end
  looks[what] = nil
end

-- A spot for `goal`'s drill (whole-number coordinates): next to the first one like it, else on the patch
-- nearest home. Returns nil and why when there's none, and true after them while it is still looking (look).
-- A spot whose drill and furnace below it would be on claimed ground (claims.keep_out: a belt line laid out there would
-- find its spot taken) is passed over.
local function find_spot(rec, w, goal)
  local s, e = state(rec), rec.entity
  local avoid = claims.keep_out(rec)
  local first = w.first[key(goal)] or w.first["loop:" .. goal.ore]
  local anchor, close = first and first.position, nil
  if not anchor then
    local bases = how_near.kept_ground(rec, util.enemy_bases(e.surface, s.home, 256 + util.NEST_CLEARANCE))
    local ore = jobs.nearest(e.surface, {goal.ore}, s.home, nil, 256, bases)
    -- (None but by a place work is kept from: another patch may lie right beside that one.)
    if not ore and next(rec.rests or {}) then
      close = 16
      bases = how_near.kept_ground(rec, util.enemy_bases(e.surface, s.home, 256 + util.NEST_CLEARANCE), close)
      ore = jobs.nearest(e.surface, {goal.ore}, s.home, nil, 256, bases)
    end
    if not ore then
      local kept = next(rec.rests or {}) and jobs.nearest(e.surface, {goal.ore}, s.home, nil, 256, util.enemy_bases(e.surface, s.home, 256 + util.NEST_CLEARANCE))
      return nil, "there's no " .. goal.ore .. " within 256 tiles that's " ..
        (kept and "out of reach of the worms, turrets or nests that kept me from it" or "safe from enemy nests")
    end
    anchor = ore.position
  end
  local bases = how_near.kept_ground(rec, util.enemy_bases(e.surface, anchor, 30 + util.NEST_CLEARANCE), close)
  local ax, ay = math.floor(anchor.x + 0.5), math.floor(anchor.y + 0.5)
  avoid = claims.round(avoid, geometry.box_around(anchor, 25))
  local ring = offsets()
  local spot, looking = look(rec, goal.kind .. " " .. goal.ore .. " " .. ax .. "," .. ay, #ring, function(i, asked)
    local p = {x = ax + ring[i][1], y = ay + ring[i][2]}
    -- (The 4x4 from the drill's corner: a pair's furnace below it, a loop's or ring's drills beside it.)
    if s.skip[p.x .. "," .. p.y] or util.base_near(bases, p) or not claims.free(avoid, geometry.box(p.x - 1, p.y - 1, p.x + 3, p.y + 3)) then return nil end
    asked.n = asked.n + SPOT
    return fits(e.surface, e.force, goal, p) and owner_clear(e.surface, e.force, p) and p
  end)
  if spot then return spot end
  if looking then return nil, "looking for a clear spot for a drill on " .. goal.ore, true end
  return nil, "there's no free spot fully on " .. goal.ore .. " near " .. serpent.line(util.pos(anchor))
end

P.PASSABLE = PASSABLE
P.can_place = can_place
P.drill_fits = drill_fits
P.chest_spot = chest_spot
P.owner_clear = owner_clear
P.RING = RING
P.fits = fits
P.offsets = offsets
P.look = look
P.SPOT, P.WAY = SPOT, WAY
P.find_spot = find_spot
return P
