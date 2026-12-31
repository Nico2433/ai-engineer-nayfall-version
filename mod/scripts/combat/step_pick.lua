-- Which of the probed directions a step takes (combat/defense_reaction.probe says what each costs).
local util = require("scripts.core.util")

local M = {}

-- What a step from `at` by way of `near` to `far` does with `worms` (calm.worms_by): whether it goes under one that doesn't reach
-- it where it stands, and whether it draws away from every one that does.
function M.by_worms(worms, at, near, far)
  local enters, reached, leaves = false, false, true
  for _, w in ipairs(worms) do
    local d = util.distance(at, w)
    if d <= w.r then
      reached = true
      leaves = leaves and util.distance(far, w) > d
    elseif util.distance(near, w) <= w.r or util.distance(far, w) <= w.r then
      enters = true
    end
  end
  return enters, reached and leaves
end
local SAME = 0.25 -- scores this close are about the same
function M.wrap(a)
  while a > math.pi do a = a - 2 * math.pi end
  while a <= -math.pi do a = a + 2 * math.pi end
  return a
end
-- The best of the probed directions toward the angle `want` (one that goes under a worm is none while another heads that way,
-- sideways at the least; in a worm's reach, of two about the same the one that leaves it); and, when that angle falls between it
-- and the next free one, that neighbour with the share of the ticks to walk it (a player's heading is no eight-way snap:
-- alternating the two gives the angle).
function M.choose(dirs, want)
  local round = false -- (there is a way that isn't under a worm)
  for _, d in ipairs(dirs) do round = round or d.free and not d.enters and math.cos(d.a - want) > -0.01 end
  local function open(d) return d.free and not (round and d.enters) end
  local best, best_score
  for i, d in ipairs(dirs) do
    if open(d) then
      local score = math.cos(d.a - want) - d.cost
      local was = best and dirs[best].leaves
      if not best_score or score > best_score + (was and not d.leaves and SAME or 0)
          or (d.leaves and not was and score > best_score - SAME) then
        best, best_score = i, score
      end
    end
  end
  if not best then return nil end
  local delta = M.wrap(want - dirs[best].a)
  if math.abs(delta) > 0.05 and math.abs(delta) <= math.pi / 4 + 0.1 then
    local next = (best - 1 + (delta > 0 and 1 or -1)) % 8 + 1
    if open(dirs[next]) and dirs[next].cost <= dirs[best].cost + 0.25 then
      return dirs[best].dir, dirs[next].dir, math.min(1, math.abs(delta) / (math.pi / 4))
    end
  end
  return dirs[best].dir
end

return M
