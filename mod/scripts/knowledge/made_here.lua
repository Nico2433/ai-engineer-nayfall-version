-- Whether an item is made here: by a running or complete goal of the engineer's, or by the force's machines on this
-- surface, whoever put them up (whose they are matters for taking from them, asked elsewhere). One answer for everybody
-- who decides whether something still has to be automated.
local index = require("scripts.knowledge.index")
local group = require("scripts.core.group")

local M = {}

local function yields(recipe, item)
  for _, p in ipairs(recipe.prototype.products) do
    if p.name == item then return true end
  end
  return false
end

-- Whether `m`, set to a recipe that yields `item`, stopped or goes on with some of it in its output. (Not
-- products_finished: it counts a machine's whole life, whatever its recipe was then.)
local function holds(m, item)
  local s = m.status
  if s ~= defines.entity_status.full_output and s ~= defines.entity_status.working then return false end
  local out = m.get_output_inventory()
  return out ~= nil and out.get_item_count(item) > 0
end

-- "goal", "machines" or false; nil while the surface is still being looked through (ask again: never a goal to add or a
-- question to the player on it). A machine counts while it holds the item, or while some was made here in the last ten
-- minutes: a moment's shortage keeps it, a long dry spell doesn't. The flow alone never does (hand crafting adds to it,
-- and full machines add nothing).
function M.of(surface, force, item, goal_list)
  for _, g in ipairs(goal_list or {}) do
    if g.item == item and g.surface == surface.name and (g.status == "ACTIVE" or g.status == "COMPLETE") then return "goal" end
  end
  local data = index.get(surface, force)
  if not data then return nil end
  local flow
  for _, r in ipairs(data.machines[item] or {}) do
    local m = r.entity
    if m and m.valid and (m.type == "assembling-machine" or m.type == "furnace") then
      local recipe = group.recipe_of(m)
      if recipe and yields(recipe, item) then
        if holds(m, item) then return "machines" end
        flow = flow or force.get_item_production_statistics(surface).get_flow_count{name = item, category = "input",
          precision_index = defines.flow_precision_index.ten_minutes}
        if flow > 0 then return "machines" end
      end
    end
  end
  return false
end

return M
