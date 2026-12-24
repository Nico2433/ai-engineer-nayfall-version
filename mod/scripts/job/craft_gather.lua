-- What a `craft` request fetches before it crafts: the raw materials its recipe still lacks (intermediates the engineer can hand-craft
-- are expanded by autopilot_acquire.plan_crafts, which also uses what is held first), from where production/supply.lua finds them
-- (own, given, then the force's production). One steps job: a take per source, then the craft. What is fetched is reserved for the
-- request (job/crafts.lua), so the automatic crafts can't spend it before the craft runs. What none of them has but can be
-- smelted from ore they do have is smelted first, as `give` does (jobs_making); `craft` doesn't mine.
local sorted = require("scripts.core.sorted")
local handcraft = require("scripts.core.handcraft")
local crafts = require("scripts.job.crafts")
local supply = require("scripts.production.supply")
local acquire = require("scripts.auto.autopilot_acquire")
local handcraft = require("scripts.core.handcraft")
local making = require("scripts.job.jobs_making")

local P = {}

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
  local steps, fetched, short, scanning, smelts = {}, {}, {}, {}, {}
  local ore_used = {}
  for _, item in ipairs(sorted.keys(raw)) do
    local left, n, looking = supply.take_steps(rec, item, raw[item], steps)
    if n > 0 then fetched[item] = n end
    if looking then scanning[item] = true end
    local from = left > 0 and not looking and making.smelted_from(rec, item)
    if from then
      local ore, ore_n, runs = handcraft.ore_for(from.prototype, item, left)
      if making.in_store(rec, ore) - (ore_used[ore] or 0) >= ore_n then
        ore_used[ore] = (ore_used[ore] or 0) + ore_n
        smelts[#smelts + 1] = {recipe = from, plate = item, count = left, runs = runs}
        left = 0
      end
    end
    if left > 0 then short[item] = left end
  end
  if next(short) then return nil, short, scanning end
  if #smelts > 0 and not making.furnace_steps(rec, smelts, steps) then
    for _, s in ipairs(smelts) do short[s.plate] = s.count end
    return nil, short, scanning
  end
  if not hold then crafts.reserve(rec, "request", fetched) end
  steps[#steps + 1] = {action = "craft", recipe = recipe.name, count = count}
  return steps
end

-- The same for things wanted (`list`: {{item, total}}, what the pack holds of each counting): the takes, then a craft for each the pack
-- is still short of; or nil and {item = short}.
function P.plan_list(rec, list)
  local e = rec.entity
  local raw = acquire.plan_crafts(e, list)
  local steps, fetched, short, scanning = {}, {}, {}, false
  for _, item in ipairs(sorted.keys(raw)) do
    local left, n, looking = supply.take_steps(rec, item, raw[item], steps)
    if n > 0 then fetched[item] = n end
    if left > 0 then short[item], scanning = left, scanning or looking end
  end
  if next(short) then return nil, short, scanning end
  for _, want in ipairs(list) do
    local item, n = want[1], want[2] - e.get_item_count(want[1])
    if n > 0 and not raw[item] then
      local recipe = handcraft.named(e, item)
      if not recipe then return nil, {[item] = n} end
      steps[#steps + 1] = {action = "craft", recipe = recipe.name, count = math.ceil(n / handcraft.makes(recipe, item))}
    end
  end
  crafts.reserve(rec, "request", fetched)
  return steps
end

return P
