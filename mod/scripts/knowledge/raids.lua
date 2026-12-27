-- Knowledge: what there is of a raid, to read and nothing more: the group an attacker belongs to, what the spawners round a spot keep
-- out, and which nests of a pollution reading send raids at a spot. combat/guards decides what to do about it; fortify's wave asks too.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local M = {}

local NEST_REACH = 200 -- how far the nests of a raid stand from what they go for (the farthest seen: 210)
local CLOUD_GAP = 1    -- chunks: a nest the cloud is at, or one from it

-- The group `cause` belongs to: how many, and {name = count}; nil when it has none (or is no unit).
function M.group(cause)
  local asked, group = pcall(function() return cause and cause.valid and cause.commandable and cause.commandable.parent_group end)
  if not (asked and group and group.valid) then return nil end
  local members, kinds = group.members, {}
  for _, u in ipairs(members) do
    if u.valid then kinds[u.name] = (kinds[u.name] or 0) + 1 end
  end
  return #members, kinds
end

-- What the spawners within `radius` of `at` keep out between them, and the unit the first of them sends most.
function M.spawners(surface, force, at, radius)
  local evolution = game.forces.enemy.get_evolution_factor(surface)
  local n, unit = 0, nil
  for _, s in ipairs(enemies.near(surface, force, at, radius, {"unit-spawner"})) do
    n = n + enemies.sends(s.prototype)
    unit = unit or enemies.spawned(s.prototype, evolution)
  end
  return n, unit
end

-- What of a reading's `threats` (auto/pollution: {position, gap, sends, unit}) sends raids at `at`: the units, the strongest kind, the
-- nearest of those nests and how far.
function M.nests(threats, at)
  local n, unit, hp, nearest, nearest_d = 0, nil, nil, nil, nil
  for _, t in ipairs(threats or {}) do
    local d = t.gap <= CLOUD_GAP and util.distance(t.position, at)
    if d and d <= NEST_REACH then
      n = n + (t.sends or 0)
      local proto = t.unit and prototypes.entity[t.unit]
      local health = proto and proto.get_max_health()
      if health and (not hp or health > hp or (health == hp and proto.name < unit)) then unit, hp = proto.name, health end
      if not nearest_d or d < nearest_d then nearest, nearest_d = t.position, d end
    end
  end
  return n, unit, nearest, nearest_d
end

return M
