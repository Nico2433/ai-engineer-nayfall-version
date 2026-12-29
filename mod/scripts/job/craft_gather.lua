-- What a craft fetches before it is made, for `craft` and for what `clear` makes: each ingredient the pack lacks is asked of
-- job/supply.lua (own, given, then the force's production; a craft the owner asked for also from the chests given for gear, the
-- kit chest among them) before it is taken apart into raw materials, and those are asked of it too. One steps job: a take per
-- source, then the craft. What is fetched is reserved for the request (crew/crafts.lua), so the automatic crafts can't spend it before
-- the craft runs. What none of them has but can be smelted from ore they do have is smelted first, as `give` does (jobs_making); `craft`
-- doesn't mine.
local sorted = require("scripts.core.sorted")
local crafts = require("scripts.crew.crafts")
local supply = require("scripts.job.supply")
local handcraft = require("scripts.core.handcraft")
local making = require("scripts.job.jobs_making")
local jobs = require("scripts.job.jobs")
local jobs_chests = require("scripts.job.jobs_chests")
local jobs_supply = require("scripts.job.jobs_supply")

local P = {}

-- THE way what a craft is made of is come by (`list`: {{item, total}}, what the pack holds counting): the takes, appended to `steps`, and the
-- smelting of the plates the base hasn't got. `ordered`: the chests given for gear count too. Returns what is fetched, the crafts it leaves
-- (handcraft.expand's), what is short (nil: nothing), which of those is still being looked for, and what there is to say. Nil: the pack has it all.
local TOLD = 3 -- places named in one refusal
local function bring(rec, list, steps, anyway, ordered, row)
  local e = rec.entity
  local plain = handcraft.expand(e, list)
  if not next(plain.raw) then return nil end
  local fetched, short, scanning, smelts = {}, {}, {}, {}
  local ore_used, said, wants, asked = {}, {}, {}, {}
  -- (The takes of `n` of an item, onto `to`: what is left, how many come, whether the base is still being looked through, why one was refused.)
  local function ask(item, n, to, told, spare)
    local left, got, looking, why, stops = supply.take_steps(rec, item, n, to, {anyway = anyway, row = row or spare and "craft_made" or "any", part = true})
    if stops then told[#told + 1] = item .. " from " .. stops .. " far chests." end
    if ordered and left > 0 and not looking then
      local more = P.from_gear_chests(rec, item, left, to, told)
      left, got = left - more, got + more
    end
    return left, got, looking, why
  end
  local function lacking(item, n)
    if n > 0 and not plain.raw[item] then wants[item] = (wants[item] or 0) + n end
  end
  for _, w in ipairs(list) do lacking(w[1], w[2] - e.get_item_count(w[1])) end
  for _, m in ipairs(plain.mid) do lacking(m[1], m[2]) end
  -- (Each made thing the walk comes to is asked for before it is taken apart, once, for the most it may take; the takes are planned once it is
  -- known how many. What a chest keeps for what it feeds isn't an ingredient to be had.)
  local x = handcraft.expand(e, list, {stock = function(item, used)
    if used or not wants[item] then return 0 end
    local _, got, looking, why = ask(item, wants[item], {}, {}, true)
    if looking and not anyway then short[item], scanning[item] = wants[item], true end
    asked[#asked + 1] = {item = item, got = got, why = why}
    return got
  end})
  if next(scanning) then return fetched, x.crafts, short, scanning end
  for _, item in ipairs(sorted.keys(x.used)) do
    local left, got = ask(item, x.used[item], steps, said, true)
    fetched[item] = got
    if left > 0 then short[item] = left end
  end
  for _, item in ipairs(sorted.keys(x.raw)) do
    local left, n, looking, why = ask(item, x.raw[item], steps, said)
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
      said[#said + 1] = why or (jobs.far_note and jobs.far_note(rec, item, left, true))
    end
  end
  if next(short) then
    for _, a in ipairs(asked) do
      if a.got < wants[a.item] and #said < TOLD then
        said[#said + 1] = a.why or (jobs.far_note and jobs.far_note(rec, a.item, wants[a.item] - a.got, true))
      end
    end
  end
  local told = #said > 0 and table.concat(said, " ") or nil
  if next(short) then return fetched, x.crafts, short, scanning, told end
  if #smelts > 0 and not making.furnace_steps(rec, smelts, steps) then
    for _, s in ipairs(smelts) do short[s.plate] = s.count end
    return fetched, x.crafts, short, scanning, told
  end
  return fetched, x.crafts, nil, nil, told
end

local function ingredients(recipe, count)
  local list = {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * count} end
  end
  return list
end

-- What `count` hand-crafts of `recipe` lack that is being crafted by hand already (the first of them), or nil: it is waited for, not fetched.
function P.coming(rec, recipe, count)
  local list = ingredients(recipe, count)
  for _, w in ipairs(list) do
    if rec.entity.get_item_count(w[1]) < w[2] and crafts.pending(rec, w[1]) then return w[1] end
  end
  for _, m in ipairs(handcraft.expand(rec.entity, list).mid) do
    if crafts.pending(rec, m[1]) then return m[1] end
  end
end

-- For a refusal of `count` crafts that are `short` of something, with a pack that allows none: how many there is enough for, or nil. (Of a
-- shortage behind an ingredient that is made itself, nothing is said.)
local function enough(rec, recipe, count, short)
  local each, n = {}, count
  for _, i in ipairs(ingredients(recipe, 1)) do each[i[1]] = i[2] end
  for item, lacks in pairs(short) do -- (the least of them: the order is no decision)
    n = each[item] and math.min(n, count - math.ceil(lacks / each[item])) or 0
  end
  return n > 0 and handcraft.count(rec.entity, recipe.name) == 0 and "There is enough to be had for " .. n .. ": ask for " .. n .. "." or nil
end

-- The steps that fetch what `count` hand-crafts of `recipe` lack and then craft it, or nil and {item = short} when something can't
-- be had from any source (nothing is reserved then), plus a set of the items whose production view is still being made (not a shortage yet).
-- Nil with no shortage: the craft needs no fetching. `hold`: reserve nothing (the caller will refuse the steps). `ordered`: the
-- owner asked for this craft, so what is still lacking is also taken from the chests they gave for gear (jobs.allowed_chests: the
-- kit chest among them, which supply leaves for arming). Fourth, what to tell of it: with the steps, what comes from where that
-- wouldn't be expected; with a shortage, why the chests holding it were left. `anyway`: the base has been looked through for long enough.
function P.plan(rec, recipe, count, hold, ordered, anyway, part)
  local steps = {}
  local fetched, _, short, scanning, told = bring(rec, ingredients(recipe, count), steps, anyway, ordered)
  if not fetched then return nil end
  if short then
    -- ("Still being looked for" is an answer only for who says so.)
    if next(scanning) and not part then supply.refuse() end
    local less = not next(scanning) and enough(rec, recipe, count, short) or nil
    return nil, short, scanning, less and told and less .. " " .. told or less or told
  end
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

-- The same for things wanted (`list`: {{item, total}}, what the pack holds of each counting): the takes, then every craft it
-- takes, the intermediates first (the game queues by itself only those whose own recipe it would pick); or nil and {item = short}.
-- `ordered`: as P.plan's. `row`: the one row all of it is asked by, where it isn't the craft's. Third: whether that is only not known yet; fourth, why what holds it was left.
function P.plan_list(rec, list, ordered, row)
  local steps = {}
  local fetched, made, short, scanning, told = bring(rec, list, steps, nil, ordered, row)
  if short then return nil, short, next(scanning) ~= nil, told end
  for _, c in ipairs(made or handcraft.expand(rec.entity, list).crafts) do steps[#steps + 1] = {action = "craft", recipe = c[1], count = c[2]} end
  crafts.reserve(rec, "request", fetched or {})
  return steps
end

-- (For the kinds in this folder: a fetch asked again, kind_steps; an order's stock, jobs_chests.)
jobs.fetch_steps = supply.take_steps

return P
