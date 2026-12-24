-- Where a building may go beyond its collision box: agricultural towers' planting areas, and warmth on
-- planets whose machines freeze (`entities_require_heating`). Prototypes and the map only, no state.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local containers = require("scripts.core.containers")
local compat = require("scripts.compat.loader")
local M = {}

-- While M.scanning runs: what towers and heat sources each area holds, asked once. A spot search asks about thousands of
-- spots and builds nothing meanwhile; one query of each a spot was a long tick.
local scope
local CELL = 64 -- tiles: an area's query is widened to these, so neighboring spots share it

-- fn(...) with the towers and heat sources asked once per area. Only for code that builds nothing.
function M.scanning(fn, ...)
  if scope then return fn(...) end
  scope = {towers = {}, heat = {}}
  local r = table.pack(pcall(fn, ...))
  scope = nil
  if not r[1] then error(r[2], 0) end
  return table.unpack(r, 2, r.n)
end

-- `read(entity)` of every entity of `types` in the box (x0, y0, x1, y1), nils left out; while scanning, of every one in
-- the cells round it (more than asked for: the caller tests each against its own box).
local function seen(kind, surface, types, read, x0, y0, x1, y1)
  local key
  if scope then
    x0, y0 = math.floor(x0 / CELL), math.floor(y0 / CELL)
    x1, y1 = math.floor(x1 / CELL), math.floor(y1 / CELL)
    key = surface.index .. ":" .. x0 .. "," .. y0 .. "," .. x1 .. "," .. y1 -- (no key of the save)
    local known = scope[kind][key]
    if known then return known end
    x0, y0, x1, y1 = x0 * CELL, y0 * CELL, (x1 + 1) * CELL, (y1 + 1) * CELL
  end
  local out = {}
  for _, e in ipairs(surface.find_entities_filtered{type = types, area = {{x0, y0}, {x1, y1}}}) do
    local v = read(e)
    if v then out[#out + 1] = v end
  end
  if key then scope[kind][key] = out end
  return out
end

---------------------------------------------------------------------------
-- Agricultural towers

-- A tower's planting area: (2 * agricultural_tower_radius + 1) cells of growth_grid_tile_size tiles, centered
-- on its position (Obsidiax's tower: radius 2, 3-tile cells, 15x15 tiles). Nil for anything else.
function M.tower_box(proto, p)
  if proto.type ~= "agricultural-tower" then return nil end
  local r, g = proto.agricultural_tower_radius or 0, proto.growth_grid_tile_size or 3
  local half = (2 * r + 1) * g / 2
  return {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
end

-- A building's footprint at p facing dir (0-3, as util.can_build), shrunk a little so neighbors don't touch.
M.footprint = geometry.footprint

local overlaps = geometry.overlaps
M.overlaps = overlaps

-- Every tower (any force) on the surface whose planting area overlaps `area`, with that area: {entity, box}.
-- Sorted by position so every peer answers the same.
local REACH = 32 -- (more than any tower's half area: vanilla's is 10.5)
local function read_tower(t)
  local box = M.tower_box(t.prototype, t.position)
  return box and {entity = t, box = box, at = t.position}
end
function M.towers_over(surface, area)
  local out = {}
  for _, t in ipairs(seen("towers", surface, "agricultural-tower", read_tower, area.left_top.x - REACH, area.left_top.y - REACH,
      area.right_bottom.x + REACH, area.right_bottom.y + REACH)) do
    if overlaps(t.box, area) then out[#out + 1] = t end
  end
  table.sort(out, function(a, b)
    local p, q = a.at, b.at
    if p.x ~= q.x then return p.x < q.x end
    return p.y < q.y
  end)
  return out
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

-- Logistics allowed in a planting area (automated harvesting needs them, as players build: inserters by the
-- tower, belts underground across it): they take cells (counted) but aren't refused. Containers only next to a
-- tower (within ADJACENT tiles of its footprint); a farm's output chest (farm.lua, the place step's `farm_chest`)
-- within FARM_ADJACENT: past the inserter taking from the tower. Everything else (furnaces, assemblers, labs,
-- drills, boilers, other towers, ...) is refused.
local LOGISTICS = {inserter = true, ["transport-belt"] = true, ["underground-belt"] = true, splitter = true,
  ["lane-splitter"] = true, loader = true, ["loader-1x1"] = true, ["linked-belt"] = true, ["electric-pole"] = true,
  pipe = true, ["pipe-to-ground"] = true, ["heat-pipe"] = true}
local CONTAINERS = containers.CHEST_SET
local ADJACENT = 1
M.FARM_ADJACENT = 2

local function inside(a, b)
  return a.left_top.x >= b.left_top.x and a.right_bottom.x <= b.right_bottom.x
    and a.left_top.y >= b.left_top.y and a.right_bottom.y <= b.right_bottom.y
end

-- The first tower (sorted) whose planting area `proto` at p facing dir may not stand in, else nil; and, when
-- it's allowed in, how many of the towers' cells it takes. `adjacent`: how far from a tower a container may be
-- (default ADJACENT; a farm's output chest FARM_ADJACENT).
-- `own` (a unit number): that tower doesn't refuse it (its seed loop's parts, farm.lua).
function M.blocking(surface, proto, p, dir, adjacent, own)
  adjacent = adjacent or ADJACENT
  if proto.type == "plant" then return nil, 0 end
  local foot = M.footprint(proto, p, dir)
  local taken = 0
  for _, over in ipairs(M.towers_over(surface, foot)) do
    local t = over.entity
    local ok = LOGISTICS[proto.type]
    if not ok and CONTAINERS[proto.type] then
      -- (By tiles: the tower's tiles and ADJACENT more round them.)
      local hx, hy = (t.prototype.tile_width or 1) / 2 + adjacent, (t.prototype.tile_height or 1) / 2 + adjacent
      local near = {left_top = {x = t.position.x - hx, y = t.position.y - hy}, right_bottom = {x = t.position.x + hx, y = t.position.y + hy}}
      ok = inside(foot, near)
    end
    if not ok and not (own and t.unit_number == own) then return over, 0 end
    -- (Cells of its grid the footprint overlaps, the tower's own cell aside.)
    local r, g = t.prototype.agricultural_tower_radius or 0, t.prototype.growth_grid_tile_size or 3
    for i = -r, r do
      for j = -r, r do
        local c = {x = t.position.x + i * g, y = t.position.y + j * g}
        if (i ~= 0 or j ~= 0) and overlaps(foot, {left_top = {x = c.x - g / 2, y = c.y - g / 2},
            right_bottom = {x = c.x + g / 2, y = c.y + g / 2}}) then taken = taken + 1 end
      end
    end
  end
  return nil, taken
end

-- For util.can_build (planners): false where the place job would refuse it. `adjacent` as for blocking (a
-- farm's output chest: FARM_ADJACENT).
function util.tower_ok(surface, name, p, dir, adjacent, own)
  local proto = prototypes.entity[name]
  if not proto or LOGISTICS[proto.type] or proto.type == "plant" then return true end
  local h = math.max(proto.tile_width or 1, proto.tile_height or 1) / 2 + REACH
  local none
  if scope then
    none = #seen("towers", surface, "agricultural-tower", read_tower, p.x - h, p.y - h, p.x + h, p.y + h) == 0
  else
    none = surface.count_entities_filtered{type = "agricultural-tower", area = {{p.x - h, p.y - h}, {p.x + h, p.y + h}}, limit = 1} == 0
  end
  if none then return true end
  return M.blocking(surface, proto, p, dir, adjacent, own) == nil
end

-- Whether `name` at p facing dir may stand where it is with towers around: nil, or a message saying whose area
-- it's in and where it could go instead (the nearest spot just outside that's buildable and allowed). Second
-- result: the planting cells it takes when allowed in an area (logistics).
function M.tower_refusal(surface, force, name, p, dir, adjacent, own)
  local proto = prototypes.entity[name]
  if not proto then return nil, 0 end
  local over, taken = M.blocking(surface, proto, p, dir, adjacent, own)
  if not over then return nil, taken end
  local box, t = over.box, over.entity
  -- (The area's edges are on tile edges for a tower on the grid: half a building's size out lands on its grid.)
  local hx, hy = (proto.tile_width or 1) / 2, (proto.tile_height or 1) / 2
  if dir == 1 or dir == 3 then hx, hy = hy, hx end
  local own = M.tower_box(proto, {x = 0, y = 0})
  if own then
    -- A tower: outside the other's area by its own half area, so the two areas don't overlap either.
    hx, hy = own.right_bottom.x, own.right_bottom.y
  end
  local candidates = {
    {x = box.left_top.x - hx, y = p.y}, {x = box.right_bottom.x + hx, y = p.y},
    {x = p.x, y = box.left_top.y - hy}, {x = p.x, y = box.right_bottom.y + hy}}
  table.sort(candidates, function(a, b)
    local da, db = util.distance(a, p), util.distance(b, p)
    if da ~= db then return da < db end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  local spot
  for _, c in ipairs(candidates) do
    if not M.blocking(surface, proto, c, dir) and util.can_build(surface, force, name, c, dir) then
      spot = c
      break
    end
  end
  local where = serpent.line(util.pos(t.position))
  local area = "(" .. (box.right_bottom.x - box.left_top.x) .. "x" .. (box.right_bottom.y - box.left_top.y) .. " tiles, x " ..
    box.left_top.x .. " to " .. box.right_bottom.x .. ", y " .. box.left_top.y .. " to " .. box.right_bottom.y .. ")"
  local what = own and ("That tower would stand inside the planting area of the " .. t.name .. " at " .. where .. " " ..
      area .. ": their planting areas would overlap and it would take that tower's cells. ")
    or ("That spot is inside the planting area of the " .. t.name .. " at " .. where .. " " .. area ..
      ": only logistics (inserters, belts, poles, pipes, a chest next to the tower) may go there. ")
  return what .. (spot and ("Place it outside, e.g. at " .. serpent.line(util.pos(spot))) or "Place it outside that area"), 0
end

-- The seeds a tower takes (accepted_seeds) as a set by name; nil: any seed.
local function accepted_seeds(proto)
  local ok, accepted = pcall(function() return proto.accepted_seeds end)
  if not (ok and accepted) then return nil end
  local only = {}
  for _, s in pairs(accepted) do only[type(s) == "table" and s.name or s] = true end
  return only
end

-- Plants a tower's seeds grow into (accepted_seeds; nil takes any seed), by name.
local function tower_plants(proto)
  local only = accepted_seeds(proto)
  local names, plants = {}, {}
  for name, item in pairs(prototypes.item) do
    if item.plant_result and (not only or only[name]) then names[#names + 1] = item.plant_result.name end
  end
  table.sort(names)
  for _, n in ipairs(names) do plants[#plants + 1] = prototypes.entity[n] end
  return plants
end

-- Tiles each plant may grow on (nil: any).
local function plant_tiles(plant)
  local ok, spec = pcall(function() return plant.autoplace_specification end)
  local list = ok and spec and spec.tile_restriction
  if not list or #list == 0 then return nil end
  local tiles = {}
  for _, r in ipairs(list) do if r.first then tiles[r.first] = true end end
  return tiles
end

-- Cells a tower `name` at p could plant: their tile takes one of its seeds' plants (opts.plant: only that
-- plant's), no water, and no building in them (trees, rocks, plants and items don't count; with opts.free, a
-- plant already there does: the cell is taken until it's harvested). Returns plantable, total, and the
-- plantable cells' centers.
function M.plantable(surface, name, p, opts)
  local proto = prototypes.entity[name]
  local r, g = proto.agricultural_tower_radius or 0, proto.growth_grid_tile_size or 3
  local allowed = {}
  local plants = opts and opts.plant and {prototypes.entity[opts.plant]} or tower_plants(proto)
  for _, plant in ipairs(plants) do
    local tiles = plant_tiles(plant)
    if not tiles then allowed = nil; break end
    for t in pairs(tiles) do allowed[t] = true end
  end
  -- (No tile named at all: any tile.)
  if allowed and next(allowed) == nil then allowed = nil end
  local skip = {plant = not (opts and opts.free)}
  for _, t in ipairs(util.PASSABLE) do skip[t] = true end
  local count, total, centers = 0, 0, {}
  for i = -r, r do
    for j = -r, r do
      if i ~= 0 or j ~= 0 then
        total = total + 1
        local c = {x = p.x + i * g, y = p.y + j * g}
        local h = g / 2 - 0.05
        local area = {{c.x - h, c.y - h}, {c.x + h, c.y + h}}
        local ok = not allowed or allowed[surface.get_tile(c.x, c.y).name]
        if ok and surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then ok = false end
        if ok then
          for _, other in ipairs(surface.find_entities_filtered{area = area}) do
            if not skip[other.type] then ok = false; break end
          end
        end
        if ok then count = count + 1; centers[#centers + 1] = c end
      end
    end
  end
  return count, total, centers
end

-- The plant `seed` grows into when tower `name` takes it, else nil.
function M.seed_plant(name, seed)
  local it = type(seed) == "string" and prototypes.item[seed]
  local plant = it and it.plant_result
  local tower = prototypes.entity[name]
  if not (plant and tower) then return nil end
  local only = accepted_seeds(tower)
  if only and not only[seed] then return nil end
  return plant.name
end

-- The seed a tower `name` placed by character `e` will plant: `seed` (the farm's) when the tower takes it, else
-- the one kind of seed it takes that `e` holds; nil when unknown (none held, or several kinds).
function M.known_seed(e, name, seed)
  if seed then return M.seed_plant(name, seed) and seed or nil end
  local inv = e.get_main_inventory()
  local found
  for _, s in ipairs(inv and inv.get_contents() or {}) do
    if M.seed_plant(name, s.name) then
      if found and found ~= s.name then return nil end
      found = s.name
    end
  end
  return found
end

-- What plant `plant` needs to grow, for a refusal: "gold-stromatolite-plant needs natural-gold-soil", or nil
-- when it grows on any tile.
function M.needs(plant)
  local tiles = M.plant_tiles(plant)
  return tiles and (plant .. " needs " .. table.concat(tiles, " or ")) or nil
end

-- The tiles plant `name` grows on (sorted names), or nil when any tile will do.
function M.plant_tiles(name)
  local proto = prototypes.entity[name]
  local tiles = proto and plant_tiles(proto)
  if not tiles then return nil end
  local out = sorted.keys(tiles)
  return #out > 0 and out or nil
end

---------------------------------------------------------------------------
-- Cold

-- Whether machines freeze on this surface (its planet's entities_require_heating).
-- The planet a surface belongs to can change in a game (a mod linking one later), and a late joiner has no memory of what was asked, so the
-- answer is a pure function of the game as it is: read again each tick (`cold_tick`: the one memo, thrown away when the tick changes, so
-- every peer gives the same answer whenever it asks), which still makes the thousands of spot checks of one tick one table read each.
-- What a prototype needs (`heats`) never changes in a game: kept per name.
local cold_of, cold_tick, heats = {}, -1, {}
function M.cold(surface)
  if cold_tick ~= game.tick then cold_of, cold_tick = {}, game.tick end
  local c = cold_of[surface.index] -- (no key of the save)
  if c == nil then
    local planet = surface.planet
    c = planet ~= nil and planet.prototype.entities_require_heating == true
    cold_of[surface.index] = c -- (no key of the save)
  end
  return c
end

-- Whether `proto` freezes on this surface away from heat, or runs on heat (a heat energy source: Obsidiax's lab) and so needs a heat source.
function M.needs_heat(surface, proto)
  if proto == nil or not M.cold(surface) then return false end
  local h = heats[proto.name]
  if h == nil then
    h = (proto.heating_energy or 0) > 0 or util.energy_kind(proto) == "heat"
    heats[proto.name] = h
  end
  return h
end

local HEAT_TYPES = {"heat-pipe", "heat-interface", "reactor"}

-- The game heats a freezing building from heat sources of any force (a neutral or enemy pipe too) hotter than
-- the utility constant freezing_temperature (30 in vanilla): a pipe at 30 gave nothing, one at 100 did.
local function freezing_temperature()
  local ok, v = pcall(function() return prototypes.utility_constants.freezing_temperature end)
  return ok and type(v) == "number" and v or 30
end

-- Heat sources (any force, hidden ones too) hot enough to heat, whose heating reach overlaps `area`: {entity, box}.
local function sources_over(surface, area)
  local out = {}
  local m = 16
  local freezing = freezing_temperature()
  local function read(s)
    local proto = s.prototype
    local radius = proto.heating_radius or 0
    if radius > 0 and (s.temperature or 0) > freezing then
      local half = math.max(proto.tile_width or 1, 1) / 2 + radius
      return {entity = s, box = geometry.box_around(s.position, half)}
    end
  end
  for _, s in ipairs(seen("heat", surface, HEAT_TYPES, read, area.left_top.x - m, area.left_top.y - m,
      area.right_bottom.x + m, area.right_bottom.y + m)) do
    if overlaps(s.box, area) then out[#out + 1] = s end
  end
  return out
end

-- Whether anything could keep a building in `area` warm: a heat source reaching into it, or a pack that heats by itself.
function M.heat_reaches(surface, area)
  return compat.may_heat(surface) or #sources_over(surface, area) > 0
end

-- Whether `name` at p facing dir would be kept warm by a heat source.
function M.warm(surface, name, p, dir)
  local proto = prototypes.entity[name]
  return #sources_over(surface, M.footprint(proto, p, dir)) > 0
end

-- Whether `name` at p facing dir (0-3) works there as far as warmth goes: nothing freezes here or it doesn't freeze, a heat source reaches
-- it, or a compat pack heats it (Obsidiax: by lava). The one answer `place`'s note, ghosts, util.can_build (every planner's spot check)
-- and the layouts read.
function M.stays_warm(surface, name, p, dir)
  -- (Where nothing freezes: one table read, before any prototype is looked up.)
  if not M.cold(surface) then return true end
  return not M.needs_heat(surface, prototypes.entity[name]) or M.warm(surface, name, p, dir or 0)
    or compat.heats(surface, name, p)
end

-- Spot checks (util.can_build) refuse where a machine would freeze.
util.warm_ok = M.stays_warm

-- The nearest hot heat source within `radius` of p, or nil. Not hidden ones (a mod's helpers, like Obsidiax's
-- heaters under buildings by lava): heat can't be piped on from them, and their names mean nothing to the AI.
function M.nearest_heat(surface, p, radius)
  local best, bd
  local area = {left_top = {x = p.x - radius, y = p.y - radius}, right_bottom = {x = p.x + radius, y = p.y + radius}}
  for _, s in ipairs(sources_over(surface, area)) do
    local d = util.distance(s.entity.position, p)
    if not s.entity.prototype.hidden and (not bd or d < bd or (d == bd and s.entity.position.x < best.position.x)) then
      best, bd = s.entity, d
    end
  end
  return best
end

-- Buildable things that give heat (heat pipes, reactors, heating towers), by item name: what heats here.
local heaters
function M.heaters()
  if not heaters then
    heaters = {}
    local seen = {}
    for name, item in pairs(prototypes.item) do
      local e = item.place_result
      if e and not item.hidden and not e.hidden and (e.heating_radius or 0) > 0 and not seen[name] then
        seen[name] = true
        heaters[#heaters + 1] = name
      end
    end
    table.sort(heaters)
  end
  return heaters
end

-- What heats here and the nearest hot source: " (heated by heat-pipe … within their heating radius); nearest heat: …".
function M.heat_help(surface, p)
  local list = M.heaters()
  local near = M.nearest_heat(surface, p, 48)
  return (#list > 0 and (" (heated by " .. table.concat(list, ", ", 1, math.min(#list, 3)) ..
    " within their heating radius)") or "") ..
    (near and ("; nearest heat: " .. near.name .. " at " .. serpent.line(util.pos(near.position))) or "; no heat source nearby")
end

-- What a frozen machine is told in observe.
function M.frozen_hint(surface, p)
  return "frozen: needs heat" .. M.heat_help(surface, p)
end

-- Placeable buildings that freeze away from heat, by entity name (prototypes only; works on the surface).
function M.freezing(surface, works)
  if not M.cold(surface) then return {} end
  local out, seen = {}, {}
  for _, item in pairs(prototypes.item) do
    local e = item.place_result
    if e and not item.hidden and not e.hidden and (e.heating_energy or 0) > 0 and not seen[e.name]
        and (not works or works(e)) then
      seen[e.name] = true
      out[#out + 1] = e.name
    end
  end
  table.sort(out)
  return out
end

return M
