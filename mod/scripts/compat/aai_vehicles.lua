-- AAI Programmable Vehicles: an order its AI is still carrying out would move the vehicle against whoever drives it, so it is told to
-- stand (its own remote interface). Its turret-creep guard takes away what is built near an enemy base, a script's build too
-- (its own setting; tested on a save: a turret 47 tiles from a worm went, one 50 off stayed). Its hidden driver and its entity swaps need nothing of ours here (vehicle_route.lua).
local util = require("scripts.core.util")
local API = "aai-programmable-vehicles"
local pack = {name = API}

function pack.boarding(v)
  local api = remote.interfaces[API]
  -- (A version without one of these is left alone.)
  if not (api and api.get_unit_by_entity and api.set_unit_command and api.get_units) then return v end
  local unit = remote.call(API, "get_unit_by_entity", v)
  if not unit or unit.mode == "passive" then return v end
  local name = v.name
  remote.call(API, "set_unit_command", {unit_id = unit.unit_id, target_speed = 0})
  -- (The order may swap the entity: the unit says which it is now.)
  if v.valid then return v end
  local after = remote.call(API, "get_units")[unit.unit_id]
  if not (after and after.vehicle and after.vehicle.valid) then
    util.fail("The " .. name .. " isn't there any more: AAI Programmable Vehicles swapped it when told to stand, and says nothing of where it went")
  end
  return after.vehicle
end

local DENIED_BY = {"unit-spawner", "turret", "ammo-turret", "electric-turret", "fluid-turret", "inserter"} -- hostile ones
function pack.keep_out()
  local range = settings.global["deadzone-construction-denial-range"]
  return range and range.value or 0, DENIED_BY
end

return pack
