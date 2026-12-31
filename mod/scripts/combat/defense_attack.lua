-- Defense attack events: what counts as a real attack, note_attack (the base_attacked event) and a building a vehicle of ours ran into.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local gunproto = require("scripts.core.gun_proto")
local containers = require("scripts.core.containers")
local jobs = require("scripts.job.jobs")
local arms = require("scripts.knowledge.arms")
local M = require("scripts.combat.defense_shared")
local defense_expect = require("scripts.combat.defense_expect")
local defense_ammo = require("scripts.combat.defense_ammo")
local deaths = require("scripts.crew.deaths")
local places = require("scripts.knowledge.guard_places")
local owned = defense_ammo.owned

local function nearest_enemy(e, position, distance)
  return enemies.nearest(e.surface, e.force, position, distance or 400)
end
-- A clear or a drive is not started away from an attack on something of ours (the base, its guns, a turret: the last hit within ATTACK_RECENT
-- ticks), in one sentence saying what is attacking and where; nil when nothing is, or when the trip leads to the attack itself (to the nest
-- the owner points at near it, to the attackers) - clearing the attackers is always allowed. `args.force` is tools.lua's to read.
local ATTACK_RECENT, TRIP_NEAR = 600, 80
function M.attack_refusal(rec, args, tool)
  local e = rec.entity
  local last = rec.defense and rec.defense.last
  if not (e and e.valid and last and game.tick - last.tick < ATTACK_RECENT and (last.attackers or 0) > 0) then return nil end
  local dest
  if type(args.x) == "number" and type(args.y) == "number" then dest = {x = args.x, y = args.y}
  elseif tool == "clear" then
    -- (No point named: the nearest nest or worm within the radius.)
    local base = geometry.nearest(enemies.enemy_bases(e.surface, e.position, math.min(args.radius or 200, 500), e.force, true), e.position)
    dest = base and base.position
  end
  if not dest then return nil end
  if util.distance(dest, last.position) <= TRIP_NEAR then return nil end
  for _, u in ipairs(enemies.near(e.surface, e.force, last.position, 60, enemies.ROAMING_TYPES)) do
    if util.distance(dest, u.position) <= TRIP_NEAR then return nil end
  end
  return string.format("your base is under attack: %d enemies hit a %s at %s %d s ago, and %s leads %d tiles away from it", last.attackers, tostring(last.what),
    serpent.line({x = math.floor(last.position.x), y = math.floor(last.position.y)}), math.floor((game.tick - last.tick) / 60), tool,
    math.floor(util.distance(dest, last.position)))
end
local HOME_NEAR = 250 -- an attack this near home turns the kit on
-- How many enemy units are around an attacked place, counted again at most every COUNT_EVERY ticks per COUNT_CELL-tile square (every
-- hit of a base attack comes here), one count for all engineers.
local COUNT_EVERY, COUNT_CELL, COUNT_KEPT = 30, 32, 32
local function attackers_at(entity)
  local p = entity.position
  local key = entity.surface.index .. ":" .. entity.force.index .. ":" .. math.floor(p.x / COUNT_CELL) .. ":" .. math.floor(p.y / COUNT_CELL)
  local seen = storage.attack_counts or {n = 0, at = {}}
  storage.attack_counts = seen
  local c = seen.at[key]
  if c and game.tick - c.tick < COUNT_EVERY then return c.count end
  if not c then
    if seen.n >= COUNT_KEPT then seen.n, seen.at = 0, {} end
    seen.n = seen.n + 1
  end
  c = {tick = game.tick, count = #enemies.near(entity.surface, entity.force, p, 40, enemies.ROAMING_TYPES)}
  seen.at[key] = c
  return c.count
end
-- A bite the clear's own fight draws: near what it is taking on, or near whoever fights it (not the engineer who sent spidertrons
-- and stays behind). One elsewhere is an attack like any.
local CLEAR_NEAR = 80
local function clears_own(rec, at)
  local job = rec.job
  if not (job and job.kind == "clear") then return false end
  if not job.fleet and util.distance(at, rec.entity.position) < CLEAR_NEAR then return true end
  if job.hunt_from and util.distance(at, job.hunt_from) < CLEAR_NEAR then return true end
  for _, t in ipairs(job.group or job.groups[1] or {}) do
    if t.valid and util.distance(at, t.position) < CLEAR_NEAR then return true end
  end
  return false
end
-- Biters hit something of the force's: remembered (where the engineer defends next) and told to the app (crew/deaths says when).
function M.note_attack(entity, cause, destroyed)
  if not (entity and entity.valid and entity.force) then return end
  if M.sally then M.sally.on_bite(entity) end
  local attackers
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity and rec.entity.valid and rec.entity
    -- (While it is dead, the team and the surface it died with: what is bitten meanwhile counts all the same.)
    if (e and e.force.name or rec.died_force) == entity.force.name and (e and e.surface.name or rec.died_on) == entity.surface.name
      and not clears_own(rec, entity.position)
      and util.distance(entity.position, rec.auto and rec.auto.home or e and e.position or entity.force.get_spawn_position(entity.surface)) < HOME_NEAR then
      local d = rec.defense or {}
      rec.defense = d
      M.kit_comes_on(d)
      attackers = attackers_at(entity)
      d.last = {position = util.pos(entity.position), tick = game.tick, what = entity.name, attackers = attackers}
      -- The worst attack, remembered by its count and kinds (what a fortification is sized by, half an hour on: defense_expect).
      local worst = d.worst
      if d.last.attackers > 0 and (not worst or d.last.attackers > worst.attackers or game.tick - worst.tick > defense_expect.RECALL_TICKS) then
        d.worst = {attackers = d.last.attackers, tick = game.tick, kinds = defense_expect.kinds_near(entity.surface, entity.force, entity.position, 40)}
      end
      -- (Walls are there to be bitten through: one lost is counted, and isn't a fight going badly.)
      local lost = destroyed and entity.type ~= "character" and entity.name or nil
      if e and deaths.says(rec, "base", lost and entity.type ~= "wall", lost) then
        local turrets = owned(rec, arms.DEFENDER_SET)
        local loaded = 0
        for _, t in ipairs(turrets) do if arms.can_fire(t) then loaded = loaded + 1 end end
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "base_attacked", {position = util.pos(entity.position), what = entity.name, destroyed = lost and true,
          attackers = d.last.attackers,
          turrets = #turrets, turrets_loaded = loaded, armed = guns and not guns.is_empty() or false,
          note = M.hunt_note(rec, entity) or "Call fortify (urgent true, x, y) to arm and put loaded turrets there, or without urgent for a bigger ring."})
      end
    end
  end
  -- (Not what a clear's own fight draws: no engineer noted it then.)
  if attackers then places.bitten(entity, cause, attackers) end
end

---------------------------------------------------------------------------
-- Whether damage to (or the death of) `entity` is a real attack: an enemy force's own attacker did it (`event.cause`, read by what it is: a
-- prototype with an attack, a spawner, a driven vehicle or a character - never by name), or, with no cause, an enemy military entity is near
-- enough to have done it. A script's explosion or projectile made with an enemy force and no attacker (a mod's crash-ship at the start) isn't.
local ATTACK_NEAR = 40

-- This runs for every hit in a base attack: the types that always count first, then whether the cause's prototype shoots, read once
-- per name (from prototypes alone, so the same on every peer).
local ATTACKER_TYPES = {character = true, car = true, ["spider-vehicle"] = true}
for _, t in ipairs(enemies.HOSTILE_TYPES) do ATTACKER_TYPES[t] = true end
local function attack_params_of(cause) return gunproto.attack(cause.prototype) end
local shoots = {}
function M.real_attack(entity, event)
  if not (entity and entity.valid and entity.force) then return false end
  local cause = event.cause
  if cause and cause.valid then
    local force = cause.force
    if not force then return false end
    local t = cause.type
    -- A unit, worm or spawner of any force that hits something of ours is hostile from then on (`enemies.note_aggressor`), even
    -- where the rest of the tools had it at cease-fire.
    if enemies.is_roaming(t) or t == "turret" or t == "unit-spawner" then enemies.note_aggressor(entity.force, force) end
    if not enemies.hostile_force(entity.force, force) then return false end
    if ATTACKER_TYPES[t] then return true end
    local name = cause.name
    if shoots[name] == nil then
      local ok, ap = pcall(attack_params_of, cause)
      shoots[name] = ok and ap ~= nil
    end
    return shoots[name]
  end
  local attacker = event.force
  if not (attacker and enemies.hostile_force(entity.force, attacker)) then return false end
  return enemies.nearest(entity.surface, entity.force, entity.position, ATTACK_NEAR) ~= nil
end

---------------------------------------------------------------------------
-- Collisions of its vehicle with its own buildings
-- An impact hurt something of ours: when a vehicle the engineer drives did it, the building is remembered for repair.
function M.vehicle_hit(entity, event)
  local cause = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
  if not (cause and containers.is_vehicle(cause.type)) or cause == entity then return end
  local driver = cause.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local sent = rec.job and rec.job.remote and rec.job.vehicle == cause -- (a vehicle it sent by remote has no driver)
    if rec.entity and rec.entity.valid and (driver == rec.entity or sent) and entity.force == rec.entity.force and entity.unit_number then
      places.damaged(entity)
      if event.final_health <= 0 then jobs.note_broke(rec, entity) end
    end
  end
end

return {nearest_enemy = nearest_enemy}
