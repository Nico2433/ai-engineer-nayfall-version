-- Tick handlers: on_tick and the nth-tick jobs (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local bridge = require("scripts.net.bridge")
local autopilot = require("scripts.auto.autopilot")
local director = require("scripts.ui.director")
local corpse = require("scripts.crew.corpse")
local tasks = require("scripts.job.tasks")
local compat = require("scripts.compat.loader")
local base_supply = require("scripts.production.base_supply")
local defense = require("scripts.combat.defense")
local chart = require("scripts.crew.chart")
local storm = require("scripts.combat.storm")
local memory = require("scripts.crew.memory")
local replace = require("scripts.auto.replace")

script.on_event(defines.events.on_tick, function(event)
  jobs.tick(event)
  gui.tick()
  director.tick(event)
  compat.tick()
  base_supply.tick()
end)
script.on_nth_tick(90, function() memory.tick() replace.tick() end)
-- Keep-busy's build order picks the next job when the engineer is free.
-- The corpse comes first (an engineer that just respawned goes back for its things when that's safe), then
-- the task queue, then keep-busy's build order.
script.on_nth_tick(30, function(event)
  chart.tick()
  corpse.tick()
  tasks.tick()
  autopilot.tick(event)
end)
script.on_nth_tick(defense.UPKEEP_TICKS, function()
  defense.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid then storm.tick(rec, rec.entity) end
  end
end)
-- A dead engineer comes back at the starting area once its owner is online. The tasks view is redrawn
-- too (the current job and goals change without the queue changing).
script.on_nth_tick(120, function()
  -- (Each engineer's view, for its owner and its guests, even with the owner offline.)
  for _, id in ipairs(engineer.ids()) do bridge.refresh_tasks(id) end
  engineer.respawn_dead(game.get_player)
end)
