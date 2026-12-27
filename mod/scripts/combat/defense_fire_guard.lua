-- Defense fire guard: the engineer's gun holds fire when its shot would reach own things.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local threat = require("scripts.knowledge.threat")
local enemies = require("scripts.core.enemies")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local BLAST_MARGIN = arms.BLAST_MARGIN
local own_near = arms.own_near
local NEST_SIZE = 8 -- a gun's range is measured to what it hits, not to its middle

-- The engineer's own gun holds fire when its ammo's blast would reach something of ours around the target.
-- Whether a shot whose effect is `info` (threat.ammo / threat.capsule's info) landing at `position` could reach what stands at `from`
-- (the shooter, or the vehicle it sits in): `info.own` is the widest area that can hit the shooter's own force, characters included.
local function reaches_from(from, info, position)
  return (info.own or 0) > 0 and util.distance(from, position) <= info.own + BLAST_MARGIN
end
M.reaches_from = reaches_from
engineer.shoot_guard = function(rec, ammo_name, position)
  local e = rec.entity
  local info = threat.ammo(ammo_name)
  -- (With the force's friendly fire off, a shot never hurts what is ours: tested with a shotgun and a wall.)
  if info.line and e.force.friendly_fire and arms.own_in_line(e, position, info.scatter, info.strikes) then return false end
  if info.own <= 0 then return true end
  -- (A clear's atomic rocket is fired by its own plan, which doesn't ask here.)
  if info.own > threat.BOMB_BLAST and not e.vehicle then return false end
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
