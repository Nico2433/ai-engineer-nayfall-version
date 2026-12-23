-- AI Engineer (Nayfall version): a second engineer driven by a model through the helper app. A fork of AI Engineer by Xvv.
-- The mod's name is `ai-engineer-nayfall`; the settings, locale keys, custom inputs and the `aie` command keep the original's `ai-engineer-*`/`aie`
-- names: info.json declares `! ai-engineer` (incompatible), so the original can never be loaded beside this mod and nothing clashes.
-- Lua's collector stays as the game sets it. In generational mode every tick pays a whole pass over the mod's memory: 0.09 ms with 1,000 small tables,
-- 20.7 ms with 150,000, against 0.04 in the default mode (measured with --benchmark-verbose, luaGarbageIncremental).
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
require("scripts.production.bus_taps")
require("scripts.production.bus_meter")

-- Commands, events and hooks live in scripts/events/ (one registration per event, none shared between files).
require("scripts.events.events_boot")
require("scripts.events.events_commands")
require("scripts.events.events_ticks")
require("scripts.events.events_wiring")
require("scripts.events.events_gui")
require("scripts.events.events_combat")
require("scripts.events.events_build")
require("scripts.events.events_world")
