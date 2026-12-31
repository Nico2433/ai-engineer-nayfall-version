-- Job part, making: the give/make-steps planner (raw needs, smelting batches, drills fed) and start_making.
local words = require("scripts.words.init")
local containers = require("scripts.core.containers")
local shared = require("scripts.job.jobs_shared")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local ground = require("scripts.job.ground")
local drills = require("scripts.core.drills")
local rates = require("scripts.core.rates")
local smelter = require("scripts.core.smelter")
local feed = require("scripts.job.feed")
local sources = require("scripts.knowledge.sources")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local base_supply = require("scripts.job.base_supply")
local jobs_find = require("scripts.job.jobs_find")
local craft_queue = require("scripts.crew.crafts")
local stopped = require("scripts.crew.stopped")
local SMELTING = jobs_find.SMELTING
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local snapped = jobs_place_spot.snapped
local jobs_policy = require("scripts.job.jobs_policy")
local HAND_MAX, by_build_order, by_itself, from_patch, home_of, too_much_by_hand = jobs_policy.HAND_MAX, jobs_policy.by_build_order, jobs_policy.by_itself, jobs_policy.from_patch, jobs_policy.home_of, jobs_policy.too_much_by_hand
local jobs_machines = require("scripts.job.jobs_machines")
local drill_gives, fed_by_drill, making = jobs_machines.drill_gives, jobs_machines.fed_by_drill, jobs_machines.making
local jobs_supply = require("scripts.job.jobs_supply")
local SUPPLY_RADIUS, owned = jobs_supply.SUPPLY_RADIUS, jobs_supply.owned
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local stocked = jobs_own_stock.stocked

local P = {}

-- How many of `item` there are without gathering any: in the pack, and what can be had of it (`stock`: stocked, a plan's own).
local function in_store(rec, item, stock)
  return rec.entity.get_item_count(item) + math.max((stock or stocked(rec))(item), 0)
end

-- The smelting recipe making `item` from something there is in store, else mined by hand near home (iron-plate from
-- iron-ore), if any: Obsidiax has no iron ore to smelt, so its plates aren't planned from ore.
local function smelted_from(rec, item, stock)
  local e = rec.entity
  local near
  stock = stock or stocked(rec)
  -- (The game's own filter: the recipes making `item`, by name for the same answer on every peer; a walk over every recipe
  -- of the force read each one's product, 3 ms.)
  local names = sorted.keys(prototypes.get_recipe_filtered{{filter = "has-product-item", elem_filters = {{filter = "name", name = item}}}})
  -- (The furnace says which recipe it takes an ore for, and what comes out of it: a recipe it wouldn't light counts only where
  -- no way to `item` is one it would.)
  local all, lit = {}, {}
  for _, name in ipairs(names) do
    local r = e.force.recipes[name]
    if r and r.enabled and handcraft.gives(r.prototype, item) and util.crafted_by(r, SMELTING) and #r.ingredients == 1
      and reach.surface_ok(r.prototype, e.surface) then
      all[#all + 1] = r
      if smelter.recipe_for(e.force, nil, r.ingredients[1].name) == name then lit[#lit + 1] = r end
    end
  end
  for _, r in ipairs(lit[1] and lit or all) do
    local ore = r.ingredients[1].name
    if in_store(rec, ore, stock) > 0 then return r end
    near = near or (sources.hand_near(e.surface, ore, home_of(rec)) and r or nil)
  end
  return near
end

-- How `n` of the raw material `name` are come by: what isn't mined by hand near home is smelted (`recipe`) from `ore`,
-- `ore_n` of it in `runs` crafts; else it is its own ore. `dig` is what of that isn't in store, so has to be mined.
-- Something mined near home is mined, not smelted from something else (Lignumis's peat lies about; smelting it from
-- stromatolite remnants took ten remnants a peat).
local function raw_source(rec, name, n, stock)
  local e = rec.entity
  local minable = sources.hand_near(e.surface, name, home_of(rec))
  local recipe = not minable and smelted_from(rec, name, stock) or nil
  local ore, ore_n, runs = name, n, nil
  if recipe then ore, ore_n, runs = handcraft.ore_for(recipe.prototype, name, n) end
  -- (The raw material's own stock is off `n` already: raw_for took it.)
  local dig = recipe and math.max(ore_n - in_store(rec, ore, stock), 0) or n
  if recipe and not sources.hand_near(e.surface, ore, home_of(rec)) and dig > 0 then recipe, minable = nil, false end
  return {recipe = recipe, minable = minable, ore = ore, ore_n = ore_n, runs = runs, dig = dig}
end

-- The raw materials (name -> count) missing to have `count` of `item`, counted as hand-crafting would use
-- them (intermediates in the inventory first), and how many times `item` itself is hand-crafted (0 when it
-- isn't: then it's one of the raw materials). With `stock` (jobs' `stocked`): what the engineer's own
-- buildings, the chests given to it and the force's production hold of the item and of each intermediate is used
-- after what's held and before crafting it, partly too; the third result says how much of each
-- (name -> count) to collect.
local function raw_for(e, item, count, stock, back)
  local avail = {}
  for name, k in pairs(back or {}) do avail[name] = e.get_item_count(name) + k end
  local x = handcraft.expand(e, {{item, count}}, {stock = stock, avail = avail})
  local top = x.crafts[#x.crafts]
  local crafts = {} -- what is crafted by name: the item, and before it what the game wouldn't pick by itself
  for _, c in ipairs(x.crafts) do
    if c[3] == 0 or c.other then crafts[#crafts + 1] = c end
  end
  return x.raw, top and top[3] == 0 and top[2] or 0, x.used, crafts
end

-- "Give me 10 iron plates" or "make me 10 magazines" with none to be had: the steps a player would take.
-- Hand-mined materials are mined; plates are smelted in furnaces of ours nearby that are free (or new ones
-- beside the engineer), two for big orders, with just the coal they burn, each plate's ore in turn fed in
-- batches as it's mined and the plates taken out as they come; then the item is hand-crafted, and a give
-- hands it over. Returns nil and why when something needed can't be mined, smelted or hand-crafted.
local SMELT_BATCH = 50 -- ore per insert: a stone furnace's input slot holds one stack of 50

-- Whether more of `item` is on its way in the engineer's own buildings: one is making it or a drill feeds it (an order's starter drills),
-- which the order waits on. (What's stocked was counted already: raw_for's `stock`.)
local function supplied(rec, item, exclude)
  for _, m in ipairs(M.machines_with(rec, item, exclude)) do
    if making(m, item) or fed_by_drill(m, item) then return true end
  end
  return false
end

-- What stands about of `need` of `item`, or else of what it is made of, that the engineer may not take or that is too far off, for the reply of an
-- order that digs, makes or refuses all the same (M.far_note); or nil.
local function not_taken(rec, item, need)
  if not (M.far_note and prototypes.item[item]) then return nil end
  local said = {M.far_note(rec, item, need, true)}
  if #said == 0 then
    local raw = raw_for(rec.entity, item, rec.entity.get_item_count(item) + need)
    for _, name in ipairs(sorted.keys(raw)) do
      if #said < 3 then said[#said + 1] = M.far_note(rec, name, raw[name], true) end
    end
  end
  return #said > 0 and table.concat(said, ". ") or nil
end

M.not_taken = not_taken

-- The owner's rule: an order for more than BIG_ORDER of something gets a few drills making it, at least
-- BIG_DRILLS drill-and-furnace pairs (or drills filling chests), so it isn't one burner drill's trickle.
local BIG_ORDER, BIG_DRILLS = 50, 3

-- Furnaces and chests within SUPPLY_RADIUS, the engineer's own or given to it, that a drill feeds `item` to (one per drill pair).
local function drill_fed(rec, item, fresh)
  local e = rec.entity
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
  local n = 0
  for _, f in ipairs(drills.fed(e.surface, e.force, pos, SUPPLY_RADIUS)) do
    local m, gives = f.machine, false
    if (smelter.is(m) or containers.is_chest(m.type)) and base_supply.its_own(rec, m) then
      for _, d in ipairs(f.drills) do gives = gives or drill_gives(m, d, item) end
    end
    if gives then n = n + 1 end
  end
  if memo then memo.items[item] = n end
  return n
end

-- The furnace to build next for hand smelting, as the item placing it: of those held and not yet `planned` the fastest, else the
-- simplest one that can be had. nil: none.
local function new_furnace(e, planned)
  local items = smelter.burner_items()
  for i = #items, 1, -1 do
    if e.get_item_count(items[i]) > (planned[items[i]] or 0) then return items[i] end
  end
  for _, name in ipairs(items) do
    local recipe = handcraft.named(e, name)
    if handcraft.can(e, recipe) and jobs_find.can_have(e, recipe) then return name end
  end
end

-- Appends to `steps` the smelting of `smelts` ({{recipe, plate, count, runs}, ...}): furnaces, their fuel, the ore in batches and
-- the plates taken out. True, or nil and why. `craft` (job/craft_gather.lua) smelts with these too.
local function furnace_steps(rec, smelts, steps, exclude)
  local e = rec.entity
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
      furnaces[#furnaces + 1] = {at = util.pos(f.position), proto = f.prototype, stored = stored, entity = f}
    end
  end
  local planned = {}
  local item = #furnaces < wanted and new_furnace(e, planned)
  -- New ones a few tiles off (so the engineer isn't standing there), side by side.
  for dx = 3, 15, 2 do
    for _, dy in ipairs({0, 3, -3}) do
      if item and #furnaces < wanted then
        local proto = prototypes.item[item].place_result
        local p = snapped(proto, {x = e.position.x + dx, y = e.position.y + dy}, defines.direction.north)
        local clear = util.can_build(e.surface, e.force, proto.name, p, 0) and not ground.reserved(rec, geometry.footprint(proto, p, 0))
        for _, f in ipairs(furnaces) do
          local apart = (f.proto.tile_width + proto.tile_width) / 2 + 0.5
          if math.abs(f.at.x - p.x) < apart and math.abs(f.at.y - p.y) < apart then clear = false end
        end
        if clear then
          furnaces[#furnaces + 1] = {at = p, proto = proto, stored = 0}
          steps[#steps + 1] = {action = "place", item = item, x = p.x, y = p.y}
          planned[item] = (planned[item] or 0) + 1
          item = #furnaces < wanted and new_furnace(e, planned)
        end
      end
    end
  end
  if #furnaces == 0 then
    if item then return nil, {code = "no_furnace_room"} end
    return nil, {code = "no_furnace"}
  end
  -- Just the fuel the smelting burns (a stone furnace: 288 kJ a plate, 4 MJ a coal, so 13.9 plates each),
  -- shared between the furnaces like the ore: the fuel this world gives for it (goals.burner_fuel: coal on
  -- Nauvis, peat on Lignumis), never coal where there's none.
  for _, f in ipairs(furnaces) do
    local burner = f.proto.burner_prototype
    if burner then
      local fuel = goals.burner_fuel(f.proto, e.surface, e.force, home_of(rec))
      if not fuel then
        local ask = goals.fuel_ask(f.proto, e.surface, e.force, home_of(rec), rec)
        return nil, {code = "nothing_burns", machine = f.proto.name, because = ask}
      end
      local energy = 0
      for _, s in ipairs(smelts) do energy = energy + s.runs * s.recipe.energy / #furnaces end
      local needed = energy / f.proto.get_crafting_speed() * rates.burner_watts(f.proto)
      local n = math.ceil((needed - f.stored) / prototypes.item[fuel].fuel_value)
      local out = n > 0 and f.entity and feed.fuel_out(f.entity, fuel)
      if out then
        -- (Another fuel in its slot, too little of it: taken back, or ours doesn't go in.)
        steps[#steps + 1] = out
        n = math.ceil((needed - f.stored + out.count * prototypes.item[out.item].fuel_value) / prototypes.item[fuel].fuel_value)
      end
      if n > 0 then steps[#steps + 1] = {action = "insert", x = f.at.x, y = f.at.y, item = fuel, count = n} end
    end
  end
  -- Each plate in turn (a furnace holds one kind of ore): its ore in batches across the furnaces, then
  -- each furnace's plates taken out as they come.
  for _, s in ipairs(smelts) do
    local ore = s.recipe.ingredients[1]
    local each = math.max(handcraft.sure(s.recipe.prototype, s.plate), 1)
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
      -- (`smelted`: the ticks until it is out, for one that sets it going and collects it later: combat/ammo_upgrade.lua.)
      if n > 0 then
        steps[#steps + 1] = {action = "take", x = f.at.x, y = f.at.y, item = s.plate, count = n,
          smelted = math.ceil((share[f] or 0) * s.recipe.energy / f.proto.get_crafting_speed() * 60)}
      end
      due = due - n
    end
  end
  return true
end

-- A player's word against drills for an order (`no_drills` true; false takes it back): kept for who said it and for that order, however it is given
-- again: the item for give and insert, the ghosts round there. The last WORDS of them. Returns whether it holds for this one.
local WORDS = 12
local function no_drills(rec, args)
  local e, player = rec.entity, util.asking(rec)
  local who, x, y, r = player and player.index or 0, args.x or e.position.x, args.y or e.position.y, args.radius or 32
  local said = rec.no_drills or {}
  local at
  for i, w in ipairs(said) do
    if w.who == who and (args.item and w.item == args.item or not args.item and not w.item and util.distance(w, {x = x, y = y}) <= w.r + r) then at = i end
  end
  if args.no_drills == nil then return at ~= nil end
  if at then table.remove(said, at) end
  if args.no_drills then
    said[#said + 1] = {who = who, item = args.item, x = x, y = y, r = r}
    if #said > WORDS then table.remove(said, 1) end
  end
  rec.no_drills = said
  return args.no_drills
end

-- What an order lacks, as the thing it takes (never the ore that would be smelted for it), of the drills it would need ({item, need}).
local function short_rows(rec, ores)
  local rows = {}
  for _, s in ipairs(ores) do rows[#rows + 1] = {need = s.need, item = s.item, held = rec.entity.get_item_count(s.item)} end
  return rows
end
local function lacking(rec, ores)
  return words.say({code = "lacking", short = short_rows(rec, ores)})
end
local BY_HAND = words.say({code = "by_hand", max = HAND_MAX})

-- Returns the steps, or nil, why and (when the base needs drills for it first) the ores to build them for; fourth, true when `why` is what to ask
-- its owner first (base_supply.before_drills).
-- `drills_ready`: the order's drills were just built for it (autopilot's M.starter), so it never asks for
-- them again: it collects from them, or ends. `exclude`: a unit number never taken from or smelted in (an
-- insert's destination). What's stocked (the engineer's own buildings, the chests given to it, the force's
-- production) of the item and its intermediates is collected first and only the rest planned.
-- `back` ({[item] = n}): counted as held too (crafts.give_way's question). `no_kit`: the order isn't the owner's, so the kit chest is left.
local function plan_steps(rec, item, count, player, drills_ready, exclude, back, no_kit)
  local e = rec.entity
  local stock = stocked(rec, exclude, false, no_kit)
  local raw, times, used, crafts = raw_for(e, item, count, stock, back)
  local steps, smelts, missing, starter, asks = {}, {}, {}, {}, {}
  local names = sorted.keys(used)
  -- (What the base has or makes comes before drills, and before the few of a big order: supply says. Returns what it said. `planned`: whoever
  -- gave the order has planned the trips for it already, and left out what isn't fetched by now.)
  local function base_first(name, n, planned)
    local how, more = base_supply.before_drills(rec, name, n, not planned and steps or nil, exclude, name ~= item and (count .. " " .. item) or nil)
    if how == "wait" then
      steps[#steps + 1] = {action = "collect", item = name, count = n, exclude = exclude, no_kit = no_kit, wait = true, comes = more}
    elseif how == "ask" then
      asks[#asks + 1] = more
    end
    return how
  end
  for _, name in ipairs(names) do
    steps[#steps + 1] = {action = "collect", item = name, count = used[name], exclude = exclude, no_kit = no_kit}
  end
  for _, name in ipairs(sorted.keys(raw)) do
    local n = raw[name]
    local from = raw_source(rec, name, n, stock)
    local recipe, minable, ore = from.recipe, from.minable, from.ore
    -- A big order with fewer than a few drills making it: more drills first, even if the base has some. (Not with the
    -- ore for all of it in store.)
    local drills = n > BIG_ORDER and from.dig > 0 and not by_itself(rec) and from_patch(ore, rec) and BIG_DRILLS or 1
    local short_of_drills = drills > 1 and not drills_ready and drill_fed(rec, name) < drills
    if supplied(rec, name, exclude) and not short_of_drills then
      steps[#steps + 1] = {action = "collect", item = name, count = n, exclude = exclude, no_kit = no_kit, wait = true}
    elseif (recipe or minable) and (short_of_drills or too_much_by_hand(rec, ore, from.dig)) then
      if not base_first(name, n) then
        -- Plates come from a drill feeding a furnace, raw ore (or coal, stone) from a drill filling a chest.
        starter[#starter + 1] = {ore = ore, kind = recipe and "pair" or "chest", target = drills, count = from.dig > 0 and from.dig or from.ore_n, item = name, need = n}
      end
    elseif recipe then
      smelts[#smelts + 1] = {recipe = recipe, plate = name, count = n, runs = from.runs}
    elseif minable then
      steps[#steps + 1] = {action = "mine", name = name, count = n}
    else
      -- (Nothing here makes it by hand: somebody of the force may have it.)
      local how = not by_itself(rec) and prototypes.item[name] and base_first(name, n, name == item)
      if not how or how == "fetch" and name == item then missing[#missing + 1] = name end
    end
  end
  if #missing > 0 then
    return nil, {code = "no_hand_source", missing = missing}
  end
  if #asks > 0 then return nil, table.concat(asks, ". "), nil, true end
  if #starter > 0 then
    local why = {code = "lacks_ore", short = short_rows(rec, starter), max = HAND_MAX}
    -- (The drills were built for this order already, or a player wants none: never again.)
    if drills_ready then return nil, why end
    why.drills = BIG_DRILLS
    return nil, why, starter
  end
  if #smelts > 0 then
    local ok, why = furnace_steps(rec, smelts, steps, exclude)
    if not ok then return nil, why end
  end
  for _, c in ipairs(times > 0 and crafts or {}) do steps[#steps + 1] = {action = "craft", recipe = c[1], count = c[2], worn = false} end -- (to give away: what it wears stays on)
  steps[#steps + 1] = {action = "give", item = item, count = count, player = player or "owner", made = true}
  return steps
end
-- An order that can't be had while a craft of the kit or keep-busy holds what it lacks: that craft gives way, and it is planned again.
local function make_steps(rec, item, count, player, drills_ready, exclude, no_kit)
  local steps, why, ores, ask = plan_steps(rec, item, count, player, drills_ready, exclude, nil, no_kit)
  if not steps and not by_build_order(rec) and craft_queue.give_way(rec, function(back)
    return plan_steps(rec, item, count, player, drills_ready, exclude, back, no_kit) ~= nil
  end) then
    steps, why, ores, ask = plan_steps(rec, item, count, player, drills_ready, exclude, nil, no_kit)
  end
  return steps, why and words.say(why), ores, ask
end
M.make_steps = make_steps -- for test-game (give needs a player, which a headless test has none of)

-- An order (give or insert) that needs drills first: the build order builds keep-busy's early base for it
-- (autopilot's M.starter: a drill and furnace or chest per ore, fueled for the order, and a coal loop
-- for a big one), then starts the order itself. Fails, so the AI is told now and doesn't start anything
-- else meanwhile.
local function wait_for_drills(rec, why, ores, order)
  -- (Only a player's order: what the engineer does by itself never becomes one, and builds no drills.)
  if by_itself(rec) then util.fail("It can't do this by itself yet: " .. why) end
  rec.starter = {ores = ores, order = order, since = game.tick, asker = util.asker(rec)}
  stopped.moved_on(rec) -- (it is begun, though the call ends as an error: tool/tools.lua's M.run doesn't get to it)
  local parts, big = {}, false
  for _, s in ipairs(ores) do
    local n = s.target or 1
    big = big or n > 1
    parts[#parts + 1] = (n > 1 and (n .. " drills, each with a ") or "a drill and ") .. (s.kind == "pair" and "furnace" or "chest") .. ", for " .. s.item
  end
  -- (A coal loop only where the drills burn coal: autopilot's M.starter builds one only then.)
  local loop = big and M.starter_fuel(rec) == "coal"
  local left = not_taken(rec, order.args.item, order.args.count or 1)
  for _, s in ipairs(left and {} or ores) do left = left or not_taken(rec, s.item, s.need) end
  local a = order.args
  local again = (order.kind == "ghosts" and "build_ghosts" or order.kind) .. " " ..
    helpers.table_to_json({x = a.x, y = a.y, radius = a.radius, name = a.name, item = order.kind ~= "ghosts" and a.item or nil,
      count = order.kind ~= "ghosts" and a.count or nil, no_drills = true})
  -- (The drills are begun when the engineer is free: a job that never ends by itself goes, as it would for the order itself. Else the
  -- drills would be promised with nobody to build them, and every other order refused.)
  local ended = M.drop_where(rec, function(job) return kinds[job.kind].endless end)
  -- (`pending`: from a running job's tick this ends the job as pending, not failed: M.tick.)
  error(util.expected("Not started yet: " .. why .. ". You're building the drills for it now (" ..
    table.concat(parts, ", ") .. (loop and ", and a coal loop to fuel them" or "") .. ") with no more tool calls, then you do this " ..
    order.kind .. "; you'll get its job_done. " .. (ended and ("For it you stop " .. ended.describe .. ": say so, and it can be asked again afterwards. ") or "") ..
    "Tell your owner in a sentence what you're building (\"I'm building a drill...\", " ..
    "never that the game or anyone else builds it) and start nothing else meanwhile. If they want no drills, or say to take it from the base, call " ..
    again .. (left and (". Not taken: " .. left) or ""), {pending = true}), 0)
end
M.wait_for_drills = wait_for_drills

-- Starts making the rest of a give's items as a steps job inside it; false (and job.why, and job.ores when
-- it needs drills first) when it can't.
local function start_making(rec, job)
  local steps, why, ores, ask = make_steps(rec, job.item, job.count, job.player, job.drills_ready, nil, not jobs_policy.owners_order(rec))
  if ask then util.fail("Not started: " .. why) end
  if not steps then
    job.why, job.ores = why, ores
    return false
  end
  job.making, job.walk = kinds.steps.start(rec, {steps = steps}), nil
  job.making.label = "Making " .. job.count .. " " .. job.item
  return true
end

P.no_drills = no_drills
P.lacking = lacking
P.BY_HAND = BY_HAND
P.BIG_DRILLS = BIG_DRILLS
P.BIG_ORDER = BIG_ORDER
P.drill_fed = drill_fed
P.furnace_steps = furnace_steps
P.in_store = in_store
P.raw_for = raw_for
P.raw_source = raw_source
P.smelted_from = smelted_from
P.start_making = start_making
P.supplied = supplied
P.wait_for_drills = wait_for_drills

return P
