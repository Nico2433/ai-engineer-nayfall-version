-- The chests that give stock and take it back: the plain and the logistic container (not linked or infinity ones,
-- machines or vehicles). Pure.
local M = {}

M.CHEST_TYPES = {"container", "logistic-container"}
M.CHEST_SET = {container = true, ["logistic-container"] = true}

-- Whether an entity type is one of the chests.
function M.is_chest(type)
  return type == "container" or type == "logistic-container"
end

-- A chest the game keeps automation out of (its prototype says nothing may take from it or fill it): somebody's to handle, like a
-- hold loaded for a one-way rocket. The engineer neither takes from, fills, mines nor marks one.
function M.hands_off(entity)
  local p = entity.prototype
  return M.is_chest(entity.type) and (p.has_flag("no-automated-item-removal") or p.has_flag("no-automated-item-insertion"))
end

-- A vehicle's trunk and ammo slots (a car or tank, else a spidertron).
function M.trunk_of(v) return v.get_inventory(defines.inventory.car_trunk) or v.get_inventory(defines.inventory.spider_trunk) end
function M.ammo_of(v) return v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo) end

return M
