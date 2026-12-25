-- Build, mine, rotate and destroy events that goals and fluid lines watch (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local compat = require("scripts.compat.loader")
local goals = require("scripts.production.goals")
local util = require("scripts.core.util")
local base_supply = require("scripts.production.base_supply")
local parts = require("scripts.production.parts")
local built = require("scripts.core.built")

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
script.on_event(defines.events.on_built_entity, function(event)
  if event.entity and event.entity.valid then goals.part_rebuilt(event.entity, event.player_index) end
  built.replaced(event.entity)
  parts.built(event.entity)
  tower_built(event)
end)
script.on_event(defines.events.on_robot_built_entity, function(event)
  built.replaced(event.entity)
  parts.built(event.entity)
  tower_built(event)
end)
-- An upgrade of an engineer's building leaves it the engineer's: by robots, marked first; by hand, built over it (core/built.lua).
script.on_event(defines.events.on_marked_for_upgrade, function(event) built.replacing(event.entity, event.target.name) end)
script.on_event(defines.events.on_pre_build, function(event)
  local player = game.get_player(event.player_index)
  if not player then return end
  for _, entity in ipairs(player.surface.find_entities_filtered{position = event.position, force = player.force}) do built.replacing(entity) end
end)
script.on_event({defines.events.script_raised_built, defines.events.script_raised_revive}, tower_built)
script.on_event(defines.events.on_marked_for_deconstruction, function(event) parts.marked(event.entity, event.player_index) end)
script.on_event(defines.events.script_raised_destroy, function(event) util.stir(event.entity) goals.outlet_event(event.entity) base_supply.pads_changed(event.entity) end)
-- A pump or an underground end turned toward a tank changes what is connected to it.
script.on_event({defines.events.on_player_rotated_entity, defines.events.on_player_flipped_entity}, function(event) goals.outlet_event(event.entity) end)
script.on_event({defines.events.on_player_mined_entity, defines.events.on_robot_mined_entity}, function(event)
  util.stir(event.entity)
  compat.removed(event.entity.unit_number)
  goals.outlet_event(event.entity)
  parts.taken(event.entity.unit_number, event.player_index)
  base_supply.pads_changed(event.entity)
end)
