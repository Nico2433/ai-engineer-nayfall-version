-- The chests that give stock and take it back: the plain and the logistic container (not linked or infinity ones,
-- machines or vehicles), and what the map's starter chests hold.
local M = {}

M.CHEST_TYPES = {"container", "logistic-container"}
M.CHEST_SET = {container = true, ["logistic-container"] = true}

-- Whether an entity type is one of the chests.
function M.is_chest(type)
  return type == "container" or type == "logistic-container"
end

-- Whether a chest asks the robots for things, a requester or a buffer with requests set: what lies in it was asked for there.
function M.asks(entity)
  if entity.type ~= "logistic-container" then return false end
  local mode = entity.prototype.logistic_mode
  if mode == "requester" then return true end
  if mode ~= "buffer" then return false end
  local point = entity.get_logistic_point(defines.logistic_member_index.logistic_container)
  return point ~= nil and next(point.filters or {}) ~= nil
end

-- How many of `name` at `quality` the robots are already on their way to take out of a logistic chest: theirs, not there to be had.
function M.promised(entity, name, quality)
  if entity.type ~= "logistic-container" then return 0 end
  local point, n = entity.get_logistic_point(defines.logistic_member_index.logistic_container), 0
  for _, x in ipairs(point and point.targeted_items_pickup or {}) do
    if x.name == name and (x.quality or "normal") == (quality or "normal") then n = n + x.count end
  end
  return n
end

-- Starter chests: the map's own (neutral force), within STARTER_RADIUS tiles of `center`, in position order.
M.STARTER_RADIUS = 64
function M.starters(surface, center)
  local chests = surface.find_entities_filtered{position = center, radius = M.STARTER_RADIUS, type = M.CHEST_TYPES, force = "neutral"}
  table.sort(chests, function(a, b)
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    return a.position.y < b.position.y
  end)
  return chests
end

-- What they hold together: {item = count}.
function M.starter_contents(surface, center)
  local out = {}
  for _, c in ipairs(M.starters(surface, center)) do
    local inv = c.get_inventory(defines.inventory.chest)
    for _, s in ipairs(inv and inv.get_contents() or {}) do out[s.name] = (out[s.name] or 0) + s.count end
  end
  return out
end

-- What is driven: the one list and test of it.
M.VEHICLE_TYPES = {"car", "spider-vehicle"}
function M.is_vehicle(type)
  return type == "car" or type == "spider-vehicle"
end

-- A chest the game lets no automation take from (its prototype's flag): somebody's to handle, like a hold loaded for a one-way rocket.
-- The engineer neither takes from, fills, mines nor marks one. (One that only refuses to be filled is a machine's output: free to take.)
function M.hands_off(entity)
  return M.is_chest(entity.type) and entity.prototype.has_flag("no-automated-item-removal")
end

-- Such a chest standing on a rocket silo (its hold, what a player clicks and loads there), or nil.
function M.hold_on(entity)
  if entity.type ~= "rocket-silo" then return nil end
  for _, c in ipairs(entity.surface.find_entities_filtered{position = entity.position, radius = 0.5, type = M.CHEST_TYPES}) do
    if M.hands_off(c) then return c end
  end
end

-- Such a chest itself, or a silo with one on top: mining either would leave the other orphaned.
function M.stays(entity)
  return M.hands_off(entity) or M.hold_on(entity) ~= nil
end

-- A vehicle's trunk and ammo slots (a car or tank, else a spidertron).
function M.trunk_of(v) return v.get_inventory(defines.inventory.car_trunk) or v.get_inventory(defines.inventory.spider_trunk) end
function M.ammo_of(v) return v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo) end

-- Steps that take `need` of `item` (normal quality) from `chests` in turn, each as much as it holds: {action = "take", item, count, x, y, tag}
-- each, in the order of the chests; the caller adds its `group`. Fewer than `need` when the chests hold fewer; second, how many they bring.
function M.take_from(chests, item, need, tag)
  local out, left = {}, need
  for _, c in ipairs(chests) do
    if left <= 0 then break end
    local n = math.min(left, c.get_item_count({name = item, quality = "normal"}))
    if n > 0 then
      out[#out + 1] = {action = "take", item = item, count = n, x = c.position.x, y = c.position.y, tag = tag}
      left = left - n
    end
  end
  return out, need - left
end

return M
