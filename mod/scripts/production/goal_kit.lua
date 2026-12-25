-- The one place a saved goal's (or its block's, or its outpost's) kit is read from.
local M = {}

-- What goals saved before kits were built with. Only goals.migrate gives it, as a copy: every goal made since chooses
-- (goals.cell_kit), and this table itself never goes into the save.
M.VANILLA = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}

function M.of(x)
  local kit = x and x.kit
  if not kit then error("no kit: every goal chooses its parts (goals.cell_kit)") end
  return kit
end

return M
