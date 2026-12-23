-- The chests that give stock and take it back: the plain and the logistic container (not linked or infinity ones,
-- machines or vehicles). Pure.
local M = {}

M.CHEST_TYPES = {"container", "logistic-container"}
M.CHEST_SET = {container = true, ["logistic-container"] = true}

-- Whether an entity type is one of the chests.
function M.is_chest(type)
  return type == "container" or type == "logistic-container"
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

return M
