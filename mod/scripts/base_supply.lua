-- Using the base (docs/plans/use-the-base.md): taking what the engineer needs from its force's automated
-- production, behind the map setting `ai-engineer-use-force-production` (off: nothing here runs).
--
-- Sources, within RADIUS tiles of the engineer, on its surface and of its force (not `rec.built`: that's
-- what the engineer manages, not what it may take from):
-- - machines: a furnace's or assembler's output inventory only;
-- - chests: plain containers fed by an inserter from a same-force machine or belt. An inserter picking up
--   from the chest (any force, even idle), a feeder taking from anything else, a loader beside it, or no
--   feeder at all rule it out. Logistic containers never count;
-- - belts: only a terminal belt tile unloaded by an inserter into a qualifying chest (the chest first).
-- Never a goal's area, a farm's harvest chest or a belt line's fuel chest (any owner's).
--
-- Discovery is incremental: chunks are scanned from `M.tick` (control.lua's on_tick) at most
-- CHUNKS_PER_TICK chunks and INSPECTIONS_PER_TICK entities a tick in all, in a fixed order, and each
-- chunk's sources are kept in storage for TTL ticks. A question asked while the cache is cold answers
-- "scanning" and asks for the scan; nothing here waits on production.
local util = require("scripts.util")
local goals = require("scripts.goals")

local M = {}

M.SETTING = "ai-engineer-use-force-production"
M.RADIUS = 64
M.TTL = 60
M.CHUNKS_PER_TICK = 2
M.INSPECTIONS_PER_TICK = 64
-- Left in each source: a few in a chest, one in a result slot or on a belt tile.
M.FLOOR = {chest = 5, machine = 1, belt = 1}
local ASKED_TICKS = 600 -- a scan nobody asked about for this long is dropped
local KEEP_TICKS = 3600 -- cached chunks older than this are dropped

local SCAN_TYPES = {"furnace", "assembling-machine", "container", "transport-belt"}
local FEEDER_TYPES = {"furnace", "assembling-machine", "transport-belt", "underground-belt", "splitter"}
local LOADER_TYPES = {"loader", "loader-1x1", "linked-belt"}

function M.on()
  return settings.global[M.SETTING].value == true
end

local function data()
  local d = storage.base_supply
  if not d then
    d = {chunks = {}, scans = {}}
    storage.base_supply = d
  end
  return d
end

local function key_of(surface, force) return surface.index .. "|" .. force.index end
local function chunk_key(cx, cy) return cx .. "," .. cy end

-- How far any inserter reaches (pickup or drop), from prototypes only: the same on every peer, worked out
-- once per load (the stated exception to "no state outside storage", like reach.lua's tables).
local REACH
local function reach()
  if REACH then return REACH end
  local most = 1.5
  for _, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "inserter"}}) do
    for _, v in ipairs({p.inserter_pickup_position, p.inserter_drop_position}) do
      local x, y = v and (v.x or v[1]) or 0, v and (v.y or v[2]) or 0
      most = math.max(most, math.abs(x), math.abs(y))
    end
  end
  REACH = math.min(math.ceil(most) + 1, 8)
  return REACH
end

-- The tiles an entity covers, as integer bounds (inclusive).
local function tiles_of(entity)
  local b = entity.bounding_box
  return math.floor(b.left_top.x), math.floor(b.left_top.y), math.ceil(b.right_bottom.x) - 1, math.ceil(b.right_bottom.y) - 1
end
local function on_tiles(p, x0, y0, x1, y1)
  local x, y = math.floor(p.x), math.floor(p.y)
  return x >= x0 and x <= x1 and y >= y0 and y <= y1
end

-- An inserter dropping into a chest is a feeder only when it picks up from a same-force machine or belt.
local function feeder_ok(inserter, chest)
  if inserter.force ~= chest.force then return false end
  return chest.surface.count_entities_filtered{position = inserter.pickup_position, type = FEEDER_TYPES, force = chest.force} > 0
end

-- Whether a plain chest qualifies as production output (see the top of the file).
local function chest_ok(chest)
  if chest.type ~= "container" then return false end
  local x0, y0, x1, y1 = tiles_of(chest)
  local surface = chest.surface
  if surface.count_entities_filtered{area = {{x0 - 1, y0 - 1}, {x1 + 2, y1 + 2}}, type = LOADER_TYPES} > 0 then return false end
  local r = reach()
  local fed = false
  -- (Searched around the chest, not its chunk: a long inserter across a chunk edge counts.)
  for _, ins in ipairs(surface.find_entities_filtered{area = {{x0 - r, y0 - r}, {x1 + 1 + r, y1 + 1 + r}}, type = "inserter"}) do
    if on_tiles(ins.pickup_position, x0, y0, x1, y1) then return false end
    if on_tiles(ins.drop_position, x0, y0, x1, y1) then
      if not feeder_ok(ins, chest) then return false end
      fed = true
    end
  end
  return fed
end

-- A terminal belt tile unloaded by an inserter into a qualifying chest: that chest, else nil.
local function belt_chest(belt)
  local n = belt.belt_neighbours
  if n and n.outputs and #n.outputs > 0 then return nil end
  local x0, y0 = math.floor(belt.position.x), math.floor(belt.position.y)
  local r = reach()
  for _, ins in ipairs(belt.surface.find_entities_filtered{area = {{x0 - r, y0 - r}, {x0 + 1 + r, y0 + 1 + r}}, type = "inserter", force = belt.force}) do
    if on_tiles(ins.pickup_position, x0, y0, x0, y0) then
      local chest = belt.surface.find_entities_filtered{position = ins.drop_position, type = "container", force = belt.force}[1]
      if chest and chest_ok(chest) then return chest end
    end
  end
  return nil
end

-- What kind of source an entity is (one inspection), or nil.
local function classify(entity)
  local t = entity.type
  if t == "furnace" or t == "assembling-machine" then return {kind = "machine", entity = entity, unit = entity.unit_number} end
  if t == "container" then
    return chest_ok(entity) and {kind = "chest", entity = entity, unit = entity.unit_number} or nil
  end
  if t == "transport-belt" then
    local chest = belt_chest(entity)
    return chest and {kind = "belt", entity = entity, unit = entity.unit_number, chest = chest} or nil
  end
end
M.classify = classify

-- The chunks around `center` within RADIUS, in a fixed order.
local function chunks_around(center)
  local out = {}
  local r = M.RADIUS
  for cx = math.floor((center.x - r) / 32), math.floor((center.x + r) / 32) do
    for cy = math.floor((center.y - r) / 32), math.floor((center.y + r) / 32) do
      -- (The chunk's nearest point to the center.)
      local nx = math.max(cx * 32, math.min(center.x, cx * 32 + 32))
      local ny = math.max(cy * 32, math.min(center.y, cy * 32 + 32))
      if (nx - center.x) ^ 2 + (ny - center.y) ^ 2 <= r * r then out[#out + 1] = {x = cx, y = cy, k = chunk_key(cx, cy)} end
    end
  end
  return out
end

local function fresh(scan, c)
  if not c then return false end
  if c.at > game.tick - M.TTL then return true end
  -- (A round that takes longer than TTL still counts its chunks until TTL after it finished.)
  return scan and scan.round_start and c.at >= scan.round_start and (not scan.round_end or game.tick - scan.round_end < M.TTL) or false
end

-- Asks for the chunks around `center` to be scanned; true when they're all fresh already.
function M.request(surface, force, center)
  local d = data()
  local key = key_of(surface, force)
  d.chunks[key] = d.chunks[key] or {}
  local cache = d.chunks[key]
  local scan = d.scans[key]
  local stale = {}
  for _, ch in ipairs(chunks_around(center)) do
    if not fresh(scan, cache[ch.k]) then stale[#stale + 1] = ch end
  end
  if #stale == 0 then
    if scan then scan.asked = game.tick end
    return true
  end
  if not scan then
    scan = {surface = surface.index, force = force.index, queue = {}, queued = {}}
    d.scans[key] = scan
  end
  scan.asked = game.tick
  if #scan.queue == 0 and not scan.cur then scan.round_start, scan.round_end = game.tick, nil end
  for _, ch in ipairs(stale) do
    if not scan.queued[ch.k] and not (scan.cur and scan.cur.k == ch.k) then
      scan.queued[ch.k] = true
      scan.queue[#scan.queue + 1] = ch
    end
  end
  return false
end

-- One scan's share of this tick's budget; returns what's left of it.
local function step(d, key, scan, chunks, inspections)
  local surface, force = game.surfaces[scan.surface], game.forces[scan.force]
  if not (surface and force) then
    d.scans[key] = nil
    return chunks, inspections
  end
  local cache = d.chunks[key]
  while inspections > 0 do
    if not scan.cur then
      if #scan.queue == 0 then
        scan.round_end = scan.round_end or game.tick
        break
      end
      if chunks <= 0 then break end
      local ch = table.remove(scan.queue, 1)
      scan.queued[ch.k] = nil
      chunks = chunks - 1
      local list = {}
      for _, ent in ipairs(surface.find_entities_filtered{area = {{ch.x * 32, ch.y * 32}, {ch.x * 32 + 32, ch.y * 32 + 32}},
          force = force, type = SCAN_TYPES}) do
        -- (Only those standing in this chunk: a building across the edge belongs to one chunk.)
        if math.floor(ent.position.x / 32) == ch.x and math.floor(ent.position.y / 32) == ch.y and ent.unit_number then
          list[#list + 1] = ent
        end
      end
      table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
      scan.cur = {x = ch.x, y = ch.y, k = ch.k, list = list, i = 1, out = {}}
    end
    local cur = scan.cur
    local ent = cur.list[cur.i]
    if not ent then
      cache[cur.k] = {at = game.tick, list = cur.out}
      scan.cur = nil
    else
      cur.i = cur.i + 1
      inspections = inspections - 1
      local entry = ent.valid and classify(ent)
      if entry then cur.out[#cur.out + 1] = entry end
    end
  end
  return chunks, inspections
end

-- control.lua's on_tick: advances the scans asked for, within the budget; nothing to do costs a lookup.
function M.tick()
  local d = storage.base_supply
  if not (d and next(d.scans)) then
    if d and game.tick % KEEP_TICKS == 0 then M.prune(d) end
    return
  end
  local keys = {}
  for k in pairs(d.scans) do keys[#keys + 1] = k end
  table.sort(keys)
  local chunks, inspections = M.CHUNKS_PER_TICK, M.INSPECTIONS_PER_TICK
  for _, key in ipairs(keys) do
    local scan = d.scans[key]
    if #scan.queue == 0 and not scan.cur and game.tick - scan.asked > ASKED_TICKS then
      d.scans[key] = nil
    elseif inspections > 0 then
      chunks, inspections = step(d, key, scan, chunks, inspections)
    end
  end
  if game.tick % KEEP_TICKS == 0 then M.prune(d) end
end

function M.prune(d)
  for _, cache in pairs(d.chunks) do
    for k, c in pairs(cache) do
      if c.at < game.tick - KEEP_TICKS then cache[k] = nil end
    end
  end
end

-- A source whose topology changed: its chunk is scanned again next time.
function M.forget(entity)
  local d = storage.base_supply
  if not (d and entity and entity.valid) then return end
  local cache = d.chunks[key_of(entity.surface, entity.force)]
  local c = cache and cache[chunk_key(math.floor(entity.position.x / 32), math.floor(entity.position.y / 32))]
  if c then c.at = -1 end
end

---------------------------------------------------------------------------
-- Reservations: what no engineer takes from here

local function in_box(p, a)
  local lt, rb = a.left_top or a[1], a.right_bottom or a[2]
  if not (lt and rb) then return false end
  local l, t, r, b = lt.x or lt[1], lt.y or lt[2], rb.x or rb[1], rb.y or rb[2]
  return p.x >= l and p.x <= r and p.y >= t and p.y <= b
end

-- Every owner's goals on this surface (not cancelled): their areas and farms' harvest chests.
local function reserved(surface)
  local areas, spots = {}, {}
  local owners = {}
  for owner in pairs(storage.goals or {}) do owners[#owners + 1] = owner end
  table.sort(owners)
  for _, owner in ipairs(owners) do
    for _, goal in ipairs(storage.goals[owner].list or {}) do
      if goal.status ~= "CANCELLED" and (not goal.surface or goal.surface == surface.name) then
        if goal.block and goal.block.area then areas[#areas + 1] = goal.block.area end
        if goal.farm and goal.farm.area then areas[#areas + 1] = goal.farm.area end
        local site = goal.farm and goal.farm.site
        if site and site.chest then spots[#spots + 1] = site.chest end
      end
    end
  end
  return {areas = areas, spots = spots}
end

local function excluded(entity, res)
  local p = entity.position
  for _, a in ipairs(res.areas) do if in_box(p, a) then return true end end
  for _, s in ipairs(res.spots) do
    if math.abs((s.x or s[1]) - p.x) < 0.6 and math.abs((s.y or s[2]) - p.y) < 0.6 then return true end
  end
  return goals.fuel_chest(entity)
end

---------------------------------------------------------------------------
-- Stock

local function inventory_of(entry)
  local e = entry.entity
  if entry.kind == "machine" then return e.get_output_inventory() end
  if entry.kind == "chest" then return e.get_inventory(defines.inventory.chest) end
end

local function stock(entry, item, quality)
  local id = {name = item, quality = quality or "normal"}
  if entry.kind == "belt" then
    local n = 0
    for i = 1, entry.entity.get_max_transport_line_index() do n = n + entry.entity.get_transport_line(i).get_item_count(id) end
    return n
  end
  local inv = inventory_of(entry)
  return inv and inv.get_item_count(id) or 0
end

-- The cached entries around the engineer, nearest first (ties by unit number); nil while scanning.
local function around(rec)
  local e = rec.entity
  if not M.request(e.surface, e.force, e.position) then return nil end
  local cache = data().chunks[key_of(e.surface, e.force)]
  local res = reserved(e.surface)
  local out = {}
  for _, ch in ipairs(chunks_around(e.position)) do
    for _, entry in ipairs(cache[ch.k] and cache[ch.k].list or {}) do
      local ent = entry.entity
      if ent.valid and ent.force == e.force then
        local d = util.distance(ent.position, e.position)
        if d <= M.RADIUS and not excluded(ent, res) and not (entry.chest and not entry.chest.valid) then
          out[#out + 1] = {entry = entry, d = d}
        end
      end
    end
  end
  table.sort(out, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.entry.unit < b.entry.unit
  end)
  return out
end
M.around = around

-- The source to take `item` from: the nearest whose stock past its floor covers `need`, else the one with
-- the most (machines and chests before belt tiles). Returns {entity, unit, kind, avail, x, y} or nil, and
-- "scanning" while the cache is cold. `skip`: unit numbers already tried in this errand. `list`: around()'s
-- answer when asking for several items at once.
function M.find(rec, item, quality, need, skip, list)
  list = list or around(rec)
  if not list then return nil, "scanning" end
  local best = {}
  for _, c in ipairs(list) do
    local entry = c.entry
    if not (skip and skip[entry.unit]) then
      local avail = stock(entry, item, quality) - M.FLOOR[entry.kind]
      if avail > 0 then
        local tier = entry.kind == "belt" and 2 or 1
        local b = best[tier]
        if not b then best[tier] = {entry = entry, avail = avail, covers = avail >= need}
        elseif not b.covers and (avail >= need or avail > b.avail) then
          -- (Nearer first: list order. A later one wins only by covering the need, or by having more while
          -- none so far does.)
          best[tier] = {entry = entry, avail = avail, covers = avail >= need}
        end
      end
    end
  end
  local b = best[1] or best[2]
  if not b then return nil end
  local ent = b.entry.entity
  return {entity = ent, unit = b.entry.unit, kind = b.entry.kind, avail = b.avail, x = ent.position.x, y = ent.position.y}
end

-- How many of `item` the base could give now (past every floor), from the warm cache only: 0 while cold.
function M.available(rec, item, quality)
  local list = around(rec)
  if not list then return 0 end
  local n = 0
  for _, c in ipairs(list) do
    n = n + math.max(0, stock(c.entry, item, quality) - M.FLOOR[c.entry.kind])
  end
  return n
end

-- What the base holds past its floors around the engineer, by item (observe, inventory): the `limit`
-- largest, or nil (and a scan asked for) while cold.
function M.surplus(rec, limit)
  local list = around(rec)
  if not list then return nil end
  local by = {}
  for _, c in ipairs(list) do
    local entry = c.entry
    local contents
    if entry.kind == "belt" then
      contents = {}
      for i = 1, entry.entity.get_max_transport_line_index() do
        for _, s in ipairs(entry.entity.get_transport_line(i).get_contents()) do contents[#contents + 1] = s end
      end
    else
      local inv = inventory_of(entry)
      contents = inv and inv.get_contents() or {}
    end
    local seen = {}
    for _, s in ipairs(contents) do
      local id = s.name .. (s.quality and s.quality ~= "normal" and ("/" .. s.quality) or "")
      seen[id] = (seen[id] or 0) + s.count
    end
    for id, count in pairs(seen) do
      local n = count - M.FLOOR[entry.kind]
      if n > 0 then
        local b = by[id]
        if not b then
          b = {item = id, count = 0, sources = 0, nearest = util.pos(entry.entity.position)}
          by[id] = b
        end
        b.count, b.sources = b.count + n, b.sources + 1
      end
    end
  end
  local out = {}
  for _, b in pairs(by) do out[#out + 1] = b end
  table.sort(out, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.item < b.item
  end)
  return {table.unpack(out, 1, math.min(#out, limit or 8))}
end

---------------------------------------------------------------------------
-- Withdrawal

local function describe(entry)
  if entry.kind == "chest" then return "the output chest" end
  if entry.kind == "belt" then return "the end of the belt" end
  return "the " .. entry.entity.name
end

-- Takes up to `need` of `item` from the source `src` (from find), the engineer beside it. Everything is
-- checked again first (the setting, the same building, force, surface, how it's fed, reservations, stock);
-- returns {taken, left, receipt}, or nil and why when anything changed (the caller looks again).
function M.withdraw(rec, src, item, quality, need)
  quality = quality or "normal"
  if not M.on() then return nil, "using the force's production was turned off in the map settings" end
  local ent, e = src.entity, rec.entity
  if not (ent and ent.valid and ent.unit_number == src.unit) then return nil, "the source is gone" end
  if ent.force ~= e.force or ent.surface ~= e.surface then return nil, "the source changed hands" end
  local entry = classify(ent)
  if not entry or entry.kind ~= src.kind then
    M.forget(ent)
    return nil, "the " .. ent.name .. " at " .. serpent.line(util.pos(ent.position)) .. " isn't production output any more"
  end
  if excluded(ent, reserved(ent.surface)) then return nil, "a goal reserves the " .. ent.name end
  local have = stock(entry, item, quality)
  local floor = M.FLOOR[entry.kind]
  local want = math.min(need, have - floor)
  local main = e.get_main_inventory()
  local id = {name = item, quality = quality}
  if main then want = math.min(want, main.get_insertable_count(id)) end
  if want <= 0 then
    if have > floor then return nil, "no room in the inventory for " .. item end
    return nil, "only " .. have .. " " .. item .. " left there"
  end
  local removed = 0
  if entry.kind == "belt" then
    for i = 1, ent.get_max_transport_line_index() do
      if removed < want then removed = removed + ent.get_transport_line(i).remove_item({name = item, quality = quality, count = want - removed}) end
    end
  else
    removed = inventory_of(entry).remove({name = item, quality = quality, count = want})
  end
  local kept = removed > 0 and e.insert({name = item, quality = quality, count = removed}) or 0
  if kept < removed and entry.kind ~= "belt" then inventory_of(entry).insert({name = item, quality = quality, count = removed - kept}) end
  local left = stock(entry, item, quality)
  local p = util.pos(ent.position)
  return {taken = kept, left = left, item = item, from = describe(entry), at = p,
    receipt = "Took " .. kept .. " " .. item .. " from " .. describe(entry) .. " at (" .. p.x .. "," .. p.y .. "); " .. left .. " remain"}
end

-- For tests: the sources around the engineer as {kind, name, x, y} (nil while scanning).
function M.sources(rec)
  local list = around(rec)
  if not list then return nil end
  local out = {}
  for _, c in ipairs(list) do
    local p = util.pos(c.entry.entity.position)
    out[#out + 1] = {kind = c.entry.kind, name = c.entry.entity.name, x = p.x, y = p.y}
  end
  return out
end

return M
