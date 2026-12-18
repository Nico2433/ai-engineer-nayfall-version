-- AI Engineer (Nayfall version): a second engineer driven by a model through the helper app. A fork of AI Engineer by Xvv.
-- The mod's name is `ai-engineer-nayfall`; the settings, locale keys, custom inputs and the `aie` command keep the original's `ai-engineer-*`/`aie`
-- names: info.json declares `! ai-engineer` (incompatible), so the original can never be loaded beside this mod and nothing clashes.
-- The memory collector in generational mode (docs/plans/fluids-complex.md, planner ticks): the planner's route calls churn a lot of small tables and strings,
-- and the default (incremental) collector turned that into single calls of 3-9 ms (a row of seven machines: 25 of 174,000 calls over 2.5 ms; none, and 10 MB
-- instead of 26, in this mode). Set in the main chunk, so it holds on a new game and on every load alike. Nothing in the simulation reads the collector (no
-- __gc, no collectgarbage("count"), weak tables only for caches looked up by live keys: fluid_line RT, goals OWNERS and GRAPH_CACHE).
local gc_ok, gc_result = pcall(collectgarbage, "generational")

local util = require("scripts.core.util")
-- (What the call answered, said once in the log and kept for the tests: ok and 0 when this runtime took the mode.)
util.gc = {ok = gc_ok, result = gc_result}
log("AI engineer: garbage collector, generational mode: " .. tostring(gc_ok) .. " (" .. tostring(gc_result) .. ")")
require("scripts.crew.engineer")
require("scripts.job.jobs")
require("scripts.ui.gui")
require("scripts.net.bridge")
require("scripts.auto.autopilot")
require("scripts.production.goals")
require("scripts.ui.director")
require("scripts.crew.corpse")
require("scripts.job.tasks")
require("scripts.tool.tools")
require("scripts.knowledge.world")
require("scripts.compat.loader")
require("scripts.crew.marks")
require("scripts.crew.roster")
require("scripts.production.base_supply")
require("scripts.production.farm")
require("scripts.production.outpost")
require("scripts.combat.defense")
require("scripts.crew.chart")
require("scripts.combat.storm")
require("scripts.crew.memory")
require("scripts.auto.replace")

-- Commands, events and hooks live in scripts/events/ (one registration per event, none shared between files).
require("scripts.events.events_boot")
require("scripts.events.events_commands")
require("scripts.events.events_ticks")
require("scripts.events.events_wiring")
require("scripts.events.events_gui")
require("scripts.events.events_combat")
require("scripts.events.events_build")
require("scripts.events.events_world")
