-- Supply, the choice: which of the places that hold an item it goes to. One rule for all of them, by what each brings and how far it is
-- (supply.lua gathers them; base_supply.find asks it over the force's production alone). No storage, no reads of the game.
local M = {}

M.MOST = 12 -- most stops for one item
local STOP = 8 -- a stop more is worth this much walking (tiles: about a second)

-- How far out of the way (tiles) one of the engineer's own is preferred to a given one, and that to the force's: the tiers' order decides
-- between about equally good places only. A belt tile holds eight and is what a machine waits for.
M.LAG = {0, 5, 10, 10}
M.BELT_LAG = 10

local function between(a, b)
  local dx, dy = a.x - b.x, a.y - b.y
  return math.sqrt(dx * dx + dy * dy)
end

-- `stops` put in the order it walks them from `at`, the nearest next; and what the round costs.
local function route(stops, at)
  local cost, lag = 0, 0
  for i = 1, #stops do
    local best, best_d
    for j = i, #stops do
      local d = between(stops[j], at)
      if not best_d or d < best_d or d == best_d and stops[j].unit < stops[best].unit then best, best_d = j, d end
    end
    stops[i], stops[best] = stops[best], stops[i]
    at, cost, lag = stops[i], cost + best_d + (i > 1 and STOP or 0), math.max(lag, stops[i].lag)
  end
  return cost + lag
end
M.route = route

-- Of `list` ({x, y, unit, avail, lag}) what to go to from `at` for `need`: the cheapest round of at most MOST stops that brings it all, in
-- the order it is walked, true and its cost; or, when no such round is, the MOST that bring most, the fullest first, and false.
-- (Looked for outwards from `at`: of what lies as near as each one or nearer, the fewest that do. A place that is dearer to reach than the best
-- round so far can't be in a cheaper one.)
function M.pick(list, need, at)
  local bound
  for _, c in ipairs(list) do
    c.cost = between(c, at) + c.lag
    if c.avail >= need and (not bound or c.cost < bound) then bound = c.cost end
  end
  local near = {}
  for _, c in ipairs(list) do
    if c.avail > 0 and (not bound or c.cost <= bound) then near[#near + 1] = c end
  end
  table.sort(near, function(a, b)
    if a.cost ~= b.cost then return a.cost < b.cost end
    return a.unit < b.unit
  end)
  local top, sum, best, best_cost = {}, 0, nil, nil -- (`top`: the fullest so far)
  for _, c in ipairs(near) do
    if best and c.cost >= best_cost then break end
    local i = #top + 1
    while i > 1 and top[i - 1].avail < c.avail do i = i - 1 end
    if i <= M.MOST then
      table.insert(top, i, c)
      sum = sum + c.avail
      if #top > M.MOST then sum = sum - table.remove(top).avail end
      if sum >= need then
        local set, left = {}, need
        for _, t in ipairs(top) do
          if left <= 0 then break end
          set[#set + 1], left = t, left - t.avail
        end
        local cost = route(set, at)
        if not best or cost < best_cost then best, best_cost = set, cost end
      end
    end
  end
  if best then return best, true, best_cost end
  return top, false
end

return M
