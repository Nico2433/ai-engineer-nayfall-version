-- Settings, research, surfaces, forces and the owner dying (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local parts = require("scripts.production.parts")
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local autopilot = require("scripts.auto.autopilot")
local world = require("scripts.knowledge.world")
local goals = require("scripts.production.goals")
local farm = require("scripts.production.farm")
local base_supply = require("scripts.production.base_supply")
local outside = require("scripts.production.outside")
script.on_event(defines.events.on_cargo_pod_finished_descending, outside.landed)
local gui = require("scripts.ui.gui")
local ship = require("scripts.crew.ship")
local memory = require("scripts.crew.memory")
local index = require("scripts.production.index")
local built = require("scripts.core.built")

-- Using the base switched off: its cache and scans go at once. (Switched on, an order still collecting the
-- old way keeps only the engineer's own buildings from then on: jobs' `collected`.)
script.on_event(defines.events.on_runtime_mod_setting_changed, function(event)
  if event.setting == base_supply.SETTING and not base_supply.on() then base_supply.drop() end
  -- Who may use which engineer (or how many a player may have) changed: every open window checks again and draws its picker anew.
  if event.setting == "ai-engineer-access" or event.setting == "ai-engineer-whitelist" or event.setting == "ai-engineer-blacklist"
    or event.setting == "ai-engineer-max-per-player" then
    gui.rebuild_all()
    memory.refresh_all() -- (a guest's standing orders are followed while they may talk to it)
  end
end)
-- Milestones and setbacks for the engineer to keep its owner's spirits up about: research finished (told on
-- the AI's next turn, not waking it) and the owner dying.
script.on_event(defines.events.on_research_finished, function(event)
  -- by_script too: the engineer's hand-crafting completes trigger research by script (triggers.lua).
  local research = event.research
  -- What's makeable changed: the world's dynamic facts are stale and fuels are looked for again.
  world.stale(research.force)
  util.stir()
  autopilot.milestones.research_changed(research.force) -- (keep-busy's requests and skips look again)
  farm.research_changed(research.force) -- (farms without a seed loop ask again)
  goals.research_changed(research.force) -- (blocked goals are planned again)
  storage.fuel_for = {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid and rec.entity.force == research.force then
      util.emit(rec.id, "research_finished", {name = research.name})
    end
  end
end)

script.on_event(defines.events.on_research_reversed, function(event)
  world.stale(event.research.force)
  autopilot.milestones.research_changed(event.research.force)
  storage.fuel_for = {}
end)

-- A deleted or cleared surface's cached world facts go (its map is gone or new).
script.on_event(defines.events.on_pre_surface_deleted, function(event)
  local surface = game.get_surface(event.surface_index)
  if surface then ship.forget_surface(surface.name); parts.forget_surface(surface.name) end -- (what the engineers kept per surface)
end)
script.on_event({defines.events.on_surface_deleted, defines.events.on_surface_cleared}, function(event)
  world.forget_surface(event.surface_index)
  for _, rec in pairs(storage.engineers) do built.forget_surface(rec, event.surface_index) end
  index.forget_surface(event.surface_index)
  autopilot.milestones.forget_surface(event.surface_index)
  storage.fuel_for = {}
  storage.fuel_items = {} -- (by surface name, gone with the surface; the rest are worked out again)
end)

-- The regions `find` looks through (production/index.lua).
script.on_event(defines.events.on_surface_created, function(event)
  index.list_surface(game.get_surface(event.surface_index))
end)
script.on_event(defines.events.on_chunk_generated, function(event)
  index.chunk_made(event.surface, event.position)
end)

-- A force merged into another or reset: what it can make changed.
script.on_event(defines.events.on_forces_merged, function(event)
  world.stale(event.destination)
  storage.fuel_for = {}
end)
script.on_event(defines.events.on_force_reset, function(event)
  world.stale(event.force)
  storage.fuel_for = {}
end)

script.on_event(defines.events.on_player_died, function(event)
  -- (Told to each engineer the dead player owns.)
  for _, id in ipairs(engineer.owned(event.player_index)) do
    util.emit(id, "owner_died", {cause = event.cause and event.cause.valid and event.cause.name or nil})
  end
end)
