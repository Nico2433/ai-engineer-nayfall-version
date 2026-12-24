-- A goal's drills with no ore left under them: THE one rule for outposts and drill-fed lines. Only the game's own
-- "no minable resources" counts: a drill mining another ore, one on an infinite patch at its minimum and one paused or
-- unpowered are none of them mined out. (The ore lines' drills aren't a goal's: autopilot_ore_growth replaces them.)

local status = require("scripts.core.status")

local M = {}

local SHARE = 0.8 -- of its drills (or its rate) a goal being verified needs to pass

-- The spots of `goal`'s own drills, each with the ore it was put on.
local function spots(goal)
  local O, out = goal.outpost, {}
  local function add(list, ore, key)
    for _, p in ipairs(list or {}) do out[#out + 1] = {at = key and p[key] or p, ore = ore} end
  end
  if O then add(O.places and O.drills, O.resource) end
  local b, L = goal.block, goal.line
  if b and L then
    add(b.direct and b.direct.units, L.resource, "drill")
    add(b.belt and b.belt.drills, L.resource)
    add(b.belt and b.belt.feeder and b.belt.feeder.drills, L.fuel_resource, "position")
  end
  return out
end

-- How many of the goal's drills are mined out, of how many it has, and in words what and where (nil when none).
function M.look(surface, goal)
  local all = spots(goal)
  local dry, first = 0, nil
  for _, s in ipairs(all) do
    local d = surface.find_entities_filtered{type = "mining-drill", position = s.at, radius = 0.5, limit = 1}[1]
    if d and status.kind(d.status) == "mined_out" then
      dry, first = dry + 1, first or s
    end
  end
  if dry == 0 then return 0, #all end
  return dry, #all, "the " .. first.ore .. " under " .. (dry == #all and ("all " .. dry) or (dry .. " of " .. #all)) ..
    " drills at (" .. math.floor(first.at.x) .. "," .. math.floor(first.at.y) .. ") is used up; ask for it again and I look for another patch"
end

-- Whether `goal`'s ore is gone: asked for again it is planned anew.
function M.gone(goal)
  local surface = game.surfaces[goal.surface]
  return surface ~= nil and M.look(surface, goal) > 0
end

-- What the goal's evaluation does about it (`goals`: production/goals.lua; `placed`: all of it is built): its owner told
-- once, no rate from before left standing, a goal being verified blocked when what is left can't pass. Returns the text
-- (nil: nothing is mined out) and whether it blocked the goal.
function M.report(goals, rec, goal, placed)
  local dry, total, text = M.look(game.surfaces[goal.surface] or rec.entity.surface, goal)
  if dry == 0 then
    goals.over(goal, "MINED_OUT")
    if goal.ran_reason then goal.reason, goal.ran_reason = goal.ran_reason, nil end
    goal.operating = nil
    return nil
  end
  local verify = goal.tasks[#goal.tasks]
  local slow = goal.line and verify.measured and verify.measured < SHARE * goal.rate
  local cant = dry == total or (placed and (slow or (goal.outpost and (total - dry) / total < SHARE)))
  local first = goals.once(goal, "MINED_OUT")
  goal.operating = "MINED_OUT"
  verify.measured = nil
  if first then
    goal.samples = {}
    if goal.outpost then goal.outpost.measured, goal.outpost.measured_before = nil, nil end
  end
  if goal.status == "ACTIVE" and cant then
    goals.block(rec, goal, "MINED_OUT", text)
    return text, true
  end
  if goal.status == "COMPLETE" then
    goal.ran_reason = goal.ran_reason or goal.reason
    goal.reason = "MINED_OUT: " .. text
  end
  if first then goals.news(rec.id, goal, "MINED_OUT: " .. text) end
  return text
end

return M
