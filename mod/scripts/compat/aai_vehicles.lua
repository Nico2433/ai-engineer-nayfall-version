-- AAI Programmable Vehicles: an order its AI is still carrying out would move the vehicle against whoever drives it, so it is told to
-- stand (its own remote interface). Its hidden driver and its entity swaps need nothing of ours here (vehicle_route.lua).
local API = "aai-programmable-vehicles"
local pack = {name = API}

function pack.boarding(v)
  local unit = remote.call(API, "get_unit_by_entity", v)
  if not unit or unit.mode == "passive" then return v end
  remote.call(API, "set_unit_command", {unit_id = unit.unit_id, target_speed = 0})
  -- (The order may swap the entity: the unit says which it is now.)
  if v.valid then return v end
  return remote.call(API, "get_units")[unit.unit_id].vehicle
end

return pack
