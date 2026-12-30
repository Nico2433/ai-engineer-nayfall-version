-- Furnaces, whatever type a mod gives them. The base game's are of type `furnace`: they take any ore and make what it smelts into. A mod can
-- turn them into assembling machines (Krastorio 2 does): the same machine, but it takes nothing until its recipe is set. Everything that asks
-- "is this a furnace" asks here, and whoever feeds (job/feed) or places one has its recipe set by what is said here.
local proto_of = require("scripts.core.proto")
local status = require("scripts.core.status")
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

-- Why a machine's work won't go on by itself (someone has to see to it), or nil.
function M.stalled(machine)
  if machine.frozen then return "is frozen (warm it)" end
  if machine.burner and machine.get_fuel_inventory().is_empty() and machine.burner.remaining_burning_fuel <= 0 then return "has no fuel" end
  -- (A network with nothing producing counts: its power comes back. is_connected_to_electric_network says false for it.)
  if machine.prototype.electric_energy_source_prototype and not machine.electric_network_id then
    return "isn't connected to any power"
  end
end

-- The share of its full speed `machine`'s power allows now: what its network gives of what is asked of it. 1: it runs on no network;
-- 0: it is on none, or on one that gives nothing.
function M.pace(machine)
  if not machine.prototype.electric_energy_source_prototype then return 1 end
  local sub = machine.electric_network
  return sub and sub.parent_network.flow_last_tick.consumption_satisfaction or 0
end

-- When a machine is no longer producing, THE one rule: nothing finished for M.patience(it) ticks - two of its crafts at the
-- speed its power allows now (M.pace), at least 30 s (a burner drill's ore comes every 4 s, and the first takes a moment). Longer only where said why (job/feed.LIMIT).
local PATIENCE = 30 * 60
function M.patience(machine, recipe)
  if machine.type ~= "furnace" and machine.type ~= "assembling-machine" then return PATIENCE end
  recipe = recipe or machine.get_recipe()
  local pace = M.pace(machine)
  return math.max(recipe and pace > 0 and math.ceil(recipe.energy / (machine.crafting_speed * pace) * 120) + 60 or 0, PATIENCE)
end

local CAUSES = {full = "has a full output", power = "has no power", fuel = "has no fuel", short = "has nothing coming in"}

-- Why a crafting machine with work in it isn't doing it, as the machine says itself ("has no fuel"), or nil.
function M.cause(machine)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine") and M.holding(machine)) then return nil end
  return M.stalled(machine) or CAUSES[status.kind(machine.status)]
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
