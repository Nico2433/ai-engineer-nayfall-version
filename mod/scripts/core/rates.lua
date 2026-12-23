-- How fast things really work: the one place a drill's rate is worked out. From the prototypes and the bonuses asked for.
local core_proto = require("scripts.core.proto")

local M = {}

-- What a drill prototype `drill` digs a second of `item` (nil: of everything) out of resource prototype `resource`, with the
-- productivity `bonus`: the force's mining_drill_productivity_bonus for one to be built, its own productivity_bonus for one
-- that stands. It doesn't empty the patch any faster: how long ore lasts is worked out without it.
function M.drill(drill, resource, item, bonus)
  local props = resource.mineable_properties
  local each = 0
  for _, p in ipairs(props.products or {}) do
    if not item or p.name == item then each = each + core_proto.average(p, bonus) end
  end
  return (drill.mining_speed or 0) / math.max(props.mining_time or 1, 0.001) * each
end

return M
