-- Enemy kinds, and where the enemy's bases are (split from util.lua).

local geometry = require("scripts.core.geometry")

local M = {}

-- Enemy entity types, as find_entities_filtered type filters: the units that roam, the structures (nests and worms),
-- and all of them.
M.ROAMING_TYPES = {"unit", "spider-unit", "segmented-unit"}
M.BASE_TYPES = {"unit-spawner", "turret"}
M.HOSTILE_TYPES = {"unit", "spider-unit", "segmented-unit", "turret", "unit-spawner"}

-- How close the engineer may go to an enemy nest or worm. Defenders attack anyone near their base,
-- and a pistol can't win that fight.
M.NEST_CLEARANCE = 40

-- Positions of enemy nests and worms within `radius` of `position`.
function M.enemy_bases(surface, position, radius)
  local bases = {}
  for _, entity in ipairs(surface.find_entities_filtered{position = position, radius = radius, force = "enemy",
    type = M.BASE_TYPES}) do
    bases[#bases + 1] = {name = entity.name, position = entity.position}
  end
  return bases
end

-- The base from `bases` within NEST_CLEARANCE of `position`, if any.
function M.base_near(bases, position)
  for _, base in ipairs(bases) do
    if geometry.distance(base.position, position) < M.NEST_CLEARANCE then return base end
  end
end

-- Who is hostile: THE rule every module reads (observe, threat, clear, defense, danger, the respawn spot, the corpse trip).
-- `ours` (a LuaForce) is hostile to `other` when it is at war with it OR `other` is at war with it: Factorio's cease-fire is one
-- way (`player.set_cease_fire("enemy", true)` stops OUR side, the biters still attack, so `ours.is_enemy(other)` says no while
-- they kill the engineer), and also when `other` has attacked something of ours (`note_aggressor`, recorded from a real attack):
-- anything that attacks counts from then on, whatever its force. Neutral (trees, rocks) and friends never are.
function M.hostile_force(ours, other)
  if other == ours or other.name == "neutral" or ours.get_friend(other) then return false end
  if ours.is_enemy(other) or other.is_enemy(ours) then return true end
  return ((storage.aggressors or {})[other.name]) ~= nil
end

function M.hostile(force, entity) return M.hostile_force(force, entity.force) end

-- `other` attacked something of `ours`'s: hostile from now on (until it becomes a friend).
function M.note_aggressor(ours, other)
  if other == ours or other.name == "neutral" or ours.get_friend(other) then return end
  storage.aggressors = storage.aggressors or {}
  storage.aggressors[other.name] = storage.aggressors[other.name] or game.tick
end

-- The hostile entities of `types` within `radius` of `position`.
function M.near(surface, force, position, radius, types)
  local out = {}
  for _, e in ipairs(surface.find_entities_filtered{position = position, radius = radius, type = types or M.HOSTILE_TYPES}) do
    if M.hostile(force, e) then out[#out + 1] = e end
  end
  return out
end

-- Hostile roaming units within `margin` of the straight line from `from` to `to` (how many, and the nearest to the line's start).
function M.near_route(surface, force, from, to, margin)
  local area = {{math.min(from.x, to.x) - margin, math.min(from.y, to.y) - margin},
    {math.max(from.x, to.x) + margin, math.max(from.y, to.y) + margin}}
  local dx, dy = to.x - from.x, to.y - from.y
  local len2 = dx * dx + dy * dy
  local n, first
  for _, e in ipairs(surface.find_entities_filtered{area = area, type = M.ROAMING_TYPES}) do
    if M.hostile(force, e) then
      local t = len2 > 0 and math.max(0, math.min(1, ((e.position.x - from.x) * dx + (e.position.y - from.y) * dy) / len2)) or 0
      local px, py = from.x + dx * t - e.position.x, from.y + dy * t - e.position.y
      if px * px + py * py <= margin * margin then
        n = (n or 0) + 1
        first = first or e
      end
    end
  end
  return n or 0, first
end

-- How far an enemy's units or weapons reach a body: a unit's vision (it chases from there), a worm's range, else NEST_CLEARANCE;
-- plus a margin. From the prototype, so modded enemies count.
function M.reach(entity, margin)
  local proto = entity.prototype
  local r
  if entity.type == "turret" then
    local ap = proto.attack_parameters
    r = ap and ap.range or nil
  elseif entity.type ~= "unit-spawner" then
    local ok, v = pcall(function() return proto.vision_distance end)
    r = ok and v or nil
  end
  return (r or M.NEST_CLEARANCE) + (margin or 8)
end

return M
