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
    known = p ~= nil and p.type == "assembling-machine" and (p.crafting_categories or {})[M.CATEGORY] == true and #p.fluidbox_prototypes == 0
    set_by_recipe[name] = known
  end
  return known
end
-- Whether `thing` (an entity or its prototype) is a furnace that takes nothing until its recipe is set.
function M.by_recipe(thing) return thing.type == "assembling-machine" and is_set_by_recipe(thing.name) end
-- Whether `thing` (an entity or its prototype) is a furnace.
function M.is(thing) return thing.type == "furnace" or M.by_recipe(thing) end
-- The recipe to place an entity `name` with to make `recipe`: nil for a furnace that takes what it is fed.
function M.placed_with(name, recipe)
  local p = name and prototypes.entity[name]
  return p and p.type == "assembling-machine" and recipe or nil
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
  if fuel and fuel.can_insert({name = item}) then return nil end
  local current = machine.get_recipe()
  if current and (not recipe or current.name == recipe) then
    for _, i in ipairs(current.ingredients) do if i.name == item then return nil end end
  end
  local want = recipe or M.recipe_for(machine.force, machine.prototype, item)
  if not want then return "nothing it can make now uses " .. item .. " alone" end
  if current and (machine.is_crafting() or not machine.get_inventory(defines.inventory.crafter_input).is_empty()) then
    return "it is set to " .. current.name .. " and still has some to make", true
  end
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

-- A furnace set by recipe with none yet, fed by a drill that mines `item`: set to smelt it. Returns the recipe set, or nil.
function M.fed_with(machine, item)
  if not (item and M.by_recipe(machine)) or machine.get_recipe() then return nil end
  local want = M.recipe_for(machine.force, machine.prototype, item)
  if want then machine.set_recipe(want) end
  return want
end

return M
