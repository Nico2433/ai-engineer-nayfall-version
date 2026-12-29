-- FEED: what a machine of ours takes by hand.
-- Reads the game and hands the facts to job/feed_decide.lua, which works the answer out, and `put` is the hand that moves it. It
-- tells nobody, starts no job, fetches nothing and writes nothing of its own: whoever wants to put something into a machine asks
-- here and does the rest.
local containers = require("scripts.core.containers")
local inventory = require("scripts.core.inventory")
local core_proto = require("scripts.core.proto")
local fuel = require("scripts.knowledge.fuel")
local ledger = require("scripts.knowledge.goals_ledger")
local reach = require("scripts.knowledge.reach")
local D = require("scripts.job.feed_decide")

local M = {}

-- Whether a recipe a furnace of prototype `p` crafts takes `item`.
local function made_there(p, item)
  for _, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = item}}}}) do
    if core_proto.crafted_by(r, p.crafting_categories) then return true end
  end
  return false
end

-- True when `item` (of `quality`) may go into `machine` by hand, else {no = code, ...} (job/feed_decide). No item: everything.
function M.may(rec, machine, item, quality)
  local f = {type = machine.type, item = item}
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
function M.wants(rec, machine, item, quality)
  local slot = machine.get_fuel_inventory()
  if not slot then return nil end
  local held = slot.get_item_count(item)
  return D.wants({type = machine.type, slot = slot.can_insert({name = item, quality = quality, count = 1}), held = held}), held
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

return M
