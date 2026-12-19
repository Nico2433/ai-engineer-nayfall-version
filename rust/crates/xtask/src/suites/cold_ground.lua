-- What the land of this surface allows for hot things: for every foundation tile of the game (ice platform, concrete, ...) and the
-- tile under the engineer, can_place_entity of a few machines and heat sources on a 12x12 patch of it. Report only.
local s = game.surfaces[@SURFACE@]
local e = storage.engineers[0].entity
local f = e.force
local THINGS = {"assembling-machine-2", "foundry", "heat-pipe", "heating-tower", "nuclear-reactor", "heat-exchanger", "pipe", "transport-belt"}
local center = {x = math.floor(e.position.x) + 40, y = math.floor(e.position.y) + 40}
local out = {}
local names = {}
for name, t in pairs(prototypes.tile) do if t.is_foundation and not t.hidden then names[#names + 1] = name end end
table.sort(names)
local here = s.get_tile(e.position).name
names[#names + 1] = here
local seen = {}
for _, tile in ipairs(names) do
  if not seen[tile] then
    seen[tile] = true
    local tiles = {}
    for x = center.x - 8, center.x + 8 do for y = center.y - 8, center.y + 8 do tiles[#tiles + 1] = {name = tile, position = {x, y}} end end
    local ok = pcall(function() s.set_tiles(tiles, true) end)
    local row = {}
    if ok then
      for _, thing in ipairs(THINGS) do
        if prototypes.entity[thing] then
          local c = s.can_place_entity{name = thing, position = {center.x + 0.5, center.y + 0.5}, force = f, build_check_type = defines.build_check_type.manual}
          row[#row + 1] = thing .. "=" .. (c and "yes" or "no")
        end
      end
    end
    out[#out + 1] = tile .. (tile == here and "*" or "") .. ": " .. (ok and table.concat(row, " ") or "can't set")
  end
end
rcon.print(table.concat(out, " | "))
