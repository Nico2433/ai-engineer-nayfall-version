-- What it fires: the engineer's own gun holds fire when its shot would reach own things (`engineer.shoot_guard`).
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local BLAST_MARGIN = arms.BLAST_MARGIN
local own_near = arms.own_near
local M = {}

-- Whether the body may fire at `entity` by itself: another force's player only once that very one has struck this engineer
-- (`rec.struck_by`: the character, by its unit number), at war with them or not. Everything else is for the hostility rule.
function M.may_shoot(rec, entity)
  return entity.type ~= "character" or (rec.struck_by or {})[entity.unit_number] ~= nil
end
local function mark(rec, who)
  if who and who.object_name == "LuaPlayer" then who = who.character end
  if who and who.valid and who.type == "character" and who.force ~= rec.entity.force then
    rec.struck_by = rec.struck_by or {}
    rec.struck_by[who.unit_number] = who
  end
end
-- A hit on the engineer's body, or on the vehicle it sits in: whoever fired is marked, those inside for a vehicle's gun. (Like a
-- force's mark as an aggressor it doesn't wear off.)
function M.struck(rec, cause)
  if not (cause and cause.valid) then return end
  if cause.type == "car" or cause.type == "spider-vehicle" then
    mark(rec, cause.get_driver())
    mark(rec, cause.get_passenger())
  else mark(rec, cause) end
end
-- A mark goes with its character: dead, or no longer in the world.
function M.forget_gone(rec)
  for n, who in pairs(rec.struck_by or {}) do
    if not who.valid then rec.struck_by[n] = nil end
  end
end
local NEST_SIZE = 8 -- a gun's range is measured to what it hits, not to its middle

-- The engineer's own gun holds fire when its ammo's blast would reach something of ours around the target.
-- Whether a shot whose effect is `info` (threat.ammo / threat.capsule's info) landing at `position` could reach what stands at `from`
-- (the shooter, or the vehicle it sits in): `info.own` is the widest area that can hit the shooter's own force, characters included.
local function reaches_from(from, info, position)
  return (info.own or 0) > 0 and util.distance(from, position) <= info.own + BLAST_MARGIN
end
M.reaches_from = reaches_from
function M.clear_to_fire(rec, ammo_name, position)
  local e = rec.entity
  local info = threat.ammo(ammo_name)
  -- (With the force's friendly fire off, a shot never hurts what is ours: tested with a shotgun and a wall.)
  if info.line and e.force.friendly_fire and arms.own_in_line(e, position, info.scatter, info.strikes) then return false end
  if info.own <= 0 then return true end
  -- (A clear's atomic rocket is fired by its own plan, which doesn't ask here.)
  if threat.bomb(ammo_name) and not e.vehicle then return false end
  -- The engineer itself (own_near leaves it out): a target inside the blast is too close for the shot.
  if reaches_from(e.position, info, position) then return false end
  if own_near(e, position, info.own + BLAST_MARGIN) then return false end
  -- (Nor does the game always shoot what is aimed at: it passes over what rounds in flight will kill for a nest or worm in reach.
  -- Those stand still, so each is asked too.)
  local reach = (threat.reach_of(threat.category(ammo_name)) or 0) + NEST_SIZE
  for _, nest in ipairs(enemies.near(e.surface, e.force, e.position, reach, enemies.BASE_TYPES)) do
    if own_near(e, nest.position, info.own + BLAST_MARGIN) then return false end
  end
  return true
end

return M
