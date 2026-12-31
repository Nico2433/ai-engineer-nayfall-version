-- Supply, the choice: which of the places that hold an item it goes to. One rule for all of them, by what each brings and how far it is
-- (supply.lua gathers them; base_supply.find asks it over the force's production alone). No storage, no reads of the game.
local M = {}

M.MOST = 24 -- most stops for one item (a column of furnaces)
local STOP = 8 -- a stop more is worth this much walking (tiles: about a second),
local BESIDE, BY = 9, 1 -- but one within reach of the last is taken from where it stands: a row of furnaces is about one place
local ROUNDS = 24 -- rounds weighed after the first that brings it all

-- How far out of the way (tiles) one of the engineer's own is preferred to a given one, and that to the force's: the tiers' order decides
-- between about equally good places only. A belt tile holds eight and is what a machine waits for.
M.LAG = {0, 5, 10, 10}
M.BELT_LAG = 10
-- One of its own machines that an arm empties is delivering what it makes: what lies ready this much farther off is taken first.
M.ARM_LAG = 30

-- How far it goes without weighing the walk: `NEAR` for a round (the look at the force's production goes no farther), `WALK` to its own and what it was given.
M.NEAR, M.WALK = 64, 100
-- A walk is worth it up to this many tiles for each item brought back (twenty wood from trees is about a 100-tile walk's time).
M.FAR_TILES = 5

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
    at, cost, lag = stops[i], cost + (i == 1 and best_d or best_d <= BESIDE and BY or best_d + STOP), math.max(lag, stops[i].lag)
  end
  return cost + lag
end
M.between, M.route = between, route

-- How many of an item a walk of `d` tiles to a place with `have` to give may bring, for something short of `need`: that or, of a raw material, a
-- stack out of half, or all of it where that is less; nil when it isn't worth the walk. `stack`: its stack size; `raw`: a hand digs or smelts it.
-- What no hand does counts as a stack: there is no other way to it.
function M.worth(need, have, d, stack, raw)
  local n = math.min(have, math.max(need, raw and math.min(stack, math.floor(have / 2)) or 0))
  local counted = raw and n or math.max(n, stack)
  return n > 0 and d <= M.FAR_TILES * counted and n or nil
end

-- Of `list` ({x, y, unit, avail, lag}) what to go to from `at` for `need`: the cheapest round of at most MOST stops that brings it all, in
-- the order it is walked, true and its cost; or, when no such round is, the MOST that bring most, the fullest first, and false.
-- (Looked for outwards from `at`: of what lies as near as each one or nearer, the fewest that do. A place that is dearer to reach than the best
-- round so far can't be in a cheaper one.)
local function pick(list, need, at)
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
  local top, sum, best, best_cost, rounds = {}, 0, nil, nil, 0 -- (`top`: the fullest so far)
  for _, c in ipairs(near) do
    if best and (c.cost >= best_cost or rounds > ROUNDS) then break end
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
        rounds = rounds + 1
        local cost = route(set, at)
        if not best or cost < best_cost then best, best_cost = set, cost end
      end
    end
  end
  if best then return best, true, best_cost end
  return top, false
end

-- The same, the loose places (`loose`: a chest nothing fills or empties) a tier of their own: only for what the others don't bring, and
-- walked to after them, so that none of it is taken in place of what production has.
function M.pick(list, need, at)
  local made, loose = {}, {}
  for _, c in ipairs(list) do
    local into = c.loose and loose or made
    into[#into + 1] = c
  end
  local stops, covers, cost = pick(made, need, at)
  if covers or not loose[1] then return stops, covers, cost end
  local short = need
  for _, c in ipairs(stops) do short = short - c.avail end
  local more, all = pick(loose, short, at)
  if all then
    cost = route(stops, at)
    cost = cost + route(more, stops[#stops] or at)
  end
  for _, c in ipairs(more) do stops[#stops + 1] = c end
  return stops, all, all and cost or nil
end

return M
