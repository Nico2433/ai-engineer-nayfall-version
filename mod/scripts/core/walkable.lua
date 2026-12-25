-- The ground one can walk on round a spot: the collision of what is there, read as points a quarter tile apart and flooded from
-- the middle. job/shut_in.lua asks whether a way leads out, crew/engineer_body.lua where a new body may stand.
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

-- The blocking things round `e`, and which of the flood's points each covers. `extra`: a box not there yet. `crowd`: characters
-- block too (they walk off by themselves, so they are left out of what is taken down).
local function survey(e, extra, crowd)
  local surface, o = e.surface, {x = e.position.x, y = e.position.y}
  local area = {{o.x - N * STEP - 1, o.y - N * STEP - 1}, {o.x + N * STEP + 1, o.y + N * STEP + 1}}
  local things, at = {}, {}
  local function add(box, entity)
    local n = #things + 1
    things[n] = {entity = entity, box = box}
    local l, t, r, b = box.left_top.x - o.x, box.left_top.y - o.y, box.right_bottom.x - o.x, box.right_bottom.y - o.y
    local pad = HALF + SQUEEZE
    for j = math.max(-N, math.floor((t - pad) / STEP) + 1), math.min(N, math.ceil((b + pad) / STEP) - 1) do
      for i = math.max(-N, math.floor((l - pad) / STEP) + 1), math.min(N, math.ceil((r + pad) / STEP) - 1) do
        -- (Right beside the engineer only what it really stands against: it may stand flush with a wall.)
        local x, y = i * STEP, j * STEP
        if math.abs(i) > 2 or math.abs(j) > 2 or (x > l - HALF and x < r + HALF and y > t - HALF and y < b + HALF) then
          local k = index(i, j)
          local of = at[k]
          if not of then of = {} at[k] = of end
          of[#of + 1] = n
        end
      end
    end
  end
  for _, c in ipairs(surface.find_entities_filtered{area = area, collision_mask = "player"}) do
    -- (Its own force's gates open for it.)
    if c ~= e and (crowd or c.type ~= "character") and not (c.type == "gate" and c.force == e.force) then add(c.bounding_box, c) end
  end
  local body = geometry.box_around(o, HALF)
  for _, tile in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "player"}) do
    local p = tile.position
    local box = {left_top = {x = p.x, y = p.y}, right_bottom = {x = p.x + 1, y = p.y + 1}}
    -- (At a shore the game lets a character stand inside a water tile's box: what it already stands in doesn't close it in.)
    if not geometry.overlaps(box, body) then add(box) end
  end
  if extra then add(extra) end
  return {origin = o, things = things, at = at}
end

local function free(grid, k, gone)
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
            for _, n in ipairs(grid.at[k]) do touched[n] = true end
          end
        end
      end
    end
  end
  return out
end

-- The points one can walk to from `from`, 8 tiles each way, and stand on but for the characters there.
function M.points(surface, force, from)
  local grid = survey({surface = surface, force = force, position = from})
  local seen, out = flood(grid, nil, function() return false end).seen, {}
  for k = 1, SIDE * SIDE do
    if seen[k] and free(grid, k) then
      out[#out + 1] = {x = grid.origin.x + ((k - 1) % SIDE - N) * STEP, y = grid.origin.y + (math.floor((k - 1) / SIDE) - N) * STEP}
    end
  end
  return out
end

M.STEP, M.N, M.SIDE, M.DIRS = STEP, N, SIDE, DIRS
M.index, M.free, M.survey, M.flood = index, free, survey, flood

return M
