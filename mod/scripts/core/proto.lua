-- Prototype and entity reads: recipe categories, entity status names, drill targets (split from util.lua).
local sorted = require("scripts.core.sorted")

local M = {}

-- A recipe's crafting category (a recipe or its prototype). Factorio 2.1 gives recipes a list of them
-- (every base recipe has one); 2.0 had a single `category`. Plain tables standing in for recipes (in
-- plans and tests) keep `category`.
-- For display only: deciding a machine or hand crafting goes through `categories`/`crafted_by`.
function M.category(recipe)
  if type(recipe) == "table" and recipe.category then return recipe.category end
  local list = recipe.categories
  return list and list[1] or "crafting"
end

-- All of a recipe's crafting categories, in the recipe's own order (Gleba Reborn adds `organic` to
-- vanilla recipes; its own list three). Plain tables with a single `category` give a list of one.
function M.categories(recipe)
  if type(recipe) == "table" and recipe.category then return {recipe.category} end
  local list = recipe.categories
  return list and list[1] and list or {"crafting"}
end

-- The first of a recipe's categories in `set` (a crafting_categories table: a character's or a
-- machine's), or nil: whoever crafts any of them can make it.
function M.crafted_by(recipe, set)
  if not set then return nil end
  for _, c in ipairs(M.categories(recipe)) do
    if set[c] then return c end
  end
end

-- What an entity prototype's energy comes from, read from the prototype: "burner" (fuel), "electric", "heat" (a heat source
-- reaching it), "fluid", "void" (nothing needed), nil for a building with none. The one place the kinds are told apart.
function M.energy_kind(proto)
  if not proto then return nil end
  local function has(key)
    local ok, v = pcall(function() return proto[key] end)
    return ok and v ~= nil and v ~= false
  end
  if has("burner_prototype") then return "burner" end
  if has("electric_energy_source_prototype") then return "electric" end
  if has("heat_energy_source_prototype") then return "heat" end
  if has("fluid_energy_source_prototype") then return "fluid" end
  if has("void_energy_source_prototype") then return "void" end
  return nil
end

-- Whether what the drill mines comes out as fluid: it drops nothing anywhere, so no drop target is no fault of its.
function M.gives_fluid(drill)
  local t = drill.mining_target
  local products = t and t.valid and t.prototype.mineable_properties.products
  if not (products and products[1]) then return false end
  for _, p in ipairs(products) do if p.type ~= "fluid" then return false end end
  return true
end

-- The building a drill drops its output into, or nil when it drops on the ground. drop_target isn't
-- always set yet for a building placed after the drill, so look at the drop position too.
function M.drill_target(drill)
  local target = drill.drop_target
  if target and target.valid then return target end
  local p = drill.drop_position
  for _, entity in ipairs(drill.surface.find_entities_filtered{area = {{p.x - 0.01, p.y - 0.01}, {p.x + 0.01, p.y + 0.01}},
    force = drill.force}) do
    if entity ~= drill and entity.type ~= "character" and (entity.get_fuel_inventory() or entity.get_output_inventory()
      or entity.type == "container") then
      drill.drop_target = entity
      return entity
    end
  end
end

local status_names
function M.status_name(status)
  if not status then return nil end
  if not status_names then
    status_names = {}
    for name, value in pairs(defines.entity_status) do status_names[value] = name end
  end
  return status_names[status]
end

-- A mod can replace what was just built (the mortar turrets are swapped for tilted ones on the build event): the one that stands there now.
function M.settled(entity, surface, force, proto_name, position)
  if entity and entity.valid then return entity end
  local ok, kind = pcall(function() return prototypes.entity[proto_name].type end)
  if not ok then return nil end
  return surface.find_entities_filtered{position = position, radius = 2, force = force, type = kind}[1]
end

-- Whether a player could drive this vehicle from the map (a vehicle entity or prototype, or its name): its prototype's
-- `allow_remote_driving`, which has no runtime field, so data-final-fixes.lua publishes it as the mod-data `ai-engineer-remote`.
function M.remote_driving(vehicle)
  local name = type(vehicle) == "string" and vehicle or vehicle.name
  local md = prototypes.mod_data["ai-engineer-remote"]
  return md ~= nil and md.data[name] == true
end

-- The tiles holding each fluid (tile.fluid.name -> {tile names}), tile names sorted.
function M.fluid_tiles()
  local out = {}
  for _, name in ipairs(sorted.keys(prototypes.tile)) do
    local f = prototypes.tile[name].fluid
    if f then
      local list = out[f.name] or {}
      list[#list + 1] = name
      out[f.name] = list
    end
  end
  return out
end

-- The recipes (not hidden) that make an item or fluid, and that take it as an ingredient, as sorted recipe
-- names: a memo of prototypes only, built on first use (a scan of every recipe, once per load), so the same
-- on every peer. Callers read the force's recipe (enabled and the rest) by the name.
local made_by, used_in
local function recipe_index()
  if made_by then return end
  made_by, used_in = {}, {}
  for _, name in ipairs(sorted.keys(prototypes.recipe)) do
    local r = prototypes.recipe[name]
    if not r.hidden then
      local seen = {}
      for _, p in ipairs(r.products) do
        if not seen[p.name] then
          seen[p.name] = true
          local list = made_by[p.name] or {}
          list[#list + 1] = name
          made_by[p.name] = list
        end
      end
      seen = {}
      for _, i in ipairs(r.ingredients) do
        if not seen[i.name] then
          seen[i.name] = true
          local list = used_in[i.name] or {}
          list[#list + 1] = name
          used_in[i.name] = list
        end
      end
    end
  end
end
local NONE = {}
function M.recipes_making(item)
  recipe_index()
  return made_by[item] or NONE
end
function M.recipes_using(item)
  recipe_index()
  return used_in[item] or NONE
end

-- The technologies (names, sorted) whose research unlocks `recipe`: an index of the prototypes, built once.
local unlock_index
function M.unlockers(recipe)
  if not unlock_index then
    unlock_index = {}
    for name, tech in pairs(prototypes.technology) do
      for _, effect in ipairs(tech.effects or {}) do
        if effect.type == "unlock-recipe" then
          unlock_index[effect.recipe] = unlock_index[effect.recipe] or {}
          table.insert(unlock_index[effect.recipe], name)
        end
      end
    end
    for _, list in pairs(unlock_index) do table.sort(list) end
  end
  return unlock_index[recipe] or {}
end

return M
