-- What a force has on a surface, for searches: machines by what they make, containers and machine outputs by what they
-- hold. Facts only (no rule about who may take what): a caller re-reads the live entity and applies its own.
--
-- Built only when asked. NOW entities or fewer are read whole within the call; a bigger base chunk by chunk, PER_TICK
-- units a tick from M.tick (and one tick's worth in the call) while the question answers "scanning" (or with the last reading, up to MAX_AGE old). A unit is an
-- entity read; a chunk looked at is CHUNK_UNITS. A reading is reused for TTL ticks and dropped after MAX_AGE, so
-- nothing is kept or run when nobody asks.
local group = require("scripts.core.group")

local M = {}

M.TYPES = {"furnace", "assembling-machine", "mining-drill", "agricultural-tower", "container", "logistic-container", "entity-ghost"}
M.NOW, M.PER_TICK = 2000, 75
M.GROUP_NOW, M.GROUP_PER_TICK = 1500, 60
M.CHUNK_UNITS = 0.25
M.TTL, M.MAX_AGE = 600, 3600

local STATES = {}
for state, names in pairs({
  working = {"working"},
  ["no ingredients"] = {"item_ingredient_shortage", "fluid_ingredient_shortage", "no_ingredients", "no_input_fluid"},
  ["output full"] = {"full_output", "waiting_for_space_in_destination"},
  ["no power"] = {"no_power", "low_power", "not_plugged_in_electric_network"},
  ["no fuel"] = {"no_fuel"},
}) do
  for _, name in ipairs(names) do
    local value = defines.entity_status[name]
    if value then STATES[value] = state end
  end
end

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
  local target = m.mining_target
  local mineable = target and target.prototype.mineable_properties
  local first = mineable and mineable.products and mineable.products[1]
  if not first then return nil end
  return first.name, m.prototype.mining_speed / mineable.mining_time * (1 + m.productivity_bonus)
end

M.mined = mined -- (ore, items a second) a drill gives, or nil

local function crafted(m)
  local recipe = group.recipe_of(m)
  if not recipe then return group.product(m) end
  local proto = recipe.prototype
  local main = proto.main_product or recipe.products[1]
  if not main then return nil end
  local amount = 1
  for _, p in ipairs(recipe.products) do
    if p.name == main.name then amount = p.amount or (p.amount_min + p.amount_max) / 2 end
  end
  return main.name, m.crafting_speed / proto.energy * amount * (1 + m.productivity_bonus)
end

local function read(data, c)
  if not c.valid then return end
  local kind = c.type
  if kind == "entity-ghost" then
    add(data.ghosts, c.ghost_name, record(c, {name = c.ghost_name}))
    return
  end
  if kind == "furnace" or kind == "assembling-machine" or kind == "mining-drill" then
    local product, rate
    if kind == "mining-drill" then product, rate = mined(c) else product, rate = crafted(c) end
    if product then
      local state = STATES[c.status] or "idle"
      local by = c.last_user
      add(data.machines, product, record(c, {entity = c, unit = c.unit_number, name = c.name, state = state,
        rate = state == "working" and rate or 0, by = by and by.name or nil}))
    end
  end
  local inv
  if kind == "furnace" or kind == "assembling-machine" then inv = c.get_output_inventory()
  elseif kind == "agricultural-tower" then inv = c.get_inventory(defines.inventory.agricultural_tower_output)
  elseif kind == "container" or kind == "logistic-container" then inv = c.get_inventory(defines.inventory.chest) end
  if not inv then return end
  -- (get_contents comes in the inventory's order, the same on every peer; one entry a quality.)
  local contents = inv.get_contents()
  local counts = {}
  for _, stack in ipairs(contents) do counts[stack.name] = (counts[stack.name] or 0) + stack.count end
  local chest = kind == "container" or kind == "logistic-container"
  local by = c.last_user
  for _, stack in ipairs(contents) do
    local n = counts[stack.name]
    if n then
      counts[stack.name] = nil
      local held = record(c, {entity = c, unit = c.unit_number, name = c.name, count = n, chest = chest, by = by and by.name or nil})
      add(data.stores, stack.name, held)
      if chest then add(data.chests, stack.name, held) end
    end
  end
end

-- What of `force` stands in the next chunk (its centre in it, so nothing is read twice).
local function next_chunk(scan)
  local surface, force = game.surfaces[scan.surface], game.forces[scan.force]
  local cx, cy = scan.chunks[scan.chunk], scan.chunks[scan.chunk + 1]
  scan.chunk = scan.chunk + 2
  local found, floor = {}, math.floor
  for _, c in ipairs(surface.find_entities_filtered{area = {{cx * 32, cy * 32}, {cx * 32 + 32, cy * 32 + 32}}, force = force, type = M.TYPES}) do
    local p = c.position
    if floor(p.x / 32) == cx and floor(p.y / 32) == cy then found[#found + 1] = c end
  end
  scan.list, scan.at = found, 1
end

local function step(e, budget)
  local scan = e.scan
  if not (game.surfaces[scan.surface] and game.forces[scan.force]) then e.scan = nil return end
  while budget > 0 do
    local c = scan.list[scan.at]
    if c then
      read(scan.data, c)
      scan.at, budget = scan.at + 1, budget - 1
    elseif scan.chunk <= #scan.chunks then
      next_chunk(scan)
      budget = budget - M.CHUNK_UNITS
    else
      scan.data.tick, scan.data.groups = game.tick, {}
      e.done, e.scan = scan.data, nil
      return
    end
  end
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
    local scan = {surface = surface.index, force = force.index, chunks = {}, chunk = 1, list = {}, at = 1,
      data = {machines = {}, stores = {}, chests = {}, ghosts = {}}}
    e.scan = scan
    -- (The engine stops counting at the limit: cheap however big the base is.)
    if surface.count_entities_filtered{force = force, type = M.TYPES, limit = M.NOW + 1} <= M.NOW then
      scan.list = surface.find_entities_filtered{force = force, type = M.TYPES}
      step(e, M.NOW + 1)
    else
      for chunk in surface.get_chunks() do
        scan.chunks[#scan.chunks + 1] = chunk.x
        scan.chunks[#scan.chunks + 1] = chunk.y
      end
      step(e, M.PER_TICK)
    end
  end
  if e.done then return e.done end
  return nil, {done = (e.scan.chunk - 1) / 2, total = #e.scan.chunks / 2}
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
