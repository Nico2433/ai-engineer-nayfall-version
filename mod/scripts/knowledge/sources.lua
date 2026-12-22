-- Where items come from without a recipe, read from prototypes (any mod's): the entities that drop an item
-- when mined (ore patches, trees, rocks, fish, plants), whether the engineer can mine each by hand, and the
-- items that spoil into it. Built once on first use from prototypes only, every list sorted by name, so
-- every game in a multiplayer session builds the same index and makes the same choices. Only presence on
-- the map (M.present) is remembered, in storage.
local sorted = require("scripts.core.sorted")
local core_proto = require("scripts.core.proto")
local staged = require("scripts.core.staged")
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

local STAGES = {
  {list = function() return sorted.keys(prototypes.get_entity_filtered({{filter = "type", type = TYPES}})) end,
    each = function(out, name)
      local proto = prototypes.entity[name]
      local props = proto.mineable_properties
      if props and props.minable then
        -- A character mines a resource only of its own categories (not deep or hard ores), never one that
        -- needs a fluid; trees, rocks, fish and plants need nothing.
        local hand = not props.required_fluid and (proto.type ~= "resource" or out.categories[proto.resource_category] == true)
        local seen = {}
        for _, product in ipairs(props.products or {}) do
          if product.type == "item" and not seen[product.name] then
            seen[product.name] = true
            add(out.mined, product.name, {name = name, hand = hand, resource = proto.type == "resource"})
          end
        end
      end
    end},
  {list = function(_, budget) return staged.names("item", budget) end,
    each = function(out, name)
      local result = prototypes.item[name].spoil_result
      if result then add(out.spoiled, result.name, name) end
    end},
  -- Recipes of one item ingredient making the item (smelting-shaped; the caller checks the machine).
  {list = function(_, budget) return staged.names("recipe", budget) end,
    each = function(out, name)
      local recipe = prototypes.recipe[name]
      local ingredients = recipe.ingredients
      if #ingredients == 1 and ingredients[1].type == "item" then
        for _, product in ipairs(recipe.products or {}) do
          if product.type == "item" and product.name ~= ingredients[1].name then add(out.smelted, product.name, name) end
        end
      end
    end},
}
local build = staged.new(STAGES, function()
  local character = prototypes.entity.character
  return {mined = {}, spoiled = {}, smelted = {}, categories = character and character.resource_categories or {["basic-solid"] = true}}
end, function(out)
  for _, list in pairs(out.mined) do table.sort(list, function(a, b) return a.name < b.name end) end
  for _, list in pairs(out.spoiled) do table.sort(list) end
  for _, list in pairs(out.smelted) do table.sort(list) end
end)

-- The index a slice at a time (core/staged.lua), for callers that spread the build over ticks.
function M.warm(budget)
  if mined_from then return true end
  local out = build(budget)
  if not out then return false end
  mined_from, spoiled_from, smelted_by = out.mined, out.spoiled, out.smelted
  return true
end

local NONE = {}

-- Entities that drop `item` when mined: {name, hand, resource}.
function M.of(item)
  if not mined_from then M.warm() end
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
  if not mined_from then M.warm() end
  return spoiled_from[item] or NONE
end

-- Recipes of one item ingredient whose products include `item`.
function M.smelted_by(item)
  if not mined_from then M.warm() end
  return smelted_by[item] or NONE
end

-- The sentence for reach.plant_hint's answer: where the item really comes from and how to farm it. The living
-- ENTITIES are what a drill can't mine (the item may have other ways).
function M.plant_text(item, hint)
  local chain = #hint.via > 0 and (item .. " comes from " .. table.concat(hint.via, " <- ") .. ", which the " .. hint.plant .. " gives")
    or (item .. " is given by the " .. hint.plant)
  local by_hand = #hint.harvest > 0 and ("; mine " .. table.concat(hint.harvest, ", ") .. " by hand to harvest (a mining drill can't mine living things)") or ""
  return chain .. by_hand .. ". To farm it: plant " .. hint.seed ..
    (hint.seed_from == "makeable" and " (made from other items here)" or "") .. " with a " .. hint.tower ..
    ": `goal` for " .. hint.seed
end

-- Whether any entity in `names` is within REACH of `center` on `surface`. A wide search, so the answer is
-- kept in storage (deterministic) per surface, center tile and `key` for PRESENT_TICKS: decisions made
-- while waiting don't scan 256 tiles again every time, least of all for something that isn't there.
-- `M.cold_budget` ({left = n}, set by a caller that answers over several calls): how many wide searches this call may still make;
-- past it a search raises M.YIELD instead (pcall it): what was found is kept, so the next call goes on from there.
M.YIELD = {}
-- Expired answers are dropped so the table stays small: at most once per SWEEP_EVERY ticks (the marker `.swept` sits in the table; a read
-- checks `till` itself, so a late sweep never changes an answer).
local SWEEP_EVERY = 300
-- An expired answer is kept this much longer (STALE_TICKS) and served while the tick's refresh allowance (REFRESH_PER_TICK wide searches) is used up,
-- so answers that all began in one tick don't all come due in one tick: each key also lives PRESENT_TICKS plus a spread (JITTER) derived from the key
-- itself (same on every peer), and an absent answer lives ABSENT_TICKS (a missing source is looked for again less often).
local ABSENT_TICKS = 3600
local JITTER = 900
local STALE_TICKS = 1800
local REFRESH_PER_TICK = 1
local function spread(k)
  local h = 0
  for i = 1, #k do h = (h * 31 + k:byte(i)) % 1000003 end
  return h % JITTER
end
local function sweep(seen)
  if seen.swept and game.tick - seen.swept < SWEEP_EVERY then return end
  seen.swept = game.tick
  for old, v in pairs(seen) do
    if type(v) == "table" and game.tick >= v.till + STALE_TICKS then seen[old] = nil end
  end
end
-- Whether an expired `hit` may be answered as it stands this tick (its refresh waits for a later tick): at most REFRESH_PER_TICK searches a tick.
-- A `forget` or a budgeted call (cold_budget) never goes through here with stale data being the reason to skip a needed search.
local function refresh_turn()
  local r = storage.sources_refresh
  if not r or r.tick ~= game.tick then r = {tick = game.tick, n = 0}; storage.sources_refresh = r end
  if r.n >= REFRESH_PER_TICK then return false end
  r.n = r.n + 1
  return true
end

-- `M.pinned` (a job's pins, set by its caller for the length of a slice, like cold_budget): what a search finds is written there the first
-- time a job asks and served from there after, without touching the caches here, so the job's answers stay the same on every peer however
-- warm its caches are. A search cut short (YIELD) writes nothing.
local function pinned(field, k, look)
  local t = M.pinned[field]
  local v = t[k]
  if v == nil then v = look(); t[k] = v end
  return v
end

local function kept(surface, k, count)
  storage.sources_seen = storage.sources_seen or {}
  local seen = storage.sources_seen
  local hit = seen[k]
  if hit and game.tick < hit.till then return hit.found end
  sweep(seen)
  if hit and not refresh_turn() then return hit.found end
  local budget = M.cold_budget
  if budget then
    if budget.left <= 0 then error(M.YIELD, 0) end
    budget.left = budget.left - 1
  end
  local found = count() > 0
  seen[k] = {found = found, till = game.tick + (found and PRESENT_TICKS or ABSENT_TICKS) + spread(k)}
  return found
end

local function near_key(surface, center, key) return surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|" .. key end

local function seen_near(surface, key, center, count)
  local k = near_key(surface, center, key)
  if M.pinned then return pinned("seen", k, function() return kept(surface, k, count) end) end
  return kept(surface, k, count)
end

-- How many entities in `names` stand within REACH of `center`, up to `limit` (a count stops there: the caller asks whether enough stand, so the
-- work is bounded by what is asked). Kept in storage like `present`, per surface, center tile and key; an answer that reached its limit holds
-- for any smaller limit, one below its limit is exact.
local function kept_count(surface, k, names, center, limit)
  storage.sources_counts = storage.sources_counts or {}
  local seen = storage.sources_counts
  local hit = seen[k]
  if hit and game.tick < hit.till and (hit.n < hit.limit or hit.limit >= limit) then return math.min(hit.n, limit) end
  sweep(seen)
  -- (A stale answer of enough limit is served while the tick's refreshes are used up.)
  if hit and (hit.n < hit.limit or hit.limit >= limit) and not refresh_turn() then return math.min(hit.n, limit) end
  local budget = M.cold_budget
  if budget then
    if budget.left <= 0 then error(M.YIELD, 0) end
    budget.left = budget.left - 1
  end
  local n = surface.count_entities_filtered{name = names, position = center, radius = M.REACH, limit = limit}
  seen[k] = {n = n, limit = limit, till = game.tick + PRESENT_TICKS + spread(k)}
  return n
end

function M.count_near(surface, key, names, center, limit)
  if #names == 0 then return 0 end
  local k = surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|" .. key
  if not M.pinned then return kept_count(surface, k, names, center, limit) end
  local hit = M.pinned.count[k]
  if hit and (hit.n < hit.limit or hit.limit >= limit) then return math.min(hit.n, limit) end
  local n = kept_count(surface, k, names, center, limit)
  M.pinned.count[k] = {n = n, limit = limit}
  return n
end

function M.present(surface, key, names, center)
  if #names == 0 then return false end
  return seen_near(surface, key, center, function()
    return surface.count_entities_filtered{name = names, position = center, radius = M.REACH, limit = 1}
  end)
end

-- Which of `groups` ({key, names}) have any of their names within REACH of `center` (a tile's when `tiles`): the
-- set of their keys. One search for all of them at a time: what it finds marks its groups, and the next asks
-- for the rest only, so this costs one search a thing found (and one), not one a group. Kept in storage for
-- PRESENT_TICKS per surface, center tile and `key` (which names the groups asked), like `present`.
local function kept_set(surface, k, groups, center, tiles)
  storage.sources_sets = storage.sources_sets or {}
  local seen = storage.sources_sets
  local hit = seen[k]
  if hit and game.tick < hit.till then return hit.found end
  sweep(seen)
  local found, left = {}, groups
  while #left > 0 do
    local names, listed = {}, {}
    for _, g in ipairs(left) do
      for _, n in ipairs(g.names) do
        if not listed[n] then listed[n] = true; names[#names + 1] = n end
      end
    end
    local find = tiles and surface.find_tiles_filtered or surface.find_entities_filtered
    local hit = find{name = names, position = center, radius = M.REACH, limit = 1}[1]
    if not hit then break end
    local rest = {}
    for _, g in ipairs(left) do
      local has = false
      for _, n in ipairs(g.names) do
        if n == hit.name then has = true; break end
      end
      if has then found[g.key] = true else rest[#rest + 1] = g end
    end
    if #rest == #left then break end
    left = rest
  end
  seen[k] = {found = found, till = game.tick + PRESENT_TICKS}
  return found
end

function M.found_set(surface, key, groups, center, tiles)
  local k = surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|" .. key
  if M.pinned then return pinned("sets", k, function() return kept_set(surface, k, groups, center, tiles) end) end
  return kept_set(surface, k, groups, center, tiles)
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
  storage.sources_sets = nil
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
  local list = sorted.keys(candidates)
  for _, item in ipairs(list) do
    local proto = prototypes.item[item]
    local value = proto and proto.fuel_value or 0
    if value > 0 and (not best_value or value > best_value) then best, best_value = item, value end
  end
  return best
end

-- What one product entry gives on average.
M.amount = core_proto.average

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
      if core_proto.chance(p) >= 1 then sure = true end
    end
  end
  return n, sure
end

-- Hand-mining effort, to choose between sources of one item: seconds per useful item, counting only what is
-- still wanted (a huge rock isn't worth a long walk for 1 stone).
local RUN = 8.9 -- tiles a second, the character's base running speed

local function mine_seconds(name)
  local props = prototypes.entity[name].mineable_properties
  local character = prototypes.entity.character
  return (props.mining_time or 1) / (character and character.mining_speed or 0.5)
end

-- Effort of walking `trip` tiles to `entity` for `wanted` more of `item`. A resource tile is mined again and
-- again from where it's reached (while its amount lasts); anything else gives once.
function M.effort(entity, item, wanted, trip)
  local each = M.yield(entity.name, item)
  if not (each > 0 and each < math.huge) then return math.huge end
  local resource = entity.type == "resource"
  local useful = math.min(resource and entity.amount * each or each, wanted)
  if useful <= 0 then return math.huge end
  local actions = resource and math.ceil(useful / each) or 1
  return (trip / RUN + actions * mine_seconds(entity.name)) / useful
end

-- The least effort any entity of `names` at least `trip` tiles away could take: a search stops widening once
-- what it found is no worse.
function M.effort_floor(names, item, wanted, trip)
  if wanted <= 0 then return math.huge end
  local walk, best = trip / RUN, math.huge
  for _, name in ipairs(names) do
    local each = M.yield(name, item)
    if each > 0 and each < math.huge then
      local seconds = mine_seconds(name)
      -- A rich resource tile spreads the walk over the whole request, but every action still costs time.
      local floor = prototypes.entity[name].type == "resource" and (walk / wanted + seconds / each)
        or (walk + seconds) / math.min(each, wanted)
      best = math.min(best, floor)
    end
  end
  return best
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
