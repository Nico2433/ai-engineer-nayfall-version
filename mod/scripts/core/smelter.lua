-- Furnaces, whatever type a mod gives them. The base game's are of type `furnace`: they take any ore and make what it smelts into. A mod can
-- turn them into assembling machines (Krastorio 2 does): the same machine, but it takes nothing until its recipe is set. Everything that asks
-- "is this a furnace" asks here, and whoever feeds or places one has its recipe set here.
local proto_of = require("scripts.core.proto")
local status = require("scripts.core.status")
local inventory = require("scripts.core.inventory")
local sorted = require("scripts.core.sorted")
local staged = require("scripts.core.staged")
local handcraft = require("scripts.core.handcraft")
local M = {}

M.CATEGORY = "smelting"
M.TYPES = {"furnace", "assembling-machine"} -- (what to look for; then M.is)

-- (Prototype-only, rebuilt on load: by entity name, whether it is an assembling machine that only smelts items. One with pipes - a foundry -
-- is a machine of its own, not a furnace.)
local set_by_recipe = {}
local function is_set_by_recipe(name)
  local known = set_by_recipe[name]
  if known == nil then
    local p = prototypes.entity[name]
    known = p ~= nil and p.type == "assembling-machine" and (p.crafting_categories or {})[M.CATEGORY] == true
      and not p.crafting_categories.crafting and #p.fluidbox_prototypes == 0
    set_by_recipe[name] = known
  end
  return known
end
-- Whether `thing` (an entity or its prototype) is a furnace that takes nothing until its recipe is set.
function M.by_recipe(thing) return thing.type == "assembling-machine" and is_set_by_recipe(thing.name) end
-- The same for a type and a name already at hand (core/built.lua keeps both).
function M.is_kind(t, name) return t == "furnace" or (t == "assembling-machine" and is_set_by_recipe(name)) end
-- Whether `thing` (an entity or its prototype) is a furnace.
function M.is(thing) return thing.type == "furnace" or M.by_recipe(thing) end
-- The recipe to place an entity `name` with to make `recipe`: nil for a furnace that takes what it is fed.
function M.placed_with(name, recipe)
  local p = name and prototypes.entity[name]
  return p and p.type == "assembling-machine" and recipe or nil
end

-- The items that place a furnace burning fuel (or needing none), the simplest (slowest) first: what hand smelting builds. From
-- prototypes only, once per load.
local burners
function M.burner_items()
  if not burners then
    burners = {}
    local speed = {}
    for _, t in ipairs(M.TYPES) do
      for _, item in ipairs(proto_of.placing(t)) do
        local p = prototypes.item[item].place_result
        local energy = proto_of.energy_kind(p)
        if M.is(p) and p.crafting_categories[M.CATEGORY] and (energy == "burner" or energy == "void") then
          burners[#burners + 1], speed[item] = item, p.get_crafting_speed()
        end
      end
    end
    table.sort(burners, function(a, b)
      if speed[a] ~= speed[b] then return speed[a] < speed[b] end
      return a < b
    end)
  end
  return burners
end

-- Smelting recipes by their first ingredient, names sorted: from prototypes only, once per load (the same on every peer; whether
-- a force has one enabled is read per call). A main product per recipe is not asked for here. A pass over every recipe, so it
-- is made while the save loads or a slice a tick (knowledge/warm.lua), not in the tick that first asks.
local SMELTS = {[M.CATEGORY] = true}
local build = staged.new({
  {list = function(_, budget) return staged.names("recipe", budget) end,
    each = function(out, name)
      local r = prototypes.recipe[name]
      local first = r.ingredients[1]
      if first and proto_of.crafted_by(r, SMELTS) then sorted.push(out, first.name, name) end
    end},
}, function() return {} end)
local by_input
-- A slice of about `budget` recipes (all when nil): whether it is complete.
function M.warm(budget)
  by_input = by_input or build(budget)
  return by_input ~= nil
end
function M.by_input(item)
  M.warm()
  return by_input[item] or {}
end

-- The recipe `proto` smelts `item` alone by (nil `proto`: any furnace), of those `force` has: the one named as what it makes first
-- (iron-plate), else by name. nil: none.
function M.recipe_for(force, proto, item)
  local best, best_own
  local found = proto and prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = item}}}}
  if not found then
    found = {}
    for _, name in ipairs(M.by_input(item)) do found[name] = prototypes.recipe[name] end
  end
  for name, r in pairs(found) do
    local mine = force.recipes[name]
    if mine and mine.enabled and not r.hidden and #r.ingredients == 1 and proto_of.crafted_by(r, proto and proto.crafting_categories or SMELTS) then
      local own = r.main_product ~= nil and r.main_product.name == name
      if not best or (own and not best_own) or (own == best_own and name < best) then best, best_own = name, own end
    end
  end
  return best
end

-- What a furnace fed `item` makes of it: by the recipe `machine` is set to, if that uses it, else by the one it would be given
-- (M.recipe_for). nil `machine`: any furnace of `force`. nil: nothing.
function M.made_from(force, item, machine)
  local current = machine and machine.get_recipe()
  for _, i in ipairs(current and current.ingredients or {}) do
    if i.name == item then return handcraft.product(current.prototype) end
  end
  local name = M.recipe_for(force, machine and machine.prototype, item)
  return name and handcraft.product(prototypes.recipe[name])
end

-- Whether `machine` still has work in it. A plain furnace or recycler with a recipe set is mid-craft, also one that starved of
-- power before any progress (is_crafting says false then, and its input may be empty): it takes nothing else until that is done.
function M.holding(machine)
  return not machine.get_inventory(defines.inventory.crafter_input).is_empty() or machine.is_crafting()
    or machine.type == "furnace" and machine.get_recipe() ~= nil
end

-- Whether `rec` may change `machine`'s recipe: none set, or its own. (Somebody else's, set by them, is left as it is.)
function M.may_set(rec, machine)
  return machine.get_recipe() == nil or (rec.built or {})[machine.unit_number] == machine
end

-- Why a machine's work won't go on by itself (someone has to see to it), or nil.
function M.stalled(machine)
  if machine.frozen then return "is frozen (warm it)" end
  if machine.burner and machine.get_fuel_inventory().is_empty() and machine.burner.remaining_burning_fuel <= 0 then return "has no fuel" end
  -- (A network with nothing producing counts: its power comes back. is_connected_to_electric_network says false for it.)
  if machine.prototype.electric_energy_source_prototype and not machine.electric_network_id then
    return "isn't connected to any power"
  end
end

-- When a machine is no longer producing, THE one rule: nothing finished for M.patience(it) ticks - two of its crafts, at
-- least 30 s (a burner drill's ore comes every 4 s, and the first takes a moment). Longer only where said why (M.LIMIT).
local PATIENCE = 30 * 60
function M.patience(machine, recipe)
  if machine.type ~= "furnace" and machine.type ~= "assembling-machine" then return PATIENCE end
  recipe = recipe or machine.get_recipe()
  return math.max(recipe and math.ceil(recipe.energy / machine.crafting_speed * 120) + 60 or 0, PATIENCE)
end

local CAUSES = {full = "has a full output", power = "has no power", fuel = "has no fuel", short = "has nothing coming in"}

-- Why a crafting machine with work in it isn't doing it, as the machine says itself ("has no fuel"), or nil.
function M.cause(machine)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine") and M.holding(machine)) then return nil end
  return M.stalled(machine) or CAUSES[status.kind(machine.status)]
end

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
  local stuck = (machine.crafting_progress > 0 or not input.is_empty()) and M.stalled(machine)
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
  if (rec.built or {})[machine.unit_number] == machine and not input.is_empty() and take(rec, input) then
    return why .. ", taken back after 5 minutes without progress", true
  end
  local cause = M.cause(machine)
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
      or not proto_of.burns(prototypes.item[item], burner.fuel_categories) then return nil end
  local held = inv.get_contents()[1]
  return {action = "take", item = held.name, count = held.count, x = machine.position.x, y = machine.position.y, optional = true}
end

-- A plain furnace or recycler before it is given `item`. In the engineer's own, what would never clear by itself is taken out:
-- a full output, another product in a one-slot output, another ingredient with no fuel or too few for one craft. Returns nil
-- when it can be given it (or waiting can't help: the insert says why), else why not yet, and true: it passes by itself.
local function clear(rec, machine, item)
  local fuel = machine.get_fuel_inventory()
  if fuel and (fuel.can_insert({name = item}) or fuel.get_item_count(item) > 0) then return nil end
  local own = (rec.built or {})[machine.unit_number] == machine
  local input, out = machine.get_inventory(defines.inventory.crafter_input), machine.get_output_inventory()
  if own and not out.is_empty() then
    local stuck = machine.status == defines.entity_status.full_output
    if not stuck and #out == 1 then
      local want = M.recipe_for(machine.force, machine.prototype, item)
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
    if own and not machine.is_crafting() and (M.stalled(machine) or machine.status == defines.entity_status.item_ingredient_shortage)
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

function M.answer(rec, machine, item, recipe)
  if machine.type == "furnace" then return clear(rec, machine, item) end
  if not M.by_recipe(machine) then return nil end
  local fuel = machine.get_fuel_inventory()
  if fuel and (fuel.can_insert({name = item}) or fuel.get_item_count(item) > 0) then return nil end -- (fuel, also with its slot full)
  local current = machine.get_recipe()
  if current and (not recipe or current.name == recipe) then
    for _, i in ipairs(current.ingredients) do if i.name == item then return nil end end
  end
  if current and not M.may_set(rec, machine) then return "its owner set it to " .. current.name .. ", which doesn't use it" end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  if current and (machine.is_crafting() or not input.is_empty()) then
    -- (What would never be worked on - too little for one craft, a machine nothing runs - comes back out.)
    if machine.is_crafting() or not (M.stalled(machine) or machine.status == defines.entity_status.item_ingredient_shortage)
        or not take(rec, input) then
      return later(rec, machine, "is set to " .. current.name .. " and still has some to make")
    end
  end
  local want = recipe or M.recipe_for(machine.force, machine.prototype, item)
  if not want then
    local out = M.fuel_out(machine, item)
    if out then return M.holds_words(out.item, out.count) end
    return "nothing it can make now uses " .. item .. " alone"
  end
  local e = rec.entity
  local has, removed = proto_of.set_recipe(machine, want)
  for _, left in ipairs(removed or {}) do
    local took = e.insert(left)
    if took < left.count then
      left.count = left.count - took
      e.surface.spill_item_stack{position = e.position, stack = left, force = e.force}
    end
  end
  if not has then return "can't be set to " .. want end
  return nil
end

-- Whether `machine`, fed by a drill, waits for its recipe: none set yet, or (`own`, the engineer's) standing empty with the one of an earlier
-- hand-fed batch. Cheap: asked of every pair at every survey.
function M.unset(machine, own)
  if not M.by_recipe(machine) then return false end
  if not machine.get_recipe() then return true end
  return own == true and not machine.is_crafting() and machine.get_inventory(defines.inventory.crafter_input).is_empty()
    and machine.get_output_inventory().is_empty()
end
-- One fed by a drill that mines `item` is set to smelt it (M.unset said it waits for that). Returns the recipe set, or nil.
function M.fed_with(machine, item)
  if not item then return nil end
  local current = machine.get_recipe()
  for _, i in ipairs(current and current.ingredients or {}) do if i.name == item then return current.name end end
  local want = M.recipe_for(machine.force, machine.prototype, item)
  return want and proto_of.set_recipe(machine, want) and want or nil
end

return M
