-- Defense attack events: note_attack (the base_attacked event) and what counts as a real attack.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local route = require("scripts.combat.vehicle_route")
local locate = require("scripts.core.where")
local enemies = require("scripts.core.enemies")
local arms = require("scripts.combat.arms")
local M = require("scripts.combat.defense_shared")
local defense_expect = require("scripts.combat.defense_expect")
local defense_ammo = require("scripts.combat.defense_ammo")
local ATTACK_TOLD = defense_ammo.ATTACK_TOLD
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
    local best
    for _, b in ipairs(enemies.enemy_bases(e.surface, e.position, math.min(args.radius or 200, 500), e.force, true)) do
      local d = util.distance(e.position, b.position)
      if not best or d < best then best, dest = d, b.position end
    end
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
-- Something of ours hit in an attack (a turret, a wall, a vehicle parked by the base) is remembered for the repair job, which runs when the
-- engineer is idle with repair packs at hand (defense_vehicle's `repair`, the one that mends what a vehicle ran into too). Once, by the
-- engineer whose home is nearest (within HOME_NEAR); a vehicle someone drives is its driver's to look after.
local REPAIRS_MAX, HOME_NEAR = 80, 250
function M.mark_damaged(entity)
  local unit = entity.unit_number
  if not unit then return end
  -- (Already marked: nothing to do, and nothing of the game's asked first.)
  local order = util.engineer_order()
  for _, id in ipairs(order) do
    local d = storage.engineers[id].defense
    if d and d.repairs and d.repairs[unit] then return end
  end
  if (entity.type == "car" or entity.type == "spider-vehicle") and route.occupant(entity) then return end
  local nearest, nearest_d = nil, HOME_NEAR
  for _, id in ipairs(order) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.force == entity.force and e.surface == entity.surface then
      local away = util.distance(entity.position, locate.home(rec))
      if away < nearest_d then nearest, nearest_d = rec, away end
    end
  end
  if not nearest then return end
  local d = nearest.defense or {}
  nearest.defense = d
  if (d.repairs_n or 0) >= REPAIRS_MAX then return end
  d.repairs = d.repairs or {}
  d.repairs[unit] = entity
  d.repairs_n = (d.repairs_n or 0) + 1
end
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
-- Biters hit something of the force's: remembered (where the engineer defends next) and told to the app, at most every 30 s.
function M.note_attack(entity)
  if not (entity and entity.valid and entity.force) then return end
  if M.sally then M.sally.on_bite(entity) end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.force == entity.force and e.surface == entity.surface and not clears_own(rec, entity.position)
      and util.distance(entity.position, locate.home(rec)) < HOME_NEAR then
      local d = rec.defense or {}
      rec.defense = d
      if d.kit_on == nil then d.kit_on = true end
      d.last = {position = util.pos(entity.position), tick = game.tick, what = entity.name,
        attackers = attackers_at(entity)}
      -- The worst attack, remembered by its count and kinds (what a fortification is sized by, half an hour on: defense_expect).
      local worst = d.worst
      if d.last.attackers > 0 and (not worst or d.last.attackers > worst.attackers or game.tick - worst.tick > defense_expect.RECALL_TICKS) then
        d.worst = {attackers = d.last.attackers, tick = game.tick, kinds = defense_expect.kinds_near(entity.surface, entity.force, entity.position, 40)}
      end
      if game.tick - (d.told or -ATTACK_TOLD) >= ATTACK_TOLD then
        d.told = game.tick
        local turrets = owned(rec, arms.DEFENDER_SET)
        local loaded = 0
        for _, t in ipairs(turrets) do if arms.can_fire(t) then loaded = loaded + 1 end end
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "base_attacked", {position = util.pos(entity.position), what = entity.name,
          attackers = d.last.attackers,
          turrets = #turrets, turrets_loaded = loaded, armed = guns and not guns.is_empty() or false,
          note = M.hunt_note(rec, entity) or "Call fortify (urgent true, x, y) to arm and put loaded turrets there, or without urgent for a bigger ring."})
      end
    end
  end
end

---------------------------------------------------------------------------
-- The engineer itself under attack: told to the app, the job set aside, fight or retreat, then the job goes on
-- Whether damage to (or the death of) `entity` is a real attack: an enemy force's own attacker did it (`event.cause`, read by what it is: a
-- prototype with an attack, a spawner, a driven vehicle or a character - never by name), or, with no cause, an enemy military entity is near
-- enough to have done it. A script's explosion or projectile made with an enemy force and no attacker (a mod's crash-ship at the start) isn't.
local ATTACK_NEAR = 40

return {ATTACK_NEAR = ATTACK_NEAR, nearest_enemy = nearest_enemy}
