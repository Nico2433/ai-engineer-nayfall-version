-- What a `craft` request fetches before it crafts: the raw materials its recipe still lacks (intermediates the engineer can hand-craft
-- are expanded by autopilot_acquire.plan_crafts, which also uses what is held first), from where production/supply.lua finds them
-- (own, given, then the force's production). One steps job: a take per source, then the craft. What is fetched is reserved for the
-- request (job/crafts.lua), so the automatic crafts can't spend it before the craft runs.
local sorted = require("scripts.core.sorted")
local crafts = require("scripts.job.crafts")
local supply = require("scripts.production.supply")
local acquire = require("scripts.auto.autopilot_acquire")

local P = {}

local SOURCES = 12 -- most sources one item is taken from

-- The steps that fetch what `count` hand-crafts of `recipe` lack and then craft it, or nil and {item = short} when something can't
-- be had from any source (nothing is reserved then), plus a set of the items whose production view is still being made (not a shortage yet).
-- Nil with no shortage: the craft needs no fetching. `hold`: reserve nothing (the caller will refuse the steps).
function P.plan(rec, recipe, count, hold)
  local list = {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * count} end
  end
  local raw = acquire.plan_crafts(rec.entity, list)
  if next(raw) == nil then return nil end
  local steps, fetched, short, scanning = {}, {}, {}, {}
  for _, item in ipairs(sorted.keys(raw)) do
    local left, used = raw[item], {}
    for _ = 1, SOURCES do
      if left <= 0 then break end
      local src = supply.find(rec, item, "normal", left, {exclude = used})
      if type(src) ~= "table" then
        if src == "scanning" then scanning[item] = true end
        break
      end
      used[src.unit] = true
      local n = math.min(src.avail or left, left)
      if src.tier == 3 then
        -- (The force's production is an errand of its own, which keeps looking until it has the count.)
        steps[#steps + 1] = {action = "collect", item = item, count = left}
        n = left
      else
        steps[#steps + 1] = {action = "take", item = item, count = n, x = src.x, y = src.y, expect_unit = src.unit}
      end
      left = left - n
      fetched[item] = (fetched[item] or 0) + n
    end
    if left > 0 then short[item] = left end
  end
  if next(short) then return nil, short, scanning end
  if not hold then crafts.reserve(rec, "request", fetched) end
  steps[#steps + 1] = {action = "craft", recipe = recipe.name, count = count}
  return steps
end

return P
