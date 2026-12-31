-- Prototype and entity reads: recipe categories, entity status names, drill targets (split from util.lua).
local words = require("scripts.words.init")
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local staged = require("scripts.core.staged")

local M = {}

-- How far a pole of `name` reaches by wire. (The one reading of the prototype's two reaches; knowledge/poles.lua hands them on.)
function M.wire_of(name, quality)
  local p = prototypes.entity[name]
  local ok, v = pcall(function() return p.get_max_wire_distance(quality) end)
  return (ok and v) or p.max_wire_distance or 7.5
end

-- Half the side of the square it powers (0 for none).
function M.supply_of(name, quality)
  local p = prototypes.entity[name]
  local ok, v = pcall(function() return p.get_supply_area_distance(quality) end)
  return ok and v or 2.5
end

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

-- What the recipe prototype `recipe` is for, where one name is wanted: its main product, else the item it is named after,
-- else the first item it gives.
function M.product(recipe)
  if recipe.main_product then return recipe.main_product.name end
  local first
  for _, p in ipairs(recipe.products) do
    if p.name == recipe.name then return p.name end
    if p.type == "item" then first = first or p.name end
  end
  return first
end

-- Why crafting machine prototype `p` can't be set to `recipe`, or nil when one of the recipe's categories is its own: the engine takes
-- any other without a word, so this is asked first. The sentence names what does make it (by hand, and the machines).
-- Nor does it hold a script to the recipe's surface conditions (the machine crafts it): those are asked here too, of `surface`.
function M.recipe_refusal(p, recipe, surface)
  if M.crafted_by(recipe, p.crafting_categories) then
    local ok, why = M.surface_ok(recipe.prototype, surface)
    if ok then return nil end
    return recipe.name .. " can't be made here: " .. words.say(why)
  end
  local names, seen = {}, {}
  for _, c in ipairs(M.categories(recipe)) do
    for name, m in pairs(prototypes.get_entity_filtered{{filter = "crafting-category", crafting_category = c}}) do
      if m.type ~= "character" and not m.hidden and not seen[name] then seen[name] = true; names[#names + 1] = name end
    end
  end
  table.sort(names)
  local hand = prototypes.entity.character
  if hand and M.crafted_by(recipe, hand.crafting_categories) then table.insert(names, 1, "hand (craft)") end
  return "A " .. p.name .. " doesn't make " .. recipe.name .. (#names > 0 and (": it is made by " .. table.concat(names, ", ")) or ": nothing here makes it")
end

-- Sets `machine` to `recipe`: whether it has it now, read back from the machine (set_recipe raises nothing for one it can't take),
-- and the stacks the change took out of it, which are the caller's to keep (job/feed.lua `change_recipe` puts them in the pack).
function M.set_recipe(machine, recipe)
  local ok, removed = pcall(machine.set_recipe, recipe)
  local now = ok and machine.get_recipe()
  return now ~= nil and now ~= false and now.name == recipe, ok and removed or nil
end

-- Whether item prototype `item` burns in `categories` (a burner's fuel_categories: a set by name).
function M.burns(item, categories)
  local ok, cats = pcall(function() return item.fuel_categories end)
  for k, v in pairs(ok and cats or {}) do
    if categories[type(k) == "string" and k or v] then return true end
  end
  return false
end

-- A prototype's `field`, or nil where this kind has none.
local function read(it, field)
  local ok, v = pcall(function() return it[field] end)
  if ok then return v end
end

-- Which of `names` (item names) to burn for `categories` (a set of fuel category names), or nil: nothing that is planted while anything
-- else burns, then the most energy, then the name. What builds something (a wooden chest) isn't burnt. The one choice of fuel: a
-- machine's, a grid's, a vehicle's, the kit's fetch.
function M.best_fuel(names, categories)
  local best, value, planted
  for _, name in ipairs(names) do
    local it = prototypes.item[name]
    local power = read(it, "fuel_value") or 0
    local seed = read(it, "plant_result") ~= nil
    if power > 0 and (seed or not read(it, "place_result")) and M.burns(it, categories) then
      if not best or (planted and not seed) or (planted == seed and (power > value or (power == value and name < best))) then
        best, value, planted = name, power, seed
      end
    end
  end
  return best
end

-- The best of what `inv` holds that burns in `categories`, or nil: its name and the quality held (normal where there is that), which
-- is what has to be asked for to move it.
function M.held_fuel(inv, categories)
  local names, quality = {}, {}
  for _, s in ipairs(inv.get_contents()) do
    names[#names + 1] = s.name
    local q = type(s.quality) == "string" and s.quality or s.quality and s.quality.name or "normal"
    if not quality[s.name] or q == "normal" then quality[s.name] = q end
  end
  local name = M.best_fuel(names, categories)
  if name then return name, quality[name] end
end

-- The names of the items `want(prototype, what it places)` picks, hidden ones left out, sorted (from prototypes: callers keep them).
function M.item_names(want)
  local out = {}
  for name, it in pairs(prototypes.item) do
    if not it.hidden and want(it, it.place_result) then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

-- The names of the items that place an entity of `type`, hidden ones left out, sorted (the game's own filter: a walk over every
-- item read each one's place_result, 2-5 ms cold).
function M.placing(type)
  local out = {}
  for name, item in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = type}}}}) do
    if not item.hidden then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

-- How likely a product entry (a recipe's, or what mining gives) comes out at all: its own roll (`independent_probability`; a test's
-- recipe may say `probability`) and its range of a roll the recipe's products share (`shared_probability`).
function M.chance(product)
  local shared = product.shared_probability
  return (product.probability or product.independent_probability or 1) * (shared and shared.max - shared.min or 1)
end

-- What a product entry gives on average: its amount (or the mean of the range) and extra count, times its chance. With a
-- productivity `bonus`, the bonus crafts too: each gives the amount less what the product leaves out of productivity (a
-- catalyst that only comes back), its extra count rolled again.
function M.average(product, bonus)
  local n = product.amount or ((product.amount_min or 1) + (product.amount_max or 1)) / 2
  local extra = product.extra_count_fraction or 0
  local more = bonus and bonus > 0 and bonus * (math.max(n - (product.ignored_by_productivity or 0), 0) + extra) or 0
  return (n + extra + more) * M.chance(product)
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
  for _, entity in ipairs(drill.surface.find_entities_filtered{area = geometry.box_around(p, 0.01),
    force = drill.force}) do
    if entity ~= drill and entity.type ~= "character" and (entity.get_fuel_inventory() or entity.get_output_inventory()
      or entity.type == "container") then
      drill.drop_target = entity
      return entity
    end
  end
end

-- The belt, underground end or splitter a drill drops onto, or nil.
function M.drop_belt(drill)
  local p = drill.drop_position
  -- (By what covers the spot: a splitter's centre is between its two tiles.)
  return drill.surface.find_entities_filtered{area = geometry.box_around(p, 0.01),
    type = {"transport-belt", "underground-belt", "splitter"}, limit = 1}[1]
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

-- The recipes (not hidden) that make an item or fluid, and that take it as an ingredient, as recipe
-- names: a memo of prototypes only, built on first use (a scan of every recipe, once per load), so the same
-- on every peer. Callers read the force's recipe (enabled and the rest) by the name.
local push = sorted.push
local build = staged.new({
  {list = function() return staged.raw_names("recipe") end,
    each = function(out, name)
      local r = prototypes.recipe[name]
      if r.hidden then return end
      for _, side in ipairs({{r.products, out.made_by}, {r.ingredients, out.used_in}}) do
        local seen = {}
        for _, x in ipairs(side[1]) do
          if not seen[x.name] then
            seen[x.name] = true
            push(side[2], x.name, name)
          end
        end
      end
    end},
}, function() return {made_by = {}, used_in = {}} end)
local build_unlocks = staged.new({
  {list = function(_, budget) return staged.names("technology", budget) end,
    each = function(out, name)
      for _, effect in ipairs(prototypes.technology[name].effects or {}) do
        if effect.type == "unlock-recipe" then push(out, effect.recipe, name) end
      end
    end},
}, function() return {} end)
local index, unlocks
-- The indexes a slice at a time (core/staged.lua): whether they are complete.
function M.warm(budget)
  index = index or build(budget)
  unlocks = unlocks or index and build_unlocks(budget)
  return unlocks ~= nil
end
local NONE = {}
-- The technologies (names, sorted) whose research unlocks `recipe`.
function M.unlockers(recipe)
  if not unlocks then M.warm() end
  return unlocks[recipe] or NONE
end
-- (Built in the prototypes' own order, which planning goes by; a name's list is sorted when first asked for.)
local sorted_lists = {made_by = {}, used_in = {}}
local function by_name(side, item)
  local out = sorted_lists[side][item]
  if not out then
    if not index then M.warm() end
    local list = index[side][item]
    if not list then return NONE end
    out = {}
    for i, name in ipairs(list) do out[i] = name end
    table.sort(out)
    sorted_lists[side][item] = out
  end
  return out
end
function M.recipes_making(item) return by_name("made_by", item) end
function M.recipes_using(item) return by_name("used_in", item) end
-- The same as recipes_making, in the prototypes' own order.
function M.recipes_making_raw(item)
  if not index then M.warm() end
  return index.made_by[item] or NONE
end

-- The technologies `tech` asks for first that aren't researched yet, sorted.
function M.missing_prerequisites(tech)
  local out = {}
  for name, pre in pairs(tech.prerequisites) do if not pre.researched then out[#out + 1] = name end end
  table.sort(out)
  return out
end

-- Whether everything a technology asks for first is researched.
function M.prerequisites_done(tech)
  return #M.missing_prerequisites(tech) == 0
end

-- A field that may not exist for this type of prototype (the API raises instead of returning nil).
function M.field(object, key)
  local ok, value = pcall(function() return object[key] end)
  if ok then return value end
end

-- Whether `proto`'s surface_conditions (a recipe's or an entity's) hold on `surface`; when not, false and why.
function M.surface_ok(proto, surface)
  local ok, conditions = pcall(function() return proto and proto.surface_conditions end)
  for _, c in ipairs(ok and conditions or {}) do
    local got, value = pcall(surface.get_property, c.property)
    if got and value and ((c.min and value < c.min) or (c.max and value > c.max)) then
      return false, {code = "surface_property", property = c.property, value = value, surface = surface.name}
    end
  end
  return true
end

-- The item (name, count) that places a ghost, or nil.
function M.ghost_item(ghost)
  local place = ghost.ghost_prototype.items_to_place_this
  local first = place and place[1]
  return first and first.name, first and (first.count or 1)
end

return M
