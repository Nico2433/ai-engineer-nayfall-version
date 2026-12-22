-- The chests that give stock and take it back: the plain and the logistic container (not linked or infinity ones,
-- machines or vehicles). Pure.
local M = {}

M.CHEST_TYPES = {"container", "logistic-container"}
M.CHEST_SET = {container = true, ["logistic-container"] = true}

-- Whether an entity type is one of the chests.
function M.is_chest(type)
  return type == "container" or type == "logistic-container"
end

-- A chest the game lets no automation take from (its prototype's flag): somebody's to handle, like a hold loaded for a one-way rocket.
-- The engineer neither takes from, fills, mines nor marks one. (One that only refuses to be filled is a machine's output: free to take.)
function M.hands_off(entity)
  return M.is_chest(entity.type) and entity.prototype.has_flag("no-automated-item-removal")
end

-- Such a chest itself, or a rocket silo with one on top: mining either would leave the other orphaned.
function M.stays(entity)
  if M.hands_off(entity) then return true end
  if entity.type ~= "rocket-silo" then return false end
  for _, c in ipairs(entity.surface.find_entities_filtered{position = entity.position, radius = 0.5, type = {"container", "logistic-container"}}) do
    if M.hands_off(c) then return true end
  end
  return false
end

-- A vehicle's trunk and ammo slots (a car or tank, else a spidertron).
function M.trunk_of(v) return v.get_inventory(defines.inventory.car_trunk) or v.get_inventory(defines.inventory.spider_trunk) end
function M.ammo_of(v) return v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo) end

return M
