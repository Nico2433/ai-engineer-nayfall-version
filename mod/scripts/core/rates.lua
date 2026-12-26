-- How fast things really work: the one place a drill's rate and what a craft gives with productivity are worked out. From the
-- prototypes and the force's research.
local core_proto = require("scripts.core.proto")

local M = {}

-- What a drill prototype `drill` digs a second of `item` (nil: of everything) out of resource prototype `resource`, with the
-- productivity `bonus`: the force's mining_drill_productivity_bonus for one to be built, its own productivity_bonus for one
-- that stands. It doesn't empty the patch any faster: how long ore lasts is worked out without it.
function M.drill(drill, resource, item, bonus)
  local props = resource.mineable_properties
  local each = 0
  for _, p in ipairs(props.products or {}) do
    if not item or p.name == item then each = each + core_proto.average(p, bonus) end
  end
  return (drill.mining_speed or 0) / math.max(props.mining_time or 1, 0.001) * each
end

-- The productivity a machine prototype has by itself (the biochamber, the foundry), 0 for none.
function M.own_productivity(machine)
  local effect = machine and machine.effect_receiver
  return effect and effect.base_effect and effect.base_effect.productivity or 0
end

-- The productivity a machine prototype `machine` (nil: any without one of its own) has on recipe `name` for `force` before any
-- module or beacon, as one that is still to be built: the recipe's research and the machine's own, at most the recipe's maximum.
-- `force`: a LuaForce, or the name a goal keeps (nil: the player force).
function M.bonus(force, name, machine)
  if force == nil or type(force) == "string" then force = force and game.forces[force] or game.forces.player end
  local recipe = force.recipes[name]
  if not recipe then return 0 end
  return math.min(recipe.productivity_bonus + M.own_productivity(machine), recipe.prototype.maximum_productivity)
end

-- The same of a standing machine `m` making `recipe` (a LuaRecipe): its own (the machine's, modules and beacons) and the
-- recipe's research, which `LuaEntity.productivity_bonus` leaves out (measured).
function M.standing_bonus(m, recipe)
  return math.min(m.productivity_bonus + recipe.productivity_bonus, recipe.prototype.maximum_productivity)
end

-- How many of `item` one craft of `recipe` (a prototype or LuaRecipe) gives on average with productivity `bonus`.
function M.yield(recipe, item, bonus)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then n = n + core_proto.average(p, bonus) end
  end
  return n
end

-- Watts of fuel a burner entity prototype burns at full use, its effectivity counted (0 for none; the API gives joules a tick).
function M.burner_watts(proto)
  if not proto then return 0 end
  local use = proto.energy_usage
  if not use or use == 0 then
    local ok, v = pcall(function() return proto.get_max_energy_usage() end)
    use = ok and v or 0
  end
  return use * 60 / ((proto.burner_prototype and proto.burner_prototype.effectivity) or 1)
end

-- Machines (or drills) for `n` of them worked out in floats: a thousandth over isn't another one; at least one.
function M.count(n) return math.max(1, math.ceil(n - 0.001)) end

-- Whole things (packs, inserters, seeds) for `n` of them: only what floats add is forgiven, a thousandth short is short.
function M.whole(n) return math.ceil(n - 1e-9) end

return M
