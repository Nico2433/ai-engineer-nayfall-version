-- Where the engineer works from, where the base is, and who owns the engineer (reads rec and the game at call time).
--
-- Two different questions. `home`: the middle of the engineer's own work (autopilot's: its first building on this planet), that its
-- searches go round. `base`: the place a person means by "the base", found from what stands there; whoever is sent to "the base" or
-- told where it is asks that.
local geometry = require("scripts.core.geometry")
local group = require("scripts.core.group")
local sorted = require("scripts.core.sorted")

local M = {}

-- Where the engineer's things go (home), else where it stands.
function M.home(rec)
  return (rec.auto and rec.auto.home) or rec.entity.position
end

-- Home, else (a fight or a walk back: the engineer moves) the force's spawn position.
function M.home_or_spawn(rec)
  local e = rec.entity
  return (rec.auto and rec.auto.home) or e.force.get_spawn_position(e.surface)
end

-- What makes a base, and what does when a force has none of that yet (a base just begun).
local MAKERS = {"assembling-machine", "furnace", "lab", "rocket-silo"}
local EARLY = {"mining-drill", "boiler", "generator", "container", "logistic-container"}
-- Buildings in cells this wide that touch are one base.
local CELL = 64
-- This many make a base of their own where there are bigger ones (less is a lone furnace at an outpost), and one player's part in it.
local OWN = 4
local PASSES = {MAKERS, EARLY}
-- A base doesn't move: it is read again this long after (sooner where nothing was found), and who asks takes the last reading.
local OLD, BARE, LOOK = 5 * 3600, 600, 60
-- The work of a reading in one tick: a building read is a unit, a search of the surface SEARCH and a part of what it found.
-- A region is REGION chunks square (knowledge/index's).
local UNITS, SEARCH, REGION = 40, 10, 4

-- Who placed it, as a player index, or nil (the engineer's own buildings too). (A function of its own: a headless game has no player.)
function M.builder(entity)
  local user = entity.last_user
  return user and user.index or nil
end

-- A reading is made in pieces, a few chunks a tick, and takes the last one's place when it is whole: storage.base_reads is
-- what is being read, storage.bases what was. Both by surface and force.
local function base_key(surface, force) return surface.index .. "|" .. force.index end

local function begin(surface, force)
  storage.base_reads = storage.base_reads or {}
  local key = base_key(surface, force)
  -- (`cells` by "cx,cy", `order` as they were found, `up`: each cell's way to the one that stands for its group.)
  storage.base_reads[key] = storage.base_reads[key] or {surface = surface.index, force = force.index, began = game.tick,
    pass = 1, region = 1, list = {}, at = 1, cells = {}, order = {}, up = {}}
end

-- One building into its cell; a new cell joins the groups of the cells round it.
local function add(read, entity)
  if entity.name:find("^crash%-site") then return end
  local p = entity.position
  local x, y = p.x, p.y
  local cx, cy = math.floor(x / CELL), math.floor(y / CELL)
  local key = cx .. "," .. cy
  local c = read.cells[key]
  if not c then
    c = {n = 0, sx = 0, sy = 0, left = x, top = y, right = x, bottom = y, by = {}, x = x, y = y,
      middle = {x = (cx + 0.5) * CELL, y = (cy + 0.5) * CELL}}
    read.cells[key], read.up[key] = c, key
    read.order[#read.order + 1] = key
    for dx = -1, 1 do
      for dy = -1, 1 do
        local near = (cx + dx) .. "," .. (cy + dy)
        if near ~= key and read.cells[near] then
          local a, b = group.root(read.up, near), group.root(read.up, key)
          if a ~= b then read.up[b] = a end
        end
      end
    end
  end
  c.n, c.sx, c.sy = c.n + 1, c.sx + x, c.sy + y
  c.left, c.top = math.min(c.left, x), math.min(c.top, y)
  c.right, c.bottom = math.max(c.right, x), math.max(c.bottom, y)
  local by = M.builder(entity)
  if by then c.by[by] = (c.by[by] or 0) + 1 end
  -- (The building nearest the cell's middle stands for it.)
  if geometry.distance(p, c.middle) < geometry.distance(c, c.middle) then c.x, c.y = x, y end
end

-- The groups of the cells read: {x, y (a building near the middle), left, top, right, bottom, n, by = {[player index] = how many}}.
local function joined(read)
  local out, of = {}, {}
  for _, key in ipairs(read.order) do
    local c, root = read.cells[key], group.root(read.up, key)
    local g = of[root]
    if not g then
      g = {n = 0, sx = 0, sy = 0, left = c.left, top = c.top, right = c.right, bottom = c.bottom, by = {}, spots = {}}
      of[root] = g
      out[#out + 1] = g
    end
    g.n, g.sx, g.sy = g.n + c.n, g.sx + c.sx, g.sy + c.sy
    g.left, g.top = math.min(g.left, c.left), math.min(g.top, c.top)
    g.right, g.bottom = math.max(g.right, c.right), math.max(g.bottom, c.bottom)
    for by, n in pairs(c.by) do g.by[by] = (g.by[by] or 0) + n end
    g.spots[#g.spots + 1] = {x = c.x, y = c.y}
  end
  for _, g in ipairs(out) do
    local middle = geometry.nearest(g.spots, {x = g.sx / g.n, y = g.sy / g.n})
    g.x, g.y, g.sx, g.sy, g.spots = middle.x, middle.y, nil, nil, nil
  end
  return out
end

-- One tick's share of a reading; true when it is whole. `regions`: the surface's, {rx, ry, chunks, ...}.
local function step(read, surface, force, regions)
  local budget, side = UNITS, REGION * 32
  while budget > 0 do
    local entity = read.list[read.at]
    if entity then
      read.at, budget = read.at + 1, budget - 1
      if entity.valid then add(read, entity) end
    elseif read.chunk then
      -- (A chunk of the region at a time, the buildings with their middle in it: nothing is read twice.)
      local cx = regions[read.region] * REGION + read.chunk % REGION
      local cy = regions[read.region + 1] * REGION + math.floor(read.chunk / REGION)
      local list = {}
      for _, found in ipairs(surface.find_entities_filtered{area = {{cx * 32, cy * 32}, {cx * 32 + 32, cy * 32 + 32}},
        force = force, type = PASSES[read.pass]}) do
        local p = found.position
        if math.floor(p.x / 32) == cx and math.floor(p.y / 32) == cy then list[#list + 1] = found end
      end
      read.list, read.at, budget = list, 1, budget - SEARCH
      read.chunk = read.chunk + 1
      if read.chunk == REGION * REGION then read.chunk, read.region = nil, read.region + 3 end
    elseif read.region <= #regions then
      local rx, ry = regions[read.region], regions[read.region + 1]
      local n = surface.count_entities_filtered{area = {{rx * side, ry * side}, {rx * side + side, ry * side + side}},
        force = force, type = PASSES[read.pass]}
      budget = budget - SEARCH - math.floor(n / 50)
      if n > 0 then read.chunk = 0 else read.region = read.region + 3 end
    elseif read.pass == 1 and not read.order[1] then
      -- (No machine anywhere: a base just begun is its drills and chests.)
      read.pass, read.region = 2, 1
    else
      return true
    end
  end
  return false
end

-- control.lua's on_tick: begins a reading where an engineer's surface has none or an old one, and goes on with the first.
-- `ids()`: the engineers in their order; `regions_of(surface)`: knowledge/index's list of them. (Both handed in: this file is
-- required too deep in the load to require either.)
function M.tick(ids, regions_of)
  if game.tick % LOOK == 0 then
    for _, id in ipairs(ids()) do
      local e = storage.engineers[id].entity
      if e and e.valid and not e.surface.platform then
        local kept = storage.bases and storage.bases[base_key(e.surface, e.force)]
        if not kept or game.tick - kept.tick >= (kept.list[1] and OLD or BARE) then begin(e.surface, e.force) end
      end
    end
  end
  local reads = storage.base_reads
  if not (reads and next(reads)) then return end
  local key = sorted.keys(reads)[1]
  local read = reads[key]
  local surface, force = game.surfaces[read.surface], game.forces[read.force]
  if not (surface and force) then
    reads[key] = nil
  elseif step(read, surface, force, regions_of(surface)) then
    storage.bases = storage.bases or {}
    storage.bases[key] = {tick = game.tick, began = read.began, list = joined(read)}
    reads[key] = nil
  end
end

local function filter(list, keep)
  local out = {}
  for _, g in ipairs(list) do if keep(g) then out[#out + 1] = g end end
  return out
end

local function holds(g, p)
  return p.x >= g.left - CELL and p.x <= g.right + CELL and p.y >= g.top - CELL and p.y <= g.bottom + CELL
end

-- Where the base is on the engineer's surface, as `asker` (a player, or nil) means it: the nearest of the bases they built; with
-- none of their own, the one the engineer works from; else the nearest of its force's. {x, y, left, top, right, bottom, which (in
-- words)}, or nil with nothing built here; nil, true while there is no reading to answer from yet. `since` (an order's tick): a
-- reading that found nothing and was begun before it doesn't answer it.
function M.base(rec, asker, since)
  local e = rec.entity
  local kept = storage.bases and storage.bases[base_key(e.surface, e.force)]
  if not kept or (since and not kept.list[1] and (kept.began or 0) < since) then
    begin(e.surface, e.force)
    return nil, true
  end
  local all = kept.list
  local real = filter(all, function(g) return g.n >= OWN end)
  if #real == 0 then real = all end
  local index = asker and asker.index
  local theirs = index and filter(all, function(g) return (g.by[index] or 0) >= OWN end) or {}
  if #theirs == 0 and index then theirs = filter(real, function(g) return (g.by[index] or 0) * 2 > g.n end) end
  local found, which
  if #theirs > 0 then
    found = geometry.nearest(theirs, e.position)
    which = (index == rec.owner and "the base your owner built" or "the base " .. asker.name .. " built") ..
      (#theirs > 1 and " (the nearest of " .. #theirs .. ")" or "")
  else
    local home = rec.auto and rec.auto.home
    found = home and filter(real, function(g) return holds(g, home) end)[1]
    which = "the base you work from"
    if not found then
      found = geometry.nearest(real, e.position)
      which = #real > 1 and "the nearest of your force's " .. #real .. " bases" or "your force's base"
    end
  end
  if not found then return nil end
  return {x = found.x, y = found.y, left = found.left, top = found.top, right = found.right, bottom = found.bottom, which = which}
end

-- A named place (the base, the start, a remembered place) is where one goes, not a point to stand on: its middle is often a
-- building. With no way to the point itself, whoever goes there tries free ground round it, one spot at a time: the nearest to the
-- point, then these many tiles from it toward itself. (Each is one more path asked for, only after the pathfinder has said no. The
-- goal is free ground: with a goal inside a building the pathfinder's radius finds a way at some sizes and none at larger ones.)
-- Last of all, where it already stands, if that is within the last of them.
local NEAR = {0, 8, 16, 32}

-- The next spot after the `tried` already asked, for a body `name` coming from `from`: the spot and the new count, or nil.
function M.beside(surface, name, point, from, tried)
  local far = geometry.distance(from, point)
  for i = tried + 1, #NEAR do
    if NEAR[i] < far then
      local spot = surface.find_non_colliding_position(name, geometry.toward(point, from, NEAR[i]), 8, 0.5)
      if spot then return spot, i end
    end
  end
  if tried <= #NEAR and far <= NEAR[#NEAR] then return {x = from.x, y = from.y}, #NEAR + 1 end
end

-- What is said of having got to `at` instead of the named place's `point`.
function M.short_of(point, at)
  return geometry.short_text(point) .. " itself can't be reached: I stopped " .. math.floor(geometry.distance(at, point) + 0.5) ..
    " tiles from it, on ground I found a way to"
end

-- What someone who asks to go to the base is told when there is none.
function M.no_base(e)
  return "There is no base on " .. e.surface.name .. " yet: nothing of your force's is built here. The start is at " ..
    geometry.short_text(e.force.get_spawn_position(e.surface))
end

-- The player at index `index` (an owner index; 0 is "no player": test engineers), or nil.
function M.player_of(index)
  return index > 0 and game.get_player(index) or nil
end

-- The owner of engineer `rec` as a player, or nil (a test engineer has none; so does a missing record).
function M.owner_player(rec)
  return rec and rec.owner > 0 and game.get_player(rec.owner) or nil
end

-- Whether the engineer is away from any planet's ground: in a cargo pod, or on a space platform. Jobs of the build order, goals, the task queue,
-- corpse trips, upkeep and the tools that work on the ground wait until it is back on a planet (crew/ship.lua keeps `rec.travel`).
function M.aboard(rec)
  if rec.travel then return true end
  local e = rec.entity
  return e ~= nil and e.valid and e.surface.platform ~= nil
end

-- Whether `force` has the ground at (x, y) on its map: the chunk charted, or asked to be charted a moment ago (a headless game
-- with nobody connected never finishes the second: the same ground).
function M.seen_ground(force, surface, x, y)
  local c = {math.floor(x / 32), math.floor(y / 32)}
  return force.is_chunk_charted(surface, c) or force.is_chunk_requested_for_charting(surface, c)
end

return M
