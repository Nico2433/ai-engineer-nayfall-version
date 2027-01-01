-- What stands in the way of a round (knowledge/arms' questions about a line of fire): what of ours it would hit, and the trees
-- and rocks that take it instead of what it is fired at.
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local util = require("scripts.core.util")
local M = {}

local function struck(ent, strikes)
  local layers = ent.prototype.collision_mask.layers
  if not strikes then return next(layers) ~= nil end
  for layer in pairs(layers) do if strikes[layer] then return true end end
  return false
end
-- Where `ent` stands from the line that leaves `from` along (ax, ay): tiles along it, and off it.
local function off_line(ent, from, ax, ay, len)
  local bx, by = ent.position.x - from.x, ent.position.y - from.y
  return (bx * ax + by * ay) / len, math.abs(bx * ay - by * ax) / len
end

-- What of ours moves by itself: it may walk into a line of fire held open, and a round that reaches it is never a pellet too many.
local MOVES = {"character", "car", "spider-vehicle", "locomotive", "cargo-wagon", "fluid-wagon", "artillery-wagon"}
local moves = {}
for _, t in ipairs(MOVES) do moves[t] = true end
-- Whether something of ours stands in the way of pellets fired from the engineer at `position` (`spread`: how wide they scatter
-- there): within a cone from half a tile wide at the muzzle. Only what they collide with (`strikes`, threat.ammo): robots fly over it.
-- What moves by itself counts as far as the gun `reach`es (a shotgun's pellets always fly on that far), and they are as wide as
-- `spread` from the target on: no narrower than the real cone, aimed there or at the end of its reach. A building counts just past
-- the target and in half that width: a stray pellet on a wall is nothing, not firing while it is bitten is its life.
function M.own_in_line(e, position, spread, strikes, reach)
  local ax, ay = position.x - e.position.x, position.y - e.position.y
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.5 then return false end
  local far = math.max(len + 4, (reach or 0) + 1)
  local mid = {x = e.position.x + ax / len * far / 2, y = e.position.y + ay / len * far / 2}
  for _, ent in ipairs(e.surface.find_entities_filtered{position = mid, radius = far / 2 + spread + 4, force = enemies.spared(e.force)}) do
    if ent ~= e and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local along, off = off_line(ent, e.position, ax, ay, len)
      local moving = moves[ent.type]
      if along > 0.5 and along < (moving and far or len + 4) then
        local half = math.max((ent.tile_width or 1), (ent.tile_height or 1)) / 2
        if off < half + 0.2 + spread * math.min(along / len, 1) * (moving and 1 or 0.5) and struck(ent, strikes) then return true end
      end
    end
  end
  return false
end

-- Whether anything of ours that moves by itself, besides the engineer and what it rides, is within `radius` of it: somebody who may
-- walk into a line of fire held open.
function M.ours_about(e, radius)
  for _, other in ipairs(e.surface.find_entities_filtered{type = MOVES, position = e.position, radius = radius, force = enemies.spared(e.force)}) do
    if other ~= e and other ~= e.vehicle then return true end
  end
  return false
end

-- The trees and rocks in `box` that rounds stopped by scenery (`stopped`: threat.ammo's) run into. (Cliffs don't: tested.)
function M.scenery(surface, box, stopped)
  local out = {}
  for _, ent in ipairs(surface.find_entities_filtered{area = box, type = {"tree", "simple-entity"}}) do
    if ent.health and struck(ent, stopped.layers) then out[#out + 1] = ent end
  end
  return out
end
-- Those of `scenery` a round `width` wide from `from` to `to` runs into.
function M.blockers(scenery, from, to, width)
  local out = {}
  local ax, ay = to.x - from.x, to.y - from.y
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.5 then return out end
  for _, ent in ipairs(scenery) do
    if ent.valid then
      local along, off = off_line(ent, from, ax, ay, len)
      if along > 0.5 and along < len - 0.5 and off < util.body_radius(ent.prototype) + width / 2 then out[#out + 1] = ent end
    end
  end
  return out
end
-- The rounds it takes to clear the lines from `from` to each of `targets`: every thing in them broken once.
function M.rounds_to_clear(scenery, from, targets, info, mult)
  -- (Asked once a way round, of the same things: where each stands and how wide it is are read from the game once for the list,
  -- which lives for one choice. Asked for every target of every way, that was most of the choosing.)
  local at = scenery.at
  if not at then
    at = {}
    for i, ent in ipairs(scenery) do
      local p = ent.position
      at[i] = {x = p.x, y = p.y, within = util.body_radius(ent.prototype) + info.stopped.width / 2}
    end
    scenery.at = at
  end
  local seen, rounds = {}, 0
  for _, t in ipairs(targets) do
    local to = t.position
    local ax, ay = to.x - from.x, to.y - from.y
    local len = math.sqrt(ax * ax + ay * ay)
    if len >= 0.5 then
      for i, s in ipairs(at) do
        local bx, by = s.x - from.x, s.y - from.y
        local along = (bx * ax + by * ay) / len
        if not seen[i] and along > 0.5 and along < len - 0.5 and math.abs(bx * ay - by * ax) / len < s.within then
          seen[i] = true
          local ent = scenery[i]
          rounds = rounds + math.ceil(ent.health / math.max(threat.per_shot(info, threat.resistances(ent.prototype), mult), 1))
        end
      end
    end
  end
  return rounds
end
-- Whether a round of `info` (threat.ammo) fired by `rec`'s engineer at `target` runs into scenery first. Asked every tick of a
-- fight, so an answer is kept LINE_TICKS, or until the engineer has moved (in its record: a joining player has the same ones).
local LINE_TICKS, LINE_MOVED = 15, 2
-- What a round from the engineer at `target` runs into first: the nearest of `others` on its line, else the target itself.
function M.first_hit(rec, target, others, info)
  if not info.stopped then return target end
  local a = rec.entity.position
  local hit, near = target, util.distance(a, target.position)
  for _, t in ipairs(M.blockers(others, a, target.position, info.stopped.width)) do
    local d = util.distance(a, t.position)
    if d < near and struck(t, info.stopped.layers) then hit, near = t, d end
  end
  return hit
end
function M.blocked(rec, target, info)
  if not info.stopped then return false end
  local e = rec.entity
  local a, b = e.position, target.position
  local lines = rec.lines
  if not lines or game.tick - lines.since >= LINE_TICKS or util.distance(lines.from, a) > LINE_MOVED then
    lines = {since = game.tick, from = {x = a.x, y = a.y}, of = {}}
    rec.lines = lines
  end
  local key = target.unit_number and target.unit_number .. " " .. info.stopped.width
  if key and lines.of[key] ~= nil then return lines.of[key] end
  local box = {{math.min(a.x, b.x) - 2, math.min(a.y, b.y) - 2}, {math.max(a.x, b.x) + 2, math.max(a.y, b.y) + 2}}
  local blocked = #M.blockers(M.scenery(e.surface, box, info.stopped), a, b, info.stopped.width) > 0
  if key then lines.of[key] = blocked end
  return blocked
end
return M
