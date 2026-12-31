-- FEED: what a machine of ours takes by hand.
-- Reads the game and hands the facts to job/feed_decide.lua, which works the answer out, and `put` is the hand that moves it. A
-- furnace is made ready first (`ready`: what is in the way comes out, its recipe is set). It tells nobody, starts no job and
-- fetches nothing: whoever wants to put something into a machine asks here and does the rest.
local containers = require("scripts.core.containers")
local drills = require("scripts.core.drills")
local crafts = require("scripts.crew.crafts")
local inventory = require("scripts.core.inventory")
local core_proto = require("scripts.core.proto")
local fuel = require("scripts.knowledge.fuel")
local ledger = require("scripts.knowledge.goals_ledger")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local smelter = require("scripts.core.smelter")
local D = require("scripts.job.feed_decide")
local by_type = require("scripts.core.built")
local parts = require("scripts.knowledge.parts")
local rates = require("scripts.core.rates")
local words = require("scripts.words.init")

local M = {}
M.OTHER_FILL = D.OTHER_FILL
M.levels = D.levels
M.amount = D.amount
M.RESERVE = D.RESERVE

-- The fuel `name` that `runs` of `recipe` take in a machine `proto` (feed_decide.batch).
function M.batch(proto, recipe, runs, name)
  return D.batch(runs, recipe.energy / proto.get_crafting_speed(), rates.burner_watts(proto), prototypes.item[name].fuel_value)
end

-- The joules `runs` of `recipe` take in a burner `proto`.
function M.joules(proto, recipe, runs) return runs * recipe.energy / proto.get_crafting_speed() * rates.burner_watts(proto) end

-- THE answer to "does what is in it cover this?", by what it burns for, whatever the fuel: how many of `name` `machine` is still
-- to be given to have `joules` to burn (what is burning and what its slot holds count), 0 when it has; and the step that takes
-- another fuel out first (M.fuel_out), after which `name` covers what that one gave.
function M.lacking(machine, joules, name)
  local stored = machine.burner and machine.burner.remaining_burning_fuel or 0
  local slot = machine.get_fuel_inventory()
  for _, x in ipairs(slot and slot.get_contents() or {}) do stored = stored + x.count * prototypes.item[x.name].fuel_value end
  local out = stored < joules and M.fuel_out(machine, name) or nil
  if out then stored = stored - out.count * prototypes.item[out.item].fuel_value end
  return math.max(0, math.ceil((joules - stored) / prototypes.item[name].fuel_value)), out
end

-- Whether a recipe a furnace of prototype `p` crafts takes `item`.
local function made_there(p, item)
  for _, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = item}}}}) do
    if core_proto.crafted_by(r, p.crafting_categories) then return true end
  end
  return false
end

-- True when `item` (of `quality`) may go into `machine` by hand, else {no = code, ...} (job/feed_decide). No item: everything.
-- `as_fuel`: into its fuel slot, whatever the machine (none: it burns nothing).
function M.may(rec, machine, item, quality, as_fuel)
  local f = {type = machine.type, item = item, as_fuel = as_fuel}
  if not item then
    f.fuel_chest = ledger.fuel_chest(machine)
    return D.may(f)
  end
  if f.type == "mining-drill" and prototypes.item[item].fuel_value > 0 then
    f.fuel, f.world = true, fuel.fuel_item(machine.surface, machine.force)
    local burner = reach.burner(machine.prototype)
    f.other = burner and burner.fuel_categories and not reach.burns(burner, f.world)
    if f.other then
      f.own = reach.fuel_for(machine.prototype, machine.surface, machine.force)
      f.burns = reach.burns(burner, item)
    end
  end
  if as_fuel then
    local slot = machine.get_fuel_inventory()
    f.slot = slot ~= nil and slot.can_insert({name = item, quality = quality, count = 1})
    local held = slot and not f.slot and slot.get_contents()[1]
    if held then f.held, f.n = held.name, held.count end
  elseif f.type == "furnace" then
    local p = machine.prototype
    local burner = p.burner_prototype
    f.module = prototypes.item[item].type == "module" and machine.get_module_inventory() ~= nil
    f.burns = burner and reach.burns(burner, item)
    f.made = not (f.module or f.burns) and made_there(p, item)
  elseif f.type == "inserter" then
    local slot = machine.get_fuel_inventory()
    if slot then
      f.slot = slot.can_insert({name = item, quality = quality, count = 1})
      local held = not f.slot and slot.get_contents()[1]
      if held then f.held, f.n = held.name, held.count end
    end
  end
  -- (Only a chest has slots to be full: index 1 of a silo or a vehicle is its fuel.)
  local inv = containers.is_chest(f.type) and machine.get_inventory(defines.inventory.chest)
  if inv then
    local used = 0
    for i = 1, #inv do if inv[i].valid_for_read then used = used + 1 end end
    f.used, f.slots, f.room = used, #inv, inv.can_insert({name = item, count = 1})
  end
  return D.may(f)
end

-- How many of `item` `machine` takes when no count is given, and how many of it its fuel slot holds; nil when all that is held.
function M.room(rec, machine, item, quality)
  local slot = machine.get_fuel_inventory()
  if not slot then return nil end
  local held = slot.get_item_count(item)
  return D.wants({type = machine.type, slot = slot.can_insert({name = item, quality = quality, count = 1}), held = held}), held
end

-- The drills that fuel each other round from `machine` back to it, or nil: each drops into the next what it mines, a fuel.
local function ring_from(machine)
  local ring, seen, d = {}, {}, machine
  repeat
    -- (An electric drill takes no fuel: no ring with one in it feeds itself.)
    if seen[d.unit_number] or not d.get_fuel_inventory() then return nil end
    seen[d.unit_number], ring[#ring + 1] = true, d
    -- (One whose ore is used up gives the next nothing: they are fuelled like any other.)
    local ore, burns = drills.ore_under(d), false
    for _, p in ipairs(ore and ore.prototype.mineable_properties.products or {}) do
      local item = p.type == "item" and prototypes.item[p.name]
      burns = burns or (item and item.fuel_value > 0) or false
    end
    if not burns then return nil end
    d = core_proto.drill_target(d)
  until not (d and d.type == "mining-drill") or d == machine
  return d == machine and ring or nil
end

-- (`rings`, the asker's, for one round: what was found, so no drill is walked from twice.)
function M.loop(machine, rings)
  if machine.type ~= "mining-drill" then return nil end
  local known = rings and rings[machine.unit_number]
  if known ~= nil then return known or nil end
  local ring = ring_from(machine)
  for _, d in ipairs(rings and (ring or {machine}) or {}) do rings[d.unit_number] = ring or false end
  return ring
end

-- What `machine` burns by: how much is in it and when it is low and full (job/feed_decide.levels). Nil: it burns nothing, or its
-- loop feeds it (the round gives a loop that is all out one coal).
function M.level(machine, rings)
  local slot = machine.get_fuel_inventory()
  if not slot or M.loop(machine, rings) then return nil end
  local l = D.levels(machine.type)
  l.fuel = slot.get_item_count()
  return l
end

-- `ask`, what whoever asks about fuel hands in, one for a whole round:
--   world            this world's fuel
--   spare, quality   by item: how many may still be given, and the quality when it is held in a higher one only. What isn't
--                    there yet is counted here when first asked for; the asker takes off what it hands out.
--   free(name)       how many of it are nobody's
--   resource         the resource the fuel drills mine (its by-products burn too)
--   brought(proto)   what came from elsewhere for this machine, or nil
--   center()         where its fuel is looked for
--   kept(machine, name)  only a hand machine of ours makes it, and this is none
-- The `ask` of one that shares nothing with a round: what is held of the world's fuel, looked for round `center`, and what was
-- brought for the machine (`outside`: goals.outside; nil for one whose fuel is its own, a farm's).
function M.asked(rec, world, center, outside)
  local way = crafts.on_the_way(rec)
  return {world = world, spare = {[world] = rec.entity.get_item_count(world)}, quality = {},
    free = function(name) return crafts.free(rec, name, "kit", way) end, center = function() return center end,
    brought = outside and function(proto) return outside.brought_fuel(rec, proto) end}
end

local function spare(ask, e, name, filter)
  if ask.spare[name] == nil then ask.spare[name] = e.get_item_count(filter or name) end
  return ask.spare[name]
end

-- The fuel a burner of `proto` is to get, standing as `machine` or not yet; nil when none fits now.
function M.choose(rec, proto, machine, ask)
  local e, world = rec.entity, ask.world
  local burner = reach.burner(proto)
  -- (The drill's rule alone: a slot that holds another fuel is asked of the one that is chosen.)
  local function drill_takes(name)
    local no = not machine or M.may(rec, machine, name)
    return no == true or no.no ~= "drill"
  end
  return D.fuel({
    brought = ask.brought and ask.brought(proto),
    world = world,
    world_burns = not (burner and burner.fuel_categories) or reach.burns(burner, world),
    world_left = ask.spare[world] or 0,
    -- The best of what it carries, not spoken for, that this burner takes: that before a trip for more. (Only what a hand
    -- gets from the ground: rocket fuel held for the silo isn't burnt. Asked of what burns in it alone: for an ore FEED looks
    -- through every recipe, 12 ms a furnace in a big pack.)
    carried = function()
      if not burner then return nil end
      local names = {}
      for _, s in ipairs(e.get_main_inventory().get_contents()) do
        local name = s.name
        if name ~= world and not ask.spare[name] then
          ask.spare[name] = math.min(ask.free(name), e.get_item_count({name = name, quality = "normal"}))
        end
        if name ~= world and ask.spare[name] > 0 and reach.burns(burner, name) and #sources.hand(name) > 0 and drill_takes(name) then
          names[#names + 1] = name
        end
      end
      return core_proto.best_fuel(names, burner.fuel_categories)
    end,
    takes = function(name)
      local no = not machine or M.may(rec, machine, name, nil, true)
      return no == true or no.no == "drill"
    end,
    own = function() return reach.fuel_for(proto, e.surface, e.force, ask.center()) end,
    count = function(name) return e.get_item_count({name = name, quality = "normal"}) end,
    held = function()
      local held, q = reach.held_fuel(burner, e)
      if held then ask.quality[held] = q ~= "normal" and q or nil end
      return held
    end,
  })
end

-- The fuel a machine of `proto` that stands empty is lit with: `ways` are how one is to be had (each asked of a fuel's name), the most
-- accessible first; the first way any fuel its burner takes comes by, `world`'s fuel before the rest. Nil when none does.
function M.first(proto, world, ways)
  local burner, names = reach.burner(proto), {}
  for _, f in ipairs(reach.fuels()) do
    if reach.burns(burner, f.name) then table.insert(names, f.name == world and 1 or #names + 1, f.name) end
  end
  for _, has in ipairs(ways) do
    for _, name in ipairs(names) do
      if has(name) then return name end
    end
  end
end

-- The fuel `machine` is to get now: {item, quality, n, fill, rank}. `n` is 0 when none may go (the round counts what it lacks);
-- `fill` is the level it is filled to; rank 1: everything electric stops without it, 2: about to go out, nil: a top-up. Nil when
-- it burns nothing, or nothing fits now.
function M.wants(rec, machine, what, ask)
  local level = what == "fuel" and (ask.level or M.level)(machine)
  if not level then return nil end
  local e = rec.entity
  local item = M.choose(rec, machine.prototype, machine, ask)
  -- (A brought fuel is counted as all that is held of it, any other as it was chosen.)
  if item then
    local brought = ask.brought and ask.brought(machine.prototype)
    spare(ask, e, item, item ~= brought and {name = item, quality = ask.quality[item] or "normal"} or nil)
  end
  -- (A by-product of the fuel drills that burns, peat's wood: used up first, in slots that take it.)
  if item == ask.world then
    for _, p in ipairs(ask.resource and prototypes.entity[ask.resource].mineable_properties.products or {}) do
      local other = p.name ~= ask.world and prototypes.item[p.name]
      if other and other.fuel_value > 0 and spare(ask, e, p.name) > 0 and M.may(rec, machine, p.name, nil, true) == true then
        item = p.name
        break
      end
    end
  end
  if not item then return nil end
  -- (A fuel slot holding another fuel can't take it: a burner inserter fuels itself from what it carries, a farm's from the
  -- fruit, and the insert failed again every minute, stopping everything else.)
  local no = M.may(rec, machine, item, ask.quality[item], true)
  if no ~= true and no.no ~= "drill" then return nil end
  local n, fill = D.amount({item = item, world = item == ask.world, fill = level.fill, fuel = level.fuel, have = ask.spare[item] or 0,
    kept = item ~= ask.world and ask.kept(machine, item)})
  return {item = item, quality = ask.quality[item], n = n, fill = fill,
    rank = machine.type == "boiler" and 1 or level.fuel < level.low and 2 or nil}
end

-- Up to `n` of `item` (of `quality`) from the engineer into `machine`, an inserter's into its fuel slot (LuaEntity.insert put it in the
-- inserter's hand, which dropped it into the chest it serves: wood in a farm's chest). {inserted = n}, or why nothing went in:
-- {no = "full", holds = k} its fuel slot is full of it, {no = "none"} none of it is held, {no = "takes"} it takes none.
function M.put(rec, machine, item, n, quality)
  local e = rec.entity
  local into = machine.type == "inserter" and machine.get_fuel_inventory() or machine
  local inserted = n > 0 and inventory.move_from(e, into, item, quality, n) or 0
  if inserted > 0 then return {inserted = inserted} end
  local fuel_slot = n > 0 and machine.get_fuel_inventory()
  if fuel_slot and fuel_slot.get_item_count(item) > 0 and not fuel_slot.can_insert({name = item, quality = quality, count = 1}) then
    return {no = "full", holds = fuel_slot.get_item_count(item)}
  end
  if e.get_item_count(quality and {name = item, quality = quality} or item) == 0 then return {no = "none"} end
  return {no = "takes"}
end

-- BEFORE IT IS FED: what is in a furnace's way is taken out, waited for or said.

local function take(rec, inv)
  local main = rec.entity.get_main_inventory()
  for _, i in ipairs(inv.get_contents()) do inventory.move_items(inv, main, i.name, i.quality) end
  return inv.is_empty()
end

-- The longer patience, for the two places where giving up costs more than waiting: a machine holding other work, whose ore
-- is then taken out of it, and a take round a whole line, fed by belts that run dry and come back (jobs_group).
local LIMIT = 5 * 3600
M.LIMIT = LIMIT

-- The answer for a machine with work in it: `why`, and true only while that passes by itself (a craft under way, power that
-- comes back). After LIMIT without progress the engineer's own gives its input back; what can't be taken out is said.
local function later(rec, machine, why)
  local input = machine.get_inventory(defines.inventory.crafter_input)
  -- (With no ore and no progress there's nothing to stall: a furnace just emptied keeps its recipe for a moment.)
  local stuck = (machine.crafting_progress > 0 or not input.is_empty()) and smelter.stalled(machine)
  if stuck then return why .. " and " .. stuck end
  local waits = rec.machine_waits or {}
  rec.machine_waits = waits
  local mark = machine.products_finished .. " " .. machine.crafting_progress
  local seen = waits[machine.unit_number]
  if not seen or seen.mark ~= mark then
    -- (Those nobody has asked about for long, mined machines among them, go.)
    for unit, w in pairs(waits) do if game.tick - w.asked > 4 * LIMIT then waits[unit] = nil end end
    waits[machine.unit_number] = {mark = mark, at = game.tick, asked = game.tick}
    return why, true
  end
  seen.asked = game.tick
  if game.tick - seen.at < LIMIT then return why, true end
  if by_type.own(rec, machine.unit_number) and not input.is_empty() and take(rec, input) then
    return why .. ", taken back after 5 minutes without progress", true
  end
  local cause = smelter.cause(machine)
  return why .. " and has made no progress for 5 minutes" .. (cause and (": it " .. cause) or " (check its power and fuel)")
end

-- What to say of the fuel `name` x `count` in a slot that keeps another out.
function M.holds_words(name, count)
  return "its fuel slot holds " .. count .. " " .. name .. ": take that out first (take " .. name .. ")"
end

-- A fuel slot that holds one fuel takes no other: the step that takes it out before `item`, a fuel `machine` burns, is put in; nil when
-- `item` goes in as it is (or isn't a fuel there). For the engineer's own machines: `step.item` and `step.count` are what is in the way.
function M.fuel_out(machine, item)
  local burner = machine.prototype.burner_prototype
  local inv = burner and machine.get_fuel_inventory()
  if not inv or inv.is_empty() or inv.can_insert({name = item}) or inv.get_item_count(item) > 0
      or not core_proto.burns(prototypes.item[item], burner.fuel_categories) then return nil end
  local held = inv.get_contents()[1]
  return {action = "take", item = held.name, count = held.count, x = machine.position.x, y = machine.position.y, optional = true}
end

-- A plain furnace or recycler before it is given `item`. In the engineer's own, what would never clear by itself is taken out:
-- a full output, another product in a one-slot output, another ingredient with no fuel or too few for one craft. Returns nil
-- when it can be given it (or waiting can't help: the insert says why), else why not yet, and true: it passes by itself.
local function clear(rec, machine, item)
  local fuel = machine.get_fuel_inventory()
  if fuel and (fuel.can_insert({name = item}) or fuel.get_item_count(item) > 0) then return nil end
  local own = by_type.own(rec, machine.unit_number)
  local input, out = machine.get_inventory(defines.inventory.crafter_input), machine.get_output_inventory()
  if own and not out.is_empty() then
    local stuck = machine.status == defines.entity_status.full_output
    if not stuck and #out == 1 then
      local want = smelter.recipe_for(machine.force, machine.prototype, item)
      local made = out.get_contents()[1].name
      stuck = want ~= nil
      for _, p in ipairs(want and prototypes.recipe[want].products or {}) do stuck = stuck and p.name ~= made end
    end
    if stuck and not take(rec, out) then return "has a full output and the engineer has no room for it" end
  end
  if machine.can_insert({name = item}) then return nil end
  local other = input.get_contents()[1]
  if other and other.name == item then return nil end -- (full of it already: the insert waits for room)
  if other then
    if own and not machine.is_crafting() and (smelter.stalled(machine) or machine.status == defines.entity_status.item_ingredient_shortage)
      and take(rec, input) then
      if machine.can_insert({name = item}) then return nil end
      return "was just emptied of " .. other.name, true -- (it drops its recipe a tick later)
    end
    return later(rec, machine, "still holds " .. other.name)
  end
  local current = machine.get_recipe()
  if current then return later(rec, machine, "is still finishing " .. current.name) end
  return nil
end

-- Makes `machine` ready to be given `item` by engineer `rec`: a furnace set by recipe gets the one that smelts it (`recipe`: that one), when it
-- stands idle and empty of other ore; what it had made comes to the engineer. A plain furnace or recycler: `clear`. Returns nil when it can
-- be given it (or isn't a furnace), else why not, and whether waiting helps (it is finishing something else).
function M.ready(rec, machine, item, recipe)
  local why, wait = M.answer(rec, machine, item, recipe)
  if not why and rec.machine_waits then rec.machine_waits[machine.unit_number] = nil end
  return why, wait
end

-- core/proto.lua `set_recipe` for `e`'s machine: whether it has it now. What that takes out of it (the old recipe's, modules the new
-- one doesn't allow) goes into `e`'s pack, else onto the ground at its feet: the game deletes what a script leaves.
function M.change_recipe(e, machine, recipe)
  local has, removed = core_proto.set_recipe(machine, recipe)
  for _, left in ipairs(removed or {}) do
    local took = e.insert(left)
    if took < left.count then
      left.count = left.count - took
      e.surface.spill_item_stack{position = e.position, stack = left, force = e.force, allow_belts = false}
    end
  end
  return has
end

function M.answer(rec, machine, item, recipe)
  if machine.type == "furnace" then return clear(rec, machine, item) end
  if not smelter.by_recipe(machine) then return nil end
  local fuel = machine.get_fuel_inventory()
  if fuel and (fuel.can_insert({name = item}) or fuel.get_item_count(item) > 0) then return nil end -- (fuel, also with its slot full)
  local current = machine.get_recipe()
  if current and (not recipe or current.name == recipe) then
    for _, i in ipairs(current.ingredients) do if i.name == item then return nil end end
  end
  local want = recipe or smelter.recipe_for(machine.force, machine.prototype, item)
  local may, goals = parts.may_set(rec, machine, want)
  if not may then
    return goals and words.say(goals) or "its owner set it to " .. current.name .. ", which doesn't use it"
  end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  if current and (machine.is_crafting() or not input.is_empty()) then
    -- (What would never be worked on - too little for one craft, a machine nothing runs - comes back out.)
    if machine.is_crafting() or not (smelter.stalled(machine) or machine.status == defines.entity_status.item_ingredient_shortage)
        or not take(rec, input) then
      return later(rec, machine, "is set to " .. current.name .. " and still has some to make")
    end
  end
  if not want then
    local out = M.fuel_out(machine, item)
    if out then return M.holds_words(out.item, out.count) end
    return "nothing it can make now uses " .. item .. " alone"
  end
  if not M.change_recipe(rec.entity, machine, want) then return "can't be set to " .. want end
  return nil
end

return M
