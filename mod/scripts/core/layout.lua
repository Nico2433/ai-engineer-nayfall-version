-- Prototype lookups the planners share: which way an inserter faces, which entity an item places, which item places an entity.
-- Pure (no requires of higher layers).
local M = {}

-- The direction (0-3) an inserter `name` faces to drop toward (vx, vy) (east is (1, 0), south (0, 1)).
function M.inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

-- The map tiles a building `name` covers at p facing dir (0-3): each set in `into` under the caller's key(x, y).
function M.tiles_of(name, p, dir, key, into)
  local proto = prototypes.entity[name]
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  if dir == 1 or dir == 3 then w, h = h, w end
  local x0, y0 = math.floor(p.x - w / 2 + 0.01), math.floor(p.y - h / 2 + 0.01)
  for x = x0, x0 + w - 1 do
    for y = y0, y0 + h - 1 do into[key(x, y)] = true end
  end
  return into
end

-- The entity placing `item` (the item's own name when it places none).
function M.entity_of(item)
  local p = prototypes.item[item]
  return p and p.place_result and p.place_result.name or item
end

-- The item that places `entity` (the entity's own name when none does).
function M.item_for(entity)
  local proto = prototypes.entity[entity]
  local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
  return item and item.name or entity
end

-- What a refusal of a site search adds when it only tried the `tried` tiles of `resource` nearest its start, of `total`: what was
-- looked at, and `how` to have the rest looked at. "" when it tried them all.
function M.bounded(tried, total, resource, how)
  if total <= tried then return "" end
  return " (only the " .. tried .. " " .. resource .. " tiles nearest there were tried, of " .. total .. "; " .. how .. ")"
end

return M
