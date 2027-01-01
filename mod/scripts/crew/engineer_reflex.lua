-- Its own defence: aiming at the biter that matters most (on foot with no gun picked: the nearest), a vehicle's gun reach (hooks set by defense/kit/capsule are read through the facade).
local containers = require("scripts.core.containers")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.knowledge.arms")
local arms_line = require("scripts.knowledge.arms_line")
local struck = require("scripts.knowledge.struck")
local BADLY_HURT = require("scripts.crew.shot").BADLY_HURT
local M = {}
local F -- (the engineer facade: its hooks shoot_guard, wear_best, choose, use_capsules are read through it when called)
function M.init(facade) F = facade end

-- A look comes every 15 ticks and the trigger stays held between, at the same point, while somebody of ours walks several tiles. So
-- with pellets going and somebody of ours that moves within their reach, the same question is asked again every tick (jobs.tick).
function M.hold_line(rec)
  local e = rec.entity
  if not (e and e.valid) or e.shooting_state.state == defines.shooting.not_shooting then return end
  local v = e.vehicle
  local slot = (v or e).selected_gun_index
  local inv = v and containers.ammo_of(v) or not v and e.get_inventory(defines.inventory.character_ammo)
  local ammo = slot and inv and inv[slot]
  if not (ammo and ammo.valid_for_read and threat.ammo(ammo.name).line) then return end
  local reach = v and M.vehicle_range(v) or select(2, arms.launcher(e.get_inventory(defines.inventory.character_guns), ammo.name))
  if arms_line.ours_about(e, (reach or 40) + 4) and not F.shoot_guard(rec, ammo.name, e.shooting_state.position) then
    e.shooting_state = {state = defines.shooting.not_shooting}
    rec.shooting, rec.refused = nil, game.tick
  end
end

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
function M.lock(job) job.hold_gun = true end
function M.unlock(job) job.hold_gun = nil end
function M.locked(job) return job ~= nil and job.hold_gun == true end

-- A job running for turrets of its own (`turrets`: where they are, nil when it runs anywhere else) says so as it runs: a gun that
-- slows the walk is held (`job.held_till`) until it stands there. Firing as it ran, they close round it and it never gets there.
-- Toward home or open ground they catch it anyway, and a gun that doesn't slow it shoots on. Said no more (the walk over or given
-- up, the clear on to its next stage, a follow that goes on), the hold lapses: nobody has to remember to take it back.
local HELD = 60
function M.running(rec, job, turrets)
  local e = rec.entity
  local i = turrets and e.selected_gun_index
  local gun = i and e.get_inventory(defines.inventory.character_guns)[i]
  local held = gun and gun.valid_for_read and (gunproto.attack(gun.prototype).movement_slow_down_factor or 0) > 0
  job.held_till = held and game.tick + HELD or nil
end
function M.aim(rec, want)
  local e = rec.entity
  if want.defence then
    if M.locked(rec.job) or rec.asked == game.tick then return end
  else rec.asked = game.tick end
  local slot, at, hold = want.slot, want.at, want.hold
  -- (An enemy that close: which gun, and whether it is turned on it, crew/shot says.)
  if want.may_cut then
    local cut = F.choose(rec, "cut_in", {range = want.may_cut, slot = slot, held = rec.close_by})
    rec.close_by = cut.held
    if cut.target then slot, at = cut.slot, cut.target.position end
  end
  if at and want.guard and F.guarded(rec, want.guard, at) then rec.refused = game.tick end
  -- (A blast refused this tick stays refused: whoever says no last wins.)
  if rec.refused == game.tick then hold = true end
  if rec.job and (rec.job.held_till or 0) > game.tick then hold = true end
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
  -- (Which gun is in hand and what it fires at are one choice, crew/shot's.)
  local job = rec.job
  local purpose, ask = job and job.kind == "evade" and "escape" or "defence", nil
  -- (Following somebody who attacks a nest or a worm: it helps them, in an escape too while they are badly hurt.)
  local beside = job and struck.helping(rec)
  local hurt = beside and beside.with.health < beside.with.max_health * BADLY_HURT
  if beside and job.kind == "follow" then
    purpose, ask = "helping", {group = beside.group, with = beside.with.position, from = e.position, hurt = hurt}
  elseif hurt and purpose == "escape" then
    ask = {with = beside.with.position}
  end
  local got = F.choose(rec, purpose, ask)
  if got.few then job.few = got.few end -- (following tells of it: job/kind_walk)
  return {target = got.target}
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
      local seat = F.choose(rec, "seat", {from = v.position, range = range, held = rec.aimed})
      target, rec.aimed = seat.target, seat.held
      if target and F.shoot_guard and not F.shoot_guard(rec, ammo_name, target.position) then target, rec.refused = nil, game.tick end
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
