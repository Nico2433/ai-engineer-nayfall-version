-- Which of the probed directions a step takes (combat/defense_reaction.probe says what each costs).
local M = {}

function M.wrap(a)
  while a > math.pi do a = a - 2 * math.pi end
  while a <= -math.pi do a = a + 2 * math.pi end
  return a
end
-- The best of the probed directions toward the angle `want`; and, when that angle falls between it and the next free one, that
-- neighbour with the share of the ticks to walk it (a player's heading is no eight-way snap: alternating the two gives the angle).
function M.choose(dirs, want)
  local best, best_score
  for i, d in ipairs(dirs) do
    if d.free then
      local score = math.cos(d.a - want) - d.cost
      if not best_score or score > best_score then best, best_score = i, score end
    end
  end
  if not best then return nil end
  local delta = M.wrap(want - dirs[best].a)
  if math.abs(delta) > 0.05 and math.abs(delta) <= math.pi / 4 + 0.1 then
    local next = (best - 1 + (delta > 0 and 1 or -1)) % 8 + 1
    if dirs[next].free and dirs[next].cost <= dirs[best].cost + 0.25 then
      return dirs[best].dir, dirs[next].dir, math.min(1, math.abs(delta) / (math.pi / 4))
    end
  end
  return dirs[best].dir
end

return M
