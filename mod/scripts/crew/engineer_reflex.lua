-- Its own defence: aiming at the biter that matters most (on foot with no gun picked: the nearest), a vehicle's gun reach (hooks set by defense/kit/capsule are read through the facade).
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local M = {}
local F -- (the engineer facade: its hooks shoot_guard, wear_best, select_gun, holds_back, use_capsules are read through it when called)
function M.init(facade) F = facade end

-- A character without a player never shoots by itself: aim at the nearest biter within gun range.
-- Nests and worms are left alone (shooting them with a pistol only starts a fight it can't win).
-- The farthest reach of a vehicle's guns that have ammo (0 when none): its indexed guns against the ammo slot of the same index.
function M.vehicle_range(v)
  local inv = containers.ammo_of(v)
  local guns = gunproto.guns(v.prototype)
  if not (inv and guns) then return 0, nil end
  local best, ammo_name = 0, nil
  for i = 1, #inv do
    local gun, slot = guns[i], inv[i]
    if gun and slot.valid_for_read then
      local range = arms.range_with(gunproto.attack(gun), slot.name)
      if range > best then best, ammo_name = range, slot.name end
    end
  end
  return best, ammo_name
end

function M.defend(rec)
  local e = rec.entity
  -- A job that holds the gun in hand and the trigger (the atomic rocket waiting to leave the launcher) is not switched away from.
  if rec.job and rec.job.hold_gun then return end
  -- Driving a vehicle with ammo in its guns: the driver's shooting state fires them (tested for a tank; a spidertron also
  -- targets by itself). Nothing for it to do with the character's own guns.
  local v = e.vehicle
  if v and v.valid then
    local range, ammo_name = M.vehicle_range(v)
    local target
    if range > 0 then
      local held = rec.aimed
      target = threat.priority(enemies.near(e.surface, e.force, v.position, range, enemies.ROAMING_TYPES), v.position, threat.worn(e), held, range)
      if target and not (held and held.target == target) then rec.aimed = {target = target, tick = game.tick} end
      if target and F.shoot_guard and not F.shoot_guard(rec, ammo_name, target.position) then target = nil end
    end
    if target then
      e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
      rec.shooting = true
    elseif rec.shooting then
      e.shooting_state = {state = defines.shooting.not_shooting}
      rec.shooting = nil
    end
    return
  end
  -- (capsule.lua: grenades, poison, slowdown and combat robots thrown at what is near.)
  if F.use_capsules then F.use_capsules(rec) end
  -- (kit.lua picks which of the three guns is in hand for the nearest enemy.)
  if F.select_gun then F.select_gun(rec) end
  local index = e.selected_gun_index
  local gun = index and e.get_inventory(defines.inventory.character_guns)[index]
  local ammo = index and e.get_inventory(defines.inventory.character_ammo)[index]
  local target
  if gun and gun.valid_for_read and ammo and ammo.valid_for_read then
    local range = arms.range_with(gunproto.attack(gun.prototype), ammo.name)
    -- Anything mobile of a force that is an enemy of ours (the biters' force, a mod's natives): by type, not by force name.
    -- (Worms too while it is being attacked: nests and worms are left alone otherwise.)
    local types = {table.unpack(enemies.ROAMING_TYPES)}
    if rec.job and rec.job.kind == "evade" then
      types[#types + 1] = "turret"
      for _, t in ipairs(enemies.ARMED_TYPES) do types[#types + 1] = t end
    end
    target = geometry.nearest(enemies.near(e.surface, e.force, e.position, range, types), e.position)
    -- The priority target (kit.engage) when the gun in hand is the one picked for it and reaches it.
    local eng = rec.engage
    if eng and eng.slot == index and eng.target and eng.target.valid and game.tick - (eng.seen or eng.tick) < 60
        and util.distance(e.position, eng.target.position) <= range then
      target = eng.target
    end
    -- (Area weapons stay quiet with its own buildings in their blast: set by defense.lua.)
    if target and F.shoot_guard and not F.shoot_guard(rec, ammo.name, target.position) then target = nil end
    -- (Rounds a siege counts on are its own: kit_roles.)
    if target and F.holds_back and F.holds_back(rec, ammo.name) then target = nil end
  end
  if target then
    e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
    rec.shooting, rec.aim = true, {x = target.position.x, y = target.position.y}
    -- (defense_reaction.lua: it keeps its distance from the first shot on, not only after the first hit.)
    if F.engaged then F.engaged(rec, target) end
  elseif rec.shooting then
    e.shooting_state = {state = defines.shooting.not_shooting}
    rec.shooting, rec.aim = nil, nil
  end
end

return M
