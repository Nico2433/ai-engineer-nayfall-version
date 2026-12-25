-- The nearest tile of a resource by growing radii, a slice a call: what one search of the whole reach would read at once.
local enemies = require("scripts.core.enemies")
local M = {}

local LIST = 250 -- tiles read at the radius one is first found (the nearest of those is the answer)
local READ = 150 -- of them looked at a call

-- One step toward the tile of `name` nearest `at` within `radii` (ascending), `S` holding the cursor (in storage; {} to begin). The
-- tiles of the first radius that holds any are listed in one call (none lies inside the radius before, so they are the ring's) and
-- looked at a slice a call. Returns the tile, or false while looking, or nil when there is none.
-- `nests`: enemy boxes (enemies.ground) whose tiles don't count; with any, a ring is read whole, so theirs can't fill the list.
function M.step(surface, name, at, radii, S, nests)
  S.sr = S.sr or 1
  local r = radii[S.sr]
  if not r then return nil end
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
    local found = surface.find_entities_filtered{name = name, position = at, radius = r, limit = not (nests and nests[1]) and LIST or nil}
    local tiles = {}
    for i, t in ipairs(found) do tiles[i] = t.position end
    for _, pos in ipairs(enemies.off_nests(tiles, nests)) do
      S.slist[#S.slist + 1], S.slist[#S.slist + 2] = math.floor(pos.x), math.floor(pos.y)
    end
    if S.slist[1] then return false end
    S.slist, S.sj = nil, nil
  end
  S.sr = S.sr + 1
  return false
end

return M
