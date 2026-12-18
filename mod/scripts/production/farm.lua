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

require("scripts.production.farm_layout").init(M, shared)
require("scripts.production.farm_loop").init(M, shared)
require("scripts.production.farm_site").init(M, shared)
require("scripts.production.farm_run").init(M, shared)

return M
