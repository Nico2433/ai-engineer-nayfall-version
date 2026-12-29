-- Where items come from without a recipe, read from prototypes (any mod's): the entities that drop an item
-- when mined (ore patches, trees, rocks, fish, plants), whether the engineer can mine each by hand, and the
-- items that spoil into it. Built once on first use from prototypes only, every list sorted by name, so
-- every game in a multiplayer session builds the same index and makes the same choices. Only presence on
-- the map (M.present) is remembered, in storage.
local sorted = require("scripts.core.sorted")
local core_proto = require("scripts.core.proto")
local staged = require("scripts.core.staged")
local geometry = require("scripts.core.geometry")
local where = require("scripts.core.where")
local copies = require("scripts.core.copy")
local M = {}

-- How far from a search center sources count, for planning (reach.makeable, autopilot) and for the mine
-- job's search alike: what's planned with is what gets mined.
M.REACH = 256
-- The patches a standard start (keep-busy's build order, written for vanilla) works.
M.START_ORES = {"iron-ore", "copper-ore", "coal", "stone"}
-- Presence answers are kept this long (a source mined out or regrown is seen again after it).
local PRESENT_TICKS = 1800

local TYPES = {"resource", "tree", "simple-entity", "fish", "plant"}
local mined_from, spoiled_from, smelted_by, launched_by -- item -> list

local add = sorted.push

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
      local proto = prototypes.item[name]
      local result = proto.spoil_result
      if result then add(out.spoiled, result.name, name) end
      for _, product in ipairs(proto.rocket_launch_products or {}) do
        add(out.launched, product.name, {name = name, amount = core_proto.average(product)})
      end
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
  return {mined = {}, spoiled = {}, smelted = {}, launched = {}, categories = character and character.resource_categories or {["basic-solid"] = true}}
end, function(out)
  for _, list in pairs(out.mined) do table.sort(list, function(a, b) return a.name < b.name end) end
  for _, list in pairs(out.spoiled) do table.sort(list) end
  for _, list in pairs(out.smelted) do table.sort(list) end
  for _, list in pairs(out.launched) do table.sort(list, function(a, b) return a.name < b.name end) end
end)

-- The index a slice at a time (core/staged.lua), for callers that spread the build over ticks.
function M.warm(budget)
  if mined_from then return true end
  local out = build(budget)
  if not out then return false end
  mined_from, spoiled_from, smelted_by, launched_by = out.mined, out.spoiled, out.smelted, out.launched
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

--- The smelt that turns one thing into `item`: of the one-ingredient smelted recipes `ok` accepts, the one giving most an
-- ingredient (then by name). The recipe prototype and that yield; nil: none.
function M.best_smelt(item, ok)
  local best, best_yield
  for _, name in ipairs(M.smelted_by(item)) do
    local r = prototypes.recipe[name]
    if r and #r.ingredients == 1 and ok(r) then
      local made = 0
      for _, p in ipairs(r.products) do
        if p.name == item then made = made + M.amount(p) end
      end
      local y = made / r.ingredients[1].amount
      if y > 0 and (not best or y > best_yield or (y == best_yield and name < best.name)) then best, best_yield = r, y end
    end
  end
  return best, best_yield
end

-- The sentence for reach.plant_hint's answer: where the item really comes from and how to farm it. The living
-- ENTITIES are what a drill can't mine (the item may have other ways).
function M.plant_text(item, hint)
  local chain = #hint.via > 0 and (item .. " comes from " .. table.concat(hint.via, " <- ") .. ", which the " .. hint.plant .. " gives")
    or (item .. " is given by the " .. hint.plant)
  local by_hand = #hint.harvest > 0 and ("; mine " .. table.concat(hint.harvest, ", ") .. " by hand to harvest (a mining drill can't mine living things)") or ""
  return chain .. by_hand .. ". To farm it: plant " .. hint.seed ..
    (hint.seed_from == "makeable" and " (made from other items here)" or hint.seed_from == "held" and " (you hold some)" or
      hint.seed_from == "starter chest" and " (in the starter chest)" or "") .. " with a " .. hint.tower ..
    ": `goal` for " .. hint.seed
end

-- How a rocket launch gives `item` (an item's `rocket_launch_products`: no recipe does), in words; nil when none does.
function M.launch_text(item)
  if not mined_from then M.warm() end
  local from = launched_by[item] and launched_by[item][1]
  return from and ("it comes from launching " .. from.name .. " in a rocket (" .. from.amount .. " a launch; I don't launch cargo, your owner does)")
end

-- Whether any entity in `names` is within REACH of `center` on `surface`. A wide search, so the answer is
-- kept in storage (deterministic) per surface, center tile and `key` for PRESENT_TICKS: decisions made
-- while waiting don't scan 256 tiles again every time, least of all for something that isn't there.
-- `M.cold_budget` ({left = n}, set by a caller that answers over several calls): how many wide searches this call may still make;
-- past it a search raises M.YIELD instead (pcall it): what was found is kept, so the next call goes on from there. `M.asks`, set the same
-- way: how many new questions reach may still ask for a job.
M.YIELD = {}
-- Expired answers are dropped so the table stays small: at most once per SWEEP_EVERY ticks (the marker `.swept` sits in the table; a read
-- checks `till` itself, so a late sweep never changes an answer).
local SWEEP_EVERY = 300
-- An expired answer is served while the tick's refresh allowance (REFRESH_PER_TICK wide searches) is used up,
-- so answers that all began in one tick don't all come due in one tick: each key also lives PRESENT_TICKS plus a spread (JITTER) derived from the key
-- itself (same on every peer), and an absent answer lives ABSENT_TICKS (a missing source is looked for again less often). "Not here"
-- over ground not made yet says little: it lives only UNMADE_TICKS and a spread, which still isn't a search each decision where a far
-- edge stays unmade for good (a platform, a narrow map).
local ABSENT_TICKS = 3600
local UNMADE_TICKS = 300
local JITTER = 900
local STALE_TICKS = 1800
local REFRESH_PER_TICK = 1
-- A presence answer is kept however old while the table holds no more than KEEP_ANSWERS (some thirty places' worth): dropped by
-- age, a decision made after a quiet minute searched for hundreds of things in one tick (120 ms with 280 mods). An old one is
-- served as it stands and asked again a tick at a time (M.refresh_one). Past that many, and for counts, age drops them.
local KEEP_ANSWERS = 4000
local function spread(k)
  local h = 0
  for i = 1, #k do h = (h * 31 + k:byte(i)) % 1000003 end
  return h % JITTER
end
-- Whether every chunk within REACH of `center` is made.
local function all_made(surface, center)
  local r = M.REACH
  for cx = math.floor((center.x - r) / 32), math.floor((center.x + r) / 32) do
    local dx = math.max(cx * 32 - center.x, center.x - cx * 32 - 32, 0)
    for cy = math.floor((center.y - r) / 32), math.floor((center.y + r) / 32) do
      local dy = math.max(cy * 32 - center.y, center.y - cy * 32 - 32, 0)
      if dx * dx + dy * dy <= r * r and not surface.is_chunk_generated({cx, cy}) then return false end
    end
  end
  return true
end
-- How long key `k`'s answer lives: `whole` is whether it found all that was asked, else `made` says whether the ground it
-- looked over is all made.
local function life(k, whole, made)
  if whole then return PRESENT_TICKS + spread(k) end
  if made then return ABSENT_TICKS + spread(k) end
  return UNMADE_TICKS + spread(k) % UNMADE_TICKS
end
local function sweep(seen, keep)
  if seen.swept and game.tick - seen.swept < SWEEP_EVERY then return end
  seen.swept = game.tick
  if keep then
    local n = 0
    for _ in pairs(seen) do n = n + 1 end
    if n <= keep then return end
  end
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

-- How many of `names` stand within REACH of `center` and aren't a tower's crop, up to `limit`: filled below.
local free_count

-- Whether `q` ({names, tiles}) finds something on `surface` round `center`, kept as key `k`'s answer.
local function search(surface, k, q, center)
  local found
  if q.tiles then found = surface.count_tiles_filtered{name = q.names, position = center, radius = M.REACH, limit = 1} > 0
  else found = free_count(surface, q.names, center, 1) > 0 end
  storage.sources_seen[k] = {found = found, till = game.tick + life(k, found, not found and all_made(surface, center))}
  return found
end

local function kept(surface, k, q, center)
  storage.sources_seen = storage.sources_seen or {}
  local seen = storage.sources_seen
  local hit = seen[k]
  if hit and game.tick < hit.till then return hit.found end
  sweep(seen, KEEP_ANSWERS)
  local budget = M.cold_budget
  -- (Who can wait, a caller with a budget, takes no answer older than STALE_TICKS: it searches, a few a call.)
  if hit and not (budget and game.tick >= hit.till + STALE_TICKS) and not refresh_turn() then
    storage.sources_open = storage.sources_open or {}
    -- (Asked again in the order they were put here: a list beside the set.)
    if not storage.sources_open[k] then
      storage.sources_order = storage.sources_order or {}
      table.insert(storage.sources_order, k)
    end
    -- (Its own list: the index's lives as long as the process, and storage holds none of those.)
    storage.sources_open[k] = {surface = surface.index, x = center.x, y = center.y, names = copies.shallow(q.names), tiles = q.tiles}
    return hit.found
  end
  if budget then
    if budget.left <= 0 then error(M.YIELD, 0) end
    budget.left = budget.left - 1
  end
  return search(surface, k, q, center)
end

-- One question that was answered from an old answer is asked of the map again: one a tick (on_tick).
function M.refresh_one()
  local open, order = storage.sources_open, storage.sources_order
  local k, q
  while order and order[1] and not q do
    k = table.remove(order, 1)
    q = open and open[k]
  end
  if not q then return end
  open[k] = nil
  local surface, hit = game.surfaces[q.surface], (storage.sources_seen or {})[k]
  -- (Forgotten or asked afresh meanwhile: nothing to do.)
  if surface and hit and game.tick >= hit.till then search(surface, k, q, {x = q.x, y = q.y}) end
end

local function near_key(surface, center, key) return surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|" .. key end

local function seen_near(surface, key, center, q)
  local k = near_key(surface, center, key)
  if M.pinned then return pinned("seen", k, function() return kept(surface, k, q, center) end) end
  return kept(surface, k, q, center)
end

-- A plant in an agricultural tower's planting area is the tower's crop: a mine job never takes it (jobs_find's `towers`), so it is
-- neither a source nor worth waiting for.
-- A tower's planting area: (2 * agricultural_tower_radius + 1) cells of growth_grid_tile_size tiles, centered
-- on its position (Obsidiax's tower: radius 2, 3-tile cells, 15x15 tiles). Nil for anything else.
function M.tower_box(proto, p)
  if proto.type ~= "agricultural-tower" then return nil end
  local r, g = proto.agricultural_tower_radius or 0, proto.growth_grid_tile_size or 3
  local half = (2 * r + 1) * g / 2
  return geometry.box_around(p, half)
end

-- The planting areas of towers within `radius` of `center`, as keep-out boxes (cells.keep_out).
function M.tower_areas(surface, center, radius)
  local out = {}
  for _, t in ipairs(surface.find_entities_filtered{type = "agricultural-tower", position = center, radius = radius}) do
    out[#out + 1] = M.tower_box(t.prototype, t.position)
  end
  table.sort(out, function(a, b)
    if a.left_top.x ~= b.left_top.x then return a.left_top.x < b.left_top.x end
    return a.left_top.y < b.left_top.y
  end)
  return out
end
-- The same within reach of `center`, kept a while like a presence answer (a tower search is milliseconds): per surface and center
-- tile, in storage, a job's pins first. Asked about plants only, nothing else is a tower's crop.
local function tower_areas(surface, center)
  local k = near_key(surface, center, "towers")
  local function look()
    storage.sources_seen = storage.sources_seen or {}
    local seen = storage.sources_seen
    local hit = seen[k]
    if hit and game.tick < hit.till then return hit.boxes end
    sweep(seen, KEEP_ANSWERS)
    local boxes = M.tower_areas(surface, center, M.REACH + 32)
    seen[k] = {boxes = boxes, till = game.tick + PRESENT_TICKS + spread(k)}
    return boxes
  end
  if M.pinned then return pinned("seen", k, look) end
  return look()
end
local function cropped(entity, towers)
  local p = entity.position
  for _, box in ipairs(towers) do
    if geometry.inside(p, box) then return true end
  end
  return false
end

M.cropped = cropped -- (`towers`: M.tower_areas)

local function plant_names(names)
  local plants = {}
  for _, n in ipairs(names) do
    local p = prototypes.entity[n]
    if p and p.type == "plant" then plants[#plants + 1] = n end
  end
  return plants
end

function free_count(surface, names, center, limit)
  local function count(n) return surface.count_entities_filtered{name = names, position = center, radius = M.REACH, limit = n} end
  local n = count(limit)
  local plants = n > 0 and plant_names(names) or NONE
  if #plants == 0 then return n end
  local crops, seen = 0, {}
  for _, box in ipairs(tower_areas(surface, center)) do
    for _, e in ipairs(surface.find_entities_filtered{name = plants, area = box}) do
      local p = e.position
      local at = p.x .. "," .. p.y -- (areas overlap: each counted once)
      local dx, dy = p.x - center.x, p.y - center.y
      if not seen[at] and dx * dx + dy * dy <= M.REACH * M.REACH then seen[at], crops = true, crops + 1 end
    end
  end
  if crops == 0 then return n end
  return math.max(0, math.min(limit, count(limit + crops) - crops))
end

-- Answers many `present` (or, with `tiles`, `tiles_present`) questions ahead of them: `groups` = {{key, names}, ...}, then asked
-- one by one. One wide search takes every name not yet answered at once; each one it finds settles the groups holding it, and when
-- it finds nothing the rest are absent. So it costs one search a thing found (and one), not one a group. Every search counts
-- against `cold_budget`; what was answered before a YIELD is kept.
function M.prime(surface, groups, center, tiles)
  storage.sources_seen = storage.sources_seen or {}
  local seen = storage.sources_seen
  local at = surface.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y) .. "|"
  -- (A job's pins answer as in `present`: what it has pinned is not asked again, and what is found here is pinned.)
  local pins = M.pinned and M.pinned.seen
  local open = {}
  for _, g in ipairs(groups) do
    local k, hit = at .. g.key, seen[at .. g.key]
    local fresh = hit and game.tick < hit.till
    if fresh and pins and pins[k] == nil then pins[k] = hit.found end
    if #g.names > 0 and not (pins and pins[k] ~= nil) and not fresh then open[#open + 1] = g end
  end
  -- (A single one is `present`'s own search.)
  if #open < 2 then return end
  sweep(seen, KEEP_ANSWERS)
  local made -- (looked up once: every group asks over the same ground)
  local function answer(g, found)
    local k = at .. g.key
    if not found and made == nil then made = all_made(surface, center) end
    seen[k] = {found = found, till = game.tick + life(k, found, made)}
    if pins then pins[k] = found end
  end
  local budget = M.cold_budget
  while #open > 0 do
    if budget then
      if budget.left <= 0 then error(M.YIELD, 0) end
      budget.left = budget.left - 1
    end
    local names, added = {}, {}
    for _, g in ipairs(open) do
      for _, n in ipairs(g.names) do
        if not added[n] then added[n] = true; names[#names + 1] = n end
      end
    end
    local filter = {name = names, position = center, radius = M.REACH, limit = 1}
    local find = tiles and surface.find_tiles_filtered or surface.find_entities_filtered
    local one = find(filter)[1]
    -- (A tower's crop answers nothing: its groups are left to be asked one by one.)
    local crop = one ~= nil and not tiles and one.type == "plant" and cropped(one, tower_areas(surface, center))
    local rest = {}
    for _, g in ipairs(open) do
      local holds = false
      for _, n in ipairs(g.names) do holds = holds or (one ~= nil and n == one.name) end
      if holds then
        if not crop then answer(g, true) end
      elseif one then rest[#rest + 1] = g else answer(g, false) end
    end
    -- (What was found is in no group: nothing more can be told from it.)
    if #rest == #open then return end
    open = rest
  end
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
  local n = free_count(surface, names, center, limit)
  -- (A count short of its limit is partly an absence; over made ground it is a count like any other.)
  local whole = n >= limit or all_made(surface, center)
  seen[k] = {n = n, limit = limit, till = game.tick + life(k, whole)}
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
  return seen_near(surface, key, center, {names = names})
end

-- Where the tiles of resource `name` are, within `where` ({position, radius} or {area}, and a `limit`): {x, y (its position), amount}, in no
-- order. THE one question for a site search; asked of the map each time (a search that takes several calls keeps its own list).
function M.tiles(surface, name, where)
  local out = {}
  for _, t in ipairs(surface.find_entities_filtered{name = name, position = where.position, radius = where.radius, area = where.area,
    limit = where.limit}) do
    local p = t.position
    out[#out + 1] = {x = p.x, y = p.y, amount = t.amount}
  end
  return out
end
-- How many of them there are.
function M.count_tiles(surface, name, where)
  return surface.count_entities_filtered{name = name, position = where.position, radius = where.radius}
end

-- Whether `entity` is a plant still growing: mined by hand before `tick_grown` it gives nothing and is gone
-- (Obsidiax's starter rock plants, created at its first visit, take 5 minutes).
function M.growing(entity)
  return entity.type == "plant" and (entity.tick_grown or 0) > game.tick
end

-- Whether a plant among `names` within REACH of `center` is grown and no tower's crop.
function M.grown(surface, names, center)
  local towers = tower_areas(surface, center)
  for _, e in ipairs(surface.find_entities_filtered{name = names, position = center, radius = M.REACH}) do
    if (e.tick_grown or 0) <= game.tick and not cropped(e, towers) then return true end
  end
  return false
end

-- Ticks until the first plant among `names` within REACH of `center` is grown, or nil when none of them is
-- growing there, and that plant's name. Only plants are scanned (a few hundred at most: trees and rocks are
-- other types). Ties go to the first name, so every peer says the same.
function M.grown_in(surface, names, center)
  local plants = plant_names(names)
  if #plants == 0 then return nil end
  local soon, which
  local towers = tower_areas(surface, center)
  for _, e in ipairs(surface.find_entities_filtered{name = plants, position = center, radius = M.REACH}) do
    local t = (e.tick_grown or 0) - game.tick
    if t > 0 and not cropped(e, towers) and (not soon or t < soon or (t == soon and e.name < which)) then soon, which = t, e.name end
  end
  return soon, which
end

-- The same for tiles: whether any tile in `names` is within REACH of `center` (cached the same way).
function M.tiles_present(surface, key, names, center)
  if #names == 0 then return false end
  return seen_near(surface, key, center, {names = names, tiles = true})
end

-- Forgets every answer kept, with what waits to be asked again.
function M.forget_all() storage.sources_seen, storage.sources_counts, storage.sources_open, storage.sources_order = nil, nil, nil, nil end

-- Forgets what was seen of `item`'s hand sources on `surface` (every center), as a group and each on its own: a mine job
-- found none left, so the next decision looks again instead of trusting a "present" for up to PRESENT_TICKS.
function M.forget(surface, item)
  local seen = storage.sources_seen
  if not seen then return end
  local prefix, suffixes = surface.name .. "|", {"|hand:" .. item}
  for _, name in ipairs(M.hand(item)) do suffixes[#suffixes + 1] = "|entity:" .. name end
  for k in pairs(seen) do
    if k:sub(1, #prefix) == prefix then
      for _, suffix in ipairs(suffixes) do
        if k:sub(-#suffix) == suffix then seen[k] = nil; break end
      end
    end
  end
end

-- Whether something the engineer can mine by hand for `item` is within REACH of `center`.
function M.hand_near(surface, item, center)
  return M.present(surface, "hand:" .. item, M.hand(item), center)
end

-- Whether `item` can be had from `center`: a patch that gives it within REACH there, on ground `force` has on its map, or
-- something near that a hand gets it from. (A patch anywhere on the surface made coal the fuel of a base living on wood.)
function M.there(force, surface, item, center)
  local patches = {}
  for _, s in ipairs(M.of(item)) do
    if s.resource then patches[#patches + 1] = s.name end
  end
  local cx, cy, last = math.floor(center.x / 32), math.floor(center.y / 32), M.REACH / 32
  local box = {{(cx - last) * 32, (cy - last) * 32}, {(cx + last + 1) * 32, (cy + last + 1) * 32}}
  -- (One count over the whole reach first; then a chunk at a time from home outwards: a start's own patch ends it at once.)
  if #patches > 0 and surface.count_entities_filtered{name = patches, area = box, limit = 1} > 0 then
    for ring = 0, last do
      for dx = -ring, ring do
        for dy = -ring, ring do
          local x, y = (cx + dx) * 32, (cy + dy) * 32
          if math.max(math.abs(dx), math.abs(dy)) == ring and where.seen_ground(force, surface, x, y)
            and surface.count_entities_filtered{name = patches, area = {{x, y}, {x + 32, y + 32}}, limit = 1} > 0 then
            return true
          end
        end
      end
    end
  end
  -- (A patch is mined by hand too: asked of the hand's sources it would count whatever the map says.)
  local rest = {}
  for _, s in ipairs(M.of(item)) do
    if s.hand and not s.resource then rest[#rest + 1] = s.name end
  end
  return M.present(surface, "hand-off-patch:" .. item, rest, center)
end

-- The fuel found around the start (goals.fuel_item, until fuel_for): the best by fuel value, then name, of
-- what the resource patches within 192 tiles (a square) of `center` give, and wood when there are trees
-- there. Lignumis: peat. Nil when nothing there burns.
function M.start_fuel(force, surface, center)
  local area = geometry.box_around(center, 192)
  local candidates, names = {}, {}
  -- (Only the patches that give something that burns are listed: it is asked again and again, and scrap or ore lie by the thousand.)
  local burning = {}
  for name, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "resource"}}) do
    for _, product in ipairs(p.mineable_properties.products or NONE) do
      local item = product.type == "item" and prototypes.item[product.name]
      if item and item.fuel_value > 0 then burning[#burning + 1] = name break end
    end
  end
  table.sort(burning)
  for _, e in ipairs(burning[1] and surface.find_entities_filtered{area = area, name = burning} or NONE) do
    -- (As in M.there: a patch off the force's map is none yet.)
    if not names[e.name] and where.seen_ground(force, surface, e.position.x, e.position.y) then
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

-- Whether drills on resource `name` can feed one another, or burners off a belt, with what they dig: it gives `fuel` and
-- nothing else. A by-product (Lignumis's peat brings wood) finds the burner's one fuel slot taken, the drill stops with it
-- in hand, and in the end they all do, for good.
function M.feeds_drills(name, fuel)
  local proto = prototypes.entity[name]
  local products = proto and proto.mineable_properties.products
  for _, p in ipairs(products or NONE) do
    if p.name ~= fuel then return false end
  end
  return products ~= nil
end

-- What mining entity `name` once gives of `item` on average, and whether it always gives some (a product
-- entry without a probability below 1). An entry with amount_min 0 counts as sure too, though it may give
-- none: it's still a main product (only chance-based entries are by-products here).
local yields = {} -- name -> item -> {average, sure}: prototypes only, asked once per entity found
function M.yield(name, item)
  if not item then return 0, false end
  local by_item = yields[name]
  if not by_item then by_item = {}; yields[name] = by_item end
  local known = by_item[item]
  if known then return known[1], known[2] end
  local proto = prototypes.entity[name]
  local props = proto and proto.mineable_properties
  local n, sure = 0, false
  for _, p in ipairs(props and props.products or NONE) do
    if p.name == item then
      n = n + M.amount(p)
      if core_proto.chance(p) >= 1 then sure = true end
    end
  end
  by_item[item] = {n, sure}
  return n, sure
end

-- Hand-mining effort, to choose between sources of one item: seconds per useful item, counting only what is
-- still wanted (a huge rock isn't worth a long walk for 1 stone).
local RUN = 8.9 -- tiles a second, the character's base running speed

local seconds_to_mine, resources = {}, {} -- name -> prototype facts
local function mine_seconds(name)
  local seconds = seconds_to_mine[name]
  if seconds then return seconds end
  local proto = prototypes.entity[name]
  local character = prototypes.entity.character
  seconds = (proto.mineable_properties.mining_time or 1) / (character and character.mining_speed or 0.5)
  seconds_to_mine[name], resources[name] = seconds, proto.type == "resource"
  return seconds
end

-- Effort of walking `trip` tiles to `entity` for `wanted` more of `item`. A resource tile is mined again and
-- again from where it's reached (while its amount lasts); anything else gives once.
-- `name`: the entity's, when the caller knows it (a search over thousands of one kind).
function M.effort(entity, item, wanted, trip, name)
  name = name or entity.name
  local each = M.yield(name, item)
  if not (each > 0 and each < math.huge) then return math.huge end
  local seconds = mine_seconds(name)
  local resource = resources[name]
  local useful = math.min(resource and entity.amount * each or each, wanted)
  if useful <= 0 then return math.huge end
  local actions = resource and math.ceil(useful / each) or 1
  return (trip / RUN + actions * seconds) / useful
end

-- The same measure for `count` that lie ready `trip` tiles away: the walk only.
function M.fetch_effort(count, trip) return trip / RUN / count end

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
      local floor = resources[name] and (walk / wanted + seconds / each)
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

-- How much an item is worth keeping when not all of it fits (a rocket's hold, a chest too small for the pack): gear and ammo,
-- then what gets built, then made things, made fuel, and last what nature gives (ore, wood, coal: there is more of it).
local GEAR = {ammo = true, gun = true, armor = true, capsule = true, module = true, ["repair-tool"] = true}
local NATURE = {tree = true, plant = true, fish = true}
local function rank(name)
  local item = prototypes.item[name]
  if GEAR[item.type] or item.place_as_equipment_result then return 1 end
  if item.place_result or item.place_as_tile_result then return 2 end
  for _, source in ipairs(M.of(name)) do
    if source.resource or NATURE[prototypes.entity[source.name].type] then return 5 end
  end
  return item.fuel_value > 0 and 4 or 3
end

-- Sorts `names` (item names) into that order, by name within a rank, and returns it.
function M.keep_order(names)
  local ranks = {}
  for _, name in ipairs(names) do ranks[name] = rank(name) end
  table.sort(names, function(a, b)
    if ranks[a] ~= ranks[b] then return ranks[a] < ranks[b] end
    return a < b
  end)
  return names
end

return M
