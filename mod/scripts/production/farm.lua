-- Farms: goals.lua's farm goals (goal.farm), built and kept here. An agricultural tower the force can use is
-- placed where most of its cells can be planted (the plant's planting tiles, free of buildings and plants,
-- out of other goals' and towers' areas), warm where machines freeze (a heat source, or a compat pack that
-- heats our builds there), with an inserter taking its harvest into a chest beside it (logistics, allowed in
-- its area) and, for an electric tower, a pole line from the network. Then the tower is kept fuelled and
-- seeded: from the engineer, starter chests near home (taken from, as the owner asked for the farm), seeds the
-- plant gives back into the chest, or made. Seeds that don't come back run out: that's said once ("no more
-- <seed>: <how to get more>"), never a self-running line. The harvest stays in the chest (the build order's
-- gathering takes from it). Status is read from the world (evaluate), like goals.lua's.
--
-- Prototypes and the map only; every list is sorted or scanned in a fixed order, so every peer chooses alike.

local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.containers")
require("scripts.core.layout")
require("scripts.production.goals")
require("scripts.knowledge.reach")
require("scripts.production.site")
require("scripts.compat.loader")
local goal_kinds = require("scripts.production.goal_kinds")

require("scripts.production.farm_layout").init(M, shared)
require("scripts.production.farm_loop").init(M, shared)
require("scripts.production.farm_site").init(M, shared)
require("scripts.production.farm_run").init(M, shared)

goal_kinds.add("farm", {
  unsupplied = true, tells_fed = true, keeps_output = true, measures_itself = true, not_again = true,
  drop = function(goal) goal.farm.search = nil end,
  release = M.release,
  boxes = function(goal, out) out[#out + 1] = goal.farm.area end,
  -- (Its seed loop's fuel chests, and its assembler: the seeds there are the tower's.)
  fuel_at = function(goal, p, assembler)
    local loop = goal.farm.loop
    for _, part in ipairs(loop and loop.parts or {}) do
      if (part.role == "assembler" or (not assembler and part.fuel))
          and math.abs(part.position.x - p.x) < 0.1 and math.abs(part.position.y - p.y) < 0.1 then return true end
    end
  end,
  -- (Its harvest chest too.)
  reserves = function(goal, area, spot)
    area(goal.farm.area)
    spot(goal.farm.site and goal.farm.site.chest)
  end,
  holds = function() return true end,
})

return M
