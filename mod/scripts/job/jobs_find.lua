-- Job part, finding: resolving mine names, nearest-source search, entity_at, smelting lookups (owns the smelting_by_input cache).
local shared = require("scripts.job.jobs_shared")
local sorted = require("scripts.core.sorted")
local M = shared.facade
local util = require("scripts.core.util")
local sources = require("scripts.knowledge.sources")

local P = {}

local SMELTING = {smelting = true} -- (any of a recipe's categories: util.crafted_by)

---------------------------------------------------------------------------
-- Finding things to mine

-- Entity names that drop `item` when mined by hand (iron-ore -> iron ore patches, wood -> trees, gold-ore
-- -> Lignumis's stromatolites, ...): resources of the character's categories without a fluid, trees, rocks,
-- fish and plants (sources.lua). Read only.
local function sources_of(item)
  return sources.hand(item)
end

-- What a player would call it: "trees" gives wood, "rocks" gives stone. Without these the AI is told
-- trees can't be mined by hand, and believes it.
local ALIASES = {tree = "wood", trees = "wood", rock = "stone", rocks = "stone"}

-- Resolve a name the AI gave: an entity name (big-rock) or an item it wants (iron-ore, wood, stone).
function M.resolve(name)
  if type(name) == "string" then name = ALIASES[name:lower()] or name end
  if prototypes.item[name] then
    local names = sources_of(name)
    if #names > 0 then return {table.unpack(names)}, name end
  end
  if prototypes.entity[name] then return {name}, nil end
  util.fail("Nothing called '" .. tostring(name) .. "' can be mined by hand. Use the item you want or an entity name " ..
    "from observe's resources or nature. Enemies (nests, worms, biters) are not found with find: clear at a ping or at x, y goes for them, defense status lists the nests seen." .. util.did_you_mean(name))
end

-- Nearest matching entity, searching outward; `skip` holds positions to avoid, and `bases` (from
-- util.enemy_bases) rules out anything too close to an enemy nest. With `home` (where the things go
-- afterwards, or where mining started), it's the shortest trip from `from` to it and on to `home`:
-- going for each next rock nearest the engineer drifted further from the base with every one.
-- With `want` ({item, count}), it's the least effort per useful item on that trip (sources.effort) instead,
-- looking wider while something farther could still be better, up to 128 tiles once anything was found.
-- `towers` (boxes, site.tower_areas): plants inside one are a tower's crop and never taken.
function M.nearest(surface, names, from, skip, max_radius, bases, home, want, towers)
  local limit = max_radius or sources.REACH
  local best, best_d = nil, math.huge
  local function in_tower(entity)
    if not (towers and entity.type == "plant") then return false end
    local p = entity.position
    for _, b in ipairs(towers) do
      if p.x >= b.left_top.x and p.x <= b.right_bottom.x and p.y >= b.left_top.y and p.y <= b.right_bottom.y then return true end
    end
    return false
  end
  for _, step in ipairs({16, 48, 128, limit}) do
    local radius = want and math.min(step, limit) or step
    local function consider(entity)
      local key = entity.position.x .. "," .. entity.position.y
      -- (A plant still growing would give nothing and be gone.)
      if not (skip and skip[key]) and not (bases and util.base_near(bases, entity.position)) and not sources.growing(entity)
        and not in_tower(entity) then
        local d = util.distance(from, entity.position) + (home and util.distance(entity.position, home) or 0)
        if want then d = sources.effort(entity, want.item, want.count, d) end
        if d < best_d then best, best_d = entity, d end
      end
    end
    for _, entity in ipairs(surface.find_entities_filtered{name = names, position = from, radius = radius}) do consider(entity) end
    if home then
      for _, entity in ipairs(surface.find_entities_filtered{name = names, position = home, radius = radius}) do consider(entity) end
    end
    if want and radius == limit then break end
    if best then
      if not want or radius >= 128 then break end
      -- Anything not seen yet lies outside both search circles. Only widen for
      -- names that could still beat the incumbent (don't rescan a dense ore patch).
      local remaining = {}
      for _, name in ipairs(names) do
        if sources.effort_floor({name}, want.item, want.count, home and 2 * radius or radius) < best_d then
          remaining[#remaining + 1] = name
        end
      end
      if #remaining == 0 then break end
      names = remaining
    end
  end
  if best then return best, util.distance(from, best.position) end
  return nil
end

-- The entity whose footprint covers `position`, else the nearest one within a tile.
-- In order: a non-hidden entity covering it, a hidden one covering it, the nearest non-hidden within a tile, the
-- nearest hidden one. (A mod's helper under a building, like the heater the Obsidiax compat pack puts under our
-- builds by lava, was taken for the burner inserter above it; Obsidiax's failed engineer's chest is hidden too,
-- and a take at its spot must not hit a container beside it.)
local function entity_at(surface, position, filter)
  local function ok(entity, hidden)
    return entity.valid and entity.type ~= "character" and entity.prototype.hidden == hidden and (not filter or filter(entity))
  end
  local exact = surface.find_entities_filtered{position = position}
  for _, hidden in ipairs({false, true}) do
    for _, entity in ipairs(exact) do
      if ok(entity, hidden) then return entity end
    end
  end
  local near = surface.find_entities_filtered{position = position, radius = 1.2}
  for _, hidden in ipairs({false, true}) do
    local best, best_d
    for _, entity in ipairs(near) do
      local d = util.distance(position, entity.position)
      if ok(entity, hidden) and (not best_d or d < best_d) then best, best_d = entity, d end
    end
    if best then return best end
  end
end

-- Single-ingredient smelting recipes by ingredient ({{recipe, product}, ...} by recipe name), built once per
-- load from prototypes only, in sorted order (the same on every client; enabled is read from the force per call).
local smelting_by_input

local function smelting_recipes(item)
  if not smelting_by_input then
    smelting_by_input = {}
    local names = sorted.keys(prototypes.recipe)
    for _, name in ipairs(names) do
      local r = prototypes.recipe[name]
      local p = r.main_product
      if p and util.crafted_by(r, SMELTING) and #r.ingredients == 1 then
        local input = r.ingredients[1].name
        smelting_by_input[input] = smelting_by_input[input] or {}
        table.insert(smelting_by_input[input], {name, p.name})
      end
    end
  end
  return smelting_by_input[item]
end

-- What `item` smelts into, when a furnace takes it (iron-ore -> iron-plate).
local function smelts_into(force, item)
  for _, r in ipairs(smelting_recipes(item) or {}) do
    local recipe = force.recipes[r[1]]
    if recipe and recipe.enabled then return r[2] end
  end
end

P.SMELTING = SMELTING
P.entity_at = entity_at
P.smelts_into = smelts_into
P.sources_of = sources_of

return P
