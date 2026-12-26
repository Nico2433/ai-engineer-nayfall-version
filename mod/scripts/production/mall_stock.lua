-- How many of a building the engineer keeps made (the mall's), the one owner: what a build or a request asks for now,
-- and a reserve by what one costs, from the prototypes: what is dear is placed one by one (ten or so machines), what is
-- cheap is laid by the hundred (a couple of stacks of belt).
local poles = require("scripts.knowledge.poles")
local crafts_queue = require("scripts.crew.crafts")

local M = {}

local BUDGET = 300 -- material units (poles.cost) a reserve of one thing is worth
local FEW, STACKS = 10, 2 -- never fewer than a few, never more than a couple of stacks

function M.reserve(item)
  return math.min(STACKS * prototypes.item[item].stack_size, math.max(FEW, math.floor(BUDGET / math.max(poles.cost(item), 1))))
end

function M.keep(rec, item) return M.reserve(item) + crafts_queue.asked(rec, item) end

-- The chest slots the reserve takes.
function M.slots(item) return math.ceil(M.reserve(item) / prototypes.item[item].stack_size) end

return M
