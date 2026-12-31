-- Build, mine, rotate and destroy events that goals and fluid lines watch (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local guard = require("scripts.core.guard")
local compat = require("scripts.compat.loader")
local goals = require("scripts.production.goals")
local util = require("scripts.core.util")
local base_supply = require("scripts.job.base_supply")
local parts = require("scripts.knowledge.parts")
local jobs = require("scripts.job.jobs")
local guards = require("scripts.combat.guards")
local built = require("scripts.core.built")
local spider_aim = require("scripts.core.spider_aim")

-- A player removed a ghost: what of the engineer's would have stood there stays out.
local function ghost_taken(ghost, player_index)
  if not (ghost and ghost.valid and ghost.type == "entity-ghost") then return end
  parts.ghost_taken(ghost, player_index)
  guards.ghost_taken(ghost)
end

-- A building mined by a player or robot: a compat pack's helpers for it go at once (Obsidiax's heater under one
-- of our buildings, which would otherwise stop the next building on that spot getting Obsidiax's own).
-- A goal's part mined by a player or robot is the owner's choice: not put back (parts.taken).
-- (The engineer's own pickups aren't these events: it has no player.)
-- A player who puts a part of their own fluid line back where it was (same item, as planned, safe) restores it: it is bound to the
-- line and the removal they made is cleared (goals.part_rebuilt).
-- An agricultural tower's planting area is something a fluid line's final check keeps clear of: the revision it reads moves
-- when one is built, by a player, a robot, a script or a revive.
local function tower_built(event)
  local entity = event.entity
  if entity then util.stir(entity) end
  if entity and entity.valid and entity.type == "agricultural-tower" then goals.bump(entity.surface.name) end
  goals.outlet_event(entity)
  base_supply.pads_changed(entity)
end
guard.on(defines.events.on_built_entity, function(event)
  if event.entity and event.entity.valid then goals.part_rebuilt(event.entity, event.player_index) end
  built.replaced(event.entity)
  parts.built(event.entity)
  tower_built(event)
end)
guard.on(defines.events.on_robot_built_entity, function(event)
  if not event.entity.valid then return end -- (another mod destroyed it in this event, before us)
  jobs.note_robot_build(event.entity.surface_index, event.entity.position)
  built.replaced(event.entity)
  parts.robot_built(event.entity)
  parts.built(event.entity)
  jobs.network_worked(event.robot and event.robot.valid and event.robot.logistic_network)
  guards.robot_built(event.entity)
  tower_built(event)
end)
guard.on(defines.events.on_robot_built_tile, function(event)
  for _, tile in ipairs(event.tiles) do jobs.note_robot_build(event.surface_index, tile.position) end
end)
-- An upgrade of an engineer's building leaves it the engineer's (core/built.lua): by hand it is built over; by robots it is
-- mined and the new one built in the same tick (below).
guard.on(defines.events.on_pre_build, function(event)
  local player = game.get_player(event.player_index)
  if not player then return end
  for _, entity in ipairs(player.surface.find_entities_filtered{position = event.position, force = player.force}) do built.replacing(entity) end
end)
-- (A script's build and revive too: a part a player took, put back by another mod, is there again, and another mod's upgrade
-- of a part is still the part.)
guard.on({defines.events.script_raised_built, defines.events.script_raised_revive}, function(event)
  parts.built(event.entity, true)
  tower_built(event)
end)
guard.on(defines.events.on_pre_ghost_deconstructed, function(event) ghost_taken(event.ghost, event.player_index) end)
guard.on(defines.events.on_marked_for_deconstruction, function(event)
  guards.taken(event.entity, event.player_index)
  parts.marked(event.entity, event.player_index)
end)
-- (What another mod takes away raising the event is lost, not taken out by a player: built again.)
guard.on(defines.events.script_raised_destroy, function(event)
  util.stir(event.entity)
  parts.died(event.entity)
  goals.outlet_event(event.entity)
  base_supply.pads_changed(event.entity)
end)
-- A pump or an underground end turned toward a tank changes what is connected to it.
guard.on({defines.events.on_player_rotated_entity, defines.events.on_player_flipped_entity}, function(event) goals.outlet_event(event.entity) end)
local spiders = {{filter = "type", type = "spider-vehicle"}}
guard.on(defines.events.on_pre_player_mined_item, function(event) spider_aim.leaves(event.entity) end, spiders)
guard.on(defines.events.on_robot_pre_mined, function(event) spider_aim.leaves(event.entity) end, spiders)
guard.on({defines.events.on_player_mined_entity, defines.events.on_robot_mined_entity}, function(event)
  util.stir(event.entity)
  ghost_taken(event.entity, event.player_index)
  guards.taken(event.entity, event.player_index)
  built.replacing(event.entity)
  compat.removed(event.entity.unit_number)
  goals.outlet_event(event.entity)
  parts.taken(event.entity.unit_number, event.player_index, event.entity)
  base_supply.pads_changed(event.entity)
end)
