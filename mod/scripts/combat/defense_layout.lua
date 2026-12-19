-- Defense layout: the shapes a fortification takes - a ring round a point, a square round a base area, a line across the way the
-- enemies come - the choice among them (by the threat's direction, the ground and what stands there), and the points of each: the
-- places of the turrets (a front band and a band behind it) and the tiles of a wall that closes it. Geometry and terrain only;
-- fortify (defense_fortify.lua) places things on them.
local util = require("scripts.core.util")
local M = {}

local TAU = 2 * math.pi

local function angle_between(a, b) return math.abs(((a - b + math.pi) % TAU) - math.pi) end

-- A square of half-side h round the origin as a loop of length 8h: the point at distance s along it, from the top-left corner going
-- clockwise, and the distance of a point on it.
local function square_at(h, s)
  s = s % (8 * h)
  local side = math.floor(s / (2 * h))
  local u = s - side * 2 * h
  if side == 0 then return -h + u, -h end
  if side == 1 then return h, -h + u end
  if side == 2 then return h - u, h end
  return -h, h - u
end
local function square_param(h, px, py)
  if math.abs(px) >= math.abs(py) then
    if px > 0 then return 2 * h + (py + h) end
    return 6 * h + (h - py)
  end
  if py < 0 then return px + h end
  return 4 * h + (h - px)
end

-- The shape: {name, center, theta (where the threat is, or nil), radius}.
function M.shape(name, center, theta, radius)
  return {name = name, center = center, theta = theta or (-math.pi / 2), known = theta ~= nil, radius = radius}
end
local function dir(shape) return math.cos(shape.theta), math.sin(shape.theta) end

-- How far `p` is from the curve the shape draws at size `r` (a ring of radius r, a square of half-side r, a line r tiles out toward the
-- threat): what a turret's spot may drift from where it was meant to be.
function M.deviation(shape, r)
  local c = shape.center
  if shape.name == "ring" then
    return function(p) return math.abs(util.distance(p, c) - r) end
  elseif shape.name == "square" then
    return function(p) return math.abs(math.max(math.abs(p.x - c.x), math.abs(p.y - c.y)) - r) end
  end
  local dx, dy = dir(shape)
  return function(p) return math.abs((p.x - c.x) * dx + (p.y - c.y) * dy - r) end
end

-- `n` points at size `r`, the first facing the threat; `shift` (0..1) moves them along by that share of one step (the band behind
-- stands between the front ones).
function M.points(shape, r, n, shift)
  local out, c = {}, shape.center
  shift = shift or 0
  if n <= 0 then return out end
  if shape.name == "ring" then
    for i = 0, n - 1 do
      local a = shape.theta + (i + shift) * TAU / n
      out[#out + 1] = {x = c.x + r * math.cos(a), y = c.y + r * math.sin(a)}
    end
  elseif shape.name == "square" then
    local dx, dy = dir(shape)
    local m = math.max(math.abs(dx), math.abs(dy))
    local s0 = square_param(r, r * dx / m, r * dy / m)
    for i = 0, n - 1 do
      local x, y = square_at(r, s0 + (i + shift) * 8 * r / n)
      out[#out + 1] = {x = c.x + x, y = c.y + y}
    end
  else
    -- (A line across the threat's direction: the middle first, then alternately each side, `r` out toward the threat; as wide as a ring is.)
    local dx, dy = dir(shape)
    local px, py = -dy, dx
    local half = math.max(shape.radius or r, 4)
    local step = 2 * half / n
    for i = 0, n - 1 do
      local t = -half + (i + 0.5 + shift) * step
      if t > half then t = t - 2 * half end
      out[#out + 1] = {x = c.x + r * dx + t * px, y = c.y + r * dy + t * py}
    end
    table.sort(out, function(a, b)
      local da, db = util.distance(a, {x = c.x + r * dx, y = c.y + r * dy}), util.distance(b, {x = c.x + r * dx, y = c.y + r * dy})
      if da ~= db then return da < db end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
  end
  return out
end

-- The tiles of a wall that closes the shape at size `rw` (the shape's own curve, one tile apart): {x, y, away} nearest the threat
-- first (`away`: the angle from it, 0 .. pi), so a wall that can't be had in full stands first where the enemies come. A ring and a square
-- close all the way round; a line is its front with short returns at both ends.
function M.wall_tiles(shape, rw)
  local out, seen, c = {}, {}, shape.center
  local function add(x, y)
    local p = {x = math.floor(x) + 0.5, y = math.floor(y) + 0.5}
    local key = p.x .. "," .. p.y
    if seen[key] then return end
    seen[key] = true
    p.away = angle_between(math.atan2(p.y - c.y, p.x - c.x), shape.theta)
    out[#out + 1] = p
  end
  if shape.name == "ring" then
    local total = math.ceil(TAU * rw)
    for t = 0, total - 1 do
      local a = shape.theta + (t + 0.5) * TAU / total
      add(c.x + rw * math.cos(a), c.y + rw * math.sin(a))
    end
  elseif shape.name == "square" then
    local total = math.ceil(8 * rw)
    for t = 0, total - 1 do
      local x, y = square_at(rw, (t + 0.5) * 8 * rw / total)
      add(c.x + x, c.y + y)
    end
  else
    local dx, dy = dir(shape)
    local px, py = -dy, dx
    local half = math.max(shape.radius or rw, 4) + 3
    for t = -math.floor(half), math.floor(half) do
      add(c.x + rw * dx + t * px, c.y + rw * dy + t * py)
    end
    for k = 1, 3 do
      for _, sgn in ipairs({-1, 1}) do
        add(c.x + (rw - k) * dx + sgn * half * px, c.y + (rw - k) * dy + sgn * half * py)
      end
    end
  end
  table.sort(out, function(a, b)
    if a.away ~= b.away then return a.away < b.away end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  return out
end

---------------------------------------------------------------------------
-- The choice

-- Whether ground at `p` can't be built on or walked across: water, or a cliff close by.
local function blocked(surface, p)
  if surface.count_tiles_filtered{position = p, radius = 1.5, collision_mask = "water_tile", limit = 1} > 0 then return true end
  return surface.count_entities_filtered{position = p, radius = 2, type = "cliff", limit = 1} > 0
end
-- The share of ground round `center` between sizes r and 1.6r (24 directions, 3 sizes each) that is blocked, by where it lies relative to
-- the threat: {back (more than 90 degrees from it), left, right (60 to 120 degrees)}.
function M.terrain(surface, center, theta, r)
  local n_back, b_back, n_left, b_left, n_right, b_right = 0, 0, 0, 0, 0, 0
  for k = 0, 23 do
    local a = k * TAU / 24
    local diff = ((a - theta + math.pi) % TAU) - math.pi
    for _, f in ipairs({1, 1.3, 1.6}) do
      local p = {x = center.x + r * f * math.cos(a), y = center.y + r * f * math.sin(a)}
      local bad = blocked(surface, p)
      if math.abs(diff) > math.pi / 2 then n_back = n_back + 1; if bad then b_back = b_back + 1 end end
      if diff > math.pi / 3 and diff < 2 * math.pi / 3 then n_right = n_right + 1; if bad then b_right = b_right + 1 end end
      if diff < -math.pi / 3 and diff > -2 * math.pi / 3 then n_left = n_left + 1; if bad then b_left = b_left + 1 end end
    end
  end
  return {back = n_back > 0 and b_back / n_back or 0, left = n_left > 0 and b_left / n_left or 0, right = n_right > 0 and b_right / n_right or 0}
end

-- The things of ours that make a base area round `center`: not turrets, walls, gates, ghosts, robots or the engineer, within `reach`:
-- their number and the box they fill {w, h}.
local NOT_BASE = {["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true, ["artillery-turret"] = true, turret = true,
  wall = true, gate = true, ["entity-ghost"] = true, character = true, ["construction-robot"] = true, ["logistic-robot"] = true,
  ["transport-belt"] = true, ["underground-belt"] = true, splitter = true, ["straight-rail"] = true, ["curved-rail-a"] = true,
  ["curved-rail-b"] = true, ["half-diagonal-rail"] = true, ["rail-signal"] = true, ["rail-chain-signal"] = true, tree = true,
  ["simple-entity"] = true, ["electric-pole"] = true, pipe = true, ["pipe-to-ground"] = true}
function M.base_area(surface, force, center, reach)
  local n, x0, x1, y0, y1 = 0, nil, nil, nil, nil
  for _, ent in ipairs(surface.find_entities_filtered{position = center, radius = reach, force = force}) do
    if ent.valid and not NOT_BASE[ent.type] and ent.is_entity_with_health then
      n = n + 1
      local p = ent.position
      x0, x1 = math.min(x0 or p.x, p.x), math.max(x1 or p.x, p.x)
      y0, y1 = math.min(y0 or p.y, p.y), math.max(y1 or p.y, p.y)
    end
  end
  return n, n > 0 and {w = x1 - x0, h = y1 - y0} or nil
end

-- Which shape and why: the owner's `layout` when given (ring, square, line), else by what is known - a line across a known attack direction
-- when the ground behind (or on both flanks) can't be built on or crossed anyway, a square when the base's buildings fill an area wider
-- than the ring, else a ring. Returns the name, the reason, and for a square the half-side it needs.
function M.choose(surface, force, center, radius, theta, wanted, max_radius)
  if wanted == "ring" or wanted == "square" or wanted == "line" then
    return wanted, "asked for: " .. wanted, nil
  end
  if theta then
    local t = M.terrain(surface, center, theta, radius)
    if t.back >= 0.6 then
      return "line", string.format("the enemies come from one side and %d%% of the ground behind is water or cliff: a line across their way", math.floor(t.back * 100)), nil
    end
    if t.left >= 0.4 and t.right >= 0.4 then
      return "line", string.format("water or cliff closes both flanks (%d%% and %d%%): a chokepoint, a line across it", math.floor(t.left * 100), math.floor(t.right * 100)), nil
    end
  end
  local n, box = M.base_area(surface, force, center, radius * 2.5)
  if n >= 8 and box and box.w >= 1.4 * radius and box.h >= 1.4 * radius and box.w <= 2.5 * box.h and box.h <= 2.5 * box.w then
    local half = math.min(math.max(radius, math.ceil(math.max(box.w, box.h) / 2) + 4), max_radius or 40)
    return "square", string.format("%d buildings of the base fill about %dx%d tiles: a square round the area", n, math.floor(box.w), math.floor(box.h)), half
  end
  return "ring", theta and "round a point, the enemies' side first (no ground to build a line on, no base area to close in)" or "round a point: no enemy direction is known", nil
end

return M
