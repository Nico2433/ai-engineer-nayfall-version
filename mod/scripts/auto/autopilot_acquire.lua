-- Getting what a step needs: craft, queue the crafting, and get_items (held, made by hand, mined, taken from chests).

local classes = require("scripts.words.classes")
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local facade = require("scripts.job.jobs_shared").facade
local smelter = require("scripts.core.smelter")
local feed = require("scripts.job.feed")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local crafts_queue = require("scripts.crew.crafts")
local goals = require("scripts.production.goals")
local ap_core = require("scripts.auto.autopilot_core")
local supply_given = require("scripts.job.supply_given")
local supply = require("scripts.job.supply")
local chest_spare = require("scripts.job.chest_spare")
local choice = require("scripts.knowledge.supply_choice")
local put_away = require("scripts.core.put_away")
local base_supply = require("scripts.job.base_supply")
local stash = require("scripts.production.stash")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local by_type = require("scripts.core.built")
local feeders = require("scripts.core.feeders")
local containers = require("scripts.core.containers")
local poles = require("scripts.knowledge.poles")
local FURNACE = ap_core.FURNACE
local MAX_FAILS = ap_core.MAX_FAILS
local COAL_RESERVE = ap_core.COAL_RESERVE
local STONE_RESERVE = ap_core.STONE_RESERVE
local state = ap_core.state
local ore_under = ap_survey.ore_under
local take = ap_actions.take
local round = ap_actions.round
local mine = ap_actions.mine
local from_stock = ap_actions.from_stock
local get_coal = ap_actions.get_coal
local find_spot = ap_layout.find_spot
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Getting what a step needs

-- What's missing to have `list` ({{item, count}, ...}) in the inventory: raw materials to gather (item ->
-- count) and the crafts to queue ({recipe, times}), in order. Crafting uses intermediates from the
-- inventory first, as a player's does (a drill takes a furnace you hold), so they're counted in the same order.
local function plan_crafts(e, list)
  local x = handcraft.expand(e, list)
  local crafts = {}
  -- (The game queues the other intermediates itself, by its own choice of recipe: where an item has several, it may say it
  -- can't, with all of it at hand. Then every step is queued, ingredients first.)
  local stepwise = false
  if not next(x.raw) then
    for _, c in ipairs(x.crafts) do
      if c[3] == 0 and handcraft.count(e, c[1]) < c[2] then stepwise = true end
    end
  end
  for _, c in ipairs(x.crafts) do
    if stepwise or c[3] == 0 or c.other then crafts[#crafts + 1] = c end
  end
  return x.raw, crafts, x.unknown
end

P.plan_crafts = plan_crafts -- (job/craft_gather.lua: what a craft request fetches)

local function craft(rec, recipe, count, by)
  crafts_queue.order(rec, {recipe = recipe, count = count, by = by or "autopilot", quiet = true})
end

local function queue(rec, crafts, by)
  for _, c in ipairs(crafts) do craft(rec, c[1], c[2], by) end
end

local ORE_OF = {["iron-plate"] = "iron-ore", ["copper-plate"] = "copper-ore"}
P.ORE_OF = ORE_OF

-- The ore lines given up on (MAX_FAILS failed builds) before they were done.
function P.lines_given_up(s)
  return (s.fails.ore_lines or 0) >= MAX_FAILS and not (s.ore_plan and s.ore_plan.done)
end

-- Whether a furnace is making these plates, or has the ore to go on with. Plates it holds are stock, not production.
local function makes(furnace, plate)
  if util.held(furnace, ORE_OF[plate]) > 0 then return true end
  local recipe = furnace.is_crafting() and furnace.get_recipe()
  return recipe and recipe.name == plate or false
end

-- How many of `furnaces` make these plates.
local function making(furnaces, plate)
  local n = 0
  for _, furnace in ipairs(furnaces) do
    if makes(furnace, plate) then n = n + 1 end
  end
  return n
end

-- Whether an ore line furnace is making these plates: a line furnace of the other ore, or one ore never reached,
-- doesn't count, nor one with ore but no fuel (a raid cut the coal: the pairs that made the plates to mend it were taken up).
function P.lines_make(w, plate)
  for _, furnace in ipairs(w.line_furnaces) do
    if makes(furnace, plate) and not smelter.stalled(furnace) then return true end
  end
  return false
end

-- Whether anything is making these plates.
local function producing(w, plate)
  return (w.count["pair:" .. ORE_OF[plate]] or 0) > 0 or M.lines_make(w, plate) or making(w.furnaces, plate) > 0
end
P.producing = producing -- (for test:lines-race)

-- No furnace makes these plates (the starting drill is gone): a furnace fed by hand, where the pair's
-- furnace goes, so a drill joins it once there are plates for one. Anything else smelted (`recipe`: gold
-- plates from ore off Lignumis's stromatolites) goes into a furnace fed by hand near home (M.hand_smelt).
local function bootstrap(rec, w, plate, wanted, recipe)
  -- (Plates the base has anywhere beat digging their ore.)
  local stored, looking = from_stock(rec, plate, wanted)
  if stored or looking then return stored, looking end
  if recipe then return M.hand_smelt(rec, w, plate, wanted, recipe) end
  local e = rec.entity
  -- (The pair goes up again before ore is dug by hand for anything but its own parts.)
  local back = not w.pairing and M.pair_for(rec, w, ORE_OF[plate])
  if back then
    w.pairing = true
    local action = M.put_back(rec, w, back)
    w.pairing = nil
    if action or crafts_queue.busy(rec) then return action, "putting back the " .. back.label end
  end
  local goal = {kind = "pair", ore = ORE_OF[plate]}
  if not prototypes.item[FURNACE] then return nil, "no stone furnace in this game to smelt " .. plate .. " by hand" end
  if e.get_item_count(FURNACE) == 0 and not crafts_queue.busy(rec) then
    if util.held(e, "stone") < 5 then return mine("stone", 10, "mining stone for a furnace") end
    craft(rec, FURNACE, 1)
  end
  -- (This world's fuel: coal where the map makes it.)
  local fuel_item = goals.work_fuel(e, 5)
  -- A hand-fed furnace of an earlier batch, done and emptied, gets the next one (no drill feeds it).
  local orphan
  for _, f in ipairs(w.orphans) do
    if f.valid and f.get_output_inventory().is_empty() and not smelter.holding(f) then orphan = f break end
  end
  -- (What this batch burns; of the earlier batch's furnace, what it still lacks: feed.lacking.)
  local smelt = prototypes.recipe[plate]
  local batch = math.min(wanted, 50)
  local runs = smelt and math.ceil(batch / smelt.ingredients[1].amount)
  local lit = smelt and feed.batch(prototypes.entity[FURNACE], smelt, runs, fuel_item) or util.PRIME_FUEL
  local add, out = lit, nil
  if orphan and smelt then
    add, out = feed.lacking(orphan, feed.joules(orphan.prototype, smelt, runs), fuel_item)
    add = math.min(add, lit)
  elseif orphan then
    out = feed.fuel_out(orphan, fuel_item)
  end
  if e.get_item_count(fuel_item) < add then
    if fuel_item == "coal" then return get_coal(rec, w, 15) end
    local action, why = M.obtain(rec, w, fuel_item, 15)
    return action, why or ("needs " .. fuel_item .. " to smelt " .. plate)
  end
  if orphan then
    local x, y = orphan.position.x, orphan.position.y
    local steps = {out}
    if add > 0 then steps[#steps + 1] = {action = "insert", item = fuel_item, count = add, x = x, y = y} end
    steps[#steps + 1] = {action = "insert", item = goal.ore, count = batch, x = x, y = y}
    return {kind = "steps", describe = "smelting hand-mined " .. goal.ore, args = {steps = steps}}
  end
  local p, why = find_spot(rec, w, goal)
  if not p then return nil, why end
  local x, y = p.x, p.y + 2
  return {kind = "steps", describe = "smelting hand-mined " .. goal.ore, spot = p, args = {steps = {
    {action = "place", item = FURNACE, x = x, y = y},
    {action = "insert", item = fuel_item, count = lit, x = x, y = y},
    {action = "insert", item = goal.ore, count = math.min(wanted, 50), x = x, y = y},
  }}}
end

-- How long a wait may come no nearer before what it waits for is looked at again.
local STALL = 3 * 3600

-- The one rule for every wait here: whether `what` is still to be waited for, `have` (how far it has got) having changed
-- within `limit` ticks. Whatever said it was coming is believed that long, then it is got another way.
local function still_coming(rec, what, have, limit)
  local s = state(rec)
  s.waits = s.waits or {}
  local w = s.waits[what]
  if not w or w.have ~= have or game.tick - w.asked > STALL then
    w = {have = have, since = game.tick}
    s.waits[what] = w
  end
  w.asked = game.tick
  return game.tick - w.since <= (limit or STALL)
end
P.still_coming = still_coming

-- The engineer's own outlets for `ore`: its drills (burner or electric) on this surface that drop into a chest of its own, with that chest. The one
-- list both waiting for an outlet and collecting from it read.
function P.outlets(rec, ore)
  local out, built = {}, rec.built or {}
  for _, entity in pairs(by_type.of(rec, "mining-drill")) do
    if entity.valid then
      local target = util.drill_target(entity)
      if target and target.valid and containers.is_chest(target.type) and target.unit_number and built[target.unit_number] == target
          and ore_under(entity) == ore and not M.base.barred(rec, target) then
        out[#out + 1] = {drill = entity, chest = target}
      end
    end
  end
  return out
end

-- Whether an owned outlet for `ore` is making it: a drill that is working now (fuel in a burner one, power for an electric one), and not for long
-- without the chest's count changing (a bounded wait of 60 s: then the caller mines by hand or builds again).
function P.outlet_productive(rec, ore)
  local running, held = false, 0
  local status = defines.entity_status
  for _, o in ipairs(M.outlets(rec, ore)) do
    held = held + o.chest.get_item_count(ore)
    if o.drill.status == status.working then running = true end
  end
  local what = "outlet:" .. ore
  if not running then
    local s = state(rec)
    if s.waits then s.waits[what] = nil end
    return false
  end
  return still_coming(rec, what, held, 3600)
end

-- `plate` from the output chests of the goals added to supply it: a job taking what they hold, or (second) what a goal short
-- of it waits for while their machines are at work.
function P.supplied(rec, plate, wanted)
  local chests, coming = goals.supply_chests(rec, plate)
  local todo, ready = {}, 0
  for _, chest in ipairs(chests) do
    local n = math.min(chest.get_item_count(plate), wanted - ready)
    if n > 0 then todo[#todo + 1] = take(chest, plate, n); ready = ready + n end
  end
  if ready > 0 then return round(rec, todo, "collecting " .. plate, {collects = true}) end
  local goal = rec.deciding_goal
  if coming and goal and goals.takes_supply(goal) then return nil, "waiting for " .. plate .. " from its supply goal" end
end

-- THE answer to whether `rec`'s getting has a way to the raw thing `item` besides what its chests and the base hold
-- (jobs.to_hand): the ways `acquire` below goes. Asked while planning (jobs.bill_lacks, the ghosts job) and where
-- `acquire` gives up, so the two can't differ. (Not reach.makeable, which asks what a factory could make: a furnace line
-- takes a smelt of two things, the engineer by hand one.)
-- `left(name)`: how many of `name` are still free for a smelt, in the pack and the chests (a bill's other parts take
-- theirs first), and left(name, n) takes them; nil: all of them.
function P.can_gather(rec, item, n, left, depth)
  depth = depth or 0
  if M.minable_near(rec, item) or goals.farms_of(rec, item)[1] then return true end
  if ORE_OF[item] and M.ore_patch_near(rec, ORE_OF[item]) then return true end -- (drill and furnace pairs)
  if M.outlets(rec, item)[1] then return true end
  local chests, coming = goals.supply_chests(rec, item)
  if chests[1] or coming then return true end
  if supply.find(rec, item, "normal", n, {row = "can_gather"}) then return true end -- (fetched from farther off: from_stock)
  for _, from in ipairs(M.reach.spoils_into(item)) do
    if M.obtainable(rec, from, depth + 1) then return true end
  end
  -- (Smelted by hand: enough of what it's smelted from, held or in the chests, or a way to that. One plate held isn't forty.)
  local recipe = depth < 4 and M.smelt_recipe(rec, item, 0, true)
  if not recipe then return false end
  local ingredient, count = handcraft.ore_for(recipe, item, n)
  local have = left and left(ingredient) or rec.entity.get_item_count(ingredient) + M.to_hand(rec)(ingredient)
  if left then left(ingredient, math.max(0, math.min(count, have))) end
  count = count - have
  return count <= 0 or M.can_gather(rec, ingredient, count, left, depth + 1)
end

-- What the sweep brings of `plate`: out of a furnace that doesn't keep it for what it feeds (a belt, a machine), and the plate chests.
local function sweepable(spare, furnace, plate)
  local n = furnace.get_output_inventory().get_item_count(plate)
  return n > 0 and spare(furnace, plate, true) > 0 and n or 0
end

-- Fewer left in a line furnace aren't worth the walk: it would go round a line for a plate or two at each.
local LEFT_WORTH = 5

-- Whether nothing takes a line furnace's plates any more: no loader, and no arm with the power to (a raid took the plant or the
-- arm). They lie there as stock, however many the arm would keep while it ran.
local function left_in(furnace)
  local arms, loaders = feeders.taking(furnace)
  if loaders[1] then return false end
  for _, arm in ipairs(arms) do
    local status = arm.status
    if status ~= defines.entity_status.no_power and status ~= defines.entity_status.no_fuel then return false end
  end
  return true
end

-- What of `name` the sweep has ready nearer than `within`.
local function swept_ready(rec, w, spare, name, within)
  local at, sum = rec.entity.position, 0
  for _, chest in ipairs(w.plate_chests or {}) do
    if util.distance(chest.position, at) < within then sum = sum + chest.get_item_count(name) end
  end
  for _, furnace in ipairs(w.furnaces or {}) do
    if util.distance(furnace.position, at) < within then sum = sum + sweepable(spare, furnace, name) end
  end
  return sum
end

-- One job toward the missing raw materials, or nil, what it's waiting for and, where that is plates still to come, {code = "smelting",
-- item, n = how many more, where known}.
local function acquire(rec, w, raw)
  local s, e = state(rec), rec.entity
  -- (A fuel ready where the fuel drills put it, whatever it is: the loops' spare, a belt line's feeder. Coal's: get_coal.)
  for _, name in ipairs(sorted.keys(raw)) do
    if name ~= "coal" then
      if rec.fuel_loops and name == goals.fuel_item(e.surface, e.force) then
        local action, why = get_coal(rec, w, raw[name], name)
        if action or why then return action, why end
      end
      local feeder = M.feeder_fuel(rec, name, raw[name])
      if feeder then return feeder end
    end
  end
  if raw.coal then
    local action, why = get_coal(rec, w, raw.coal + 10)
    if action or why then return action, why end
  end
  if raw.stone then
    local todo, got = {}, 0
    for _, chest in ipairs(w.chests) do
      local n = util.held(chest, "stone")
      if n > 0 and got < raw.stone then todo[#todo + 1] = take(chest, "stone"); got = got + n end
    end
    -- (w.chests are the engineer's own: survey reads rec.built. What they hold is taken even when short;
    -- the rest is mined on the next decision.)
    if got > 0 then return round(rec, todo, "collecting stone", {collects = true}) end
    -- Stone comes from an owned drill into a chest while one works (base or not): collected above, waited for here; hand-mined only if there's none.
    if M.outlet_productive(rec, "stone") then return nil, "waiting for stone from the stone drill" end
    local outlet, looking = M.recurring_outlet(rec, w, "stone")
    if outlet or looking then return outlet, looking end
    return mine("stone", math.max(raw.stone, 10), "mining stone", M.search_center(rec))
  end
  if raw.wood then
    local action = M.from_drills(rec, w, "wood", raw.wood)
    if action then return action end
    return mine("wood", raw.wood, "getting wood", M.search_center(rec))
  end
  -- Plates, and anything else: mined by hand where it's found nearby, else smelted from what can be got
  -- (one ingredient, in a furnace), else spoiled from something that can be (M.obtain).
  -- (Iron and copper first, then the rest by name, so every game picks the same.)
  local order, rest = {"iron-plate", "copper-plate"}, {}
  for item in pairs(raw) do
    if not ORE_OF[item] and item ~= "coal" and item ~= "stone" and item ~= "wood" then rest[#rest + 1] = item end
  end
  table.sort(rest)
  for _, item in ipairs(rest) do order[#order + 1] = item end
  for _, plate in ipairs(order) do
    local wanted = raw[plate]
    local supplied, coming
    if wanted then supplied, coming = P.supplied(rec, plate, wanted) end
    if supplied then return supplied end
    if coming and still_coming(rec, "supply:" .. plate, e.get_item_count(plate)) then return nil, coming end
    -- (What an owned drill's furnace already finished of an item that isn't a plate of an ore, bricks: collected first.)
    local finished = wanted and not ORE_OF[plate] and M.from_drills(rec, w, plate, wanted)
    if finished then return finished end
    -- (What isn't a plate of an ore, steel, comes from a store farther off before it's smelted by hand; those: bootstrap.)
    if wanted and not ORE_OF[plate] then
      local stored, looking = from_stock(rec, plate, wanted, {home = M.search_center(rec)})
      if stored or looking then return stored, looking end
    end
    -- (Any smelting recipe here: what's already smelted is collected even when no more ingredient is left.
    -- Iron and copper plates come from pairs on their ore's patch, or like the rest where there's none.)
    local paired = ORE_OF[plate] and M.ore_patch_near(rec, ORE_OF[plate])
    local recipe = wanted and not paired and not M.minable_near(rec, plate) and M.smelt_recipe(rec, plate, 0, true)
    if wanted and not (paired or recipe) then
      local action, why = M.obtain(rec, w, plate, wanted)
      if action or why then return action, why end
    elseif wanted then
      local made = not recipe and producing(w, plate)
      local todo, ready = {}, 0
      -- The ore lines' plate chests first.
      for _, chest in ipairs(w.plate_chests) do
        local n = chest.get_item_count(plate)
        if n > 0 and ready < wanted then todo[#todo + 1] = take(chest, plate, n); ready = ready + n end
      end
      local spare = chest_spare.counter(rec)
      for _, furnace in ipairs(w.furnaces) do
        local n = sweepable(spare, furnace, plate)
        if n > 0 then todo[#todo + 1] = take(furnace); ready = ready + n end
      end
      -- (Only as many as make up what's short: a line has a score of them, far apart.)
      for _, furnace in ipairs(w.line_furnaces) do
        local n = ready < wanted and furnace.get_output_inventory().get_item_count(plate) or 0
        if n >= LEFT_WORTH and left_in(furnace) then todo[#todo + 1] = take(furnace); ready = ready + n end
      end
      -- (Fed by hand: whatever is done is taken at once, since maintenance only collects 40 at a time. So is
      -- what is left once nothing makes these plates any more.)
      if ready >= wanted or (not made and ready > 0) then return round(rec, todo, "collecting " .. plate, {collects = true}) end
      local still = still_coming(rec, "smelt:" .. plate, ready + (ORE_OF[plate] and making(w.furnaces, plate) or 0))
      if not recipe and not (made and still) then
        if ready > 0 then return round(rec, todo, "collecting " .. plate, {collects = true}) end
        return bootstrap(rec, w, plate, wanted)
      end
      if recipe then
        -- A furnace holding this recipe's ingredient but not smelting it, its output slot taken by something else (plates of an earlier
        -- batch nobody collected): emptied, or it waits for good ("waiting for N more to smelt").
        local ingredient_name = recipe.ingredients[1].name
        for _, furnace in ipairs(w.furnaces) do
          local out = furnace.get_output_inventory()
          if not furnace.is_crafting() and furnace.get_item_count(ingredient_name) > 0 and not out.is_empty() and out.get_item_count(plate) == 0 then
            return round(rec, {take(furnace)}, "emptying a furnace that holds other plates, to smelt " .. plate)
          end
        end
        -- More goes in once what the furnaces hold won't make enough, if there's more to be had.
        local short = wanted - (still and M.smelting(w, plate, recipe) or 0)
        if short > 0 then
          local ingredient = recipe.ingredients[1].name
          -- (No ore of it here: the plates the base has farther off all the same, as the bill counts them.)
          local stored, looking
          if ORE_OF[plate] then stored, looking = from_stock(rec, plate, short) end
          if stored or looking then return stored, looking end
          if M.obtainable(rec, ingredient, 1) then return bootstrap(rec, w, plate, short, recipe) end
          local action, why = M.obtain(rec, w, plate, wanted)
          if action or why then return action, why end
          -- (A plant's product the wild plants no longer give: the goal adds a farm for it, goals' wrapper in cells.decide.)
          rec.starved = {item = ingredient, tick = game.tick, rate = wanted}
          return nil, "needs " .. ingredient .. " to smelt " .. plate .. ", and there's none within " .. M.sources.REACH .. " tiles"
        end
      elseif not s.base_done then
        -- Still smelting: stock up meanwhile (while the base goes up; after that, wood is collected instead).
        local fuel_item = goals.work_fuel(e, COAL_RESERVE)
        if prototypes.item[fuel_item] and e.get_item_count(fuel_item) < COAL_RESERVE then
          if fuel_item == "coal" then return get_coal(rec, w, COAL_RESERVE) end
          local action = M.obtain(rec, w, fuel_item, COAL_RESERVE)
          if action then return action end
        end
        if prototypes.item.stone and e.get_item_count("stone") < STONE_RESERVE then return mine("stone", STONE_RESERVE, "mining stone") end
      end
      return nil, "waiting for " .. (wanted - ready) .. " more " .. plate .. " to smelt", {code = "smelting", item = plate, n = wanted - ready}
    end
  end
  local other = rest[1] or next(raw)
  for _, name in ipairs(rest) do
    if not M.can_gather(rec, name, raw[name]) then other = name break end
  end
  -- (A fuel that only a machine burning it makes: that cycle, with the one thing that starts it.)
  local c = rec.fuel_cycle
  if c and game.tick - c.tick < 600 and raw[c.item] then return nil, c.text end
  if other then
    local text = "needs " .. other .. ", which can't be made yet"
    -- (What a goal that waits on this is asked about, with the parts get_items was after: autopilot_decide's goal_work.)
    rec.unmade = {text = text, tick = game.tick}
    return nil, text
  end
end

-- The chests a build takes from, in order, the goals whose harvest chests are among them, what it waits for, and which were
-- given to the engineer (by unit number): those are taken from for what its parts are made of too, not only for the parts.
local function item_sources(rec, opts, wanted)
  local e = rec.entity
  local farm_of, listed, given = {}, {}, {}
  -- The owner's designated chests first (memory.lua: what it builds with, then spare storage), then its own, then every
  -- other chest it was given (supply_given: a remembered place's, a ping's). The two roles are named for the order, and
  -- because supply_given leaves out one that stands in the kit's row.
  local sources = {}
  -- (A farm's harvest chest that isn't for this: not as one of its own buildings either.)
  local withheld = {}
  local stored = stash.chests(rec, state(rec))
  for _, list in ipairs({M.memory.chests(rec, "build"), M.memory.chests(rec, "storage"), stored, supply_given.list(rec)}) do
    for _, c in ipairs(list) do
      if not (list == stored and M.base.barred(rec, c)) and not listed[c.unit_number] then listed[c.unit_number] = true; given[c.unit_number] = true; sources[#sources + 1] = c end
    end
  end
  for _, goal in ipairs(goals.here(rec)) do
    for _, out in ipairs(goal.products and goal.block and goal.block.outputs or {}) do
      local chest = out.chest and util.standing_type(e.surface, e.force, containers.CHEST_TYPES, out.chest, 0.5)
      if chest and not M.base.barred(rec, chest) then sources[#sources + 1] = chest end
    end
    -- (A farm's harvest chest, farm.lua: a source, or withheld where this isn't for it, then not as an own building either.)
    local farm = goal.farm and goal.farm.site
    local chest = farm and util.standing_type(e.surface, e.force, containers.CHEST_TYPES, farm.chest, 0.5)
    if chest and ((opts and opts.no_harvest) or M.seed_pending(rec)) then
      withheld[chest.unit_number] = true
    elseif chest and not M.base.barred(rec, chest) then
      sources[#sources + 1] = chest; farm_of[chest.unit_number] = goal
    end
  end
  -- (What this goal counts on another goal for: from that goal's chests.)
  local wait
  if opts and opts.counted then
    local chests
    chests, wait = goals.counted_chests(rec, opts.counted, wanted)
    for _, c in ipairs(chests) do
      if not listed[c.unit_number] then listed[c.unit_number] = true; sources[#sources + 1] = c end
    end
  end
  return sources, farm_of, wait, given, withheld
end

-- How many of `item` its own building `m` has for a part (supply's row `own_parts`): none of one its work leaves alone or an
-- order had it put in (for its own work: `by`, a player whose order it is, takes that too), else what is past what it keeps for
-- what it feeds. The taking's (get_items) and the count's (to_hand).
local function own_gives(rec, spare, m, item, by)
  if base_supply.barred(rec, m) or not by and put_away.holds(rec, m, item) then return 0 end
  return spare(m, item, true)
end

-- Whether the `item` an order had put into `chest` stays there: its own works leave it (`by`: whose order it is; nil: its own).
local function left_put(rec, chest, item, by)
  return not by and put_away.holds(rec, chest, item)
end

-- How many of an item a build can have without crafting or gathering, past what's held: in get_items' own chests and buildings and,
-- with its setting on, the force's production (by the index until it has been looked through: supply.by_index). And, as a second
-- answer, P.can_gather of `rec`, for who asks both (the bills). The same for a part and for what one is made of: get_items fetches both.
function P.to_hand(rec, by)
  local sources, _, _, given, withheld = item_sources(rec)
  local skip, spare = {}, chest_spare.counter(rec)
  for _, chest in ipairs(sources) do skip[chest.unit_number] = true end
  -- (An own building is counted once, as its own: never among the force's, as in the taking.)
  -- (What an order put away is left out of the force's too.)
  local function apart(item)
    return setmetatable({}, {__index = function(_, unit)
      local at = rec.put_away and rec.put_away[unit]
      return skip[unit] or by_type.own(rec, unit) or at ~= nil and at.chest.valid and left_put(rec, at.chest, item, by)
    end})
  end
  -- (Its own buildings that aren't among those, asked as get_items asks them next.)
  local others, look = {}, {}
  for _, set in ipairs({skip, withheld}) do
    for unit in pairs(set) do others[unit] = true end
  end
  return function(item)
    local n = 0
    for _, chest in ipairs(sources) do
      local have = not left_put(rec, chest, item, by) and spare(chest, item, given[chest.unit_number], true) or 0
      if have > 0 and M.base.going(rec, chest, item, have, have) then n = n + have end
    end
    for _, src in ipairs(supply.where(rec, {item = item, need = math.huge, row = "own_parts", exclude = others, most = true, look = look}).lines) do
      n = n + math.max(0, math.min(src.avail, own_gives(rec, spare, src.entity, item, by)))
    end
    -- (And the force's production as far as the view reads, landing pads wherever; by the index until looked through. Not its far chests.)
    local left_out = apart(item)
    return n + M.base.available(rec, item, "normal", left_out) + supply.by_index(rec, item, "normal", left_out)
  end, function(item, n, left) return M.can_gather(rec, item, n, left) end
end
poles.stock = P.to_hand

-- Whether a decision should wait for the force's production to be looked through: only an idle engineer's, only where
-- there's more than one pole to choose between (what's in chests decides it), and not for ever.
function P.looking(rec)
  if rec.job or not poles.a_choice(rec.entity.force) or M.base.ready(rec) then
    return false
  end
  return not supply.look_over(rec)
end

-- What stands about of what `list` is short of that it may not take, said with why it can't be had (jobs' not_taken); looked for once in
-- LEFT_TICKS, for the first of them.
local LEFT_TICKS = 600
local function left_there(rec, list)
  local s, item, need = state(rec), nil, nil
  for _, want in ipairs(list) do
    local lacks = want[2] - rec.entity.get_item_count(want[1])
    if not item and lacks > 0 then item, need = want[1], lacks end
  end
  if not item then return "" end
  local kept = s.left_there
  if not (kept and kept.item == item and game.tick - kept.tick < LEFT_TICKS) then
    kept = {item = item, tick = game.tick, text = facade.not_taken(rec, item, need)}
    s.left_there = kept
  end
  return kept.text and (". Not taken: " .. kept.text) or ""
end

-- Past this many of one ingredient, more chests aren't counted: each one looked at is checked for what it feeds.
local PLENTY = 1000
local OWN_LOOKS = 4 -- times its own buildings are asked for one item in one decision (supply_choice.lua says which)

-- Gather for and queue the crafts of `list`; returns nil, nil once it's all in the inventory. What the
-- mall's chests (goals.add_mall) and the storage chests (stash.lua) hold is taken from there first
-- instead of being hand-crafted or mined.
-- `opts.no_harvest`: not from farms' harvest chests (the owner's goal products; build_ghosts).
local function get_items(rec, w, list, label, opts)
  local e = rec.entity
  local todo, taking = {}, {}
  local sources, farm_of, wait, given, withheld = item_sources(rec, opts, list)
  local spare, trips, planned = chest_spare.counter(rec), {}, {}
  -- What `chest` still has for this trip, and putting `n` of it on the trip. What's on `list` is a part.
  local parts = {}
  for _, item in ipairs(list) do parts[item[1]] = true end
  local by = opts and opts.by
  local function left(chest, name)
    if left_put(rec, chest, name, by) then return 0 end
    return spare(chest, name, given[chest.unit_number], parts[name]) - (planned[chest.unit_number .. name] or 0)
  end
  local function fetch(chest, name, n)
    local key = chest.unit_number .. name
    if not planned[key] then trips[#trips + 1] = {chest = chest, item = name, key = key} end
    planned[key] = (planned[key] or 0) + n
    taking[name] = (taking[name] or 0) + n
  end
  -- What `chest` would give of `name` on this trip, one far off only what is worth the walk.
  local function gives(chest, name)
    local n = left(chest, name)
    return n > 0 and M.base.going(rec, chest, name, n, n) and n or 0
  end
  -- Puts up to `n` of `name` on the trip out of `from`, the chests supply_choice.lua says; each(chest, count) for every one. How many.
  local function bring(name, n, from, each)
    local cands, got = {}, 0
    for _, chest in ipairs(from) do
      local have, p = gives(chest, name), chest.position
      if have > 0 then cands[#cands + 1] = {chest = chest, unit = chest.unit_number, avail = have, x = p.x, y = p.y, lag = 0} end
    end
    for _, c in ipairs((choice.pick(cands, n, e.position))) do
      local k = math.min(c.avail, n - got)
      if k > 0 then
        fetch(c.chest, name, k)
        if each then each(c.chest, k) end
        got = got + k
      end
    end
    return got
  end
  for _, item in ipairs(list) do
    local n = item[2] - e.get_item_count(item[1]) - (taking[item[1]] or 0)
    if n > 0 then
      bring(item[1], n, sources, function(chest, k)
        -- (What a farm's chest gave to the machines: counted on its goal.)
        local fg = farm_of[chest.unit_number]
        if fg then fg.farm.carried = (fg.farm.carried or 0) + k end
      end)
    end
  end
  -- Then what its own buildings hold, as an order's takes ask (supply's tier 1), each keeping what it feeds, a belt or a loader
  -- too. Not its furnaces the sweep empties (acquire, below: one way for one thing), nor what an order had it put in a chest.
  for _, chest in ipairs(sources) do withheld[chest.unit_number] = true end
  for _, furnace in ipairs(w.furnaces or {}) do withheld[furnace.unit_number] = true end -- (a caller's own `w` may lack the lists)
  put_away.prune(rec)
  local function own_left(m, name) return math.max(0, own_gives(rec, spare, m, name, opts and opts.by) - (planned[m.unit_number .. name] or 0)) end
  local function own_lines(name)
    return supply.where(rec, {item = name, need = math.huge, row = "own_parts", exclude = withheld, most = true}).lines
  end
  local function own_stops(name, n, exclude) return supply.plan(rec, name, "normal", n, {row = "own_parts", exclude = exclude}) end
  for _, item in ipairs(list) do
    local used = {}
    for unit in pairs(withheld) do used[unit] = true end
    -- (Once more when what those keep for what they feed leaves it short.)
    for _ = 1, OWN_LOOKS do
      local n = item[2] - e.get_item_count(item[1]) - (taking[item[1]] or 0)
      local stops = n > 0 and own_stops(item[1], n, used) or {}
      if not stops[1] then break end
      for _, src in ipairs(stops) do
        used[src.unit] = true
        local m = src.entity
        local have = math.min(n, src.avail, own_gives(rec, spare, m, item[1], opts and opts.by) - (planned[m.unit_number .. item[1]] or 0))
        -- (A craft on the spot beats a walk that brings less than it costs.)
        local far = util.distance(m.position, e.position)
        if have > 0 and far > base_supply.FAR_TILES * have then
          -- (From what is held, and what lies ready nearer: the sweep's, and the given chests'. All that is still short of the whole list
          -- must come out of those, the rest of this item too: the same plates don't make two things.)
          local want = {}
          for _, x in ipairs(list) do want[#want + 1] = {x[1], x[2] - (taking[x[1]] or 0)} end
          local made = handcraft.expand(e, want, {avail = {}, stock = function(name)
            local sum = swept_ready(rec, w, spare, name, far)
            for _, chest in ipairs(sources) do
              if given[chest.unit_number] and util.distance(chest.position, e.position) < far then sum = sum + math.max(0, left(chest, name)) end
            end
            for _, src in ipairs(own_lines(name)) do
              if util.distance(src.entity.position, e.position) < far then sum = sum + math.min(src.avail, own_left(src.entity, name)) end
            end
            return sum
          end})
          if not next(made.raw) and not made.unknown then have = 0 end
        end
        if have > 0 then
          fetch(m, item[1], have)
          n = n - have
        end
      end
    end
  end
  -- (`opts.least`: not worth walking to the chests for fewer than this; what is got another way is asked for in full.)
  if opts and opts.least and #trips > 0 then
    local sum = 0
    for _, t in ipairs(trips) do sum = sum + planned[t.key] end
    if sum < opts.least then trips, taking, planned = {}, {}, {} end
  end
  -- What the rest is made of, from the given chests and then its own buildings, the highest level first (steel, then the plates it's smelted from, then
  -- their ore). Only when something is missing: what the pack can make, it makes.
  local rest = {}
  for _, item in ipairs(list) do rest[#rest + 1] = {item[1], item[2] - (taking[item[1]] or 0)} end
  -- (The bill is walked up to five times below, nothing changing what is held before the last: the walks share their answers.)
  local look = handcraft.looks(e)
  local short = look(handcraft.expand, e, rest)
  if next(short.raw) and not short.unknown then
    local shown = {}
    for _, chest in ipairs(sources) do if given[chest.unit_number] then shown[#shown + 1] = chest end end
    -- (What is listed comes out of its own buildings above or not at all: the walk there was weighed there.)
    local function own_too(name) return not parts[name] end
    local function stock(name, n)
      if n then
        local got = bring(name, n, shown)
        for _, src in ipairs(own_too(name) and got < n and own_stops(name, n - got, withheld) or {}) do
          local k = math.min(n - got, src.avail, own_left(src.entity, name))
          if k > 0 then
            fetch(src.entity, name, k)
            got = got + k
          end
        end
        return got
      end
      local sum = 0
      for _, chest in ipairs(shown) do
        if sum >= PLENTY then break end
        sum = sum + gives(chest, name)
      end
      for _, src in ipairs(own_too(name) and sum < PLENTY and own_lines(name) or {}) do sum = sum + math.min(src.avail, own_left(src.entity, name)) end
      return sum
    end
    local want, avail = rest, {}
    for _ = 1, 3 do
      local raw = look(handcraft.expand, e, want, {stock = stock, avail = avail}).raw
      want = {}
      for _, name in ipairs(sorted.keys(raw)) do
        local recipe = look(M.smelt_recipe, rec, name, 0, true)
        if recipe then
          want[#want + 1] = {handcraft.ore_for(recipe, name, raw[name])}
        end
      end
      if not next(want) then break end
    end
  end
  for _, t in ipairs(trips) do
    local visit = take(t.chest, t.item, planned[t.key])
    visit.step.upto = supply.upto(rec, t.chest, t.item)
    todo[#todo + 1] = visit
  end
  if #todo > 0 then
    local job, left = round(rec, todo, "taking what's needed from its chests and buildings", {collects = true})
    if not job then return nil, left and (label .. ": " .. left), true end
    job.describe = label .. ": " .. job.describe
    return job, nil, true
  end
  if wait then
    local have = 0
    for _, item in ipairs(list) do have = have + e.get_item_count(item[1]) end
    if still_coming(rec, "counted:" .. label, have) then return nil, label .. ": " .. wait, true end
  end
  local raw, crafts, unknown = look(plan_crafts, rec.entity, list)
  -- (Which recipe isn't known for a few ticks: neither gathered nor crafted by a guess.)
  if unknown then return nil, label .. ": seeing what can be had here", true end
  -- Then the force's production (base_supply, its map setting on): the items themselves, then what they're
  -- crafted from, before crafting and gathering.
  -- (Its own before the base's: what the sweep has all of isn't looked for there.)
  local function own(name) return swept_ready(rec, w, spare, name, math.huge) end
  local from, looking = look(M.from_base, rec, list, raw, own, by)
  if from then
    from.describe = label .. ": " .. from.describe
    return from, nil, true
  elseif looking then
    -- (A look through the base is over in moments: who has something else to do meanwhile can tell it from a long wait.)
    state(rec).base_look_at = game.tick
    return nil, label .. ": " .. looking, true
  end
  if next(raw) then
    local action, why, wait_code = acquire(rec, w, raw)
    why = why and words.say(why) -- (joined to words below, until this file's reasons are codes)
    if action then action.describe = label .. ": " .. action.describe end
    local unmade = rec.unmade
    if why and unmade and unmade.tick == game.tick and classes.mentions(why, unmade.text) then
      unmade.bill = {}
      for _, item in ipairs(list) do unmade.bill[item[1]] = (unmade.bill[item[1]] or 0) + item[2] end
    end
    -- (No way to it, not a wait.)
    local starved = rec.starved
    why = why and words.say(why) -- (joined to words below, until this file's reasons are codes)
    if why and (unmade and unmade.tick == game.tick or starved and starved.tick == game.tick) then why = why .. left_there(rec, list) end
    return action, why and (label .. ": " .. why) or nil, true, wait_code
  end
  if #crafts > 0 then
    -- (Held, the orders would be refused without a word, and what needs them would start without them.)
    if crafts_queue.held(rec) then return nil, label .. ": hand crafting is stopped until you ask me for something again", true end
    -- (`opts.urgent`: this can't wait behind growth's crafts - it goes ahead of them, as upkeep's do.)
    local urgent = opts and opts.urgent and "upkeep" or nil
    if crafts_queue.busy(rec) and not (urgent and crafts_queue.preempts(rec, urgent)) then return nil, label .. ": waiting for crafting", true end
    queue(rec, crafts, urgent)
    -- (Refused, or the game can't start it: said, not waited for in silence.)
    if not crafts_queue.busy(rec) then
      return nil, label .. ": crafting " .. crafts[1][1] .. " doesn't start (crafting is stopped, its parts are set aside, or the game can't chain it)", true
    end
  end
  return nil, nil, false
end

get_items = crafts_queue.for_builds(get_items)
P.get_items = get_items -- (maintenance, above, asks for fuel with it)

function P.init(facade) M = facade end
P.craft = craft
P.queue = queue
P.get_items = get_items
return P
