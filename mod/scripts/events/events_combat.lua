-- Deaths and damage: our buildings, the engineer, vehicles, storms (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local guard = require("scripts.core.guard")
local containers = require("scripts.core.containers")
local enemies = require("scripts.core.enemies")
local kept = require("scripts.core.kept")
local parts = require("scripts.knowledge.parts")
local struck = require("scripts.knowledge.struck")
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local turret_filter = require("scripts.core.turret_filter")
local spider_aim = require("scripts.core.spider_aim")
local autopilot = require("scripts.auto.autopilot")
local guards = require("scripts.combat.guards")
local corpse = require("scripts.crew.corpse")
local deaths = require("scripts.crew.deaths")
local compat = require("scripts.compat.loader")
local defense = require("scripts.combat.defense")
local storm = require("scripts.combat.storm")
local own_trips = require("scripts.combat.own_trips")
local memory = require("scripts.crew.memory")
local gui = require("scripts.ui.gui")
local ship = require("scripts.crew.ship")
local base_supply = require("scripts.job.base_supply")
local clear_late = require("scripts.combat.clear_late")

-- What is watched: a bite on one is an attack and it is mended, one destroyed gets turrets (keep-busy puts them there); and the
-- engineer dying. (Walls are watched for bites only, in the damage filters below.)
local ATTACKED_TYPES = {"character"}
for _, t in ipairs(require("scripts.knowledge.base_types")) do ATTACKED_TYPES[#ATTACKED_TYPES + 1] = t end
-- A part of anything may be of any type (parts.died), so every death is told but those of the commonest of nature and the
-- enemy, left out by type below (others of theirs, Gleba's walkers, asteroids and wild plants, are told too: one lookup
-- each). What else is done for a death is done for the types above, as before.
local told = {}
for _, t in ipairs(ATTACKED_TYPES) do told[t] = true end
for _, t in ipairs({"car", "spider-vehicle"}) do told[t] = true end
local died_filters = {}
for i, t in ipairs({"unit", "tree", "fish", "simple-entity"}) do
  died_filters[i] = {filter = "type", type = t, invert = true, mode = "and"}
end

-- The team an engineer is on: its body's, or while it is dead the one it died in.
local function team_of(rec)
  local e = rec.entity
  if e and e.valid then return e.force.name end
  return rec.died_force
end

guard.on(defines.events.on_entity_died, function(event)
  local entity = event.entity
  -- (A nest's or worm's death is heard for a clear's count alone: nothing below is for them.)
  if entity.type == "unit-spawner" or entity.type == "turret" then clear_late.fell(entity) return end
  if entity.type == "space-platform-hub" then
    if entity.surface.platform then deaths.ship_lost(entity.surface.platform) end
    return
  end
  parts.died(entity)
  -- (A wall lost is only told: nothing is put back for it.)
  if entity.type == "wall" and defense.real_attack(entity, event) then defense.note_attack(entity, event.cause, true) end
  if not told[entity.type] then return end
  if entity.force.name ~= "enemy" and entity.force.name ~= "neutral" then util.stir(entity) end
  if containers.is_vehicle(entity.type) then
    compat.removed(entity.unit_number)
    spider_aim.leaves(entity)
    memory.vehicle_died(entity) -- (only a destroyed one is replaced: auto/replace.lua)
    return
  end
  if defense.real_attack(entity, event) then autopilot.attacked(entity); guards.lost(entity, event.cause); defense.note_attack(entity, event.cause, true) end
  compat.removed(entity.unit_number) -- (a mod's helpers for it: Obsidiax's heater under our building)
  base_supply.pads_changed(entity)
  turret_filter.died(entity)
  -- A chest the owner gave a role (kit, building items, ...) destroyed: told at once, in one line, with where it stood.
  if containers.is_chest(entity.type) then
    for _, id in ipairs(util.engineer_order()) do
      local rec = storage.engineers[id]
      local role = team_of(rec) == entity.force.name and memory.role_of(rec, entity)
      if role then
        gui.note(rec.id, "A " .. role .. " chest of yours was destroyed at " .. serpent.line(util.pos(entity.position)) .. ": what was in it is gone.")
      end
    end
  end
  if entity.type ~= "character" then return end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity == entity then
      local trip = corpse.trip(rec) -- (a trip to a corpse is read before it ends with the rest)
      local dropped = jobs.lost(rec)
      rec.died_on, rec.died_force = entity.surface.name, entity.force.name
      kept.forget_body(entity.unit_number)
      -- (On a trip: the schedule stop it asked for goes, and `rec.travel` with it: the sweep must not report a second death.)
      ship.died(rec)
      local cause = event.cause and event.cause.valid and event.cause.name or nil
      corpse.died(rec, entity, cause, trip)
      -- A death soon after another is one fight: told once, with a count, by deaths.tick (not a wake per death).
      local joined = deaths.record(rec, entity.position, cause, entity.surface.name)
      -- The job it was on ended with it, unfinished: said as a failure, so nobody takes it for done (a model told its owner "the nests
      -- are cleared" the moment after the engineer died on the way to them).
      if dropped then
        local left
        if dropped.kind == "clear" and dropped.all then
          local alive = 0
          for _, t in ipairs(dropped.all) do if t.valid then alive = alive + 1 end end
          left = alive .. " of " .. #dropped.all .. " nests and worms still stand"
        end
        local _, turrets = jobs.cut_turrets(rec)
        util.emit(rec.id, "job_failed", {job = dropped.describe, reason = "The engineer died" .. (cause and (" (killed by " .. cause .. ")") or "") ..
          " at " .. serpent.line(util.pos(entity.position)) .. " and the job ended with it, unfinished: nothing it was doing is done" ..
          (left and (" (" .. left .. ")") or "") .. ". Do not report it as done." ..
          (dropped.over_why and (" The clear was over before that: " .. dropped.over_why .. ".") or "") ..
          (turrets and (" " .. turrets) or "") ..
          (dropped.task and " Its queued task waits at the front of the queue, which is paused." or
            dropped.queue_paused and " The queue is paused: the tasks in it wait." or "") .. (dropped.freed and (" " .. dropped.freed) or "")})
      end
      if not joined then
        -- (Said by corpse.post_died, which has the corpse: the body is empty by now.)
        rec.dying_told = {position = util.pos(entity.position), surface = entity.surface.name, cause = cause}
      end
    end
  end
end, died_filters)
-- Biters hitting something of ours (the engineer, turrets, walls, buildings): defense.note_attack tells the app (as crew/deaths says) and
-- remembers where. Filtered by the damaged entity's type, so only fights over our things reach the handler.
local damaged_filters = {{filter = "type", type = "wall"}, {filter = "damage-type", type = "impact"}}
for _, t in ipairs(ATTACKED_TYPES) do damaged_filters[#damaged_filters + 1] = {filter = "type", type = t} end
for _, t in ipairs(containers.VEHICLE_TYPES) do damaged_filters[#damaged_filters + 1] = {filter = "type", type = t} end
-- And nests and worms, for who hit them (knowledge/struck): an enemy's, so they leave the handler at its first test.
for _, t in ipairs({"unit-spawner", "turret"}) do damaged_filters[#damaged_filters + 1] = {filter = "type", type = t} end
-- Only a thing of a force one of our engineers belongs to can be a fight over ours (everything below, `defense.note_attack`,
-- `defense.vehicle_hit` and the engineer's own checks, compares with an engineer's force): a tree or rock a car runs over (neutral), a nest
-- or a biter under fire (enemy), another force's building leave here with one pass over the engineers.
local function engineer_force(force)
  for _, id in ipairs(util.engineer_order()) do
    if team_of(storage.engineers[id]) == force.name then return true end
  end
  return false
end
guard.on(defines.events.on_entity_damaged, function(event)
  local entity = event.entity
  if not (entity and entity.valid) then return end
  if not engineer_force(entity.force) then struck.note(entity, event.cause) return end
  -- (A turret of ours of the worms' type is heard only as before, by the filter of impacts.)
  local kind = entity.type
  if (kind == "unit-spawner" or kind == "turret") and not told[kind] and not (event.damage_type and event.damage_type.name == "impact") then return end
  -- A vehicle the engineer drives hit one of its own things: remembered for repair (defense.lua).
  if event.damage_type and event.damage_type.name == "impact" then defense.vehicle_hit(entity, event) end
  -- Hostile: any force that is an enemy of the damaged thing's (the biters, a mod's natives), not just the one named `enemy`.
  if defense.real_attack(entity, event) then
    if entity.type == "character" then
      -- A corpse of its own within reach is taken before anything else (the evade reaction replaces the job that was walking to it).
      for _, id in ipairs(util.engineer_order()) do
        local rec = storage.engineers[id]
        if rec.entity == entity then
          jobs.grab_under_fire(rec)
          if own_trips.go(rec, defense.bare) then gui.tell(rec, {"ai-engineer-chat.kit-once"})
          elseif defense.stays_bare(rec) then gui.tell(rec, {"ai-engineer-chat.kit-held"}) end
        end
      end
      defense.engineer_hit(entity, event)
    elseif containers.is_vehicle(entity.type) then defense.ride_hit(entity, event) guards.damaged(entity)
    else defense.note_attack(entity, event.cause) guards.damaged(entity) end
  elseif entity.type == "character" then
    if storm.stormy(entity.surface) then
      local source = (event.source and event.source.valid and event.source) or (event.cause and event.cause.valid and event.cause) or nil
      if (source and source.type == "lightning") or (not source and event.damage_type and event.damage_type.name == "electric") then storm.struck(entity) end
    end
    defense.burnt(entity, event)
  end
end, damaged_filters)
guard.on(defines.events.on_post_entity_died, function(event)
  if event.prototype.type == "character" then corpse.post_died(event) else parts.post_died(event) end
end, died_filters)
-- A group of the enemy's gathers at its nests and sets out: where its raid comes from.
guard.on(defines.events.on_unit_group_finished_gathering, function(event) guards.gathered(event.group) end)
guard.on(defines.events.on_biter_base_built, function(event) enemies.settled(event.entity.surface, event.entity.position, event.entity) end)
