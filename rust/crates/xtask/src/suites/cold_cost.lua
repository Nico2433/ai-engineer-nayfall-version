-- What the warm check costs: N spot checks of one building over a grid, one variant a call (the caller times the whole call, rcon included).
-- @VARIANT@: as_is (util.can_build), no_warm (warm_ok off), place_cold (util.can_place_cold), needs (site.needs_heat alone).
local s = game.surfaces[@SURFACE@]
local e = storage.engineers[0].entity
local f = e.force
local U, SI = mod('util'), mod('site')
local name = "@NAME@"
local proto = prototypes.entity[name]
local N = @N@
local variant = "@VARIANT@"
local keep = U.warm_ok
local hit = 0
if variant == "no_warm" then U.warm_ok = function() return true end end
for i = 1, N do
  local p = {x = e.position.x + (i % 100) * 3 - 150, y = e.position.y + math.floor(i / 100) * 3 - 60}
  local r
  if variant == "needs" then r = SI.needs_heat(s, proto)
  elseif variant == "place_cold" then r = U.can_place_cold(s, f, name, p, 0)
  else r = U.can_build(s, f, name, p, 0) end
  if r then hit = hit + 1 end
end
U.warm_ok = keep
rcon.print(hit)
