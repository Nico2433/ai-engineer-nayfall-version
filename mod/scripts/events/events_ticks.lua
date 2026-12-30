-- Tick handlers: on_tick and the nth-tick jobs (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local guard = require("scripts.core.guard")
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local route = require("scripts.crew.vehicle_route")
local gui = require("scripts.ui.gui")
local bridge = require("scripts.net.bridge")
local autopilot = require("scripts.auto.autopilot")
local director = require("scripts.ui.director")
local corpse = require("scripts.crew.corpse")
local deaths = require("scripts.crew.deaths")
local tasks = require("scripts.job.tasks")
local compat = require("scripts.compat.loader")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local base_supply = require("scripts.job.base_supply")
local index = require("scripts.knowledge.index")
local group_judge = require("scripts.production.group_judge")
local locate = require("scripts.core.where")
local defense = require("scripts.combat.defense")
local mend = require("scripts.combat.mend")
local chart = require("scripts.crew.chart")
local storm = require("scripts.combat.storm")
local memory = require("scripts.crew.memory")
local replace = require("scripts.auto.replace")
local keep_fed = require("scripts.auto.autopilot_keep")
local ship = require("scripts.crew.ship")
local roster = require("scripts.crew.roster")
local pins = require("scripts.crew.pins")
local warm = require("scripts.knowledge.warm")
local travel_ride = require("scripts.job.travel_ride")
local block_build = require("scripts.production.block_build")

local parts = require("scripts.knowledge.parts")
local goals = require("scripts.production.goals")
local mined_out = require("scripts.production.mined_out")
local spider_aim = require("scripts.core.spider_aim")

local M = {}

-- (Each call of a tick is guarded by itself: one that breaks takes none of those after it.)
local run = guard.call

-- The periodic jobs, each run by on_tick when (tick + offset) % period == 0. `script.on_nth_tick` fires every job at tick % period == 0,
-- so the 30, 90, 120 and 150 jobs all landed on one tick every 1800 ticks; the offsets put them on different residues mod 30
-- (0, 20, 10, 15, 5, 25), so no two ever share a tick. Each keeps its own period. Slots depend on the tick only (the same on every peer, after a load).
local function keep_busy() -- (in the order jobs_break gives them the engineer: it says it)
  run("on_tick chart", chart.tick)
  run("on_tick corpse", corpse.tick)
  run("on_tick tasks", tasks.tick)
  run("on_tick kit.back", defense.kit.back)
  run("on_tick autopilot", autopilot.tick)
  run("on_tick sally", defense.sally.tick)
end
local function upkeep()
  -- (The order in which those that share this clock get the engineer: a reload given up, turrets, mending, then its own guns and the kit.)
  run("on_tick reload watch", defense.watch_reloads)
  run("on_tick spider aim", spider_aim.tick)
  run("on_tick defense", defense.tick)
  run("on_tick mend", mend.look)
  run("on_tick guns_and_kit", defense.guns_and_kit)
  util.each_engineer("the lightning look", function(rec)
    if rec.entity and rec.entity.valid then storm.tick(rec, rec.entity) end
  end)
end
-- A dead engineer comes back at the starting area once its owner is online. The tasks view is redrawn too (the current job and
-- goals change without the queue changing), each engineer's, for its owner and its guests, even with the owner offline.
local function respawn()
  util.each_engineer("the tasks view", function(_, id) bridge.refresh_tasks(id) end)
  run("on_tick ship", ship.sweep) -- (a trip with nobody running it; a platform deleted with the engineer aboard, before it respawns)
  run("on_tick pins", pins.sweep) -- (players' pins on an engineer, after a trip or a death)
  run("on_tick respawn", engineer.respawn_dead, game.get_player)
  run("on_tick roster", roster.sweep)
  run("on_tick deaths", deaths.tick)
end
M.SLOTS = {
  {period = 30, offset = 0, run = keep_busy},
  {period = 90, offset = 10, run = function()
    run("on_tick memory", memory.tick)
    run("on_tick replace", replace.tick)
    run("on_tick keep_fed", keep_fed.tick, replace.unsafe)
  end},
  {period = 120, offset = 20, run = respawn},
  {period = 60, offset = 15, run = function() run("on_tick parts", parts.free_arms) run("on_tick goal parts", goals.parts_watch) end},
  {period = 600, offset = 25, run = function() run("on_tick mined_out", mined_out.tick, goals) end},
  {period = defense.UPKEEP_TICKS, offset = 5, run = upkeep},
}

function M.due(tick, slot) return (tick + slot.offset) % slot.period == 0 end

guard.on(defines.events.on_tick, function(event)
  guard.call_local("on_tick warm", warm.tick)
  run("on_tick milestones", autopilot.milestones.tick)
  run("on_tick reach", reach.had_tick)
  run("on_tick sources", sources.refresh_one)
  run("on_tick jobs", jobs.tick, event)
  run("on_tick gui", gui.tick)
  run("on_tick director", director.tick, event)
  run("on_tick compat", compat.tick)
  run("on_tick vehicle_route", route.restore)
  run("on_tick travel_ride", travel_ride.sweep)
  run("on_tick base_supply", base_supply.tick)
  run("on_tick block_build", block_build.tick)
  -- (Not on the decision's tick: it takes its own share, and two never fall with the survey's cost.)
  if not M.due(event.tick, M.SLOTS[1]) then run("on_tick searches", autopilot.step_searches) end
  run("on_tick index", index.tick)
  run("on_tick where", locate.tick, util.engineer_order, index.regions)
  run("on_tick group_judge", group_judge.tick)
  run("on_tick kit.step_all", defense.kit.step_all)
  for _, slot in ipairs(M.SLOTS) do
    if M.due(event.tick, slot) then slot.run() end
  end
end)

return M
