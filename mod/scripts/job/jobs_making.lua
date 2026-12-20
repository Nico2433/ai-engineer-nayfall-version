-- Job part, making: the give/make-steps planner (raw needs, smelting batches, drills fed) and start_making.
local shared = require("scripts.job.jobs_shared")
local sorted = require("scripts.core.sorted")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local sources = require("scripts.knowledge.sources")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local base_supply = require("scripts.production.base_supply")
local jobs_find = require("scripts.job.jobs_find")
local SMELTING = jobs_find.SMELTING
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local snapped = jobs_place_spot.snapped
local jobs_policy = require("scripts.job.jobs_policy")
local HAND_MAX, by_build_order, from_patch, home_of, too_much_by_hand = jobs_policy.HAND_MAX, jobs_policy.by_build_order, jobs_policy.from_patch, jobs_policy.home_of, jobs_policy.too_much_by_hand
local jobs_machines = require("scripts.job.jobs_machines")
local drill_gives, fed_by_drill, making, takeable = jobs_machines.drill_gives, jobs_machines.fed_by_drill, jobs_machines.making, jobs_machines.takeable
local jobs_supply = require("scripts.job.jobs_supply")
local SUPPLY_RADIUS, owned = jobs_supply.SUPPLY_RADIUS, jobs_supply.owned
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local machines_with, stocked = jobs_own_stock.machines_with, jobs_own_stock.stocked

local P = {}

-- The smelting recipe making `item` from something mined by hand near home (iron-plate from iron-ore), if
-- any: Obsidiax has no iron ore to smelt, so its plates aren't planned from ore.
local function smelted_from(rec, item)
  local e = rec.entity
  -- (The game's own filter: the recipes making `item`, by name for the same answer on every peer; a walk over every recipe
  -- of the force read each one's product, 3 ms.)
  local names = sorted.keys(prototypes.get_recipe_filtered{{filter = "has-product-item", elem_filters = {{filter = "name", name = item}}}})
  for _, name in ipairs(names) do
    local r = e.force.recipes[name]
    local p = r and r.prototype.main_product
    if r and r.enabled and p and p.name == item and util.crafted_by(r, SMELTING) and #r.ingredients == 1
      and reach.surface_ok(r.prototype, e.surface)
      and sources.hand_near(e.surface, r.ingredients[1].name, home_of(rec)) then return r end
  end
end

-- The raw materials (name -> count) missing to have `count` of `item`, counted as hand-crafting would use
-- them (intermediates in the inventory first), and how many times `item` itself is hand-crafted (0 when it
-- isn't: then it's one of the raw materials). With `stock` (jobs' `stocked`, base_supply on): what the
-- engineer's own buildings and the force's production hold of the item and of each intermediate is used
-- after what's held and before crafting it, partly too; the third result says how much of each
-- (name -> count) to collect.
local function raw_for(e, item, count, stock)
  local held, extra, raw, times, used = {}, {}, {}, 0, {}
  local handcraft = e.prototype.crafting_categories or {}
  local function need(name, n, top)
    if held[name] == nil then
      held[name] = e.get_item_count(name)
      extra[name] = stock and prototypes.item[name] and stock(name) or 0
    end
    local use = math.min(held[name], n)
    held[name], n = held[name] - use, n - use
    if n > 0 and extra[name] > 0 then
      local take = math.min(extra[name], n)
      extra[name], n = extra[name] - take, n - take
      used[name] = (used[name] or 0) + take
      stock(name, take)
    end
    if n <= 0 then return end
    local recipe = e.force.recipes[name]
    if recipe and recipe.enabled and util.crafted_by(recipe, handcraft) then
      local makes = recipe.products[1].amount or 1
      local t = math.ceil(n / makes)
      if top then times = t end
      for _, i in ipairs(recipe.ingredients) do need(i.name, i.amount * t) end
      held[name] = held[name] + t * makes - n
    else
      raw[name] = (raw[name] or 0) + n
    end
  end
  need(item, count, true)
  return raw, times, used
end

-- "Give me 10 iron plates" or "make me 10 magazines" with none to be had: the steps a player would take.
-- Hand-mined materials are mined; plates are smelted in furnaces of ours nearby that are free (or new ones
-- beside the engineer), two for big orders, with just the coal they burn, each plate's ore in turn fed in
-- batches as it's mined and the plates taken out as they come; then the item is hand-crafted, and a give
-- hands it over. Returns nil and why when something needed can't be mined, smelted or hand-crafted.
local SMELT_BATCH = 50 -- ore per insert: a stone furnace's input slot holds one stack of 50

-- Whether the base can supply `n` of `item`: machines and storage have that many ready, or a furnace or
-- assembler is making it, or a drill feeds a furnace or chest with it.
-- (With base_supply's setting on, what's stocked was counted already (raw_for's `stock`): only the
-- engineer's own buildings making it or fed it by a drill, like an order's starter drills, which the order
-- waits on.)
local function supplied(rec, item, n, exclude)
  local on = base_supply.on()
  local ready, busy = 0, false
  for _, m in ipairs(machines_with(rec, item, nil, exclude)) do
    ready = ready + takeable(m, item)
    busy = busy or making(m, item) ~= nil or fed_by_drill(m, item)
  end
  if on then return busy end
  return ready >= n or busy
end

-- The owner's rule: an order for more than BIG_ORDER of something gets a few drills making it, at least
-- BIG_DRILLS drill-and-furnace pairs (or drills filling chests), so it isn't one burner drill's trickle.
local BIG_ORDER, BIG_DRILLS = 50, 3

-- Furnaces and chests within SUPPLY_RADIUS that a drill feeds `item` to (one per drill pair).
local function drill_fed(e, item, fresh)
  -- (Asked several times in one decision; each asks every furnace and chest nearby whether a drill feeds it.
  -- The answer is kept 60 ticks for this engineer, surface, force and spot, so a big base costs one scan a
  -- second; `fresh`: a one-shot decision (ghost preflight) asks the game.)
  local memo
  local pos = e.position
  if not fresh then
    storage.drill_fed = storage.drill_fed or {} -- (per engineer unit number: {tick, x, y, surface, force, items})
    memo = storage.drill_fed[e.unit_number]
    if not memo or game.tick - memo.tick >= 60 or memo.x ~= pos.x or memo.y ~= pos.y
      or memo.surface ~= e.surface.index or memo.force ~= e.force.index then
      memo = {tick = game.tick, x = pos.x, y = pos.y, surface = e.surface.index, force = e.force.index, items = {}}
      storage.drill_fed[e.unit_number] = memo
      -- (Entries of engineers long gone go.)
      for unit, m in pairs(storage.drill_fed) do
        if game.tick - m.tick > 3600 then storage.drill_fed[unit] = nil end
      end
    end
    if memo.items[item] then return memo.items[item] end
  end
  -- (From the drills: one search, each asked where it drops; a furnace or chest fed by several counts once.)
  local n, seen = 0, {}
  for _, d in ipairs(e.surface.find_entities_filtered{position = e.position, radius = SUPPLY_RADIUS + 8, force = e.force, type = "mining-drill"}) do
    local m = util.drill_target(d)
    if m and m.valid and (smelter.is(m) or m.type == "container") and not seen[m.unit_number]
      and util.distance(m.position, e.position) <= SUPPLY_RADIUS and drill_gives(m, d, item) then
      seen[m.unit_number] = true
      n = n + 1
    end
  end
  if memo then memo.items[item] = n end
  return n
end

-- Returns the steps, or nil, why and (when the base needs drills for it first) the ores to build them for.
-- `drills_ready`: the order's drills were just built for it (autopilot's M.starter), so it never asks for
-- them again: it collects from them, or ends. `exclude`: a unit number never taken from or smelted in (an
-- insert's destination). With base_supply on, what's stocked (the engineer's own buildings, the force's
-- production) of the item and its intermediates is collected first and only the rest planned.
local function make_steps(rec, item, count, player, drills_ready, exclude)
  local e = rec.entity
  local raw, times, used = raw_for(e, item, count, stocked(rec, exclude))
  local steps, smelts, missing, starter = {}, {}, {}, {}
  local names = sorted.keys(used)
  for _, name in ipairs(names) do steps[#steps + 1] = {action = "collect", item = name, count = used[name], exclude = exclude} end
  for name, n in pairs(raw) do
    -- (Mined by hand only from what's near home: iron ore has sources on Nauvis, none on Obsidiax.)
    local minable = sources.hand_near(e.surface, name, home_of(rec))
    -- Something mined near home is mined, not smelted from something else (Lignumis's peat lies about; smelting
    -- it from stromatolite remnants took ten remnants a peat).
    local recipe = not minable and smelted_from(rec, name) or nil
    local runs = recipe and math.ceil(n / (recipe.prototype.main_product.amount or 1))
    -- What would be mined by hand for it: the ore for plates, else the item itself.
    local ore, ore_n = name, n
    if recipe then ore, ore_n = recipe.ingredients[1].name, runs * recipe.ingredients[1].amount end
    -- A big order with fewer than a few drills making it: more drills first, even if the base has some.
    local drills = n > BIG_ORDER and not by_build_order(rec) and from_patch(ore, rec) and BIG_DRILLS or 1
    local short_of_drills = drills > 1 and not drills_ready and drill_fed(e, name) < drills
    if supplied(rec, name, n, exclude) and not short_of_drills then
      steps[#steps + 1] = {action = "collect", item = name, count = n, exclude = exclude, wait = true}
    elseif (recipe or minable) and (short_of_drills or too_much_by_hand(rec, ore, ore_n)) then
      -- Plates come from a drill feeding a furnace, raw ore (or coal, stone) from a drill filling a chest.
      starter[#starter + 1] = {ore = ore, kind = recipe and "pair" or "chest", target = drills, count = ore_n}
    elseif recipe then
      smelts[#smelts + 1] = {recipe = recipe, plate = name, count = n, runs = runs}
    elseif minable then
      steps[#steps + 1] = {action = "mine", name = name, count = n}
    else
      missing[#missing + 1] = name
    end
  end
  if #missing > 0 then
    return nil, "it needs " .. table.concat(missing, ", ") .. ", which can't be mined, smelted or hand-crafted here"
  end
  if #starter > 0 then
    local names = {}
    for _, s in ipairs(starter) do names[#names + 1] = s.ore end
    -- (The drills were built for this order already: never the same drills again.)
    if drills_ready then
      return nil, "the drills built for it don't give enough " .. table.concat(names, " and ") .. " (over " .. HAND_MAX .. " would be mined by hand)"
    end
    return nil, "it takes more " .. table.concat(names, " and ") .. " than is mined by hand (over " .. HAND_MAX ..
      "), and not enough drills make it yet (a big order gets at least " .. BIG_DRILLS .. ")", starter
  end
  if #smelts > 0 then
    local plates, runs = {}, 0
    for _, s in ipairs(smelts) do
      plates[s.plate] = true
      runs = runs + s.runs
    end
    -- Hand-mining is the slow part (about 2 s an ore): a big order gets a second furnace, fed a batch at a
    -- time as the ore is mined, so the smelting keeps up instead of starting once it's all mined.
    local wanted = runs > SMELT_BATCH and 2 or 1
    local furnaces = {} -- {at, proto, stored}
    -- (Only the engineer's own furnaces outside goals' areas: another engineer's goal furnace isn't for
    -- hand-smelting, and its plates aren't taken with ours. Never the insert's destination.)
    local candidates = e.surface.find_entities_filtered{position = e.position, radius = 32, force = e.force, type = smelter.TYPES}
    local res = base_supply.reservations(e.surface)
    local mine = {}
    for _, f in ipairs(candidates) do
      if smelter.is(f) and owned(rec, f) and f.unit_number ~= exclude and not base_supply.reserved(f, res) then mine[#mine + 1] = f end
    end
    candidates = mine
    table.sort(candidates, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
    for _, f in ipairs(candidates) do
      local input, output = f.get_inventory(defines.inventory.crafter_input), f.get_output_inventory()
      local free = output.is_empty()
      for _, stack in ipairs(output.get_contents()) do free = free or plates[stack.name] end
      if input.is_empty() and free and #furnaces < wanted then
        -- Fuel energy already in it: the burning item's rest and what's in its fuel slot.
        local stored = f.burner and f.burner.remaining_burning_fuel or 0
        local fuel = f.get_fuel_inventory()
        for _, stack in ipairs(fuel and fuel.get_contents() or {}) do
          stored = stored + stack.count * prototypes.item[stack.name].fuel_value
        end
        furnaces[#furnaces + 1] = {at = util.pos(f.position), proto = f.prototype, stored = stored}
      end
    end
    local name = e.get_item_count("steel-furnace") > 0 and "steel-furnace" or "stone-furnace"
    local proto = prototypes.entity[name]
    -- New ones a few tiles off (so the engineer isn't standing there), side by side.
    for dx = 3, 15, 2 do
      for _, dy in ipairs({0, 3, -3}) do
        local p = snapped(proto, {x = e.position.x + dx, y = e.position.y + dy}, defines.direction.north)
        local clear = #furnaces < wanted and e.surface.can_place_entity{name = name, position = p, force = e.force}
        for _, f in ipairs(furnaces) do
          if math.abs(f.at.x - p.x) < 2.5 and math.abs(f.at.y - p.y) < 2.5 then clear = false end
        end
        if clear then
          furnaces[#furnaces + 1] = {at = p, proto = proto, stored = 0}
          steps[#steps + 1] = {action = "place", item = name, x = p.x, y = p.y}
        end
      end
    end
    if #furnaces == 0 then return nil, "there's no room nearby for a furnace" end
    -- Just the fuel the smelting burns (a stone furnace: 288 kJ a plate, 4 MJ a coal, so 13.9 plates each),
    -- shared between the furnaces like the ore: the fuel this world gives for it (goals.burner_fuel: coal on
    -- Nauvis, peat on Lignumis), never coal where there's none.
    for _, f in ipairs(furnaces) do
      local burner = f.proto.burner_prototype
      if burner then
        local fuel = goals.burner_fuel(f.proto, e.surface, e.force, home_of(rec))
        if not fuel then
          local ask = goals.fuel_ask(f.proto, e.surface, e.force, home_of(rec))
          return nil, "nothing here burns in a " .. f.proto.name .. (ask and (": it " .. ask) or "")
        end
        local energy = 0
        for _, s in ipairs(smelts) do energy = energy + s.runs * s.recipe.energy / #furnaces end
        local per_tick = f.proto.energy_usage or f.proto.get_max_energy_usage()
        local needed = energy / f.proto.get_crafting_speed() * 60 * per_tick / (burner.effectivity or 1)
        local n = math.ceil((needed - f.stored) / prototypes.item[fuel].fuel_value)
        if n > 0 then steps[#steps + 1] = {action = "insert", x = f.at.x, y = f.at.y, item = fuel, count = n} end
      end
    end
    -- Each plate in turn (a furnace holds one kind of ore): its ore in batches across the furnaces, then
    -- each furnace's plates taken out as they come.
    for _, s in ipairs(smelts) do
      local ore = s.recipe.ingredients[1]
      local each = s.recipe.prototype.main_product.amount or 1
      local share = {}
      local left, i = s.runs, 0
      while left > 0 do
        local batch = math.min(left, SMELT_BATCH)
        local f = furnaces[i % #furnaces + 1]
        steps[#steps + 1] = {action = "insert", x = f.at.x, y = f.at.y, item = ore.name, count = batch * ore.amount, recipe = smelter.by_recipe(f.proto) and s.recipe.name or nil}
        share[f] = (share[f] or 0) + batch
        left, i = left - batch, i + 1
      end
      local due = s.count
      for _, f in ipairs(furnaces) do
        local n = math.min(due, (share[f] or 0) * each)
        if n > 0 then steps[#steps + 1] = {action = "take", x = f.at.x, y = f.at.y, item = s.plate, count = n} end
        due = due - n
      end
    end
  end
  if times > 0 then steps[#steps + 1] = {action = "craft", recipe = item, count = times} end
  steps[#steps + 1] = {action = "give", item = item, count = count, player = player or "owner", made = true}
  return steps
end
M.make_steps = make_steps -- for test-game (give needs a player, which a headless test has none of)

-- An order (give or insert) that needs drills first: the build order builds keep-busy's early base for it
-- (autopilot's M.starter: a drill and furnace or chest per ore, fueled for the order, and a coal loop
-- for a big one), then starts the order itself. Fails, so the AI is told now and doesn't start anything
-- else meanwhile.
local function wait_for_drills(rec, why, ores, order)
  rec.starter = {ores = ores, order = order, since = game.tick}
  local parts, big = {}, false
  for _, s in ipairs(ores) do
    local n = s.target or 1
    big = big or n > 1
    parts[#parts + 1] = (n > 1 and (n .. " drills, each with a ") or "a drill and ") .. (s.kind == "pair" and "furnace" or "chest") .. ", for " .. s.ore
  end
  -- (A coal loop only where the drills burn coal: autopilot's M.starter builds one only then.)
  local loop = big and M.starter_fuel(rec) == "coal"
  -- (`pending`: from a running job's tick this ends the job as pending, not failed: M.tick.)
  error({expected = true, pending = true, message = "Not started yet: " .. why .. ". You're building the drills for it now (" ..
    table.concat(parts, ", ") .. (loop and ", and a coal loop to fuel them" or "") .. ") with no more tool calls, then you do this " ..
    order.kind .. "; you'll get its job_done. Tell your owner in a sentence what you're building (\"I'm building a drill...\", " ..
    "never that the game or anyone else builds it) and start nothing else meanwhile"}, 0)
end
M.wait_for_drills = wait_for_drills

-- Starts making the rest of a give's items as a steps job inside it; false (and job.why, and job.ores when
-- it needs drills first) when it can't.
local function start_making(rec, job)
  local steps, why, ores = make_steps(rec, job.item, job.count, job.player, job.drills_ready)
  if not steps then
    job.why, job.ores = why, ores
    return false
  end
  job.making, job.walk = kinds.steps.start(rec, {steps = steps}), nil
  job.making.label = "Making " .. job.count .. " " .. job.item
  return true
end

P.BIG_DRILLS = BIG_DRILLS
P.BIG_ORDER = BIG_ORDER
P.drill_fed = drill_fed
P.raw_for = raw_for
P.smelted_from = smelted_from
P.start_making = start_making
P.supplied = supplied
P.wait_for_drills = wait_for_drills

return P
