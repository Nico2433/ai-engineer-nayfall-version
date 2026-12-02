-- Where items come from without a recipe, read from prototypes (any mod's): the entities that drop an item
-- when mined (ore patches, trees, rocks, fish, plants), whether the engineer can mine each by hand, and the
-- items that spoil into it. Built once on first use from prototypes only, every list sorted by name, so
-- every game in a multiplayer session builds the same index and makes the same choices. Only presence on
-- the map (M.present) is remembered, in storage.
local M = {}

-- How far from a search center sources count, for planning (reach.makeable, autopilot) and for the mine
-- job's search alike: what's planned with is what gets mined.
M.REACH = 256
-- Presence answers are kept this long (a source mined out or regrown is seen again after it).
local PRESENT_TICKS = 1800

local TYPES = {"resource", "tree", "simple-entity", "fish", "plant"}
local mined_from, spoiled_from, smelted_by -- item -> list

local function add(t, k, v)
  local list = t[k]
  if not list then list = {}; t[k] = list end
  list[#list + 1] = v
end

local function build()
  mined_from, spoiled_from, smelted_by = {}, {}, {}
  local character = prototypes.entity.character
  local categories = character and character.resource_categories or {["basic-solid"] = true}
  for name, proto in pairs(prototypes.get_entity_filtered({{filter = "type", type = TYPES}})) do
    local props = proto.mineable_properties
    if props and props.minable then
      -- A character mines a resource only of its own categories (not deep or hard ores), never one that
      -- needs a fluid; trees, rocks, fish and plants need nothing.
      local hand = not props.required_fluid and (proto.type ~= "resource" or categories[proto.resource_category] == true)
      local seen = {}
      for _, product in ipairs(props.products or {}) do
        if product.type == "item" and not seen[product.name] then
          seen[product.name] = true
          add(mined_from, product.name, {name = name, hand = hand, resource = proto.type == "resource"})
        end
      end
    end
  end
  for name, item in pairs(prototypes.item) do
    local result = item.spoil_result
    if result then add(spoiled_from, result.name, name) end
  end
  -- Recipes of one item ingredient making the item (smelting-shaped; the caller checks the machine).
  for name, recipe in pairs(prototypes.recipe) do
    local ingredients = recipe.ingredients
    if #ingredients == 1 and ingredients[1].type == "item" then
      for _, product in ipairs(recipe.products or {}) do
        if product.type == "item" and product.name ~= ingredients[1].name then add(smelted_by, product.name, name) end
      end
    end
  end
  for _, list in pairs(mined_from) do table.sort(list, function(a, b) return a.name < b.name end) end
  for _, list in pairs(spoiled_from) do table.sort(list) end
  for _, list in pairs(smelted_by) do table.sort(list) end
end

local NONE = {}

-- Entities that drop `item` when mined: {name, hand, resource}.
function M.of(item)
  if not mined_from then build() end
  return mined_from[item] or NONE
end

-- Names of the entities the engineer can mine by hand for `item`.
local hand_cache = {}
function M.hand(item)
  local names = hand_cache[item]
  if names then return names end
  names = {}
  for _, s in ipairs(M.of(item)) do
    if s.hand then names[#names + 1] = s.name end
  end
  hand_cache[item] = names
  return names
end

-- Items that spoil into `item`.
function M.spoils_into(item)
  if not mined_from then build() end
  return spoiled_from[item] or NONE
end

-- Recipes of one item ingredient whose products include `item`.
function M.smelted_by(item)
  if not mined_from then build() end
  return smelted_by[item] or NONE
end

-- When `item` comes from living things that aren't ore patches on this planet's prototypes, and can be farmed
-- (Lignumis's gold ore: a tree, gold-stromatolite, that also gives gold-bacteria and its own seed, and a plant
-- of the same kind; or an item that spoils from one's product): {harvest = entity names the engineer mines by
-- hand (trees, plants), via = items between when it spoils from something, seed = the seed item among what
-- they give (first by name), plant = what the seed grows, tower = first agricultural tower item}; else nil.
-- Prototypes only, sorted. Wood from ordinary trees (no seed among their products) is not one; nor is
-- anything with a hand-minable ore or rock source.
function M.plant_path(item)
  local function living(name, any)
    local out, other = {}, false
    for _, s in ipairs(M.of(name)) do
      if s.hand then
        local proto = prototypes.entity[s.name]
        if proto and (proto.type == "plant" or proto.type == "tree") then out[#out + 1] = s.name else other = true end
      end
    end
    if other and not any then return nil end
    table.sort(out)
    return #out > 0 and out or nil
  end
  local function seed_of(names)
    local seeds = {}
    for _, n in ipairs(names) do
      for _, product in ipairs(prototypes.entity[n].mineable_properties.products or {}) do
        local it = product.type == "item" and prototypes.item[product.name]
        if it and it.plant_result then seeds[#seeds + 1] = {seed = product.name, plant = it.plant_result.name} end
      end
    end
    table.sort(seeds, function(a, b) return a.seed < b.seed end)
    return seeds[1]
  end
  local function walk(name, depth, via)
    local names = living(name, depth > 0)
    if names then return names, via end
    if depth >= 3 or #M.hand(name) > 0 then return nil end
    for _, from in ipairs(M.spoils_into(name)) do
      local n, v = walk(from, depth + 1, {from, table.unpack(via)})
      if n then return n, v end
    end
  end
  local names, via = walk(item, 0, {})
  if not names then return nil end
  local found = seed_of(names)
  if not found then return nil end
  local towers = {}
  for _, proto in pairs(prototypes.entity) do
    if proto.type == "agricultural-tower" and proto.items_to_place_this and proto.items_to_place_this[1] then
      towers[#towers + 1] = proto.items_to_place_this[1].name
    end
  end
  table.sort(towers)
  return {harvest = names, via = via, seed = found.seed, plant = found.plant, tower = towers[1]}
end

-- The sentence for such an item: where it really comes from and what to do instead of drills.
function M.plant_text(item, path)
  local from = table.concat(path.harvest, ", ")
  local chain = #path.via > 0 and (item .. " comes from " .. table.concat(path.via, " <- ") .. ", got from " .. from)
    or (item .. " is got from " .. from)
  return chain .. " (living things, not an ore patch: mine them by hand; a mining drill can't). To farm it: plant " ..
    path.seed .. " (grows " .. path.plant .. ") with a " .. (path.tower or "agricultural tower") ..
    ": `goal` for " .. path.seed .. ". Never drills"
end

-- Whether any entity in `names` is within REACH of `center` on `surface`. A wide search, so the answer is
-- kept in storage (deterministic) per surface, center tile and `key` for PRESENT_TICKS: decisions made
-- while waiting don't scan 256 tiles again every time, least of all for something that isn't there.
local function seen_near(surface, key, center, count)
  storage.sources_seen = storage.sources_seen or {}
  local seen = storage.sources_seen
  local k = surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|" .. key
  local hit = seen[k]
  if hit and game.tick < hit.till then return hit.found end
  -- (Expired answers are dropped as new ones come in, so the table stays small.)
  for old, v in pairs(seen) do
    if game.tick >= v.till then seen[old] = nil end
  end
  local found = count() > 0
  seen[k] = {found = found, till = game.tick + PRESENT_TICKS}
  return found
end

function M.present(surface, key, names, center)
  if #names == 0 then return false end
  return seen_near(surface, key, center, function()
    return surface.count_entities_filtered{name = names, position = center, radius = M.REACH, limit = 1}
  end)
end

-- Whether `entity` is a plant still growing: mined by hand before `tick_grown` it gives nothing and is gone
-- (Obsidiax's starter rock plants, created at its first visit, take 5 minutes).
function M.growing(entity)
  return entity.type == "plant" and (entity.tick_grown or 0) > game.tick
end

-- Ticks until the first plant among `names` within REACH of `center` is grown, or nil when none of them is
-- growing there, and that plant's name. Only plants are scanned (a few hundred at most: trees and rocks are
-- other types). Ties go to the first name, so every peer says the same.
function M.grown_in(surface, names, center)
  local plants = {}
  for _, n in ipairs(names) do
    local p = prototypes.entity[n]
    if p and p.type == "plant" then plants[#plants + 1] = n end
  end
  if #plants == 0 then return nil end
  local soon, which
  for _, e in ipairs(surface.find_entities_filtered{name = plants, position = center, radius = M.REACH}) do
    local t = (e.tick_grown or 0) - game.tick
    if t > 0 and (not soon or t < soon or (t == soon and e.name < which)) then soon, which = t, e.name end
  end
  return soon, which
end

-- The same for tiles: whether any tile in `names` is within REACH of `center` (cached the same way).
function M.tiles_present(surface, key, names, center)
  if #names == 0 then return false end
  return seen_near(surface, key, center, function()
    return surface.count_tiles_filtered{name = names, position = center, radius = M.REACH, limit = 1}
  end)
end

-- Forgets what was seen of `item`'s hand sources on `surface` (every center): a mine job found none left,
-- so the next decision looks again instead of trusting a "present" for up to PRESENT_TICKS.
function M.forget(surface, item)
  local seen = storage.sources_seen
  if not seen then return end
  local prefix, suffix = surface.name .. "|", "|hand:" .. item
  for k in pairs(seen) do
    if k:sub(1, #prefix) == prefix and k:sub(-#suffix) == suffix then seen[k] = nil end
  end
end

-- Whether something the engineer can mine by hand for `item` is within REACH of `center`.
function M.hand_near(surface, item, center)
  return M.present(surface, "hand:" .. item, M.hand(item), center)
end

-- The fuel found around the start (goals.fuel_item, until fuel_for): the best by fuel value, then name, of
-- what the resource patches within 192 tiles (a square) of `center` give, and wood when there are trees
-- there. Lignumis: peat. Nil when nothing there burns.
function M.start_fuel(surface, center)
  local area = {{center.x - 192, center.y - 192}, {center.x + 192, center.y + 192}}
  local candidates, names = {}, {}
  for _, e in ipairs(surface.find_entities_filtered{area = area, type = "resource"}) do
    if not names[e.name] then
      names[e.name] = true
      local props = e.prototype.mineable_properties
      for _, p in ipairs(props and props.products or NONE) do candidates[p.name] = true end
    end
  end
  if surface.count_entities_filtered{area = area, type = "tree", limit = 1} > 0 then candidates.wood = true end
  local best, best_value
  local list = {}
  for item in pairs(candidates) do list[#list + 1] = item end
  table.sort(list)
  for _, item in ipairs(list) do
    local proto = prototypes.item[item]
    local value = proto and proto.fuel_value or 0
    if value > 0 and (not best_value or value > best_value) then best, best_value = item, value end
  end
  return best
end

-- How likely one product entry comes out at all (`probability`, and Factorio 2.1's `independent_probability`:
-- Lignumis's peat gives wood that way, 10% of the time).
local function chance(product)
  return (product.probability or 1) * (product.independent_probability or 1)
end

-- What one product entry gives on average.
function M.amount(product)
  return (product.amount or ((product.amount_min or 1) + (product.amount_max or 1)) / 2) * chance(product)
end

-- What mining entity `name` once gives of `item` on average, and whether it always gives some (a product
-- entry without a probability below 1). An entry with amount_min 0 counts as sure too, though it may give
-- none: it's still a main product (only chance-based entries are by-products here).
function M.yield(name, item)
  local proto = prototypes.entity[name]
  local props = proto and proto.mineable_properties
  local n, sure = 0, false
  for _, p in ipairs(props and props.products or NONE) do
    if p.name == item then
      n = n + M.amount(p)
      if chance(p) >= 1 then sure = true end
    end
  end
  return n, sure
end

-- `names` (entities dropping `item`) split into the ones to mine first and the by-product ones to mine only
-- when none of those is within reach: an entity that gives `item` only by chance, and on average under half
-- what the best sure source gives per mining action (Lignumis's peat: wood 10% of the time, 0.45 a mine,
-- where a tree gives 4). Nil when there's nothing to split. Order kept (by name).
function M.by_yield(item, names)
  local best = 0
  for _, name in ipairs(names) do
    local n, sure = M.yield(name, item)
    if sure and n > best then best = n end
  end
  if best == 0 then return nil end
  local first, rest = {}, {}
  for _, name in ipairs(names) do
    local n, sure = M.yield(name, item)
    if not sure and n < best / 2 then rest[#rest + 1] = name else first[#first + 1] = name end
  end
  if #rest == 0 then return nil end
  return first, rest
end

return M
