-- The ground one can walk on round a spot. job/shut_in.lua asks whether a way leads out (the collision of what is there, read as
-- points a quarter tile apart and flooded from the middle); whoever puts a body somewhere asks `spot` where it may stand.
local geometry = require("scripts.core.geometry")

local M = {}

local STEP = 0.25 -- tiles between the flood's points
local N = 32 -- points each way from the engineer: 8 tiles
local SIDE = 2 * N + 1
local HALF = 0.2 -- the character's collision box
-- A gap narrower than this wider than the character is closed: the pathfinder found no way through the 0.6 between machines.
local SQUEEZE = 0.2
local DIRS, NONE = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}}, {}
local function index(i, j) return (j + N) * SIDE + i + N + 1 end

-- The flood's points round `o` that `box` covers: `each(k)`.
local function cover(o, box, each)
  local l, t, r, b = box.left_top.x - o.x, box.left_top.y - o.y, box.right_bottom.x - o.x, box.right_bottom.y - o.y
  local pad = HALF + SQUEEZE
  for j = math.max(-N, math.floor((t - pad) / STEP) + 1), math.min(N, math.ceil((b + pad) / STEP) - 1) do
    for i = math.max(-N, math.floor((l - pad) / STEP) + 1), math.min(N, math.ceil((r + pad) / STEP) - 1) do
      -- (Right beside the engineer only what it really stands against: it may stand flush with a wall.)
      local x, y = i * STEP, j * STEP
      if math.abs(i) > 2 or math.abs(j) > 2 or (x > l - HALF and x < r + HALF and y > t - HALF and y < b + HALF) then each(index(i, j)) end
    end
  end
end

-- The blocking things round `e`, and which of the flood's points each covers. `crowd`: characters block too (they walk off by
-- themselves, so they are left out of what is taken down).
local function survey(e, crowd)
  local surface, o = e.surface, {x = e.position.x, y = e.position.y}
  local area = {{o.x - N * STEP - 1, o.y - N * STEP - 1}, {o.x + N * STEP + 1, o.y + N * STEP + 1}}
  local things, at = {}, {}
  local function add(box, entity)
    local n = #things + 1
    things[n] = {entity = entity, box = box}
    cover(o, box, function(k)
      local of = at[k]
      if not of then of = {} at[k] = of end
      of[#of + 1] = n
    end)
  end
  for _, c in ipairs(surface.find_entities_filtered{area = area, collision_mask = "player"}) do
    -- (Its own force's gates open for it.)
    if c ~= e and (crowd or c.type ~= "character") and not (c.type == "gate" and c.force == e.force) then add(c.bounding_box, c) end
  end
  local body = geometry.box_around(o, HALF)
  for _, tile in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "player"}) do
    local p = tile.position
    local box = geometry.box(p.x, p.y, p.x + 1, p.y + 1)
    -- (At a shore the game lets a character stand inside a water tile's box: what it already stands in doesn't close it in.)
    if not geometry.overlaps(box, body) then add(box) end
  end
  return {origin = o, things = things, at = at}
end

-- The same grid with a box that isn't there yet in it too.
local function with(grid, box)
  local extra = {}
  cover(grid.origin, box, function(k) extra[k] = true end)
  return {origin = grid.origin, things = grid.things, at = grid.at, extra = extra}
end

-- Whether nothing that blocks a body stands on the straight way from `from` to `to` (along x or y), nor `box`, not there yet.
-- (A yes is sure; a no is only that this way isn't: the flood knows of bends.)
local function straight(e, from, to, box)
  local pad = HALF + SQUEEZE
  local area = geometry.box(math.min(from.x, to.x) - pad, math.min(from.y, to.y) - pad, math.max(from.x, to.x) + pad,
    math.max(from.y, to.y) + pad)
  if box and geometry.overlaps(area, box) then return false end
  local surface = e.surface
  for _, c in ipairs(surface.find_entities_filtered{area = area, collision_mask = "player"}) do
    if c ~= e and c.type ~= "character" and not (c.type == "gate" and c.force == e.force) then return false end
  end
  return surface.count_tiles_filtered{area = area, collision_mask = "player", limit = 1} == 0
end

-- Whether a straight way leads from `from` out of the flood's reach, `box` standing.
local function straight_out(e, from, box)
  for _, d in ipairs(DIRS) do
    if straight(e, from, {x = from.x + d[1] * N * STEP, y = from.y + d[2] * N * STEP}, box) then return true end
  end
  return false
end

local function free(grid, k, gone)
  if grid.extra and grid.extra[k] then return false end
  for _, n in ipairs(grid.at[k] or NONE) do
    if not (gone and gone[n]) then return false end
  end
  return true
end

-- From the engineer, with the things in `gone` taken away. `open` at the flood's edge means out. Stops at the first point
-- `goal` takes (else at the edge). Returns {out, seen = {[k] = parent}, touched = {[n] = true}, found}.
local function flood(grid, gone, goal)
  local seen, touched = {[index(0, 0)] = 0}, {}
  local queue, head = {{0, 0}}, 1
  local out = {seen = seen, touched = touched}
  while queue[head] do
    local i, j = queue[head][1], queue[head][2]
    head = head + 1
    if goal then
      if goal(i, j) then out.found = index(i, j) return out end
    elseif math.abs(i) == N or math.abs(j) == N then
      out.out = true
      return out
    end
    for _, d in ipairs(DIRS) do
      local x, y = i + d[1], j + d[2]
      if math.abs(x) <= N and math.abs(y) <= N then
        local k = index(x, y)
        if not seen[k] then
          if free(grid, k, gone) then
            seen[k] = index(i, j)
            queue[#queue + 1] = {x, y}
          else
            for _, n in ipairs(grid.at[k] or NONE) do touched[n] = true end
          end
        end
      end
    end
  end
  return out
end

-- Where a body may stand. The game's own search is tried first, but it takes a corner tile of water for free ground, and it
-- steps over a wall or a shore: where one of those, or a cliff, is within REACH of the spot asked for, the ground is flooded
-- tile by tile from there and only what that gets to will do. One flood for a tick and a place, however many bodies ask.
local REACH = 16
local ACROSS = 2 * REACH + 1
local AROUND = {{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}, {1, 1}, {1, -1}, {-1, 1}, {-1, -1}}
-- (What walks or drives off by itself closes nothing in.)
local MOVES = {character = true, unit = true, car = true, ["spider-vehicle"] = true, ["spider-leg"] = true, locomotive = true,
  ["cargo-wagon"] = true, ["fluid-wagon"] = true, ["artillery-wagon"] = true}

-- {tiles, has(position)}: the ground one can walk to from `near`; nil when nothing here closes any in, or `near` is in the middle
-- of what does (no ground to walk from).
local function flooded(surface, force, near)
  local cx, cy = math.floor(near.x), math.floor(near.y)
  local left, top = cx - REACH, cy - REACH
  local area = {{left, top}, {left + ACROSS, top + ACROSS}}
  if surface.count_entities_filtered{area = area, type = {"wall", "gate", "cliff"}, limit = 1} == 0
      and surface.count_tiles_filtered{area = area, collision_mask = "player", limit = 1} == 0 then return nil end
  local function key(x, y)
    if x >= left and x < left + ACROSS and y >= top and y < top + ACROSS then return (y - top) * ACROSS + x - left end
  end
  local blocked = {}
  for _, tile in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "player"}) do
    local k = key(tile.position.x, tile.position.y)
    if k then blocked[k] = true end
  end
  -- (What the game hasn't made yet isn't among those tiles: no ground, and no way round either.)
  for chunk_y = math.floor(top / 32), math.floor((top + ACROSS - 1) / 32) do
    for chunk_x = math.floor(left / 32), math.floor((left + ACROSS - 1) / 32) do
      if not surface.is_chunk_generated({chunk_x, chunk_y}) then
        for y = chunk_y * 32, chunk_y * 32 + 31 do
          for x = chunk_x * 32, chunk_x * 32 + 31 do
            local k = key(x, y)
            if k then blocked[k] = true end
          end
        end
      end
    end
  end
  for _, c in ipairs(surface.find_entities_filtered{area = area, collision_mask = "player"}) do
    if not MOVES[c.type] and not (c.type == "gate" and c.force == force) then
      -- (A tile is closed when a character standing at its middle would be in the box.)
      local box = c.bounding_box
      for y = math.ceil(box.left_top.y - HALF - 0.5), math.floor(box.right_bottom.y + HALF - 0.5) do
        for x = math.ceil(box.left_top.x - HALF - 0.5), math.floor(box.right_bottom.x + HALF - 0.5) do
          local k = key(x, y)
          if k then blocked[k] = true end
        end
      end
    end
  end
  local start, best
  for _, d in ipairs(AROUND) do
    local k = key(cx + d[1], cy + d[2])
    local dx, dy = cx + d[1] + 0.5 - near.x, cy + d[2] + 0.5 - near.y
    if not blocked[k] and (not best or dx * dx + dy * dy < best) then start, best = k, dx * dx + dy * dy end
  end
  if not start then return nil end
  local reached, seen, head = {start}, {[start] = true}, 1
  local function step(k)
    if k >= 0 and k < ACROSS * ACROSS and not blocked[k] and not seen[k] then seen[k], reached[#reached + 1] = true, k end
  end
  while reached[head] do
    local k = reached[head]
    head = head + 1
    if k % ACROSS > 0 then step(k - 1) end
    if k % ACROSS < ACROSS - 1 then step(k + 1) end
    step(k - ACROSS)
    step(k + ACROSS)
  end
  local tiles = {}
  for i, k in ipairs(reached) do tiles[i] = {x = left + k % ACROSS, y = top + math.floor(k / ACROSS)} end
  return {tiles = tiles, has = function(p)
    local k = key(math.floor(p.x), math.floor(p.y))
    return k ~= nil and seen[k] == true
  end}
end

-- (This tick's last flood. Not saved: every peer makes the same one in the same tick.)
local last = {}
local function ground(surface, force, near)
  local key = surface.index .. " " .. force.index .. " " .. math.floor(near.x) .. " " .. math.floor(near.y) -- (no key of the save)
  if last.tick ~= game.tick or last.key ~= key then last.tick, last.key, last.ground = game.tick, key, flooded(surface, force, near) end
  return last.ground
end

local SUB = {{0.5, 0.5}, {0.25, 0.25}, {0.75, 0.25}, {0.25, 0.75}, {0.75, 0.75}}
-- The point of `tiles` nearest `wished` that `fits`, or nil.
local function nearest(tiles, wished, fits)
  local by = {}
  for i, t in ipairs(tiles) do
    local dx, dy = t.x + 0.5 - wished.x, t.y + 0.5 - wished.y
    by[i] = {d = dx * dx + dy * dy, i = i, t = t}
  end
  table.sort(by, function(a, b) if a.d ~= b.d then return a.d < b.d end return a.i < b.i end)
  for _, x in ipairs(by) do
    for _, o in ipairs(SUB) do
      local p = {x = x.t.x + o[1], y = x.t.y + o[2]}
      if fits(p) then return p end
    end
  end
end

local RINGS = 6
--- Where a body may stand near `near`, as close to `wished` as can be: on ground one can walk to from `near` (a `near` in water:
--- the dry ground nearest it), and with `apart`, with no character within that many tiles if there is room. Nil: none within
--- `reach`.
function M.spot(surface, force, near, wished, reach, apart)
  -- (Ground the game hasn't made yet has no tile to ask: it is none, and nothing here asks for it to be made.)
  local function dry(p)
    local tile = surface.get_tile(p)
    return tile.valid and not tile.collides_with("player")
  end
  local function fits(p) return dry(p) and surface.can_place_entity{name = "character", position = p} end
  local on = ground(surface, force, near)
  if not dry(near) then wished = near end
  local p = surface.find_non_colliding_position("character", wished, reach, 0.5)
  if on then
    if not (p and dry(p) and on.has(p)) then p = nearest(on.tiles, wished, fits) end
  elseif p and not dry(p) then
    local tiles = {}
    for i, t in ipairs(surface.find_tiles_filtered{position = wished, radius = reach, collision_mask = "player", invert = true}) do
      tiles[i] = t.position
    end
    p = nearest(tiles, wished, fits)
  end
  if not (p and apart) then return p end
  local function alone(q) return surface.count_entities_filtered{type = "character", position = q, radius = apart, limit = 1} == 0 end
  if alone(p) then return p end
  for ring = 1, RINGS do
    for k = 0, ring * 8 - 1 do
      local a = k * math.pi / (4 * ring)
      local q = {x = p.x + ring * (apart + 0.5) * math.cos(a), y = p.y + ring * (apart + 0.5) * math.sin(a)}
      if alone(q) and fits(q) and (not on or on.has(q)) then return q end
    end
  end
  return p
end

M.STEP, M.N, M.SIDE, M.DIRS = STEP, N, SIDE, DIRS
M.index, M.free, M.survey, M.flood = index, free, survey, flood
M.with, M.straight, M.straight_out = with, straight, straight_out
M.with, M.straight, M.straight_out = with, straight, straight_out

return M
