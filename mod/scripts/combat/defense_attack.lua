-- Defense attack events: note_attack (the base_attacked event) and what counts as a real attack.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local M = require("scripts.combat.defense_shared")
local defense_expect = require("scripts.combat.defense_expect")
local defense_ammo = require("scripts.combat.defense_ammo")
local ATTACK_TOLD = defense_ammo.ATTACK_TOLD
local TURRET_TYPES = defense_ammo.TURRET_TYPES
local ammo_count = defense_ammo.ammo_count
local owned = defense_ammo.owned

local function nearest_enemy(e, position, distance)
  return e.surface.find_nearest_enemy{position = position, max_distance = distance or 400, force = e.force}
end
-- What is attacking the base or its guns now, in one sentence, or nil. A clear or a far trip is not started into it (tools.lua asks):
-- the last attack on something of ours within the last 10 s, or enemy units close to the engineer.
local ATTACK_RECENT, ATTACK_UNITS = 600, 60
function M.attack_now(rec)
  local e = rec.entity
  if not (e and e.valid) then return nil end
  local last = rec.defense and rec.defense.last
  if last and game.tick - last.tick < ATTACK_RECENT and (last.attackers or 0) > 0 then
    return string.format("your base is under attack: %d enemies at %s (they hit a %s %d s ago)", last.attackers,
      serpent.line({x = math.floor(last.position.x), y = math.floor(last.position.y)}), tostring(last.what), math.floor((game.tick - last.tick) / 60))
  end
  local near = e.surface.find_enemy_units(e.position, ATTACK_UNITS, e.force)
  if #near > 0 then
    local first = near[1]
    return string.format("%d enemy units are within %d tiles of me (the nearest, a %s, at %s)", #near, ATTACK_UNITS, first.name,
      serpent.line({x = math.floor(first.position.x), y = math.floor(first.position.y)}))
  end
end
-- Biters hit something of the force's: remembered (where the engineer defends next) and told to the app, at most every 30 s.
function M.note_attack(entity)
  if not (entity and entity.valid and entity.force) then return end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.force == entity.force and e.surface == entity.surface and not (rec.job and rec.job.kind == "clear")
      and util.distance(entity.position, locate.home(rec)) < 250 then
      local d = rec.defense or {}
      rec.defense = d
      if d.kit_on == nil then d.kit_on = true end
      d.last = {position = util.pos(entity.position), tick = game.tick, what = entity.name,
        attackers = #entity.surface.find_enemy_units(entity.position, 40, entity.force)}
      -- The worst attack, remembered by its count and kinds (what a fortification is sized by, half an hour on: defense_expect).
      local worst = d.worst
      if d.last.attackers > 0 and (not worst or d.last.attackers > worst.attackers or game.tick - worst.tick > defense_expect.RECALL_TICKS) then
        d.worst = {attackers = d.last.attackers, tick = game.tick, kinds = defense_expect.kinds_near(entity.surface, entity.force, entity.position, 40)}
      end
      if game.tick - (d.told or -ATTACK_TOLD) >= ATTACK_TOLD then
        d.told = game.tick
        local turrets = owned(rec, TURRET_TYPES)
        local loaded = 0
        for _, t in ipairs(turrets) do if ammo_count(t) > 0 then loaded = loaded + 1 end end
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "base_attacked", {position = util.pos(entity.position), what = entity.name,
          attackers = d.last.attackers,
          turrets = #turrets, turrets_loaded = loaded, armed = guns and not guns.is_empty() or false,
          note = "Call fortify (urgent true, x, y) to arm and put loaded turrets there, or without urgent for a bigger ring."})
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
