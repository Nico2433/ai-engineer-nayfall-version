-- Job part, finding: resolving mine names, nearest-source search, entity_at, smelting lookups (owns the smelting_by_input cache).
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local smelter = require("scripts.core.smelter")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local sources = require("scripts.knowledge.sources")
local remnants = require("scripts.knowledge.remnants")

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

-- Whether `e`, which can hand-craft `recipe`, can have one now: true, and what has to be mined for it first ({item, count}; nil:
-- nothing); else false and the ingredients it lacks, worded.
local function can_have(e, recipe)
  if handcraft.count(e, recipe) > 0 then return true end
  local missing, raw = {}, {}
  for _, i in ipairs(recipe.ingredients) do
    local have = e.get_item_count(i.name)
    if have < i.amount then
      missing[#missing + 1] = i.name .. " (have " .. have .. ", need " .. i.amount .. ")"
      if i.type == "item" and sources.hand_near(e.surface, i.name, e.position) then raw[#raw + 1] = {item = i.name, count = i.amount} end
    end
  end
  if #raw < #missing then return false, missing end
  return true, raw
end

-- What of `short` ({[item] = n}) has to be mined for it, after the takes bring `fetched`: {item, count to have}; nil when some of it
-- can't be mined by hand near.
local function to_dig(e, short, fetched)
  local raw = {}
  for _, item in ipairs(sorted.keys(short)) do
    if not sources.hand_near(e.surface, item, e.position) then return nil end
    raw[#raw + 1] = {item = item, count = e.get_item_count(item) + (fetched[item] or 0) + short[item]}
  end
  return raw
end

-- What a player would call it: "trees" gives wood, "rocks" gives stone. Without these the AI is told
-- trees can't be mined by hand, and believes it.
local ALIASES = {tree = "wood", trees = "wood", rock = "stone", rocks = "stone"}

-- The transport belt covering `position`, or nil.
function P.belt_at(surface, position)
  return surface.find_entities_filtered{position = position, type = "transport-belt"}[1]
end

-- Resolve a name the AI gave: an entity name (big-rock) or an item it wants (iron-ore, wood, stone).
function M.resolve(name)
  if type(name) == "string" then name = ALIASES[name:lower()] or name end
  if prototypes.item[name] then
    local names = sources_of(name)
    if #names > 0 then return {table.unpack(names)}, name end
    local left = remnants.giving(name)
    if #left > 0 then return left, name end
  end
  if prototypes.entity[name] then return {name}, nil end
  local left = type(name) == "string" and remnants.named(name) or {}
  if #left > 0 then return left, nil end
  util.fail("Nothing called '" .. tostring(name) .. "' can be mined by hand. Use the item you want or an entity name " ..
    "from observe's resources or nature. Enemies (nests, worms, biters) are not found with find: clear at a ping or at x, y goes for them, defense status lists the nests seen." .. util.did_you_mean(name))
end

-- The radii M.nearest looks through, nearest first. The rings marked `step` are the ones that settle for the best
-- seen in them; the ones between only end the search early, when nothing farther could be better.
local function radii(limit, capped)
  local out, last = {}, 0
  for _, step in ipairs({16, 48, 128, limit}) do
    local radius = capped and math.min(step, limit) or step
    for _, between in ipairs({8, 32, 64, 96, 192, 256, 320, 384, 448}) do
      if between > last and between < radius then out[#out + 1] = {between} end
    end
    if radius > last then
      out[#out + 1] = {radius, step = true}
      last = radius
    end
  end
  return out
end

-- Nearest matching entity, searching outward; `skip` holds positions to avoid, and `bases` (from
-- util.enemy_bases) rules out anything too close to an enemy nest. With `home` (where the things go
-- afterwards, or where mining started), it's the shortest trip from `from` to it and on to `home`:
-- going for each next rock nearest the engineer drifted further from the base with every one.
-- With `want` ({item, count}), it's the least effort per useful item on that trip (sources.effort) instead,
-- looking wider while something farther could still be better, up to 128 tiles once anything was found.
-- `towers` (boxes, site.tower_areas): plants inside one are a tower's crop and never taken.
-- `off` (position -> true): what is put off, not looked at.
-- A forest or an ore patch holds thousands of them: the rings grow in small steps, and an entity is looked at
-- closer only when its trip alone could still beat the best.
function M.nearest(surface, names, from, skip, max_radius, bases, home, want, towers, off)
  local limit = max_radius or sources.REACH
  local best, best_d = nil, math.huge
  local apart = home and util.distance(from, home) or 0
  local function in_tower(entity)
    if not (towers and entity.type == "plant") then return false end
    local p = entity.position
    for _, b in ipairs(towers) do
      if geometry.inside(p, b) then return true end
    end
    return false
  end
  local only = #names == 1 and names[1] or nil -- (spares reading each one's name)
  local seen = 0 -- the radius already looked through: what's inside it has had its turn
  local function consider(entity)
    local position = entity.position
    local near = util.distance(from, position)
    local back = home and util.distance(position, home)
    if near <= seen or (back and back <= seen) then return end
    local trip = near + (back or 0)
    local d = want and sources.effort(entity, want.item, want.count, trip, only) or trip
    if d >= best_d then return end
    -- (A plant still growing would give nothing and be gone.)
    if (skip and skip[position.x .. "," .. position.y]) or (bases and util.base_near(bases, position))
      or (off and off(position)) or sources.growing(entity) or in_tower(entity) then return end
    best, best_d = entity, d
  end
  local function look(center, radius)
    for _, entity in ipairs(surface.find_entities_filtered{name = names, position = center, radius = radius}) do consider(entity) end
  end
  local function none_within(center)
    return surface.count_entities_filtered{name = names, position = center, radius = limit, limit = 1} == 0
  end
  for _, ring in ipairs(radii(limit, want ~= nil)) do
    local radius = ring[1]
    look(from, radius)
    if home then look(home, radius) end
    seen = radius
    if best then
      if want then
        if ring.step and radius >= 128 then break end
        -- Anything not seen yet lies outside both search circles. Only widen for names that could still
        -- beat the incumbent (don't rescan a dense ore patch).
        local outside = home and math.max(2 * radius, apart) or radius
        local remaining = {}
        for _, name in ipairs(names) do
          if sources.effort_floor({name}, want.item, want.count, outside) < best_d then remaining[#remaining + 1] = name end
        end
        if #remaining == 0 then break end
        names = remaining
      -- (Whatever could make a shorter trip lies within half of it, plus half the way home, of both ends.)
      elseif ring.step or (best_d + apart) / 2 <= radius then break end
    elseif ring.step and radius == 16 and limit > 16 and none_within(from) and (not home or none_within(home)) then
      -- (Nothing anywhere: one look says so, not one a ring.)
      break
    end
  end
  if best then return best, util.distance(from, best.position) end
  return nil
end

-- The nearest tile of each of the `limit` nearest patches of resource `name` within `radius` of `from`: {entity, distance}. A
-- patch here is the 8-tile cells that hold the resource and touch each other (found through 128-tile blocks and their 32-tile
-- squares, so empty ground costs one look a block). A cell is asked for one tile only, and tiles are read only of the cells that may hold a listed
-- patch's nearest, so the cost hardly grows with a patch (by its area in cells, not in tiles).
local BLOCK, SQUARE, CELL = 128, 32, 8
function M.patches(surface, name, from, limit, radius)
  if surface.count_entities_filtered{name = name, position = from, radius = radius, limit = 1} == 0 then return {} end
  -- The square or cell `x`, `y` of side `size` when some of it is in reach and it holds the resource; else false.
  local function look(x, y, size)
    local dx = math.max(x * size - from.x, 0, from.x - (x + 1) * size)
    local dy = math.max(y * size - from.y, 0, from.y - (y + 1) * size)
    local s = {x = x, y = y, d = math.sqrt(dx * dx + dy * dy), area = {{x * size, y * size}, {x * size + size, y * size + size}}}
    return s.d <= radius and surface.count_entities_filtered{name = name, area = s.area, limit = 1} > 0 and s
  end
  local function nearer(a, b) if a.d ~= b.d then return a.d < b.d end if a.x ~= b.x then return a.x < b.x end return a.y < b.y end
  local squares, list = {}, {}
  local within = BLOCK / SQUARE
  for bx = math.floor((from.x - radius) / BLOCK), math.floor((from.x + radius) / BLOCK) do
    for by = math.floor((from.y - radius) / BLOCK), math.floor((from.y + radius) / BLOCK) do
      if look(bx, by, BLOCK) then
        for x = bx * within, bx * within + within - 1 do
          for y = by * within, by * within + within - 1 do
            local s = look(x, y, SQUARE)
            if s then squares[x .. "," .. y], list[#list + 1] = s, s end
          end
        end
      end
    end
  end
  table.sort(list, nearer)
  local cells = {}
  local function cell(x, y)
    local key = x .. "," .. y
    if cells[key] == nil then
      cells[key] = squares[math.floor(x * CELL / SQUARE) .. "," .. math.floor(y * CELL / SQUARE)] and look(x, y, CELL) or false
    end
    return cells[key]
  end
  local out = {}
  local function patch_of(first)
    first.taken = true
    local patch, todo = {}, {first}
    while todo[1] do
      local c = table.remove(todo)
      patch[#patch + 1] = c
      for dx = -1, 1 do
        for dy = -1, 1 do
          local o = cell(c.x + dx, c.y + dy)
          if o and not o.taken then o.taken, todo[#todo + 1] = true, o end
        end
      end
    end
    table.sort(patch, nearer)
    local best, best_d
    for _, c in ipairs(patch) do
      if best and c.d >= best_d then break end
      for _, o in ipairs(surface.find_entities_filtered{name = name, area = c.area}) do
        local d = util.distance(from, o.position)
        if d <= radius and (not best or d < best_d) then best, best_d = o, d end
      end
    end
    if best then
      out[#out + 1] = {entity = best, distance = best_d}
      table.sort(out, function(a, b) return a.distance < b.distance end)
    end
  end
  local per = SQUARE / CELL
  for _, s in ipairs(list) do
    -- (No square further off than the last one listed holds anything nearer.)
    if #out >= limit and s.d >= out[limit].distance then break end
    for x = s.x * per, s.x * per + per - 1 do
      for y = s.y * per, s.y * per + per - 1 do
        local c = cell(x, y)
        if c and not c.taken then patch_of(c) end
      end
    end
  end
  for i = #out, limit + 1, -1 do out[i] = nil end
  return out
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
    local best = geometry.nearest(near, position, function(entity) return ok(entity, hidden) end)
    if best then return best end
  end
end

P.SMELTING = SMELTING
P.entity_at = entity_at
P.smelts_into = smelter.made_from
P.sources_of = sources_of
P.can_have = can_have
P.to_dig = to_dig

return P
