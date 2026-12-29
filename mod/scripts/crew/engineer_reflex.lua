-- Its own defence: aiming at the biter that matters most (on foot with no gun picked: the nearest), a vehicle's gun reach (hooks set by defense/kit/capsule are read through the facade).
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local M = {}
local F -- (the engineer facade: its hooks shoot_guard, wear_best, select_gun, use_capsules are read through it when called)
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

-- THE engine of the gun in hand and the trigger (docs/decisions.md): they are written here and nowhere else. Callers say what they
-- want; who gets them is decided here, in this order:
--   1. A job that may not be cut (M.lock: the atomic rocket waiting to leave) is the only one heard, and the kit's filling keeps off.
--   2. Else a job's ask stands; `may_cut` lets saving itself come first: an enemy that close gets the other loaded gun when that
--      one kills it well, or the job's own gun when the engineer is badly hurt.
--   3. Else its own defence (`want.defence`), which never goes over a job's ask of the same tick.
-- `want`: slot (the gun to have in hand, of `vehicle` or the engineer), at (where to fire) or hold (don't), guard (the ammo to ask
-- the own-buildings guard about before firing), may_cut (tiles), defence. What isn't said stays as it is.
local BADLY_HURT = 0.5 -- of its health: below this the rounds a siege counts on may be used to save it
-- The ammo a siege under way or ahead counts on (`plan.mags` of `plan.ammo`), while no more than that is held: not the reflex's to
-- use, unless its life hangs on it. Nil when none is held back.
function M.reserved(rec)
  local e, job = rec.entity, rec.job
  job = job and (job.keeps ~= nil and job or job.aside) -- (the clear, or the clear the escape has set aside)
  local keeps = job and job.keeps
  if not (keeps and e.health >= e.max_health * BADLY_HURT) then return nil end
  -- (The count takes in what is in the gun.)
  if e.get_item_count(keeps.ammo) <= keeps.mags then return keeps.ammo end
end
local KILL_SECONDS = 3 -- another gun that kills an enemy close by within this takes it
function M.lock(job) job.hold_gun = true end
function M.unlock(job) job.hold_gun = nil end
function M.locked(job) return job ~= nil and job.hold_gun == true end

local function guarded(rec, ammo, at) return F.shoot_guard ~= nil and not F.shoot_guard(rec, ammo, at) end
-- The slot of a loaded gun other than `slot` that does (no blast, nothing of ours in its way).
local function other_gun(rec, slot, foe)
  local e = rec.entity
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local resist = threat.resistances(foe.prototype)
  for i = 1, #guns do
    local a = ammo[i]
    if i ~= slot and guns[i].valid_for_read and a.valid_for_read and threat.blast(a.name) == 0 then
      local stats = threat.shot_stats(e.force, gunproto.attack(guns[i].prototype), a.name)
      if foe.health <= threat.per_shot(threat.ammo(a.name), resist, stats.mult) * stats.rate * KILL_SECONDS
          and util.distance(e.position, foe.position) >= (stats.dead or 0) and not guarded(rec, a.name, foe.position) then return i end
    end
  end
end
-- The enemy on the move nearest within `radius`, looked for every few ticks.
local function close_by(rec, radius)
  local e, c = rec.entity, rec.close_by
  if not c or game.tick - c.tick >= 5 then
    local near = {}
    for _, u in ipairs(enemies.near(e.surface, e.force, e.position, radius)) do
      if enemies.moves(u.type) and F.may_shoot(rec, u) then near[#near + 1] = u end
    end
    c = {tick = game.tick, unit = geometry.nearest(near, e.position)}
    rec.close_by = c
  end
  return c.unit and c.unit.valid and c.unit or nil
end
-- A job running for turrets of its own (`turrets`: where they are, nil when it runs anywhere else) says whether it may fire
-- (`job.fires`): a gun that slows the walk is held until it stands there. Firing as it ran, they close round it and it never gets
-- there. Toward home or open ground they catch it anyway, and a gun that doesn't slow it shoots on.
function M.running(rec, job, turrets)
  local e = rec.entity
  local i = turrets and e.selected_gun_index
  local gun = i and e.get_inventory(defines.inventory.character_guns)[i]
  local held = gun and gun.valid_for_read and (gunproto.attack(gun.prototype).movement_slow_down_factor or 0) > 0
  job.fires = nil
  if held then job.fires = false end
end
function M.aim(rec, want)
  local e = rec.entity
  if want.defence then
    if M.locked(rec.job) or rec.asked == game.tick then return end
  else rec.asked = game.tick end
  local slot, at, hold = want.slot, want.at, want.hold
  local foe = want.may_cut and close_by(rec, want.may_cut)
  if foe then
    local other = other_gun(rec, slot, foe)
    if other then slot, at = other, foe.position
    elseif e.health < e.max_health * BADLY_HURT then at = foe.position end
  end
  if at and want.guard and guarded(rec, want.guard, at) then hold = true end
  if rec.job and rec.job.fires == false then hold = true end
  local shooter = want.vehicle or e
  if slot and shooter.selected_gun_index ~= slot then shooter.selected_gun_index = slot end
  -- (`rec.shooting`: the trigger is pulled, whoever asked. A job cut short doesn't let go of it: `defend` does, with nothing to shoot at.)
  if hold then
    e.shooting_state = {state = defines.shooting.not_shooting}
    rec.shooting = nil
  elseif at then
    e.shooting_state = {state = defines.shooting.shooting_enemies, position = at}
    rec.shooting = true
  end
end

-- What its gun would fire at on foot, as `defend` pulls the trigger: the capsules are thrown and the gun picked first.
-- {target = the entity, or nil}. Nothing for a gun a job holds, nor from a vehicle's seat (`defend`'s own).
function M.sight(rec)
  local e = rec.entity
  if M.locked(rec.job) or (e.vehicle and e.vehicle.valid) then return {} end
  -- (capsule.lua: grenades, poison, slowdown and combat robots thrown at what is near.)
  if F.use_capsules then F.use_capsules(rec) end
  -- (crew/shot picks which of the three guns is in hand for the nearest enemy.)
  F.select_gun(rec)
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
    local near = {}
    for _, u in ipairs(enemies.near(e.surface, e.force, e.position, range, types)) do
      if F.may_shoot(rec, u) then near[#near + 1] = u end
    end
    target = geometry.nearest(near, e.position)
    -- The priority target (crew/shot) when the gun in hand is the one picked for it and reaches it.
    local eng = rec.engage
    if eng and eng.slot == index and eng.target and eng.target.valid and game.tick - (eng.seen or eng.tick) < 60
        and util.distance(e.position, eng.target.position) <= range then
      target = eng.target
    end
    -- (Area weapons stay quiet with its own buildings in their blast: set by defense.lua.)
    if target and F.shoot_guard and not F.shoot_guard(rec, ammo.name, target.position) then target = nil end
    -- (Rounds a siege counts on are its own: `reserved`.)
    if target and M.reserved(rec) == ammo.name then target = nil end
  end
  return {target = target}
end

-- `seen`: what `sight` answered this tick, when somebody looked in between.
function M.defend(rec, seen)
  local e = rec.entity
  F.forget_gone(rec)
  -- A job that holds the gun in hand and the trigger (the atomic rocket waiting to leave the launcher) is not switched away from.
  if M.locked(rec.job) then return end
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
      M.aim(rec, {at = target.position, defence = true})
    elseif rec.shooting then
      M.aim(rec, {hold = true, defence = true})
    end
    return
  end
  local target = (seen or M.sight(rec)).target
  if target then
    M.aim(rec, {at = target.position, defence = true})
    rec.aim = {x = target.position.x, y = target.position.y}
  elseif rec.shooting then
    M.aim(rec, {hold = true, defence = true})
    rec.aim = nil
  end
end

return M
