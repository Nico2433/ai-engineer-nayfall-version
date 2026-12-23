-- What a machine's status means, for everybody who sums machines up. (Code that acts on one status in particular reads it itself.)
local proto = require("scripts.core.proto")

local M = {}

local KINDS = {
  working = "working",
  full_output = "full", waiting_for_space_in_destination = "full", full_burnt_result_output = "full",
  item_ingredient_shortage = "short", fluid_ingredient_shortage = "short", no_ingredients = "short", no_input_fluid = "short",
  no_power = "power", low_power = "power", not_plugged_in_electric_network = "power",
  no_fuel = "fuel", no_minable_resources = "mined_out",
}

-- "working", "full", "short", "power", "fuel", "mined_out", or nil for any other (and for none).
function M.kind(status)
  return KINDS[proto.status_name(status) or ""]
end

return M
