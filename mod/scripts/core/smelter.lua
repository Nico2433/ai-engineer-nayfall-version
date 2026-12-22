-- Furnaces, whatever type a mod gives them. The base game's are of type `furnace`: they take any ore and make what it smelts into. A mod can
-- turn them into assembling machines (Krastorio 2 does): the same machine, but it takes nothing until its recipe is set. Everything that asks
-- "is this a furnace" asks here, and whoever feeds or places one has its recipe set here.
local proto_of = require("scripts.core.proto")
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

-- Smelting recipes by their first ingredient, names sorted: from prototypes only, once per load (the same on every peer; whether
-- a force has one enabled is read per call). A main product per recipe is not asked for here.
local by_input
function M.by_input(item)
  if not by_input then
    by_input = {}
    local names = {}
    for name in pairs(prototypes.recipe) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do
      local r = prototypes.recipe[name]
      local first = r.ingredients[1]
      if first and proto_of.crafted_by(r, {[M.CATEGORY] = true}) then
        by_input[first.name] = by_input[first.name] or {}
        table.insert(by_input[first.name], name)
      end
    end
  end
  return by_input[item] or {}
end

-- What `proto` smelts `item` alone into, of the recipes `force` has: the one named as what it makes first (iron-plate), else by name. nil: none.
function M.recipe_for(force, proto, item)
  local best, best_own
  for name, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = item}}}}) do
    local mine = force.recipes[name]
    if mine and mine.enabled and not r.hidden and #r.ingredients == 1 and proto_of.crafted_by(r, proto.crafting_categories) then
      local own = r.main_product ~= nil and r.main_product.name == name
      if not best or (own and not best_own) or (own == best_own and name < best) then best, best_own = name, own end
    end
  end
  return best
end

-- Makes `machine` ready to be given `item` by engineer `rec`: a furnace set by recipe gets the one that smelts it (`recipe`: that one), when it
-- stands idle and empty of other ore; what it had made comes to the engineer. Returns nil when it can be given it (or isn't such a furnace),
-- else why not, and whether waiting helps (it is finishing something else).
function M.ready(rec, machine, item, recipe)
  if not M.by_recipe(machine) then return nil end
  local fuel = machine.get_fuel_inventory()
  if fuel and (fuel.can_insert({name = item}) or fuel.get_item_count(item) > 0) then return nil end -- (fuel, also with its slot full)
  local current = machine.get_recipe()
  if current and (not recipe or current.name == recipe) then
    for _, i in ipairs(current.ingredients) do if i.name == item then return nil end end
  end
  -- (Somebody else's, set by them: left as it is.)
  if current and (rec.built or {})[machine.unit_number] ~= machine then return "its owner set it to " .. current.name .. ", which doesn't use it" end
  if current and (machine.is_crafting() or not machine.get_inventory(defines.inventory.crafter_input).is_empty()) then
    return "it is set to " .. current.name .. " and still has some to make", true
  end
  local want = recipe or M.recipe_for(machine.force, machine.prototype, item)
  if not want then return "nothing it can make now uses " .. item .. " alone" end
  local e = rec.entity
  for _, left in ipairs(machine.set_recipe(want) or {}) do
    local took = e.insert(left)
    if took < left.count then
      left.count = left.count - took
      e.surface.spill_item_stack{position = e.position, stack = left, force = e.force}
    end
  end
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
  if want then machine.set_recipe(want) end
  return want
end

return M
