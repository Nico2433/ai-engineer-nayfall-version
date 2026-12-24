-- The one place a saved goal's (or its block's, or its outpost's) kit is read from: older saves have some without one.
local M = {}

-- The parts such a goal was built with. Nothing new is made of them: every goal now chooses (goals.cell_kit).
M.VANILLA = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}

function M.of(x) return x and x.kit or M.VANILLA end

return M
