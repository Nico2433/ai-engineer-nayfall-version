-- Build, mine, rotate and destroy events that goals and fluid lines watch (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local compat = require("scripts.compat.loader")
local goals = require("scripts.production.goals")
local util = require("scripts.core.util")
local base_supply = require("scripts.production.base_supply")
local parts = require("scripts.production.parts")
local jobs = require("scripts.job.jobs")

-- A building mined by a player or robot: a compat pack's helpers for it go at once (Obsidiax's heater under one
-- of our buildings, which would otherwise stop the next building on that spot getting Obsidiax's own).
-- A goal's part mined by a player or robot is the owner's choice: not put back (parts.taken).
-- (The engineer's own pickups aren't these events: it has no player.)
-- A player who puts a part of their own fluid line back where it was (same item, as planned, safe) restores it: it is bound to the
-- line and the removal they made is cleared (goals.part_rebuilt).
-- An agricultural tower's planting area is something a fluid line's final check keeps clear of: the revision it reads moves
-- when one is built, by a player, a robot, a script or a revive.
local SCRIPTED = {[defines.events.script_raised_built] = true, [defines.events.script_raised_revive] = true}
local function built(event)
  local entity = event.entity
  parts.built(entity, SCRIPTED[event.name])
  if entity then util.stir(entity) end
  if entity and entity.valid and entity.type == "agricultural-tower" then goals.bump(entity.surface.name) end
  goals.outlet_event(entity)
  base_supply.pads_changed(entity)
end
script.on_event(defines.events.on_built_entity, function(event)
  if event.entity and event.entity.valid then goals.part_rebuilt(event.entity, event.player_index) end
  built(event)
end)
script.on_event(defines.events.on_robot_built_entity, function(event)
  jobs.robot_built(event.entity.surface_index, event.entity.name, event.entity.position)
  built(event)
end)
script.on_event(defines.events.on_robot_built_tile, function(event)
  for _, tile in ipairs(event.tiles) do jobs.robot_built(event.surface_index, event.tile.name, tile.position) end
end)
-- (A script's build and revive too: a part a player took, put back by another mod, is there again.)
script.on_event({defines.events.script_raised_built, defines.events.script_raised_revive}, built)
script.on_event(defines.events.on_marked_for_deconstruction, function(event) parts.marked(event.entity, event.player_index) end)
-- (What another mod takes away raising the event is lost, not taken out by a player: built again.)
script.on_event(defines.events.script_raised_destroy, function(event)
  util.stir(event.entity)
  parts.died(event.entity)
  goals.outlet_event(event.entity)
  base_supply.pads_changed(event.entity)
end)
-- A pump or an underground end turned toward a tank changes what is connected to it.
script.on_event({defines.events.on_player_rotated_entity, defines.events.on_player_flipped_entity}, function(event) goals.outlet_event(event.entity) end)
script.on_event({defines.events.on_player_mined_entity, defines.events.on_robot_mined_entity}, function(event)
  util.stir(event.entity)
  compat.removed(event.entity.unit_number)
  goals.outlet_event(event.entity)
  parts.taken(event.entity.unit_number, event.player_index)
  base_supply.pads_changed(event.entity)
end)
