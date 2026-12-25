-- The nearest tile of a resource by growing radii, a slice a call: what one search of the whole reach would read at once.
local enemies = require("scripts.core.enemies")
local M = {}

local LIST = 250 -- tiles read at the radius one is first found (the nearest of those is the answer)
local READ = 150 -- of them looked at a call
local CELL = 32 -- tiles a side of what is read in a call when nests hold every tile of the first listing

local function all_held(nests, x0, y0)
  for _, a in ipairs(nests) do
    if x0 >= a.left_top.x and y0 >= a.left_top.y and x0 + CELL <= a.right_bottom.x and y0 + CELL <= a.right_bottom.y then return true end
  end
end

-- The ring of radius `r` a cell a call, the nearest tile off the nests kept in S: false while reading, then the tile or nil. A cell
-- past the ring, no nearer than the best, or wholly on a nest's ground isn't read.
local function by_cells(surface, name, at, r, S, nests)
  local n = math.ceil(2 * r / CELL) + 1
  while S.sc < n * n do
    local x0, y0 = math.floor(at.x - r) + (S.sc % n) * CELL, math.floor(at.y - r) + math.floor(S.sc / n) * CELL
    S.sc = S.sc + 1
    local dx, dy = math.max(x0 - at.x, 0, at.x - x0 - CELL), math.max(y0 - at.y, 0, at.y - y0 - CELL)
    local least = dx * dx + dy * dy
    if least <= r * r and not (S.sd and least >= S.sd) and not all_held(nests, x0, y0) then
      local tiles = {}
      for i, t in ipairs(surface.find_entities_filtered{name = name, area = {{x0, y0}, {x0 + CELL, y0 + CELL}}}) do tiles[i] = t.position end
      for _, p in ipairs(enemies.off_nests(tiles, nests)) do
        local x, y = math.floor(p.x), math.floor(p.y)
        local d = (x + 0.5 - at.x) ^ 2 + (y + 0.5 - at.y) ^ 2
        local best = S.sbest
        if d <= r * r and (not S.sd or d < S.sd or (d == S.sd and (x < best.x or (x == best.x and y < best.y)))) then
          S.sbest, S.sd = {x = x, y = y}, d
        end
      end
      return false
    end
  end
  local best = S.sbest
  S.sc, S.sbest, S.sd = nil, nil, nil
  return best
end

-- One step toward the tile of `name` nearest `at` within `radii` (ascending), `S` holding the cursor (in storage; {} to begin). The
-- tiles of the first radius that holds any are listed in one call (none lies inside the radius before, so they are the ring's) and
-- looked at a slice a call. Returns the tile, or false while looking, or nil when there is none.
-- `nests`: enemy boxes (enemies.ground) whose tiles don't count. When they hold all that was listed, the ring is read by cells.
function M.step(surface, name, at, radii, S, nests)
  S.sr = S.sr or 1
  local r = radii[S.sr]
  if not r then return nil end
  if S.sc then
    local best = by_cells(surface, name, at, r, S, nests or {})
    if best == false then return false end
    if not best then S.sr = S.sr + 1 end
    return best or false
  end
  if S.sj then
    local best, bd = S.sbest, S.sd
    local list = S.slist
    local stop = math.min(#list, S.sj + READ * 2 - 1)
    for i = S.sj, stop, 2 do
      local x, y = list[i], list[i + 1]
      local d = (x + 0.5 - at.x) ^ 2 + (y + 0.5 - at.y) ^ 2
      if not bd or d < bd or (d == bd and (x < best.x or (x == best.x and y < best.y))) then best, bd = {x = x, y = y}, d end
    end
    S.sbest, S.sd, S.sj = best, bd, stop + 1
    if S.sj > #list then
      S.sj, S.slist, S.sbest, S.sd = nil, nil, nil, nil
      return best
    end
    return false
  end
  if surface.count_entities_filtered{name = name, position = at, radius = r, limit = 1} > 0 then
    S.slist, S.sj = {}, 1
    local found = surface.find_entities_filtered{name = name, position = at, radius = r, limit = LIST}
    local tiles = {}
    for i, t in ipairs(found) do tiles[i] = t.position end
    for _, pos in ipairs(enemies.off_nests(tiles, nests)) do
      S.slist[#S.slist + 1], S.slist[#S.slist + 2] = math.floor(pos.x), math.floor(pos.y)
    end
    if S.slist[1] then return false end
    S.slist, S.sj = nil, nil
    if #found == LIST and nests and nests[1] then
      S.sc = 0
      return false
    end
  end
  S.sr = S.sr + 1
  return false
end

return M
