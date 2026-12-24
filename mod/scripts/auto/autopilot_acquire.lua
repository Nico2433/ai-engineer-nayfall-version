-- Getting what a step needs: craft, queue the crafting, and get_items (held, made by hand, mined, taken from chests).

local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local crafts_queue = require("scripts.job.crafts")
local goals = require("scripts.production.goals")
local ap_core = require("scripts.auto.autopilot_core")
local supply_given = require("scripts.production.supply_given")
local chest_spare = require("scripts.production.chest_spare")
local stash = require("scripts.auto.stash")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local by_type = require("scripts.core.built")
local poles = require("scripts.knowledge.poles")
local jobs_supply = require("scripts.job.jobs_supply")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local MAX_FAILS = ap_core.MAX_FAILS
local COAL_RESERVE = ap_core.COAL_RESERVE
local STONE_RESERVE = ap_core.STONE_RESERVE
local state = ap_core.state
local ore_under = ap_survey.ore_under
local take = ap_actions.take
local route = ap_actions.route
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

local function craft(rec, recipe, count)
  crafts_queue.order(rec, {recipe = recipe, count = count, by = "autopilot", quiet = true})
end

local function queue(rec, crafts)
  for _, c in ipairs(crafts) do craft(rec, c[1], c[2]) end
end

local ORE_OF = {["iron-plate"] = "iron-ore", ["copper-plate"] = "copper-ore"}

-- The ore lines given up on (MAX_FAILS failed builds) before they were done.
function P.lines_given_up(s)
  return (s.fails.ore_lines or 0) >= MAX_FAILS and not (s.ore_plan and s.ore_plan.done)
end

-- Whether an ore line furnace is making (or holds) these plates or their ore: a line furnace of the other
-- ore, or one ore never reached, doesn't count.
function P.lines_make(w, plate)
  for _, furnace in ipairs(w.line_furnaces) do
    if furnace.get_item_count(plate) > 0 or furnace.get_item_count(ORE_OF[plate]) > 0 then return true end
    local recipe = furnace.get_recipe()
    if recipe and recipe.name == plate then return true end
  end
  return false
end

-- Whether any furnace is making (or holds) these plates.
local function producing(w, plate)
  if (w.count["pair:" .. ORE_OF[plate]] or 0) > 0 or M.lines_make(w, plate) then return true end
  for _, furnace in ipairs(w.furnaces) do
    if furnace.get_item_count(plate) > 0 or furnace.get_item_count(ORE_OF[plate]) > 0 then return true end
  end
  return false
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
  local goal = {kind = "pair", ore = ORE_OF[plate]}
  if e.get_item_count(FURNACE) == 0 and not crafts_queue.busy(rec) then
    if e.get_item_count("stone") < 5 then return mine("stone", 10, "mining stone for a furnace") end
    craft(rec, FURNACE, 1)
  end
  -- (This world's fuel: coal where the map makes it.)
  local fuel_item = goals.fuel_item(e.surface, e.force)
  if e.get_item_count(fuel_item) < 5 then
    if fuel_item == "coal" then return get_coal(rec, w, 15) end
    local action, why = M.obtain(rec, w, fuel_item, 15)
    return action, why or ("needs " .. fuel_item .. " to smelt " .. plate)
  end
  -- A hand-fed furnace of an earlier batch, done and emptied, gets the next one (no drill feeds it).
  for _, f in ipairs(w.orphans) do
    if f.valid and f.get_output_inventory().is_empty() and not smelter.holding(f) then
      local x, y = f.position.x, f.position.y
      return {kind = "steps", describe = "smelting hand-mined " .. goal.ore, args = {steps = {
        {action = "insert", item = fuel_item, count = 5, x = x, y = y},
        {action = "insert", item = goal.ore, count = math.min(math.max(wanted, 10), 50), x = x, y = y},
      }}}
    end
  end
  local p, why = find_spot(rec, w, goal)
  if not p then return nil, why end
  local x, y = p.x, p.y + 2
  return {kind = "steps", describe = "smelting hand-mined " .. goal.ore, spot = p, args = {steps = {
    {action = "place", item = FURNACE, x = x, y = y},
    {action = "insert", item = fuel_item, count = 5, x = x, y = y},
    {action = "insert", item = goal.ore, count = math.min(math.max(wanted, 10), 50), x = x, y = y},
  }}}
end

-- The engineer's own outlets for `ore`: its drills (burner or electric) on this surface that drop into a chest of its own, with that chest. The one
-- list both waiting for an outlet and collecting from it read.
function P.outlets(rec, ore)
  local out, built, surface = {}, rec.built or {}, rec.entity.surface
  for _, entity in pairs(by_type.of(rec, "mining-drill")) do
    if entity.valid and entity.type == "mining-drill" and entity.surface == surface then
      local target = util.drill_target(entity)
      if target and target.valid and target.type == "container" and target.unit_number and built[target.unit_number] == target
          and ore_under(entity) == ore then
        out[#out + 1] = {drill = entity, chest = target}
      end
    end
  end
  return out
end

-- Whether an owned outlet for `ore` is making it: a drill that is working now (fuel in a burner one, power for an electric one), and not for long
-- without the chest's count changing (a bounded wait of 60 s: then the caller mines by hand or builds again).
function P.outlet_productive(rec, ore)
  local s = state(rec)
  s.outlet_wait = s.outlet_wait or {}
  local running, held = false, 0
  local status = defines.entity_status
  for _, o in ipairs(M.outlets(rec, ore)) do
    held = held + o.chest.get_item_count(ore)
    if o.drill.status == status.working then running = true end
  end
  if not running then s.outlet_wait[ore] = nil; return false end
  local w = s.outlet_wait[ore]
  -- (The deadline runs from when the chest's count last changed, across whatever jobs came between: only a change, or the drill stopping, restarts it.)
  if not w or w.held ~= held then
    s.outlet_wait[ore] = {held = held, since = game.tick}
    return true
  end
  return game.tick - w.since <= 3600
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
  if ready > 0 then return route(rec, todo, "collecting " .. plate) end
  local goal = rec.deciding_goal
  if coming and goal and goals.takes_supply(goal) then return nil, "waiting for " .. plate .. " from its supply goal" end
end

-- One job toward the missing raw materials, or nil and what it's waiting for.
local function acquire(rec, w, raw)
  local s, e = state(rec), rec.entity
  if raw.coal then
    local action, why = get_coal(rec, w, raw.coal + 10)
    if action or why then return action, why end
  end
  if raw.stone then
    local todo, got = {}, 0
    for _, chest in ipairs(w.chests) do
      local n = chest.get_item_count("stone")
      if n > 0 and got < raw.stone then todo[#todo + 1] = take(chest, "stone"); got = got + n end
    end
    -- (w.chests are the engineer's own: survey reads rec.built. What they hold is taken even when short;
    -- the rest is mined on the next decision.)
    if got > 0 then return route(rec, todo, "collecting stone") end
    -- Stone comes from an owned drill into a chest while one works (base or not): collected above, waited for here; hand-mined only if there's none.
    if M.outlet_productive(rec, "stone") then return nil, "waiting for stone from the stone drill" end
    local outlet = M.recurring_outlet(rec, w, "stone", raw.stone)
    if outlet then return outlet end
    return mine("stone", math.max(raw.stone, 10), "mining stone", M.search_center(rec))
  end
  if raw.wood then return M.from_drills(rec, w, "wood", raw.wood) or mine("wood", raw.wood, "getting wood", M.search_center(rec)) end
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
    if coming then return nil, coming end
    -- (What an owned drill's furnace already finished of an item that isn't a plate of an ore, bricks: collected first.)
    local finished = wanted and not ORE_OF[plate] and M.from_drills(rec, w, plate, wanted)
    if finished then return finished end
    -- (Any smelting recipe here: what's already smelted is collected even when no more ingredient is left.
    -- Iron and copper plates come from pairs on their ore's patch, or like the rest where there's none.)
    local paired = ORE_OF[plate] and M.ore_patch_near(rec, ORE_OF[plate])
    local recipe = wanted and not paired and not M.minable_near(rec, plate) and M.smelt_recipe(rec, plate, 0, true)
    if wanted and not (paired or recipe) then
      local action, why = M.obtain(rec, w, plate, wanted)
      if action or why then return action, why end
    elseif wanted then
      if not recipe and not producing(w, plate) then return bootstrap(rec, w, plate, wanted) end
      local todo, ready = {}, 0
      -- The ore lines' plate chests first.
      for _, chest in ipairs(w.plate_chests) do
        local n = chest.get_item_count(plate)
        if n > 0 and ready < wanted then todo[#todo + 1] = take(chest, plate, n); ready = ready + n end
      end
      for _, furnace in ipairs(w.furnaces) do
        local n = furnace.get_output_inventory().get_item_count(plate)
        if n > 0 then todo[#todo + 1] = take(furnace); ready = ready + n end
      end
      -- (Fed by hand: whatever is done is taken at once, since maintenance only collects 40 at a time. So is
      -- what a hand-fed furnace with no drill made once nothing smelts these plates any more: a furnace holding
      -- only plates counts as producing, and the engineer waited for it for good.)
      local idle = not recipe and ready > 0 and (w.count["pair:" .. ORE_OF[plate]] or 0) == 0 and not M.lines_make(w, plate)
      for _, furnace in ipairs(idle and w.furnaces or {}) do
        if furnace.get_item_count(ORE_OF[plate]) > 0 or furnace.is_crafting() then idle = false end
      end
      if ready >= wanted or ((recipe or idle) and ready > 0) then return route(rec, todo, "collecting " .. plate) end
      if recipe then
        -- A furnace holding this recipe's ingredient but not smelting it, its output slot taken by something else (plates of an earlier
        -- batch nobody collected): emptied, or it waits for good ("waiting for N more to smelt").
        local ingredient_name = recipe.ingredients[1].name
        for _, furnace in ipairs(w.furnaces) do
          local out = furnace.get_output_inventory()
          if not furnace.is_crafting() and furnace.get_item_count(ingredient_name) > 0 and not out.is_empty() and out.get_item_count(plate) == 0 then
            return route(rec, {take(furnace)}, "emptying a furnace that holds other plates, to smelt " .. plate)
          end
        end
        -- More goes in once what the furnaces hold won't make enough, if there's more to be had.
        local short = wanted - M.smelting(w, plate, recipe)
        if short > 0 then
          local ingredient = recipe.ingredients[1].name
          if M.obtainable(rec, ingredient, 1) then return bootstrap(rec, w, plate, short, recipe) end
          local action, why = M.obtain(rec, w, plate, wanted)
          if action or why then return action, why end
          -- (A plant's product the wild plants no longer give: the goal adds a farm for it, goals' wrapper in cells.decide.)
          rec.starved = {item = ingredient, tick = game.tick, rate = wanted}
          return nil, "needs " .. ingredient .. " to smelt " .. plate .. ", and there's none within " .. M.sources.REACH .. " tiles"
        end
      elseif not s.base_done then
        -- Still smelting: stock up meanwhile (while the base goes up; after that, wood is collected instead).
        if e.get_item_count("coal") < COAL_RESERVE then return get_coal(rec, w, COAL_RESERVE) end
        if e.get_item_count("stone") < STONE_RESERVE then return mine("stone", STONE_RESERVE, "mining stone") end
      end
      return nil, "waiting for " .. (wanted - ready) .. " more " .. plate .. " to smelt"
    end
  end
  local other = rest[1] or next(raw)
  -- (A fuel that only a machine burning it makes: that cycle, with the one thing that starts it.)
  local c = rec.fuel_cycle
  if c and game.tick - c.tick < 600 and raw[c.item] then return nil, c.text end
  if other then return nil, "needs " .. other .. ", which can't be made yet" end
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
  for _, list in ipairs({M.memory.chests(rec, "build"), M.memory.chests(rec, "storage"), stash.chests(rec, state(rec)), supply_given.list(rec)}) do
    for _, c in ipairs(list) do
      if not listed[c.unit_number] then listed[c.unit_number] = true; given[c.unit_number] = true; sources[#sources + 1] = c end
    end
  end
  for _, goal in ipairs(goals.list(rec.id)) do
    for _, out in ipairs(goal.products and goal.block and goal.block.outputs or {}) do
      local chest = out.chest and e.surface.find_entities_filtered{name = CHEST, force = e.force, position = out.chest, radius = 0.5}[1]
      if chest then sources[#sources + 1] = chest end
    end
    -- (A farm's harvest chest, farm.lua.)
    local f = not (opts and opts.no_harvest) and goal.farm and goal.farm.site and not M.seed_pending(rec) and goal.farm.site
    local chest = f and e.surface.find_entities_filtered{type = "container", force = e.force, position = f.chest, radius = 0.5}[1]
    if chest then sources[#sources + 1] = chest; farm_of[chest.unit_number] = goal end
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
  return sources, farm_of, wait, given
end

-- How many of an item a build can have without crafting or gathering, past what's held: in get_items' own chests and,
-- with its setting on, the force's production (0 there until it has been looked through: P.looking).
function P.to_hand(rec)
  local sources, _, _, given = item_sources(rec)
  local skip, spare = {}, chest_spare.counter(rec)
  for _, chest in ipairs(sources) do skip[chest.unit_number] = true end
  return function(item)
    local n = 0
    for _, chest in ipairs(sources) do n = n + spare(chest, item, given[chest.unit_number], true) end
    if M.base.on() then n = n + M.base.available(rec, item, "normal", skip) end
    return n
  end
end
poles.stock = P.to_hand

-- Whether a decision should wait for the force's production to be looked through: only an idle engineer's, only where
-- there's more than one pole to choose between (what's in chests decides it), and not for ever.
function P.looking(rec)
  if rec.job or not M.base.on() or not poles.a_choice(rec.entity.force) or M.base.ready(rec) then
    rec.base_look = nil
    return false
  end
  rec.base_look = rec.base_look or game.tick
  return game.tick - rec.base_look <= jobs_supply.SUPPLY_SCAN_TICKS
end

-- How long what a trip takes stays the job's (the trip), and how long after all of it is in the pack (the job's steps
-- use it): meanwhile it isn't spare for the standing kit (defense_ammo's surplus_ok).
local FETCH_TRIP, FETCH_USE = 3600, 600
local function fetching(rec, items)
  local s = state(rec)
  local f = s.fetched and game.tick < s.fetched.till and s.fetched or {items = {}}
  for name in pairs(items) do f.items[name] = true end
  f.till = game.tick + FETCH_TRIP
  s.fetched = f
end

-- Past this many of one ingredient, more chests aren't counted: each one looked at is checked for what it feeds.
local PLENTY = 1000

-- Gather for and queue the crafts of `list`; returns nil, nil once it's all in the inventory. What the
-- mall's chests (goals.add_mall) and the storage chests (stash.lua) hold is taken from there first
-- instead of being hand-crafted or mined.
-- `opts.no_harvest`: not from farms' harvest chests (the owner's goal products; build_ghosts).
local function get_items(rec, w, list, label, opts)
  local e = rec.entity
  local todo, taking = {}, {}
  local sources, farm_of, wait, given = item_sources(rec, opts, list)
  local spare, trips, planned = chest_spare.counter(rec), {}, {}
  -- What `chest` still has for this trip, and putting `n` of it on the trip. What's on `list` is a part.
  local parts = {}
  for _, item in ipairs(list) do parts[item[1]] = true end
  local function left(chest, name)
    return spare(chest, name, given[chest.unit_number], parts[name]) - (planned[chest.unit_number .. name] or 0)
  end
  local function fetch(chest, name, n)
    local key = chest.unit_number .. name
    if not planned[key] then trips[#trips + 1] = {chest = chest, item = name, key = key} end
    planned[key] = (planned[key] or 0) + n
    taking[name] = (taking[name] or 0) + n
  end
  for _, chest in ipairs(sources) do
    for _, item in ipairs(list) do
      local n = item[2] - e.get_item_count(item[1]) - (taking[item[1]] or 0)
      if n > 0 then n = math.min(left(chest, item[1]), n) end
      if n > 0 then
        fetch(chest, item[1], n)
        -- (What a farm's chest gave to the machines: counted on its goal.)
        local fg = farm_of[chest.unit_number]
        if fg then fg.farm.carried = (fg.farm.carried or 0) + n end
      end
    end
  end
  -- What the rest is made of, from the given chests, the highest level first (steel, then the plates it's smelted from, then
  -- their ore). Only when something is missing: what the pack can make, it makes.
  local rest = {}
  for _, item in ipairs(list) do rest[#rest + 1] = {item[1], item[2] - (taking[item[1]] or 0)} end
  local short = handcraft.expand(e, rest)
  if next(short.raw) and not short.unknown then
    local function stock(name, n)
      local sum = 0
      for _, chest in ipairs(sources) do
        if sum >= (n or PLENTY) then break end
        if given[chest.unit_number] then
          local have = math.max(0, left(chest, name))
          if n then
            have = math.min(have, n - sum)
            if have > 0 then fetch(chest, name, have) end
          end
          sum = sum + have
        end
      end
      return sum
    end
    local want, avail = rest, {}
    for _ = 1, 3 do
      local raw = handcraft.expand(e, want, {stock = stock, avail = avail}).raw
      want = {}
      for _, name in ipairs(sorted.keys(raw)) do
        local recipe = M.smelt_recipe(rec, name, 0, true)
        if recipe then
          want[#want + 1] = {recipe.ingredients[1].name, math.ceil(raw[name] / M.makes(recipe, name)) * recipe.ingredients[1].amount}
        end
      end
      if not next(want) then break end
    end
  end
  for _, t in ipairs(trips) do todo[#todo + 1] = take(t.chest, t.item, planned[t.key]) end
  if #todo > 0 then
    local job = route(rec, todo, "taking what's needed from the mall and storage")
    job.describe = label .. ": " .. job.describe
    fetching(rec, taking)
    return job, nil, true
  end
  if wait then return nil, label .. ": " .. wait, true end
  local raw, crafts, unknown = plan_crafts(rec.entity, list)
  -- (Which recipe isn't known for a few ticks: neither gathered nor crafted by a guess.)
  if unknown then return nil, label .. ": seeing what can be had here", true end
  -- What it's made of, from the same chests: nothing else takes a given chest's plates to craft with.
  if next(raw) then
    local parts = {}
    for _, mid in ipairs(handcraft.expand(e, list, {depth = 9}).mid) do parts[#parts + 1] = mid end
    for _, name in ipairs(sorted.keys(raw)) do parts[#parts + 1] = {name, raw[name]} end
    local taking = {}
    for _, chest in ipairs(sources) do
      for _, part in ipairs(parts) do
        local n = math.min(chest.get_item_count(part[1]), math.ceil(part[2]) - (taking[part[1]] or 0))
        if n > 0 then
          todo[#todo + 1] = take(chest, part[1], n)
          taking[part[1]] = (taking[part[1]] or 0) + n
        end
      end
    end
    if #todo > 0 then
      local job = route(rec, todo, "taking what it's made of from the mall and storage")
      job.describe = label .. ": " .. job.describe
      fetching(rec, taking)
      return job, nil, true
    end
  end
  -- Then the force's production (base_supply, its map setting on): the items themselves, then what they're
  -- crafted from, before crafting and gathering.
  if M.base.on() then
    local action, why = M.from_base(rec, list, raw)
    if action or why then
      if action then
        action.describe = label .. ": " .. action.describe
        fetching(rec, {[action.args.item] = true})
      end
      return action, why and (label .. ": " .. why) or nil, true
    end
  end
  if next(raw) then
    local action, why = acquire(rec, w, raw)
    if action then action.describe = label .. ": " .. action.describe end
    return action, why and (label .. ": " .. why) or nil, true
  end
  if #crafts > 0 then
    -- (Held, the orders would be refused without a word, and what needs them would start without them.)
    if crafts_queue.held(rec) then return nil, label .. ": hand crafting is stopped until you ask me for something again", true end
    if crafts_queue.busy(rec) then return nil, label .. ": waiting for crafting", true end
    queue(rec, crafts)
    -- (Refused, or the game can't start it: said, not waited for in silence.)
    if not crafts_queue.busy(rec) then
      return nil, label .. ": crafting " .. crafts[1][1] .. " doesn't start (crafting is stopped, its parts are set aside, or the game can't chain it)", true
    end
  end
  local f = state(rec).fetched
  if f then f.till = math.min(f.till, game.tick + FETCH_USE) end
  return nil, nil, false
end

get_items = crafts_queue.for_builds(get_items)
P.get_items = get_items -- (maintenance, above, asks for fuel with it)

-- get_items' turn at the force's production (base_supply.lua, its map setting on): what's short of `list`
-- itself, then the hand-crafted intermediates it's made of, then its raw materials (`raw`, by name), the
-- first the base has past its floors becomes one trip (a `supply` job), then the build order decides again.
-- Nil, why while the base is still being looked through; nil, nil when it has none of them.
function P.from_base(rec, list, raw)
  local e = rec.entity
  local main = e.get_main_inventory()
  local order, seen = {}, {}
  local function add(name, n)
    if n > 0 and not seen[name] and prototypes.item[name] then
      seen[name] = true
      order[#order + 1] = {name, n}
    end
  end
  for _, item in ipairs(list) do add(item[1], item[2] - e.get_item_count(item[1])) end
  -- (Intermediates counted as plan_crafts does: what's held is used first.)
  for _, mid in ipairs(handcraft.expand(e, list, {depth = 9}).mid) do add(mid[1], mid[2]) end
  local names = sorted.keys(raw)
  for _, name in ipairs(names) do add(name, raw[name]) end
  if #order == 0 then return nil end
  for _, want in ipairs(order) do
    if not main or main.get_insertable_count({name = want[1], quality = "normal"}) > 0 then
      local src, scanning = M.base.find(rec, want[1], "normal", want[2])
      if scanning then return nil, "looking through the base for " .. order[1][1] end
      if src then
        -- (`all`: the whole of it, for one that goes round several sources in one errand.)
        return {kind = "supply", args = {item = want[1], count = math.min(want[2], src.avail), trips = 1, all = want[2]},
          describe = "taking " .. want[1] .. " from the base"}
      end
    end
  end
end

function P.init(facade) M = facade end
P.craft = craft
P.queue = queue
P.get_items = get_items
return P
