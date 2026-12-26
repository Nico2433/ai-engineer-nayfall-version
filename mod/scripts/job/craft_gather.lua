-- What a `craft` request fetches before it crafts: the raw materials its recipe still lacks (intermediates the engineer can hand-craft
-- are expanded by autopilot_acquire.plan_crafts, which also uses what is held first), from where production/supply.lua finds them
-- (own, given, then the force's production; a craft the owner asked for also from the chests given for gear, the kit chest
-- among them). One steps job: a take per source, then the craft. What is fetched is reserved for the
-- request (crew/crafts.lua), so the automatic crafts can't spend it before the craft runs. What none of them has but can be
-- smelted from ore they do have is smelted first, as `give` does (jobs_making); `craft` doesn't mine.
local sorted = require("scripts.core.sorted")
local crafts = require("scripts.crew.crafts")
local supply = require("scripts.production.supply")
local acquire = require("scripts.auto.autopilot_acquire")
local handcraft = require("scripts.core.handcraft")
local making = require("scripts.job.jobs_making")
local jobs = require("scripts.job.jobs")
local jobs_chests = require("scripts.job.jobs_chests")
local jobs_supply = require("scripts.job.jobs_supply")

local P = {}

-- THE way the raw materials of a craft are come by (`raw`: item -> count), for `craft` and for what `clear` makes: the takes,
-- appended to `steps`, and the smelting of the plates the base hasn't got. `ordered`: the chests given for gear count too. Returns
-- what is fetched, what is short (nil: nothing), which of those is still being looked for, and what there is to say.
local function bring(rec, raw, steps, anyway, ordered)
  local fetched, short, scanning, smelts = {}, {}, {}, {}
  local ore_used, said = {}, {}
  for _, item in ipairs(sorted.keys(raw)) do
    local left, n, looking, why, stops = supply.take_steps(rec, item, raw[item], steps, {anyway = anyway})
    if stops then said[#said + 1] = item .. " from " .. stops .. " far chests." end
    if ordered and left > 0 and not looking then
      local got = P.from_gear_chests(rec, item, left, steps, said)
      n, left = n + got, left - got
    end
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
    if left > 0 then
      short[item] = left
      -- (Why the nearest chest holding it was refused, else what stands about of it.)
      said[#said + 1] = why or (jobs.far_note and jobs.far_note(rec, item, true))
    end
  end
  local told = #said > 0 and table.concat(said, " ") or nil
  if next(short) then return fetched, short, scanning, told end
  if #smelts > 0 and not making.furnace_steps(rec, smelts, steps) then
    for _, s in ipairs(smelts) do short[s.plate] = s.count end
    return fetched, short, scanning, told
  end
  return fetched, nil, nil, told
end

-- The steps that fetch what `count` hand-crafts of `recipe` lack and then craft it, or nil and {item = short} when something can't
-- be had from any source (nothing is reserved then), plus a set of the items whose production view is still being made (not a shortage yet).
-- Nil with no shortage: the craft needs no fetching. `hold`: reserve nothing (the caller will refuse the steps). `ordered`: the
-- owner asked for this craft, so what is still lacking is also taken from the chests they gave for gear (jobs.allowed_chests: the
-- kit chest among them, which supply leaves for arming). Fourth, what to tell of it: with the steps, what comes from where that
-- wouldn't be expected; with a shortage, why the chests holding it were left. `anyway`: the base has been looked through for long enough.
function P.plan(rec, recipe, count, hold, ordered, anyway)
  local list = {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * count} end
  end
  local raw = acquire.plan_crafts(rec.entity, list)
  if next(raw) == nil then return nil end
  local steps = {}
  local fetched, short, scanning, told = bring(rec, raw, steps, anyway, ordered)
  if short then return nil, short, scanning, told end
  if not hold then crafts.reserve(rec, "request", fetched) end
  steps[#steps + 1] = {action = "craft", recipe = recipe.name, count = count}
  return steps, nil, nil, told
end

-- Appends to `steps` the takes of up to `need` of `item` from the chests the owner gave for gear that no step takes it from yet,
-- and to `said` how many and from where. Returns how many.
function P.from_gear_chests(rec, item, need, steps, said)
  local used = {}
  for _, s in ipairs(steps) do
    if s.item == item and s.expect_unit then used[s.expect_unit] = true end
  end
  local chests, kit = {}, false
  for _, c in ipairs(jobs.allowed_chests(rec, item)) do
    if not used[c.unit_number] then chests[#chests + 1] = c end
  end
  local got = 0
  for _, take in ipairs(jobs_chests.take_from(chests, item, need)) do
    steps[#steps + 1] = take
    got = got + take.count
  end
  if got > 0 then
    for _, c in ipairs(chests) do kit = kit or jobs_supply.kit(rec, c) end
    said[#said + 1] = got .. " " .. item .. " from " .. (kit and "the kit chest" or "the chests you showed me") .. "."
  end
  return got
end

-- The same for things wanted (`list`: {{item, total}}, what the pack holds of each counting): the takes, then a craft for each the pack
-- is still short of; or nil and {item = short}.
function P.plan_list(rec, list)
  local e = rec.entity
  local raw = acquire.plan_crafts(e, list)
  local steps = {}
  local fetched, short, scanning = bring(rec, raw, steps)
  if short then return nil, short, next(scanning) ~= nil end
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

-- (For the kinds in this folder: a fetch asked again, kind_steps; an order's stock, jobs_chests.)
jobs.fetch_steps = supply.take_steps

return P
