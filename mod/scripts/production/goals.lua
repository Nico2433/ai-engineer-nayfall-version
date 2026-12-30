-- Goals: what the engineer works toward, planned from the game's own recipes and tech tree instead of a
-- hand-written plan. "Automate electronic-circuit at 15/min" becomes tasks: research, supplies,
-- power, machines to build and a check that they really make it. The goals and their tasks are kept in
-- the save with stable ids, so asking again never duplicates them, and their status is read from the
-- world: a task is done when the game shows it (research done, machines placed, output measured), never
-- because a build job ran. cells.lua does the building.
--
-- Who a goal is for decides when it runs: the owner's goals (PLAYER) run whether keep-busy is on or off;
-- keep-busy's own (AUTONOMOUS) only while it's on, and pause when it's turned off.

local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.copy")
require("scripts.core.where")
require("scripts.core.containers")
require("scripts.knowledge.plan")
require("scripts.knowledge.sources")
require("scripts.production.lines")
require("scripts.production.fluid_line")
require("scripts.knowledge.reach")
require("scripts.knowledge.imports")
require("scripts.core.frame")
require("scripts.knowledge.site")
require("scripts.production.salvage")

require("scripts.production.goals_graph").init(M, shared)
require("scripts.production.goals_fixture").init(M, shared)
require("scripts.production.goals_index").init(M)
require("scripts.production.goals_fluid").init(M, shared)
require("scripts.production.goals_capabilities").init(M, shared)
require("scripts.production.goals_farms").init(M, shared)
require("scripts.production.goals_create").init(M, shared)
require("scripts.production.goals_planning").init(M, shared)
require("scripts.production.goals_shared").init(M)
require("scripts.production.goals_measure").init(M, shared)
require("scripts.production.goals_supply").init(M, shared)
require("scripts.production.goals_lifecycle").init(M, shared)
require("scripts.production.goals_view").init(M, shared)
require("scripts.production.goals_parts").init(M)

return M
