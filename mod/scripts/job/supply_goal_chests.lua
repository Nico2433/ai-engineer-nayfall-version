-- What the goals say of their chests, for supply's places: which are taken from freely, which a harvest is held in, and what
-- stays for the goal's owner.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local ledger = require("scripts.knowledge.goals_ledger")

local M = {}

-- Whether a goal making a farm's seeds (goals.ensure_seed_goal: `for_farm`) is still building its line while the goal now being decided
-- is another one: the farm's harvest is then kept for it. The seeds are what keeps the farm going, and the plates its parts are made of
-- come out of that harvest; a science goal that carried it all off left the seed goal nothing (and the farm, no seeds).
M.SEED_LIMIT = 36000 -- (ten minutes from the seed goal's start: whatever it is doing, the other goals go on)
M.SEED_HOLD = 9000 -- (two and a half minutes of game time)
function M.seed_pending(rec)
  local d = rec.deciding_goal
  if d and d.for_farm then return false end
  local harvested = 0
  for _, g in ipairs(ledger.here(rec)) do
    if g.farm and g.status ~= "CANCELLED" then harvested = harvested + (g.farm.harvested or 0) end
  end
  for _, goal in ipairs(ledger.here(rec)) do
    -- (Bounded: the harvest rots to stone in its chest in five minutes, so the reservation lasts SEED_HOLD ticks from the first harvest that
    -- came while the seed goal was still unbuilt; after that the goal that can use it takes it, whatever the seed goal is doing.)
    if harvested > 0 and not goal.reserve_since then goal.reserve_since = game.tick end
    local idle = (goal.reserve_since and game.tick - goal.reserve_since > M.SEED_HOLD) or game.tick - (goal.created or game.tick) > M.SEED_LIMIT
    if goal.for_farm and goal.status == "ACTIVE" and goal ~= d and not (goal.block and goal.block.placed) and not idle then return true end
  end
  return false
end

-- By unit, of this surface's goals: "open" (a mall's output, a farm's harvest, whoever asked for the farm: nothing is held for a goal
-- in them), "held" (a harvest kept for the goal that feeds a farm, until it is built), or {item, open}: the output chest of a goal
-- its owner asked for, `item` what the goal makes (supply leaves that there while the force's production isn't to be taken),
-- `open` as above. Second, the farm goal of each harvest chest that isn't held.
function M.chests(rec)
  local e, out, farm_of = rec.entity, {}, {}
  local held
  local function standing(at) return at and util.standing_type(e.surface, e.force, containers.CHEST_TYPES, at, 0.5) end
  for _, goal in ipairs(ledger.here(rec)) do
    local theirs = goal.origin == "PLAYER" and not goal.products and not ledger.is_supply(goal) and goal.item
    local function note(chest, open)
      out[chest.unit_number] = theirs and {item = theirs, open = open} or open and "open" or nil
    end
    for _, output in ipairs(goal.block and goal.block.outputs or {}) do
      local chest = (theirs or goal.products) and standing(output.chest)
      if chest then note(chest, goal.products ~= nil) end
    end
    local chest = standing(goal.farm and goal.farm.site and goal.farm.site.chest)
    if chest then
      if held == nil then held = M.seed_pending(rec) end
      if held then out[chest.unit_number] = "held"
      else
        out[chest.unit_number] = "open"
        farm_of[chest.unit_number] = goal
      end
    end
  end
  return out, farm_of
end

return M
