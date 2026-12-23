-- Defense fire guard: the engineer's gun holds fire when its shot would reach own things.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.combat.arms")
local BLAST_MARGIN = arms.BLAST_MARGIN
local own_near = arms.own_near

-- The engineer's own gun holds fire when its ammo's blast would reach something of ours around the target.
-- Whether something of ours stands in the way of pellets fired from the engineer at `position` (`spread`: how wide they scatter
-- there): within a cone from half a tile wide at the muzzle. Only what they collide with (`strikes`, threat.ammo): robots fly over it.
local function struck(ent, strikes)
  local layers = ent.prototype.collision_mask.layers
  if not strikes then return next(layers) ~= nil end
  for layer in pairs(layers) do if strikes[layer] then return true end end
  return false
end
local function in_line(e, position, spread, strikes)
  local ax, ay = position.x - e.position.x, position.y - e.position.y
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.5 then return false end
  local mid = {x = e.position.x + ax / 2, y = e.position.y + ay / 2}
  for _, ent in ipairs(e.surface.find_entities_filtered{position = mid, radius = len / 2 + spread + 4, force = e.force}) do
    if ent ~= e and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local bx, by = ent.position.x - e.position.x, ent.position.y - e.position.y
      local along = (bx * ax + by * ay) / len
      -- (Past the target too: pellets fly on.)
      if along > 0.5 and along < len + 4 then
        local off = math.abs(bx * ay - by * ax) / len
        local half = math.max((ent.tile_width or 1), (ent.tile_height or 1)) / 2
        if off < half + 0.2 + spread * math.min(along / len, 1) * 0.5 and struck(ent, strikes) then return true end
      end
    end
  end
  return false
end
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
  if info.line and e.force.friendly_fire and in_line(e, position, info.scatter, info.strikes) then return false end
  if info.own <= 0 then return true end
  -- The engineer itself (own_near leaves it out): a target inside the blast is too close for the shot.
  if reaches_from(e.position, info, position) then return false end
  return own_near(e, position, info.own + BLAST_MARGIN) == nil
end

return M
