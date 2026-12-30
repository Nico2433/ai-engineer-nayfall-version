-- What is there from outside on an engineer's surface, the one owner of it: what of an item stands where it may be taken (carried,
-- its own and given chests, the force's production and landing pads), and what keeps coming to a pad from a platform, measured from
-- the pods that landed, never promised. Nothing here starts a shipment.
local by_type = require("scripts.core.built")
local core_proto = require("scripts.core.proto")
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local gone = require("scripts.core.gone")
local locate = require("scripts.core.where")
local handcraft = require("scripts.core.handcraft")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local piped = require("scripts.production.piped_column")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.job.base_supply")
local supply_given = require("scripts.job.supply_given")
local supply = require("scripts.job.supply")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local lines = require("scripts.production.lines")
local news = require("scripts.crew.news")
local ledger = require("scripts.knowledge.goals_ledger")
local kits = require("scripts.production.goal_kit")
local power = require("scripts.knowledge.power")
local M = {}

M.WINDOW = 108000 -- ticks of arrivals a rate is measured over (30 minutes)
local BATCH = 600 -- pods landing this close together are one delivery

local function data()
  storage.outside = storage.outside or {arrivals = {}, asked = {}}
  return storage.outside
end

local function key_of(surface, force) return surface.index .. "|" .. force.index end

-- control.lua's on_cargo_pod_finished_descending (the only moment the pod still holds its cargo): what a platform sent a pad.
function M.landed(event)
  local pod = event.cargo_pod
  if not (pod and pod.valid) then return end
  local from, to = pod.cargo_pod_origin, pod.cargo_pod_destination
  local pad = to and to.station
  if not (from and from.valid and from.type == "space-platform-hub" and pad and pad.valid and pad.type == "cargo-landing-pad") then return end
  local inv = pod.get_inventory(defines.inventory.cargo_unit)
  if not inv then return end
  local key = key_of(pad.surface, pad.force)
  local by = data().arrivals[key] or {}
  data().arrivals[key] = by
  local now, platform = game.tick, from.surface.platform.index
  for _, c in ipairs(inv.get_contents()) do
    if c.quality == "normal" then
      local list = by[c.name] or {}
      by[c.name] = list
      local last = list[#list]
      if last and now - last.tick < BATCH then last.n = last.n + c.count
      else list[#list + 1] = {tick = now, n = c.count} end
      list.platform = platform
      while list[1] and now - list[1].tick > M.WINDOW do table.remove(list, 1) end
    end
  end
end

-- After a change of mods: what landed or was handed over of things that are gone.
function M.forget_missing()
  local d = storage.outside or {}
  for _, by_place in ipairs({d.arrivals or {}, d.handed or {}}) do
    for _, items in pairs(by_place) do gone.drop_keys(items) end
  end
end

local function requested(surface, force, item)
  local busy
  for _, pad in ipairs(base_supply.pads(surface, force)) do
    local point = pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester)
    for _, f in ipairs(point and point.enabled and point.filters or {}) do
      if f.name == item and (f.count or 0) > 0 then
        -- (What inserters take off a pad is theirs up to what it asks for: nothing of that keeps coming to the engineer.)
        if base_supply.pad_keep(pad, item) == 0 then return true end
        busy = true
      end
    end
  end
  return false, busy
end

-- Per minute of `item` that keeps coming, and why none does any more when some did: two deliveries at least in the window, the
-- platform of the last still there, and a pad still asking. 0 with the force's production off (it couldn't be taken).
function M.rate(rec, item)
  local e = rec.entity
  local list = (data().arrivals[key_of(e.surface, e.force)] or {})[item]
  if not list then return 0 end
  local now = game.tick
  while list[1] and now - list[1].tick > M.WINDOW do table.remove(list, 1) end
  if not base_supply.on() then return 0, "using the force's production was turned off" end
  local platform = e.force.platforms[list.platform]
  if not platform or platform.scheduled_for_deletion > 0 then return 0, "the platform that brought it is gone" end
  local asked, busy = requested(e.surface, e.force, item)
  if not asked then return 0, busy and "the pad that asks for it feeds inserters, which have first call on it" or "no landing pad asks for it any more" end
  if not list[1] then return 0, "nothing has landed for " .. math.floor(M.WINDOW / 3600) .. " minutes" end
  if not list[2] then return 0 end
  local n = 0
  for i = 2, #list do n = n + list[i].n end
  return n * 3600 / (now - list[1].tick)
end

-- The engineer's own and given chests on its surface (no belt line's fuel chest), kept on it: {tick, surface, list, seen}.
-- Listing them costs a millisecond or two on a real base, so the watch lists them in three calls of its own (M.watch) and
-- reads that list; who asks otherwise gets this tick's.
local function list_chests(rec, own, given)
  local e, list, seen = rec.entity, {}, {}
  for _, from in ipairs({own, given}) do
    for _, c in ipairs(from) do
      if c.valid and not seen[c.unit_number] and c.surface == e.surface then
        seen[c.unit_number] = true
        if not goals.fuel_chest(c) then list[#list + 1] = c end
      end
    end
  end
  rec.outside_chests = {tick = game.tick, surface = e.surface.index, list = list, seen = seen}
  return rec.outside_chests
end

-- How old a list may be: 0 but inside the watch and for a fuel, set and cleared within one call.
local within = {max_age = 0}

local function stock_chests(rec)
  local kept = rec.outside_chests
  if kept and kept.surface == rec.entity.surface.index and game.tick - kept.tick <= within.max_age then return kept end
  return list_chests(rec, jobs_own_stock.own_sources(rec), supply_given.list(rec))
end

-- How many of `item` stand where the engineer may take them, and, with the force's production off, what the pads hold that it
-- may not: {n, x, y}.
function M.have(rec, item)
  local e = rec.entity
  local n, chests = e.get_item_count(item), stock_chests(rec)
  for _, c in ipairs(chests.list) do
    if c.valid then n = n + c.get_item_count(item) end
  end
  if base_supply.on() then
    return n + base_supply.available(rec, item, nil, chests.seen) + supply.by_index(rec, item, nil, chests.seen)
  end
  local locked
  for _, pad in ipairs(base_supply.pads(e.surface, e.force)) do
    local k = pad.get_item_count(item)
    if k > 0 then
      locked = locked or {n = 0, x = pad.position.x, y = pad.position.y}
      locked.n = locked.n + k
    end
  end
  return n, locked
end

-- What the engineer has in hand, for reach's `ctx.held`: carried, or in a chest, furnace or crafting machine of its own (ore
-- being smelted). What it carries is read every time; the rest is a walk over its machines (ms in a big base), so it is made
-- only when asked, and kept until something is put into a machine or chest (core/inventory) or, as long as a "can't be had"
-- answer stands, the goals' retry: 5 minutes.
local HELD_TICKS = 5 * 60 * 60
local CRAFTER = {defines.inventory.crafter_input, defines.inventory.crafter_output}
local HOLDERS = {furnace = CRAFTER, ["assembling-machine"] = CRAFTER, container = {defines.inventory.chest},
  ["logistic-container"] = {defines.inventory.chest}}

local function held_now(rec, surface)
  local set = {}
  for type, inventories in pairs(HOLDERS) do
    for _, m in pairs(by_type.of(rec, type)) do
      if m.valid and m.surface == surface then
        -- (A craft under way has taken its ore out of the slot: what it makes is what is in hand.)
        local recipe = inventories == CRAFTER and m.is_crafting() and m.get_recipe()
        for _, p in ipairs(recipe and recipe.products or {}) do set[p.name] = true end
        for _, id in ipairs(inventories) do
          local inv = m.get_inventory(id)
          if inv and not inv.is_empty() then
            for _, stack in ipairs(inv.get_contents()) do set[stack.name] = true end
          end
        end
      end
    end
  end
  return {set = set, surface = surface.index, tick = game.tick}
end

-- How many of `name` lie in the furnaces and crafting machines of the engineer's goals here, and in the input of its other furnaces (on
-- its way to plates; what else those others hold is jobs.to_hand's to count); no end of them while one of its own, a goal's or not, is making it.
function M.in_machines(rec, name)
  local goals_ground = base_supply.reservations(rec.entity.surface)
  local n = 0
  for _, type in ipairs({"furnace", "assembling-machine"}) do
    for _, m in pairs(by_type.of(rec, type)) do
      if m.valid and m.surface == rec.entity.surface then
        local recipe = m.is_crafting() and m.get_recipe()
        for _, p in ipairs(recipe and recipe.products or {}) do
          if p.name == name then return math.huge end
        end
        if base_supply.reserved(m, goals_ground) then n = n + m.get_item_count(name)
        elseif type == "furnace" then n = n + m.get_inventory(defines.inventory.crafter_input).get_item_count(name) end
      end
    end
  end
  return n
end

function M.holdings(rec)
  return function(item)
    local e = rec.entity
    if e.get_item_count(item) > 0 then return true end
    local kept = rec.held_stock
    if not (kept and kept.surface == e.surface.index and game.tick - kept.tick < HELD_TICKS and kept.tick > (storage.put_at or -1)) then
      kept = held_now(rec, e.surface)
      rec.held_stock = kept
    end
    return kept.set[item] == true
  end
end

-- What planning counts of `item` here: {have, rate, locked}.
function M.look(rec, item)
  local have, locked = M.have(rec, item)
  if locked then locked.text = M.locked_text(item, locked) end
  return {have = have, rate = M.rate(rec, item), locked = locked}
end

function M.locked_text(item, locked)
  return "the " .. item .. " is in the landing pad at " .. geometry.short_text(locked) .. "; may I take it? (turn on Use force production, or hand it to me)"
end

-- What an ask for `item` adds when a place it leaves alone holds some (supply.left: which, and why): the owner decides about a stock.
-- `per_minute`: what is needed, when it is a rate. "" when there is none; `plain`: without the brackets, nil when none; `order`: said of
-- so many to fetch now, not of a supply.
function M.far_note(rec, item, per_minute, plain, order)
  local left = prototypes.item[item] and supply.left(rec, item, order)
  if not left then return not plain and "" or nil end
  local why = left.why
  if left.quality then
    -- (Of this ask, which is for normal ones: a ghost of a quality is fetched at it.)
    why = "this takes normal quality, not " .. left.quality
  elseif order then
    why = why or left.death and "the way there may well kill me" or (left.off and (left.off .. " tiles off, farther than I go by myself for this: ") or "") .. "take it from there first"
  else
    local lasts = ""
    if per_minute and per_minute > 0 then
      local minutes = math.floor(left.n / per_minute)
      lasts = ", enough for " .. (minutes < 1 and "under a minute" or ("about " .. minutes .. (minutes == 1 and " minute" or " minutes"))) .. " of this"
    end
    why = "a stock, not a supply" .. lasts .. (why and ("; " .. why) or "")
  end
  local text = left.n .. " " .. (left.quality and (left.quality .. " ") or "") .. item .. " in the " .. left.name .. " at " .. geometry.short_text(left) ..
    (left.more and ", more elsewhere" or "") .. ": " .. why
  return plain and text or (" (" .. text .. ")")
end

-- Asked once on a planet: again only after the pad had none of it, or on another, whose pad is another one.
function M.ask_take(rec, item, locked)
  local asked = data().asked
  local key = rec.id .. "|" .. item
  if not locked then asked[key] = nil return end
  local here = rec.entity.surface.index
  if asked[key] == here then return end
  asked[key] = here
  news.tell(rec, (M.locked_text(item, locked):gsub("^t", "T")))
end

-- Whether there is anything to say `item` is from elsewhere, beyond not being made here now (what is left of a local fuel
-- whose source is gone isn't): a delivery of it on record, some in a landing pad, a goal waiting for or standing on it, or
-- one that asked for it and then saw it here (kept: the goal is planned again with the old one set aside).
local function came(rec, item)
  local e = rec.entity
  if (data().arrivals[key_of(e.surface, e.force)] or {})[item] then return true end
  if ((data().handed or {})[key_of(e.surface, e.force)] or {})[item] then return true end
  for _, pad in ipairs(base_supply.pads(e.surface, e.force)) do
    if pad.get_item_count(item) > 0 then return true end
  end
  for _, id in ipairs(util.engineer_order()) do
    for _, g in ipairs((ledger.peek(id) or {list = {}}).list) do
      if g.status ~= "CANCELLED" and g.surface == e.surface.name and g.force == e.force.name then
        if g.outside and g.outside.need[item] then return true end
        for _, waited in ipairs(g.awaits or {}) do
          if waited == item then return true end
        end
      end
    end
  end
  return false
end

-- A fuel burner `proto` can't be given from here but that has come, or comes, from elsewhere, or nil. Only one a goal
-- would ask the owner for (goals' `fuel_import`: not made here, and another planet gives it). Kept for the tick.
local fuel_tick, fuel_seen
function M.brought_fuel(rec, proto)
  local burner = reach.burner(proto)
  if not (burner and burner.fuel_categories) then return nil end
  if fuel_tick ~= game.tick then fuel_tick, fuel_seen = game.tick, {} end
  local key = rec.id .. "|" .. proto.name
  if fuel_seen[key] == nil then
    -- (Around home, as goals and the build order look for fuel.)
    local e, home, found = rec.entity, locate.home(rec), false
    if not goals.burner_fuel(proto, e.surface, e.force, home) then
      found = util.during(within, "max_age", M.CHECK_TICKS, function()
        local here = reach.now(e.force, e.surface, home)
        local elsewhere = imports.checker(e.force, e.surface, home, here).elsewhere
        for _, f in ipairs(reach.fuels()) do
          -- (Whether any came first: what can be made here is the dear question.)
          if reach.burns(burner, f.name) and came(rec, f.name) and not reach.makeable(here, f.name) and #elsewhere(f.name) > 0
              and (M.have(rec, f.name) > 0 or M.rate(rec, f.name) > 0) then return f.name end
        end
        return false
      end)
    end
    fuel_seen[key] = found
  end
  return fuel_seen[key] or nil
end

-- goals.add's graph asks about what is here through these.
function M.on_graph(rec, g)
  g.outside = function(item) return M.look(rec, item) end
  g.brought_fuel = function(proto) return M.brought_fuel(rec, proto) end
  g.far_note = function(item, per_minute) return M.far_note(rec, item, per_minute) end
end

local function per_craft(goal)
  local n = 0
  for _, x in ipairs(prototypes.recipe[goal.recipe] and prototypes.recipe[goal.recipe].products or {}) do
    if x.name == goal.item then n = n + core_proto.average(x) end
  end
  return n > 0 and n or 1
end

local function built(goal) return goal.block and goal.block.placed end

-- What `goal` still counts on of a pile of `item`: its parts while it isn't built, and what is left to make of its count.
local function holds(goal, item)
  local from = goal.outside
  if goal.status ~= "ACTIVE" or from.sustained or not from.finite then return 0 end
  local left = math.max(0, from.finite - math.floor(goal.made * per_craft(goal)))
  return math.ceil(left * from.need[item] / goal.rate - 1e-6) + (not built(goal) and from.parts and from.parts[item] or 0)
end

-- A goal added to feed others: it gets of what's from elsewhere only what the rest leave.
local function helper(g) return goals.is_supply(g) or g.for_farm == true end

-- What the other goals on this surface and force, every engineer's, count on of `item`: the pile (units), the rate (a minute)
-- and which goals those are. A helper's claim never stands against a goal that isn't one.
local function claimed(rec, goal, item)
  local pile, rate, who, first = 0, 0, {}, not helper(goal)
  for _, id in ipairs(util.engineer_order()) do
    for _, g in ipairs((ledger.peek(id) or {list = {}}).list) do
      if g ~= goal and g.outside and g.outside.need[item] and g.surface == goal.surface and g.force == goal.force
          and not (first and helper(g)) then
        local held = holds(g, item)
        local coming = g.outside.sustained and goals.running(g) and g.outside.need[item] or 0
        pile, rate = pile + held, rate + coming
        if held > 0 or coming > 0 then who[#who + 1] = "the " .. g.item .. " goal (" .. g.id .. ")" end
      end
    end
  end
  return pile, rate, who
end

-- What the goal's own machines and power are made of that comes out of the piles in `need`, not held already.
local function parts_of(rec, goal, p, need)
  local e, list, cost = rec.entity, {}, {}
  local function add(item, n)
    if item and prototypes.item[item] and n > 0 then list[#list + 1] = {item, n} end
  end
  local kit, piped_machines = kits.of(goal), 0
  for _, entry in ipairs(p.recipes) do
    local machine = entry.machine and prototypes.entity[entry.machine]
    if machine then
      local n = math.ceil(entry.count or 1)
      local place = machine.items_to_place_this
      add(place and place[1] and place[1].name, n)
      add(kit.inserter, 2 * n)
      add(kit.chest, n)
      add(kit.pole, n)
      if piped.fluid(entry.machine) then piped_machines = piped_machines + n end
    end
  end
  -- (A gap between piped machines each, and the longest run to the line they join.)
  if piped_machines > 0 then add(handcraft.part(e.force, "pipe"), piped_machines + piped.RUN) end
  if kit.pole and not goals.has_power(e.surface, e.force, e.position) then
    for _, item in ipairs(power.PLANT) do add(item, 1) end
  end
  local avail = {}
  for item in pairs(need) do avail[item] = 0 end -- (held of a pile's item is counted with the pile)
  handcraft.look(e, handcraft.expand, e, list, {avail = avail, leaf = function(name, n)
    if not need[name] then return false end
    cost[name] = (cost[name] or 0) + n
    return true
  end})
  return cost
end

-- What the goal stands on from elsewhere, said on it: `from.sustained` when everything keeps coming fast enough for its rate
-- beside the other goals', else `from.finite`, how many of its item the piles give after its own parts and what others count
-- on (nil while something comes, if too slowly). The item and the pile when they give none.
local function weigh(rec, goal)
  local from = goal.outside
  local sustained, slow, finite, said, short = true, false, nil, {}, nil
  from.sustained, from.finite = nil, nil
  for _, item in ipairs(sorted.keys(from.need)) do
    local need, have = from.need[item], M.have(rec, item)
    local taken, coming_taken, who = claimed(rec, goal, item)
    local coming = math.max(0, M.rate(rec, item) - coming_taken)
    if coming >= need * 0.999 then
      said[#said + 1] = item .. " keeps coming (" .. util.rate_text(coming) .. ")"
    else
      sustained = false
      if coming > 0 then
        slow = true
        said[#said + 1] = item .. " comes at " .. util.rate_text(coming) .. ", less than the " .. util.rate_text(need) .. " needed (" .. have .. " here)"
      else
        local parts = not built(goal) and from.parts[item] or 0
        local gives = math.floor(math.max(0, have - taken - parts) * goal.rate / need + 1e-6)
        finite = math.min(finite or gives, gives)
        local less = (parts > 0 and (", " .. parts .. " for its machines") or "") .. (taken > 0 and (", " .. taken .. " for other goals") or "")
        said[#said + 1] = have .. " " .. item .. " here, not coming at a rate" .. less .. ": enough for at most " .. gives .. " " .. goal.item
        if gives == 0 and not short then
          short = {item = item, have = have, less = less, least = parts + math.ceil(need / goal.rate - 1e-6), who = taken > 0 and who}
        end
      end
    end
  end
  from.sustained = sustained or nil
  if finite and not slow and finite > 0 then from.finite = math.floor(goal.made * per_craft(goal)) + finite end
  from.text = "from elsewhere: " .. table.concat(said, "; ")
  return short
end

-- Why a goal left nothing of a pile is refused: whose it is, when another goal's.
local function refusal(short)
  if not short.who then return "not enough " .. short.item .. " to spare (" .. short.have .. " here" .. short.less .. "): bring more" end
  return "the " .. short.item .. " here is kept for " .. table.concat(short.who, " and ") .. " first (" .. short.have
    .. " here): bring more for this one"
end

-- goals.add: the plan `p` of `goal` takes these from elsewhere. A blocker when what's here is all spoken for.
function M.planned(rec, goal, p)
  local need = {}
  for _, r in ipairs(p.raw) do
    if r.outside then need[r.item] = r.rate end
  end
  -- (A burner nothing here fuels, at full use.)
  for _, entry in ipairs(p.recipes) do
    local machine = entry.machine and prototypes.entity[entry.machine]
    local fuel = machine and machine.burner_prototype and M.brought_fuel(rec, machine)
    if fuel then
      local a_minute = lines.burn_rate(machine, fuel)
      need[fuel] = (need[fuel] or 0) + a_minute * math.ceil(entry.count or 1)
    end
  end
  if not next(need) then return nil end
  goal.outside = {need = need, parts = parts_of(rec, goal, p, need)}
  local short = weigh(rec, goal)
  goal.trace[#goal.trace + 1] = goal.outside.text
  if not short then return nil end
  goal.short_of = {[short.item] = short.least}
  return {code = "NEEDS_IMPORT", what = short.item, item = short.item, text = refusal(short) .. M.far_note(rec, short.item)}
end

-- Which of what a sustained line stands on has stopped coming, and why, or nil.
local function lost(rec, goal)
  for _, item in ipairs(sorted.keys(goal.outside.need)) do
    local _, why = M.rate(rec, item)
    if why then return item, why end
  end
end

local function waiting(rec, book, goal)
  local all, coming, more = true, true, false
  for _, item in ipairs(goal.awaits) do
    local have, locked = M.have(rec, item)
    M.ask_take(rec, item, have == 0 and locked or nil)
    local rate = M.rate(rec, item)
    if rate == 0 then coming = false end
    if have == 0 and rate == 0 then all = false end
    if have > 0 then
      local handed, key = data().handed or {}, key_of(rec.entity.surface, rec.entity.force)
      data().handed, handed[key] = handed, handed[key] or {}
      handed[key][item] = true
      fuel_tick = nil -- (a fuel answered "none" earlier this tick is asked again)
    end
    local least = goal.short_of and goal.short_of[item]
    if least and (have - claimed(rec, goal, item) >= least or rate - select(2, claimed(rec, goal, item)) > 0) then more = true end
  end
  if goal.lost_outside then
    -- (A built line: it goes on as it stands, on the rate again, or on what has newly arrived; one left nothing by
    -- another goal's claim, only once there is enough beside it.)
    local back
    if goal.short_of then back = more else back = coming or (all and not goal.seen_outside) end
    if back then
      goals.take_up(rec.id, goal)
      goal.lost_outside, goal.awaits, goal.short_of = nil, nil, nil
      weigh(rec, goal)
      goals.touch(goal, rec.id)
      if goals.on_unblocked then goals.on_unblocked(rec, goal) end
    end
    goal.seen_outside = all or nil
  elseif goal.short_of then
    -- (Short of what's to spare: only more of it, or a rate, is news.)
    if more then goals.replan_now(rec, book) end
  else
    if all and not goal.seen_outside then goals.replan_now(rec, book) end
    goal.seen_outside = all or nil
  end
end

-- A helper planned before the goal it feeds was there took what is that goal's: weighed again, and stopped when nothing
-- is left to it. True when it was.
local function yielded(rec, goal)
  local claims = false
  for _, item in ipairs(sorted.keys(goal.outside.need)) do
    local pile, rate = claimed(rec, goal, item)
    claims = claims or pile > 0 or rate > 0
  end
  local short = claims and weigh(rec, goal)
  if not (short and short.who) then return false end
  goals.block(rec, goal, "NEEDS_IMPORT", refusal(short) .. M.far_note(rec, short.item))
  goal.awaits, goal.short_of = {short.item}, {[short.item] = short.least}
  goal.lost_outside = built(goal) and true or nil
  goals.touch(goal, rec.id)
  return true
end

local function standing(rec, goal)
  if goal.status == "ACTIVE" and helper(goal) and yielded(rec, goal) then return end
  local item, why
  if goal.outside.sustained then item, why = lost(rec, goal) end
  if item then
    local text = item .. " no longer comes: " .. why .. M.far_note(rec, item)
    goals.block(rec, goal, "NEEDS_IMPORT", text)
    goal.lost_outside, goal.awaits, goal.seen_outside = true, {item}, M.have(rec, item) > 0 or nil
    goal.outside.sustained = nil
    goals.touch(goal, rec.id)
    news.tell(rec, "The " .. goal.item .. " line has stopped: " .. text .. ".")
  elseif goal.status == "ACTIVE" and not goal.outside.sustained then
    -- (The count stands as planned: what has been taken since isn't gone. Only a rate that has come changes it.)
    local coming = true
    for need_item, need in pairs(goal.outside.need) do -- (one answer for all of them: no order in it)
      local _, taken = claimed(rec, goal, need_item)
      if M.rate(rec, need_item) - taken < need * 0.999 then coming = false end
    end
    if coming then weigh(rec, goal) end
    local finite = goal.outside.finite
    if finite and goal.made * per_craft(goal) >= finite then
      goal.spent = true -- (fed no more: what arrives now is for whoever waits for it)
      goals.finish(rec, goal, "COMPLETE", goal.item .. ": " .. finite .. " made from what was brought (" .. goal.outside.text .. ")")
    end
  end
end

local function watched(goal)
  if goal.status == "BLOCKED" then return goal.awaits ~= nil end
  return goals.running(goal) and (goal.outside or goal.counts_on) ~= nil
end

-- One goal of the round.
local function look(rec, book, goal)
  if goal.status == "BLOCKED" then return waiting(rec, book, goal) end
  if goal.outside then standing(rec, goal) end
  if goal.counts_on and goal.status ~= "BLOCKED" then
    local said = goals.check_makers(rec, goal)
    if said then news.tell(rec, said) end
  end
end

-- Goals that wait for, or stand on, something from elsewhere or another goal's output (goals.replan_tick): one of them a
-- call, a round starting at most every CHECK_TICKS.
M.CHECK_TICKS, M.STOCK_TICKS = 300, 1800
function M.watch(rec, book)
  if not book.watch_cursor then
    if game.tick < (book.watch_at or 0) then return end
    book.watch_at = game.tick + M.CHECK_TICKS
    local any = false
    for _, goal in ipairs(book.list) do any = any or watched(goal) end
    if not any then return end
    book.watch_cursor, book.watch_own = 1, jobs_own_stock.own_sources(rec)
    return
  end
  if book.watch_own then
    -- (The given ones in one call, the two merged in the next.)
    if book.watch_given then
      list_chests(rec, book.watch_own, book.watch_given)
      book.watch_own, book.watch_given = nil, nil
    else
      book.watch_given = supply_given.list(rec)
    end
    return
  end
  for i = book.watch_cursor, #book.list do
    local goal = book.list[i]
    if goal.surface == rec.entity.surface.name and watched(goal) then
      book.watch_cursor = i + 1
      -- (The round's list serves all its goals.)
      util.during(within, "max_age", M.STOCK_TICKS, look, rec, book, goal)
      return
    end
  end
  book.watch_cursor = nil
end

goals.outside = M
return M
