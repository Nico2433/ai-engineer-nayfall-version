-- Ratios of a block (docs/plans/bus-blocks.md, sections 1 and 2), pure: facts come in as plain tables (block_facts.lua).
-- A plan is {product, steps = {[item] = {yield (items a craft, productivity in), per_s (crafts a second a machine),
-- ins = {{name, amount}}}}}: an item with a step is made in the block, any other is taken.
local rates = require("scripts.core.rates")
local sorted = require("scripts.core.sorted")

local M = {}

M.MAX_MACHINES = 24
local PART = 0.1 -- of a machine's time: a line with less to spare has nothing
local MARGIN = 1.1 -- an inserter covers its need with this much over

-- What inserters move (block_facts.inserter), in items a second. Each figure is at or under what the suite block-facts
-- measures, at no, some and all research. Between chests and machines: the formula itself (`rate`).

-- Off a belt into a machine, of `supply` items a second that come by.
function M.take(f, supply)
  return math.min(f.rate * (f.hand <= 2 and 0.95 or 0.8), supply)
end

-- Onto a lane that carries `lane` items a second unstacked and already has `other` of those positions taken. A big hand
-- waits for room: the lane, not the arm, is the limit, and only a stacking inserter gets more on it.
function M.put(f, lane, other)
  other = other or 0
  local share
  if other > 0 then share = f.hand == 1 and 1 or f.hand == 2 and 0.75 or 0.4
  else share = f.hand <= 2 and 1 or 0.65 end
  return math.max(0, math.min(f.rate * share, math.min(lane - other, 0.8 * lane) * f.stack))
end

-- Whether choice `a` ({inserter, count, cost}) is the better buy than `b`: cheaper, else fewer, else drawing less power.
function M.cheaper(a, b)
  if not b then return true end
  if math.abs(a.cost - b.cost) > 1e-9 then return a.cost < b.cost end
  if a.count ~= b.count then return a.count < b.count end
  return (a.inserter.power or 0) < (b.inserter.power or 0)
end

-- The inserters for one edge: of `list` with `reach`, the cheapest that covers `need` with a margin, as one of a kind whose
-- rate_of does, or two of a kind whose pair does (`second_of(f, first)`: what the other adds; nil: no room for a second).
-- Among equals the first in `list`. Nil: none does.
function M.pick(list, reach, need, rate_of, second_of)
  local best
  for _, f in ipairs(list) do
    if f.reach == reach then
      local rate, count = rate_of(f), 1
      if rate < need * MARGIN and second_of then rate, count = rate + second_of(f, rate), 2 end
      local got = {inserter = f, count = count, rate = rate, cost = (f.price or 0) * count}
      if rate >= need * MARGIN and M.cheaper(got, best) then best = got end
    end
  end
  return best
end

-- The machines a rate of the product takes: {[item] = {machines, rate}}, what is taken {[item] = items a second}, the total.
function M.counts(plan, rate)
  local made, takes = {}, {}
  local function need(item, r, seen)
    local s = plan.steps[item]
    if not s or seen[item] then takes[item] = (takes[item] or 0) + r return end
    made[item] = made[item] or {rate = 0}
    made[item].rate = made[item].rate + r
    seen[item] = true
    for _, i in ipairs(s.ins) do need(i.name, r / s.yield * i.amount, seen) end
    seen[item] = nil
  end
  need(plan.product, rate, {})
  local total = 0
  for item, m in pairs(made) do
    local s = plan.steps[item]
    m.machines = rates.count(m.rate / (s.yield * s.per_s))
    total = total + m.machines
  end
  return made, takes, total
end

-- What stops `rate`: "machines", or a taken item with less than that left (`left`: {[item] = items a second}, absent:
-- enough). Nil: it fits.
local function limit(plan, rate, left)
  local _, takes, total = M.counts(plan, rate)
  if total > M.MAX_MACHINES then return "machines" end
  for _, item in ipairs(sorted.keys(takes)) do
    if left[item] and takes[item] > left[item] + 1e-9 then return item end
  end
end

-- The rate to build. `asked` items a second: as asked, or {limit, most} naming what stops it and the most that fits (0:
-- not even one final machine). Not asked: the rate at which the first maker of a direct input fills one machine, lowered
-- to what fits, in whole final machines; where not even one is kept busy, the rate of one with that much work, from PART of its
-- time on, and {limit, part}.
-- `upto` (with nothing asked): the most that fits, no further than that.
function M.rate(plan, left, asked, upto)
  local top = plan.steps[plan.product]
  local final = top.yield * top.per_s
  local n
  if upto then n = math.min(M.MAX_MACHINES, math.ceil(upto / final - 0.001))
  elseif not asked then
    for _, i in ipairs(top.ins) do
      local s = plan.steps[i.name]
      if s then
        local m = math.ceil(s.yield * s.per_s / i.amount * top.yield / final - 0.001)
        n = n and math.min(n, m) or m
      end
    end
  end
  local why = asked and limit(plan, asked, left)
  if asked and not why then return asked end
  n = math.max(1, n or M.MAX_MACHINES)
  while n > 0 and limit(plan, n * final, left) do n = n - 1 end
  if asked then return nil, {limit = why, most = math.min(n * final, asked)} end
  if n > 0 then return n * final end
  local part, _, takes = 1, M.counts(plan, final)
  local thin = limit(plan, final, left)
  for _, item in ipairs(sorted.keys(takes)) do
    if left[item] and left[item] / takes[item] < part then part, thin = left[item] / takes[item], item end
  end
  if part >= PART and not limit(plan, part * final, left) then return part * final, {limit = thin, part = part} end
  return nil, {limit = thin, most = 0}
end

return M
