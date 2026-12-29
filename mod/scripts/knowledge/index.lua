-- What a force has on a surface, for searches: machines by what they make, containers and machine outputs by what they
-- hold. Facts only (no rule about who may take what): a caller re-reads the live entity and applies its own.
--
-- Built only when asked, region by region (REGION chunks square): NOW units in the call, so a small base is answered
-- at once, then PER_TICK a tick from M.tick while the question answers "scanning" (or with the last reading, up to
-- MAX_AGE old). A unit is an entity read, one more for a machine and ITEM_UNITS for each item it holds; a region looked at is 1 and
-- CHUNK_UNITS a chunk. A reading is reused for TTL ticks and dropped after MAX_AGE, so nothing is read or run when
-- nobody asks.
--
-- Which regions hold generated chunks is kept in storage.ground (listing 15,000 chunks took 30 ms, and one
-- find_entities_filtered over such a surface 9 ms): made at init and on a mod change, then added to as chunks come.
local containers = require("scripts.core.containers")
local rates = require("scripts.core.rates")
local status = require("scripts.core.status")
local group = require("scripts.core.group")
local handcraft = require("scripts.core.handcraft")

local M = {}

M.TYPES = {"furnace", "assembling-machine", "mining-drill", "agricultural-tower", "container", "logistic-container", "entity-ghost"}
M.NOW, M.PER_TICK = 400, 75
M.GROUP_NOW, M.GROUP_PER_TICK = 1500, 60
M.REGION, M.CHUNK_UNITS, M.ITEM_UNITS = 4, 0.25, 0.25
M.TTL, M.MAX_AGE = 600, 3600

-- What a searched machine is called by the kind of its status (core/status); any other is "idle".
local WORDS = {working = "working", short = "no ingredients", full = "output full", power = "no power", fuel = "no fuel", mined_out = "mined out"}

-- A record's place: its position and its bounding box's edges.
local function record(c, fields)
  local p, box = c.position, c.bounding_box
  fields.x, fields.y = p.x, p.y
  fields.l, fields.t, fields.r, fields.b = box.left_top.x, box.left_top.y, box.right_bottom.x, box.right_bottom.y
  return fields
end

local function add(map, key, value)
  local list = map[key]
  if not list then list = {} map[key] = list end
  list[#list + 1] = value
end

-- What a drill digs, and how fast it does.
local function mined(m)
  local first = group.digs(m)[1]
  if not first then return nil end
  return first.name, first.rate
end

M.mined = mined -- (ore, items a second) a drill gives, or nil

-- What a machine on each recipe is listed under, by the recipe's name: everything it is a way to (handcraft.gives) and every
-- by-product beside a main one, {name, beside} each. `beside`: not what the recipe is for, nor what it is named after. Of
-- the prototype alone, so worked out once a load.
local listed = {}
local function listed_under(proto)
  local out = listed[proto.name]
  if out then return out end
  local main, seen = proto.main_product, {}
  out = {}
  for _, p in ipairs(proto.products) do
    local name = p.name
    if not seen[name] and (main and main.name ~= name or handcraft.gives(proto, name)) then
      seen[name] = true
      out[#out + 1] = {name = name, beside = not (main and main.name == name or proto.name == name) or nil}
    end
  end
  listed[proto.name] = out
  return out
end

-- What crafter `m` gives: {name, items a second, beside} for all its recipe lists it under.
local function crafted(m)
  local recipe = group.recipe_of(m)
  if not recipe then
    local name = group.product(m)
    return name and {{name}} or {}
  end
  local proto, out = recipe.prototype, {}
  local per_s, bonus = m.crafting_speed / proto.energy, rates.standing_bonus(m, recipe)
  for i, x in ipairs(listed_under(proto)) do
    out[i] = {x.name, per_s * rates.yield(recipe, x.name, bonus), x.beside}
  end
  return out
end

-- The records of the reading `data` that make `name`: what their recipe is for, or what they dig. With `beside`, instead
-- those it only comes to beside something else (a recycler's scrap, kovarex): no goal counts those as making it. nil: none.
function M.makers(data, name, beside)
  local out = {}
  for _, x in ipairs(data.machines[name] or {}) do
    if (x.beside == true) == (beside == true) then out[#out + 1] = x end
  end
  return out[1] and out
end

-- Reads `c` into `data`; the units it cost.
local function read(data, c)
  if not c.valid then return 1 end
  local kind = c.type
  if kind == "entity-ghost" then
    add(data.ghosts, c.ghost_name, record(c, {name = c.ghost_name}))
    return 1
  end
  local units = 1
  if kind == "furnace" or kind == "assembling-machine" or kind == "mining-drill" then
    units = 2 -- (its recipe and rate are read too)
    local made
    if kind == "mining-drill" then
      local product, rate = mined(c)
      made = product and {{product, rate}} or {}
    else
      made = crafted(c)
    end
    local state = WORDS[status.kind(c.status) or ""] or "idle"
    local by = c.last_user
    for _, x in ipairs(made) do
      add(data.machines, x[1], record(c, {entity = c, unit = c.unit_number, name = c.name, state = state,
        rate = state == "working" and x[2] or 0, beside = x[3], by = by and by.name or nil}))
    end
  end
  local inv
  if kind == "furnace" or kind == "assembling-machine" then inv = c.get_output_inventory()
  elseif kind == "agricultural-tower" then inv = c.get_inventory(defines.inventory.agricultural_tower_output)
  elseif containers.is_chest(kind) then inv = c.get_inventory(defines.inventory.chest) end
  if not inv then return units end
  -- (get_contents comes in the inventory's order, the same on every peer; one entry a quality.)
  local contents = inv.get_contents()
  local counts, better = {}, {} -- (`count`: all qualities; `better`: what of it isn't normal, {[quality] = n})
  for _, stack in ipairs(contents) do
    counts[stack.name] = (counts[stack.name] or 0) + stack.count
    if stack.quality ~= "normal" then
      better[stack.name] = better[stack.name] or {}
      better[stack.name][stack.quality] = (better[stack.name][stack.quality] or 0) + stack.count
    end
  end
  local chest = containers.is_chest(kind)
  local by = c.last_user
  for _, stack in ipairs(contents) do
    local n = counts[stack.name]
    if n then
      counts[stack.name] = nil
      units = units + M.ITEM_UNITS
      local held = record(c, {entity = c, unit = c.unit_number, name = c.name, count = n, better = better[stack.name], chest = chest, by = by and by.name or nil})
      add(data.stores, stack.name, held)
      if chest then add(data.chests, stack.name, held) end
    end
  end
  return units
end

local function add_chunk(ground, x, y)
  local rx, ry = math.floor(x / M.REGION), math.floor(y / M.REGION)
  local key = rx .. "," .. ry
  local i = ground.at[key]
  if not i then
    i = #ground.list + 1
    ground.at[key] = i
    ground.list[i], ground.list[i + 1], ground.list[i + 2] = rx, ry, 0
  end
  ground.list[i + 2] = ground.list[i + 2] + 1
end

-- `surface`'s regions: {list = {rx, ry, chunks, ...}, at = {["rx,ry"] = where in list}}.
local function ground_of(surface)
  storage.ground = storage.ground or {}
  local ground = storage.ground[surface.index]
  if not ground then
    ground = {list = {}, at = {}}
    for chunk in surface.get_chunks() do add_chunk(ground, chunk.x, chunk.y) end
    storage.ground[surface.index] = ground
  end
  return ground
end

-- `surface`'s regions, REGION chunks square, as a flat list {rx, ry, chunks made, ...} that only grows: read, never written.
function M.regions(surface) return ground_of(surface).list end

-- (A surface not listed yet is listed whole when first asked, so only listed ones are added to.)
function M.chunk_made(surface, position)
  local ground = storage.ground and storage.ground[surface.index]
  if ground then add_chunk(ground, position.x, position.y) end
end

function M.list_surface(surface)
  if surface then ground_of(surface) end
end

-- Lists every surface anew (on_init, on_configuration_changed: a moment nobody notices).
function M.list_ground()
  storage.ground = {}
  for _, surface in pairs(game.surfaces) do ground_of(surface) end
end

-- What of `force` stands in the next region (its centre in it, so nothing is read twice); the units the look cost.
local function next_region(scan, ground)
  local surface, force = game.surfaces[scan.surface], game.forces[scan.force]
  local rx, ry, chunks = ground.list[scan.region], ground.list[scan.region + 1], ground.list[scan.region + 2]
  scan.region = scan.region + 3
  local found, floor, side = {}, math.floor, M.REGION * 32
  for _, c in ipairs(surface.find_entities_filtered{area = {{rx * side, ry * side}, {rx * side + side, ry * side + side}},
    force = force, type = M.TYPES}) do
    local p = c.position
    if floor(p.x / side) == rx and floor(p.y / side) == ry then found[#found + 1] = c end
  end
  scan.list, scan.at = found, 1
  -- (A region chunks keep coming to counts them again if they're generated again: only the cost estimate.)
  return 1 + math.min(chunks, M.REGION * M.REGION) * M.CHUNK_UNITS
end

local function step(e, budget)
  local scan = e.scan
  if not (game.surfaces[scan.surface] and game.forces[scan.force]) then e.scan = nil return end
  local ground = ground_of(game.surfaces[scan.surface])
  while budget > 0 do
    local c = scan.list[scan.at]
    if c then
      budget = budget - read(scan.data, c)
      scan.at = scan.at + 1
    elseif scan.region <= #ground.list then
      budget = budget - next_region(scan, ground)
    else
      scan.data.tick, scan.data.groups = game.tick, {}
      e.done, e.scan = scan.data, nil
      return
    end
  end
end

-- What of `types` `force` has standing on `surface` now, live entities: for who can't wait for a reading (M.get), which is
-- by product, may be minutes old and holds no inserter. The engineer's own buildings are core/built's.
function M.every(surface, force, types)
  return surface.find_entities_filtered{type = types, force = force}
end

-- The reading of `force`'s things on `surface`: {tick, machines = {[product] = records}, stores = {[item] = records},
-- chests = the chests among them, ghosts = {[name] = records}}, or nil and how far the first one is: {done, total}.
function M.get(surface, force)
  storage.find_index = storage.find_index or {}
  local key = surface.index .. "|" .. force.index
  local e = storage.find_index[key]
  if not e then e = {} storage.find_index[key] = e end
  if e.done and game.tick - e.done.tick > M.MAX_AGE then e.done = nil end
  if not e.scan and not (e.done and game.tick - e.done.tick <= M.TTL) then
    e.scan = {surface = surface.index, force = force.index, region = 1, list = {}, at = 1,
      data = {machines = {}, stores = {}, chests = {}, ghosts = {}}}
    step(e, M.NOW)
  end
  if e.done then return e.done end
  return nil, {done = (e.scan.region - 1) / 3, total = #ground_of(surface).list / 3}
end

-- The groups (core/group.lua's rule) of `list`, a list of the reading `data`'s, kept with it under `tag`; or nil and how
-- far: {done, total}. A long one is grouped from M.tick.
function M.groups(data, tag, list, gap)
  local g = data.groups[tag]
  if not g then
    g = group.cluster_start(list, gap)
    data.groups[tag] = g
    if #list <= M.GROUP_NOW then g = {groups = group.cluster_step(g, 2 * #list + 1)} data.groups[tag] = g end
  end
  if g.groups then return g.groups end
  return nil, {done = math.floor((g.at - 1 + g.done) / 2), total = #g.list}
end

-- One step of the first unfinished grouping of a reading, if any.
local function group_some(data)
  local tags = {}
  for tag, g in pairs(data.groups) do
    if not g.groups then tags[#tags + 1] = tag end
  end
  if #tags == 0 then return false end
  table.sort(tags)
  local found = group.cluster_step(data.groups[tags[1]], M.GROUP_PER_TICK)
  if found then
    data.groups[tags[1]] = {groups = found}
    data.tick = game.tick -- (fresh again: the question it answers comes after)
  end
  return true
end

function M.tick()
  local d = storage.find_index
  if not d then return end
  -- (In key order: the same work on every peer.)
  local keys = {}
  for key in pairs(d) do keys[#keys + 1] = key end
  table.sort(keys)
  local busy = false
  for _, key in ipairs(keys) do
    local e = d[key]
    if e.done and game.tick - e.done.tick > M.MAX_AGE then e.done = nil end
    if not (e.scan or e.done) then
      d[key] = nil
    elseif not busy then
      -- (A grouping first: it answers a question asked of a reading already made.)
      busy = e.done ~= nil and group_some(e.done)
      if not busy and e.scan then
        step(e, M.PER_TICK)
        busy = true
      end
    end
  end
  if not next(d) then storage.find_index = nil end
end

return M
