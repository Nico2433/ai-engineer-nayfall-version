-- What a craft fetches before it is made, for `craft` and for what `clear` makes: each ingredient the pack lacks is asked of
-- job/supply.lua, row `craft` (its own work) or `craft_order` (somebody asked: supply_decide says what that one may besides) before it is taken apart into raw materials, and those are asked of it too. One steps job: a take per
-- source, then the craft. What is fetched is reserved for the request (crew/crafts.lua), so the automatic crafts can't spend it before
-- the craft runs. What none of them has but can be smelted from ore they do have is smelted first, as `give` does (jobs_making); `craft`
-- doesn't mine.
local sorted = require("scripts.core.sorted")
local crafts = require("scripts.crew.crafts")
local supply = require("scripts.job.supply")
local words = require("scripts.words.init")
local handcraft = require("scripts.core.handcraft")
local making = require("scripts.job.jobs_making")
local jobs = require("scripts.job.jobs")

local P = {}

-- THE way what a craft is made of is come by (`list`: {{item, total}}, what the pack holds counting): the takes, appended to `steps`, and the
-- smelting of the plates the base hasn't got. `by`: who asked for it (nil: its own work), which chooses the row (supply_decide). Returns what is fetched, the crafts it leaves
-- (handcraft.expand's), what is short (nil: nothing), which of those is still being looked for, and what there is to say. Nil: the pack has it all.
local TOLD = 3 -- places named in one refusal
local function bring(rec, list, steps, anyway, by, row)
  local e = rec.entity
  -- (Asked by somebody: what the orders waiting already hold isn't in the pack for this one.)
  local free = {}
  for item, n in pairs(by and crafts.waiting_uses(rec) or {}) do free[item] = math.max(0, e.get_item_count(item) - n) end
  local function unheld()
    local avail = {}
    for item, n in pairs(free) do avail[item] = n end -- (into a table: the order is no matter)
    return avail
  end
  local plain = handcraft.expand(e, list, {avail = unheld()})
  if not next(plain.raw) then return nil end
  local fetched, short, scanning, smelts = {}, {}, {}, {}
  local ore_used, said, wants, asked = {}, {}, {}, {}
  -- (What comes out of the kit chest is said only when it is taken: a refusal takes nothing.)
  local of_kit = {}
  local function drop_kit()
    for i = #said, 1, -1 do
      if of_kit[said[i]] then table.remove(said, i) end
    end
  end
  -- (The takes of `n` of an item, onto `to`: what is left, how many come, whether the base is still being looked through, why one was refused.)
  local function ask(item, n, to, told)
    local before = #to
    local left, got, looking, why, stops, no = supply.take_steps(rec, item, n, to, {anyway = anyway, row = row or "craft", part = true, by = by})
    if stops then told[#told + 1] = item .. " from " .. stops .. " far chests." end
    local kit = 0
    for i = before + 1, #to do
      if to[i].from_kit then kit = kit + to[i].count end
    end
    if kit > 0 then
      local note = kit .. " " .. item .. " from the kit chest."
      told[#told + 1], of_kit[note] = note, true
    end
    return left, got, looking, why or words.made(no)
  end
  local function lacking(item, n)
    if n > 0 and not plain.raw[item] then wants[item] = (wants[item] or 0) + n end
  end
  for _, w in ipairs(list) do lacking(w[1], w[2] - (free[w[1]] or e.get_item_count(w[1]))) end
  for _, m in ipairs(plain.mid) do lacking(m[1], m[2]) end
  -- (Each made thing the walk comes to is asked for before it is taken apart, once, for the most it may take; the takes are planned once it is
  -- known how many.)
  local x = handcraft.expand(e, list, {avail = unheld(), stock = function(item, used)
    if used or not wants[item] then return 0 end
    local _, got, looking, why = ask(item, wants[item], {}, {})
    if looking and not anyway then short[item], scanning[item] = wants[item], true end
    asked[#asked + 1] = {item = item, got = got, why = why}
    return got
  end})
  if next(scanning) then return fetched, x.crafts, short, scanning end
  for _, item in ipairs(sorted.keys(x.used)) do
    local left, got = ask(item, x.used[item], steps, said)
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
      -- (A caller's `row` holds for the ore too: what may not be taken isn't smelted. The furnace is then fed from the pack.)
      local free, takes = making.in_store(rec, ore) - (ore_used[ore] or 0), {}
      if row then
        local lacks = ore_n - math.max(e.get_item_count(ore) - (ore_used[ore] or 0), 0)
        local still, _, _, no = ask(ore, math.max(lacks, 0), takes, said)
        free, why = ore_n - still, why or no
      end
      if free >= ore_n then
        for _, step in ipairs(takes) do steps[#steps + 1] = step end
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
    drop_kit()
    for _, a in ipairs(asked) do
      if a.got < wants[a.item] and #said < TOLD then
        said[#said + 1] = a.why or (jobs.far_note and jobs.far_note(rec, a.item, wants[a.item] - a.got, true))
      end
    end
  end
  local told = #said > 0 and table.concat(said, " ") or nil
  -- (With something else short too: what can be smelted is, for a caller that takes the takes as far as they go, P.partly.)
  if #smelts > 0 and not making.furnace_steps(rec, smelts, steps) then
    for _, s in ipairs(smelts) do short[s.plate] = s.count end
    drop_kit()
    told = said[1] and table.concat(said, " ") or nil
  end
  if next(short) then return fetched, x.crafts, short, scanning, told end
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

-- (`row`: the one row all of it is asked by, where the asker's own holds rather than the craft's.)
-- The steps that fetch what `count` hand-crafts of `recipe` lack and then craft it, or nil and {item = short} when something can't
-- be had from any source (nothing is reserved then), plus a set of the items whose production view is still being made (not a shortage yet).
-- Nil with no shortage: the craft needs no fetching. `hold`: reserve nothing (the caller will refuse the steps). `ordered`: the
-- owner asked for this craft, so what is still lacking is also taken from the kit chest (which supply
-- leaves for arming otherwise). Fourth, what to tell of it: with the steps, what comes from where that
-- wouldn't be expected; with a shortage, why the chests holding it were left. `anyway`: the base has been looked through for long enough.
-- With a shortage, fifth and sixth: the takes and the smelting as far as they go, and what they fetch, for who digs the rest itself
-- (kind_place).
function P.plan(rec, recipe, count, hold, ordered, anyway, part, row)
  local steps = {}
  local fetched, _, short, scanning, told = bring(rec, ingredients(recipe, count), steps, anyway, ordered and rec.owner or ordered == false and "ai" or nil, row)
  if not fetched then return nil end
  if short then
    -- ("Still being looked for" is an answer only for who says so.)
    if next(scanning) and not part then supply.refuse() end
    local less = not next(scanning) and enough(rec, recipe, count, short) or nil
    return nil, short, scanning, less and told and less .. " " .. told or less or told, steps, fetched
  end
  if not hold then crafts.reserve(rec, "request", fetched) end
  steps[#steps + 1] = {action = "craft", recipe = recipe.name, count = count}
  return steps, nil, nil, told
end

-- The same for things wanted (`list`: {{item, total}}, what the pack holds of each counting): the takes, then every craft it
-- takes, the intermediates first (the game queues by itself only those whose own recipe it would pick); or nil and {item = short}.
-- `ordered`: as P.plan's. `row`: the one row all of it is asked by, where it isn't the craft's. Third: whether that is only not known
-- yet; fourth, why what holds it was left.
function P.plan_list(rec, list, ordered, row, hold)
  local steps = {}
  local fetched, made, short, scanning, told = bring(rec, list, steps, nil, ordered and rec.owner or nil, row)
  if short then return nil, short, next(scanning) ~= nil, told end
  for _, c in ipairs(made or handcraft.expand(rec.entity, list).crafts) do steps[#steps + 1] = {action = "craft", recipe = c[1], count = c[2]} end
  if not hold then crafts.reserve(rec, "request", fetched or {}) end
  return steps
end

-- (For the kinds in this folder: a fetch asked again, kind_steps; an order's stock, jobs_chests.)
jobs.fetch_steps = supply.take_steps
-- (For a blueprint's bill and observe's ghosts: what a take would bring, so what they promise is what the job fetches.)
jobs.have = supply.have

return P
