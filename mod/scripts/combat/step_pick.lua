-- Where a step can go: the eight directions, what each costs over burning ground and under worms, and which one a step takes.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local threat = require("scripts.knowledge.threat")
local how_near = require("scripts.knowledge.calm")
local standable = require("scripts.knowledge.refuge").standable

local M = {}

-- What a step from `at` by way of `near` to `far` does with `worms` (calm.worms_by): whether it goes under one that doesn't reach
-- it where it stands, and whether it draws away from every one that does.
function M.by_worms(worms, at, near, far)
  local enters, reached, leaves = false, false, true
  for _, w in ipairs(worms) do
    local d = util.distance(at, w)
    if d <= w.r then
      reached = true
      leaves = leaves and util.distance(far, w) > d
    elseif util.distance(near, w) <= w.r or util.distance(far, w) <= w.r then
      enters = true
    end
  end
  return enters, reached and leaves
end
local SAME = 0.25 -- scores this close are about the same
function M.wrap(a)
  while a > math.pi do a = a - 2 * math.pi end
  while a <= -math.pi do a = a + 2 * math.pi end
  return a
end
-- The best of the probed directions toward the angle `want` (one that goes under a worm is none while another heads that way,
-- sideways at the least; in a worm's reach, of two about the same the one that leaves it); and, when that angle falls between it
-- and the next free one, that neighbour with the share of the ticks to walk it (a player's heading is no eight-way snap:
-- alternating the two gives the angle).
function M.choose(dirs, want)
  local round = false -- (there is a way that isn't under a worm)
  for _, d in ipairs(dirs) do round = round or d.free and not d.enters and math.cos(d.a - want) > -0.01 end
  local function open(d) return d.free and not (round and d.enters) end
  local best, best_score
  for i, d in ipairs(dirs) do
    if open(d) then
      local score = math.cos(d.a - want) - d.cost
      local was = best and dirs[best].leaves
      if not best_score or score > best_score + (was and not d.leaves and SAME or 0)
          or (d.leaves and not was and score > best_score - SAME) then
        best, best_score = i, score
      end
    end
  end
  if not best then return nil end
  local delta = M.wrap(want - dirs[best].a)
  if math.abs(delta) > 0.05 and math.abs(delta) <= math.pi / 4 + 0.1 then
    local next = (best - 1 + (delta > 0 and 1 or -1)) % 8 + 1
    if open(dirs[next]) and dirs[next].cost <= dirs[best].cost + 0.25 then
      return dirs[best].dir, dirs[next].dir, math.min(1, math.abs(delta) / (math.pi / 4))
    end
  end
  return dirs[best].dir
end

local STEP_DIRS = {}
for i, name in ipairs(geometry.DIRECTIONS) do STEP_DIRS[i] = {(i - 1) * 45, name} end
-- Burning ground near the engineer (acid splashes, flames: the `fire` entities, any mod's): where not to walk.
-- And the clouds that hurt (a dying toxic biter leaves one, a poison capsule makes one): each as {position, radius}, read from the
-- cloud's own damaging action (data-final-fixes.lua). `pool_reach` (the job's, `widened`): kept on the list, for `burning`.
function M.hazards_at(surface, position, radius, pool_reach)
  local list = surface.find_entities_filtered{type = "fire", position = position, radius = radius}
  list.pool_reach = pool_reach
  if prototypes.mod_data["ai-engineer-clouds"] then
    for _, c in ipairs(surface.find_entities_filtered{type = "smoke-with-trigger", position = position, radius = radius + 6}) do
      local info = threat.cloud(c.name)
      if info and info.harm then list[#list + 1] = {position = c.position, radius = (info.radius or 3) + 1} end
    end
  end
  return list
end
function M.hazards(e, pool_reach)
  return M.hazards_at(e.surface, e.position, 8, pool_reach)
end
-- Tiles from a pool's middle a body is taken to be in it, until that pool has hurt it from farther: no prototype says how far a
-- pool reaches, and one that later spits came down by is fed by them and hurts where they landed too.
local POOL = 1.6
-- How far from `pool`'s middle a body is in it, by what the job has seen of it (`seen`: {pool, far} each, or nil). A fire has no
-- unit number: a pool is told by its entity.
local function pool_far(seen, pool)
  for _, s in ipairs(seen or {}) do
    if s.pool == pool then return s.far end
  end
  return POOL
end
-- `seen` with this hit taken in (`source`, if a pool: half a tile past where it hurt) and the pools that are gone dropped.
function M.widened(seen, e, source)
  if not (source and source.valid and source.type == "fire") then return seen end
  local far = util.distance(source.position, e.position) + 0.5
  if far <= pool_far(seen, source) then return seen end
  local out = {{pool = source, far = far}}
  for _, s in ipairs(seen or {}) do
    if s.pool.valid and s.pool ~= source then out[#out + 1] = s end
  end
  return out
end
-- How much of `list` is within `within` of `position`: a fire counts one; a cloud one to three, the deeper in, the more. No `within`:
-- whether a body there is in it, each pool as far as it has shown (`list.pool_reach`).
function M.burning(list, position, within)
  local n = 0
  for _, f in ipairs(list) do
    local d = util.distance(f.position, position)
    -- (A cloud is a plain table with a radius; a fire is an entity, which has no such field to ask for.)
    if type(f) == "table" then
      if d <= math.max(within or POOL, f.radius) then n = n + 1 + 2 * math.max(0, 1 - d / f.radius) end
    elseif d <= (within or pool_far(list.pool_reach, f)) then
      n = n + 1
    end
  end
  return n
end
-- The eight directions as the walk can take them: whether the step ahead is ground to stand on, and what burning ground costs on
-- it (the step ahead and the one after); standing in it already, the way out matters more than the way wanted. One probe is eight
-- searches of the ground, so a fight takes one every 10 ticks and chooses from it every 5 (`choose`).
function M.probe(e, fires)
  fires = fires or M.hazards(e)
  local inside = M.burning(fires, e.position) > 0
  local worms = how_near.worms_by(e)
  local out = {}
  for i, d in ipairs(STEP_DIRS) do
    local a = math.rad(d[1])
    local target = {x = e.position.x + math.cos(a) * 1.6, y = e.position.y + math.sin(a) * 1.6}
    local entry = {a = a, dir = defines.direction[d[2]], free = false, cost = 0}
    if standable(e, target) then
      local on = M.burning(fires, target)
      local further = {x = e.position.x + math.cos(a) * 3.6, y = e.position.y + math.sin(a) * 3.6}
      local beyond = M.burning(fires, further)
      entry.enters, entry.leaves = M.by_worms(worms, e.position, target, further)
      entry.free, entry.cost = true, (inside and 2 or 1.5) * math.min(on, 3) + (inside and 1 or 0.5) * math.min(beyond, 3)
    end
    out[i] = entry
  end
  return out
end
-- The best of the eight directions toward (dx, dy) whose next step is ground to stand on, keeping off burning ground.
function M.step_toward(e, dx, dy, fires)
  return (M.choose(M.probe(e, fires), math.atan2(dy, dx)))
end

return M
