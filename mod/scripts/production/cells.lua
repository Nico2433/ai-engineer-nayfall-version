-- Works on goals (goals.lua): their research, power, and machines. Each machine is a "cell": an assembler
-- set to its recipe with a pole, in one column per goal beside the power network, so it grows by adding
-- cells at its open end. Beside the main bus (bus.lua) a feeder belt brings plates to the assemblers, and
-- neighboring cells pass parts by inserter; the engineer carries the rest by hand. The goal's last cell has
-- an inserter into a chest, where its product collects. It's simple, works for any
-- recipe without fluids, and the output is real machine output, which is what a goal is checked against.
--
-- Keep-busy's helpers (gathering, crafting, routes, steam power, the lab) come from autopilot.lua as `h`.

local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.containers")
require("scripts.knowledge.poles")
require("scripts.production.goals")
require("scripts.knowledge.plan")
require("scripts.knowledge.power")
require("scripts.production.bus")
require("scripts.core.frame")
require("scripts.core.layout")
require("scripts.production.lines")
require("scripts.production.belt_line")
require("scripts.knowledge.reach")
require("scripts.knowledge.site")
require("scripts.compat.loader")
require("scripts.production.farm")
require("scripts.production.salvage")
require("scripts.production.outpost")
require("scripts.production.fluid_line")

require("scripts.production.cells_geometry").init(M, shared)
require("scripts.production.cells_sites").init(M, shared)
require("scripts.production.cells_search").init(M, shared)
require("scripts.production.cells_plan").init(M, shared)
require("scripts.production.cells_places").init(M, shared)
require("scripts.production.cells_bus").init(M, shared)
require("scripts.production.cells_build").init(M, shared)
require("scripts.production.cells_feed").init(M, shared)
require("scripts.production.cells_labs").init(M, shared)
require("scripts.production.cells_upkeep").init(M, shared)

return M
