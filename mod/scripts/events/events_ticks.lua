-- Tick handlers: on_tick and the nth-tick jobs (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local route = require("scripts.combat.vehicle_route")
local gui = require("scripts.ui.gui")
local bridge = require("scripts.net.bridge")
local autopilot = require("scripts.auto.autopilot")
local director = require("scripts.ui.director")
local corpse = require("scripts.crew.corpse")
local deaths = require("scripts.crew.deaths")
local tasks = require("scripts.job.tasks")
local compat = require("scripts.compat.loader")
local reach = require("scripts.knowledge.reach")
local base_supply = require("scripts.production.base_supply")
local index = require("scripts.production.index")
local group_judge = require("scripts.production.group_judge")
local defense = require("scripts.combat.defense")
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

local parts = require("scripts.production.parts")
local goals = require("scripts.production.goals")
local mined_out = require("scripts.production.mined_out")

local M = {}

-- The periodic jobs, each run by on_tick when (tick + offset) % period == 0. `script.on_nth_tick` fires every job at tick % period == 0,
-- so the 30, 90, 120 and 150 jobs all landed on one tick every 1800 ticks; the offsets put them on different residues mod 30
-- (0, 20, 10, 15, 5, 25), so no two ever share a tick. Each keeps its own period. Slots depend on the tick only (the same on every peer, after a load).
local function keep_busy() -- (the corpse first, then the task queue, then a pack left in chests here, then keep-busy's build order)
  chart.tick()
  corpse.tick()
  tasks.tick()
  defense.kit.back()
  autopilot.tick()
  defense.sally.tick()
end
local function upkeep()
  defense.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid then storm.tick(rec, rec.entity) end
  end
end
-- A dead engineer comes back at the starting area once its owner is online. The tasks view is redrawn too (the current job and
-- goals change without the queue changing), each engineer's, for its owner and its guests, even with the owner offline.
local function respawn()
  for _, id in ipairs(engineer.ids()) do bridge.refresh_tasks(id) end
  ship.sweep() -- (a trip with nobody running it; a platform deleted with the engineer aboard, before it respawns)
  pins.sweep() -- (players' pins on an engineer, after a trip or a death)
  engineer.respawn_dead(game.get_player)
  roster.sweep()
  deaths.tick()
end
M.SLOTS = {
  {period = 30, offset = 0, run = keep_busy},
  {period = 90, offset = 10, run = function() memory.tick() replace.tick() keep_fed.tick(replace.busy) end},
  {period = 120, offset = 20, run = respawn},
  {period = 60, offset = 15, run = parts.tick},
  {period = 600, offset = 25, run = function() mined_out.tick(goals) end},
  {period = defense.UPKEEP_TICKS, offset = 5, run = upkeep},
}

function M.due(tick, slot) return (tick + slot.offset) % slot.period == 0 end

script.on_event(defines.events.on_tick, function(event)
  warm.tick()
  autopilot.milestones.tick()
  reach.had_tick()
  jobs.tick(event)
  gui.tick()
  director.tick(event)
  compat.tick()
  route.restore()
  travel_ride.sweep()
  base_supply.tick()
  block_build.tick()
  -- (Not on the decision's tick: it takes its own share, and two never fall with the survey's cost.)
  if not M.due(event.tick, M.SLOTS[1]) then autopilot.step_searches() end
  index.tick()
  group_judge.tick()
  defense.kit.step_all()
  for _, slot in ipairs(M.SLOTS) do
    if M.due(event.tick, slot) then slot.run() end
  end
end)

return M
