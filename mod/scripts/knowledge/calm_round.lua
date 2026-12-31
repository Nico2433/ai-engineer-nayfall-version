-- The way round what stands and reaches a walk's path: the worms and others' guns it knows of (a part of knowledge/calm, which
-- judges a way; this one finds another).
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local enemies = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local danger = require("scripts.knowledge.danger")
local M = {}

-- The way round a worm: `path` (waypoints from the pathfinder, which knows nothing of enemies) from `from` to `to` passes within the
-- reach of a worm seen on the map, and neither end is within it: a point outside that reach, on the side the path already passes,
-- to go by. The first such worm along the path; nil: none. A worm never seen isn't known.
local DETOUR_CLEAR = 10 -- tiles beyond the reach the way goes by
local STRETCH = 32 -- waypoints of a path looked at together
local GUNS = {"turret", "ammo-turret", "electric-turret", "fluid-turret"}
-- The worms and others' guns within 64 tiles and `more` of the box round `a` and `b`, each with where it stands and what it
-- reaches: read once by one that asks about several ways.
function M.about(surface, force, a, b, more)
  local hostile, out = enemies.forces(force), {}
  if #hostile == 0 then return out end
  local m = 64 + more
  return M.of(surface.find_entities_filtered{area = {{math.min(a.x, b.x) - m, math.min(a.y, b.y) - m}, {math.max(a.x, b.x) + m, math.max(a.y, b.y) + m}}, force = hostile, type = GUNS})
end
-- The same of guns already read.
function M.of(guns)
  local out = {}
  for _, gun in ipairs(guns) do
    if gun.valid then out[#out + 1] = {gun = gun, worm = gun.type == "turret", position = gun.position, reach = danger.reach(gun)} end
  end
  return out
end
-- What a point every tile from `a` to `b`, and `b`, would say of the circle of `r` round `c`, worked out instead of tried: the
-- number of the first of them inside it and the one nearest to `c`; nil: none is.
local function entry(a, b, c, r)
  local d = util.distance(a, b)
  local n = math.ceil(d)
  local function point(k) return geometry.toward(a, b, math.min(k, d)) end
  local along, off = geometry.along(a, b, c)
  local k = math.max(0, math.min(n, math.floor(along)))
  local nearest, near = point(k), nil
  near = util.distance(nearest, c)
  if k < n then
    local p = point(k + 1)
    local q = util.distance(p, c)
    if q < near then nearest, near = p, q end
  end
  if near >= r then return nil end
  k = math.max(0, math.min(n, math.floor(along - math.sqrt(math.max(0, r * r - off * off)))))
  while k > 0 and util.distance(point(k - 1), c) < r do k = k - 1 end
  while util.distance(point(k), c) >= r do k = k + 1 end
  return k + 1, nearest
end
-- `path` nil: the straight leg from `from` to `to`. `about`: M.about's, already read.
function M.way_round(surface, force, path, from, to, about)
  if path and #path < 2 or about and not about[1] then return nil end
  -- (The path in stretches, each with its box: a worm whose reach touches none of them costs a few comparisons, not every waypoint.)
  local stretches, box = {}, nil
  local left, top, right, bottom = from.x, from.y, from.x, from.y
  for i, w in ipairs(path or {}) do
    local p = w.position
    if not box or i - box.first >= STRETCH then
      box = {first = i, last = i, left = p.x, top = p.y, right = p.x, bottom = p.y}
      stretches[#stretches + 1] = box
    else
      box.last = i
      box.left, box.top = math.min(box.left, p.x), math.min(box.top, p.y)
      box.right, box.bottom = math.max(box.right, p.x), math.max(box.bottom, p.y)
    end
    left, top, right, bottom = math.min(left, p.x), math.min(top, p.y), math.max(right, p.x), math.max(bottom, p.y)
  end
  if not path then left, top, right, bottom = math.min(left, to.x), math.min(top, to.y), math.max(right, to.x), math.max(bottom, to.y) end
  local first, at, closest
  for _, one in ipairs(about or M.about(surface, force, {x = left, y = top}, {x = right, y = bottom}, 0)) do
    local worm, r, c = one.gun, one.reach, one.position
    local seen
    -- (One nowhere near a straight leg is not asked about at all.)
    if not path and (c.x <= left - r or c.x >= right + r or c.y <= top - r or c.y >= bottom + r) then
      seen = false
    elseif one.worm then
      seen = util.distance(from, c) > r and util.distance(to, c) > r
      if seen then
        if one.seen == nil then one.seen = locate.seen_ground(force, surface, c.x, c.y) end
        seen = one.seen
      end
    else
      -- (A gun is gone round unless the start or the target is truly under it: enemies.covers, as the walk is refused.)
      local under, a, b = enemies.reach(worm, 2), util.distance(from, c), util.distance(to, c)
      seen = a > under and b > under
      if seen then
        if one.counts == nil then one.counts = enemies.walk_counts(force, surface, worm) and true or false end
        seen = one.counts
      end
      r = math.max(under, math.min(r, a - 1, b - 1))
    end
    if seen then
      -- (Its first waypoint inside, and the closest the path comes to it.)
      local enters, near, nearest
      if not path then enters, nearest = entry(from, to, c, r) end
      for _, s in ipairs(stretches) do
        if c.x > s.left - r and c.x < s.right + r and c.y > s.top - r and c.y < s.bottom + r then
          for i = s.first, s.last do
            local p = path[i].position
            local d = util.distance(p, c)
            if d < r then
              enters = enters or i
              if not near or d < near then near, nearest = d, p end
            end
          end
        end
      end
      if enters and (not at or enters < at) then first, at, closest = one, enters, nearest end
    end
  end
  if not first then return nil end
  local c, r = first.position, first.reach + DETOUR_CLEAR
  -- (Across the way from the worm, to the side the path is on.)
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  local ux, uy = -dy / len, dx / len
  if (closest.x - c.x) * ux + (closest.y - c.y) * uy < 0 then ux, uy = -ux, -uy end
  return {x = c.x + ux * r, y = c.y + uy * r}, first
end

-- A clear's way round (knowledge/calm.round): the nearest of the points abreast of a blocking one of `circles` ({x, y, r}), on either
-- side, whose two legs (`from` to it, it to `to`) keep clear of every circle `from` isn't already inside; nil when no such point exists.
-- (Its own search beside way_round: a clear has been told to get there and tries every side; a walk may give up and say so.)
-- (How far out, in reaches: abreast of the nest at once is no way round - the legs cut the circle - so farther out until both legs clear.)
local DETOUR_MARGINS = {1.0, 1.3, 1.7, 2.2, 3.0}
local DETOUR_PAD = 6
function M.abreast(circles_all, from, to)
  local circles = {}
  for _, c in ipairs(circles_all) do if util.distance(from, c) > c.r then circles[#circles + 1] = c end end
  local function clear_of(a, b)
    for _, c in ipairs(circles) do if geometry.to_segment(c, a, b) < c.r + DETOUR_PAD * 0.5 then return false end end
    return true
  end
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  local px, py = -dy / len, dx / len
  local best, best_len
  for _, margin in ipairs(DETOUR_MARGINS) do
    for _, c in ipairs(circles) do
      if geometry.to_segment(c, from, to) < c.r then
        for _, side in ipairs({1, -1}) do
          local off = c.r * margin + DETOUR_PAD
          local v = {x = c.x + px * side * off, y = c.y + py * side * off}
          local inside = false
          for _, o in ipairs(circles) do if util.distance(v, o) < o.r then inside = true end end
          if not inside and clear_of(from, v) and clear_of(v, to) then
            local total = util.distance(from, v) + util.distance(v, to)
            if not best_len or total < best_len then best, best_len = v, total end
          end
        end
      end
    end
    if best then return best end
  end
end
return M
