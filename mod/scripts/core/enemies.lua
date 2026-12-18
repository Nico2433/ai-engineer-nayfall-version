-- Enemy kinds, and where the enemy's bases are (split from util.lua).

local geometry = require("scripts.core.geometry")

local M = {}

-- How close the engineer may go to an enemy nest or worm. Defenders attack anyone near their base,
-- and a pistol can't win that fight.
M.NEST_CLEARANCE = 40

-- Positions of enemy nests and worms within `radius` of `position`.
function M.enemy_bases(surface, position, radius)
  local bases = {}
  for _, entity in ipairs(surface.find_entities_filtered{position = position, radius = radius, force = "enemy",
    type = {"unit-spawner", "turret"}}) do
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

return M
