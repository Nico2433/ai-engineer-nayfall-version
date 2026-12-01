-- Using the base (docs/plans/use-the-base.md): taking what the engineer needs from its force's automated
-- production, behind the map setting `ai-engineer-use-force-production` (off: nothing here runs, and the
-- cache is dropped).
--
-- Sources, within RADIUS tiles of the engineer, on its surface and of its force (the engineer's own
-- buildings, `rec.built`, are its own tier in jobs.lua; here they count like anyone's):
-- - machines: a furnace's or assembler's output inventory only;
-- - chests: plain containers fed by an inserter from a same-force machine or belt. An inserter picking up
--   from the chest (any force, even idle), a feeder taking from anything else, a loader beside it, or no
--   feeder at all rule it out. Logistic containers never count. With any inserter whose reach can't be
--   read from its prototype (custom vectors) or is past MAX_REACH, no chest counts (fail closed);
-- - belts: only a terminal belt tile unloaded by an inserter into a qualifying chest (the chest first).
-- Never a goal's area, a farm's harvest chest or a belt line's fuel chest (any owner's); a belt tile also
-- not when the chest it unloads into is reserved.
--
-- Discovery is incremental: CELL-tile squares are scanned from `M.tick` (control.lua's on_tick), at most
-- CELLS_PER_TICK looked at and UNITS_PER_TICK units of work a tick in all (counting a cell's entities, a
-- unit per 2 entities listed, an entity looked at, each query about inserters or loaders, each inserter
-- read; a cell is listed only when its share fits what's left of the tick, or the tick has done nothing
-- yet), in a fixed order; each
-- cell's sources are kept in storage for TTL ticks. A question asked while the cache is cold answers
-- "scanning" and asks for the scan; nothing here waits on production.
local util = require("scripts.util")

local M = {}

M.SETTING = "ai-engineer-use-force-production"
M.RADIUS = 64
M.TTL = 60
M.CELL = 8
M.CELLS_PER_TICK = 8
M.UNITS_PER_TICK = 16
M.MAX_REACH = 6 -- inserters reaching further than this (tiles) make chests fail closed
-- Left in each source: a few in a chest, one in a result slot or on a belt tile.
M.FLOOR = {chest = 5, machine = 1, belt = 1}
local ASKED_TICKS = 600 -- a scan nobody asked about for this long is dropped
local KEEP_TICKS = 3600 -- cached cells older than this are dropped

local SCAN_TYPES = {"furnace", "assembling-machine", "container", "transport-belt"}
local FEEDER_TYPES = {"furnace", "assembling-machine", "transport-belt", "underground-belt", "splitter"}
local LOADER_TYPES = {"loader", "loader-1x1", "linked-belt"}

function M.on()
  return settings.global[M.SETTING].value == true
end

local function data()
  local d = storage.base_supply
  if not d then
    d = {cells = {}, scans = {}}
    storage.base_supply = d
  end
  return d
end

-- The setting turned off: the cache and every scan go (control.lua's on_runtime_mod_setting_changed, and
-- M.tick as a backstop).
function M.drop()
  storage.base_supply = nil
end

local function key_of(surface, force) return surface.index .. "|" .. force.index end
-- (A number: cells span at most ±262144 on any axis on a 2M-tile map.)
local function cell_key(cx, cy) return cx * 1048576 + cy end
local function cell_of(p) return math.floor(p.x / M.CELL), math.floor(p.y / M.CELL) end

-- How far any inserter reaches (pickup or drop, tiles), from prototypes only: the same on every peer, worked
-- out once per load (the stated exception to "no state outside storage", like reach.lua's tables). False
-- when some inserter's reach can't be known (custom vectors, no vectors) or is past MAX_REACH: then chests
-- fail closed.
local REACH
local function reach()
  if REACH ~= nil then return REACH end
  local most = 0
  for _, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "inserter"}}) do
    local pick, drop = p.inserter_pickup_position, p.inserter_drop_position
    if p.allow_custom_vectors or not (pick and drop) then
      REACH = false
      return REACH
    end
    for _, v in ipairs({pick, drop}) do
      most = math.max(most, math.abs(v.x or v[1] or 0), math.abs(v.y or v[2] or 0))
    end
  end
  most = math.ceil(most + 0.5)
  REACH = most <= M.MAX_REACH and most or false
  return REACH
end
M.reach = reach

-- The tiles an entity covers, as integer bounds (inclusive).
local function tiles_of(entity)
  local b = entity.bounding_box
  return math.floor(b.left_top.x), math.floor(b.left_top.y), math.ceil(b.right_bottom.x) - 1, math.ceil(b.right_bottom.y) - 1
end
local function on_tiles(p, x0, y0, x1, y1)
  local x, y = math.floor(p.x), math.floor(p.y)
  return x >= x0 and x <= x1 and y >= y0 and y <= y1
end

-- Whether a plain chest qualifies as production output (see the top of the file); and the units it cost.
local function chest_ok(chest)
  if chest.type ~= "container" then return false, 1 end
  local r = reach()
  if not r then return false, 1 end
  local x0, y0, x1, y1 = tiles_of(chest)
  local surface = chest.surface
  local cost = 2
  if surface.count_entities_filtered{area = {{x0 - 1, y0 - 1}, {x1 + 2, y1 + 2}}, type = LOADER_TYPES} > 0 then return false, cost end
  local fed = false
  -- (Searched around the chest, not its cell: a long inserter across a chunk edge counts.)
  local list = surface.find_entities_filtered{area = {{x0 - r, y0 - r}, {x1 + 1 + r, y1 + 1 + r}}, type = "inserter"}
  cost = cost + 1
  for _, ins in ipairs(list) do
    cost = cost + 1
    if on_tiles(ins.pickup_position, x0, y0, x1, y1) then return false, cost end
    if on_tiles(ins.drop_position, x0, y0, x1, y1) then
      cost = cost + 1
      if ins.force ~= chest.force
        or surface.count_entities_filtered{position = ins.pickup_position, type = FEEDER_TYPES, force = chest.force} == 0 then
        return false, cost
      end
      fed = true
    end
  end
  return fed, cost
end

-- A terminal belt tile unloaded by an inserter into a qualifying chest: that chest (else nil), and the cost.
local function belt_chest(belt)
  local n = belt.belt_neighbours
  if n and n.outputs and #n.outputs > 0 then return nil, 1 end
  local r = reach()
  if not r then return nil, 1 end
  local x0, y0 = math.floor(belt.position.x), math.floor(belt.position.y)
  local cost = 2
  for _, ins in ipairs(belt.surface.find_entities_filtered{area = {{x0 - r, y0 - r}, {x0 + 1 + r, y0 + 1 + r}}, type = "inserter", force = belt.force}) do
    cost = cost + 1
    if on_tiles(ins.pickup_position, x0, y0, x0, y0) then
      local chest = belt.surface.find_entities_filtered{position = ins.drop_position, type = "container", force = belt.force}[1]
      cost = cost + 1
      if chest then
        local ok, c = chest_ok(chest)
        cost = cost + c
        if ok then return chest, cost end
      end
    end
  end
  return nil, cost
end

-- What kind of source an entity is, or nil; and the units it cost. An entry keeps its position and the
-- inventory taken from (these buildings don't move; both are checked again before anything is taken).
local function entry_of(kind, entity, inv, chest)
  local p = entity.position
  return {kind = kind, entity = entity, unit = entity.unit_number, x = p.x, y = p.y, inv = inv, chest = chest,
    cx = chest and chest.position.x, cy = chest and chest.position.y}
end
local function classify(entity)
  local t = entity.type
  if t == "furnace" or t == "assembling-machine" then return entry_of("machine", entity, entity.get_output_inventory()), 1 end
  if t == "container" then
    local ok, cost = chest_ok(entity)
    return ok and entry_of("chest", entity, entity.get_inventory(defines.inventory.chest)) or nil, cost
  end
  if t == "transport-belt" then
    local chest, cost = belt_chest(entity)
    return chest and entry_of("belt", entity, nil, chest) or nil, cost
  end
  return nil, 1
end
M.classify = classify

-- The cells around `center` within RADIUS, in a fixed order: the bounds, and whether a cell is in range.
local function cell_bounds(center)
  local r, c = M.RADIUS, M.CELL
  return math.floor((center.x - r) / c), math.floor((center.x + r) / c), math.floor((center.y - r) / c), math.floor((center.y + r) / c)
end
local function cell_in_range(center, cx, cy)
  local c = M.CELL
  -- (The cell's nearest point to the center.)
  local nx = math.max(cx * c, math.min(center.x, cx * c + c))
  local ny = math.max(cy * c, math.min(center.y, cy * c + c))
  local dx, dy = nx - center.x, ny - center.y
  return dx * dx + dy * dy <= M.RADIUS * M.RADIUS
end

local function fresh(scan, c, now)
  if not c then return false end
  if c.at > now - M.TTL then return true end
  -- (A round that takes longer than TTL still counts its cells until TTL after it finished.)
  return scan and scan.round_start and c.at >= scan.round_start and (not scan.round_end or now - scan.round_end < M.TTL) or false
end

-- Asks for the cells around `center` to be scanned; true when they're all fresh already.
function M.request(surface, force, center)
  local d = data()
  local key = key_of(surface, force)
  d.cells[key] = d.cells[key] or {}
  local cache = d.cells[key]
  local scan = d.scans[key]
  local stale
  local now = game.tick
  local x0, x1, y0, y1 = cell_bounds(center)
  center = {x = center.x, y = center.y}
  for cx = x0, x1 do
    for cy = y0, y1 do
      local k = cell_key(cx, cy)
      if not fresh(scan, cache[k], now) and cell_in_range(center, cx, cy) then
        stale = stale or {}
        stale[#stale + 1] = {x = cx, y = cy, k = k}
      end
    end
  end
  if not stale then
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
local function step(d, key, scan, cells, units)
  local surface, force = game.surfaces[scan.surface], game.forces[scan.force]
  if not (surface and force) then
    d.scans[key] = nil
    return cells, units
  end
  local cache = d.cells[key]
  while units > 0 do
    if not scan.cur then
      if #scan.queue == 0 then
        scan.round_end = scan.round_end or game.tick
        break
      end
      if cells <= 0 then break end
      local ch = scan.queue[1]
      local c = M.CELL
      local area = {{ch.x * c, ch.y * c}, {ch.x * c + c, ch.y * c + c}}
      if not ch.n then
        ch.n = surface.count_entities_filtered{area = area, force = force, type = SCAN_TYPES}
        units, cells = units - 1, cells - 1
      end
      -- (Listed in a tick of its own when it wouldn't fit what's left of this one.)
      local share = math.ceil(ch.n / 2)
      if ch.n > 0 and share > units and units < M.UNITS_PER_TICK - 1 then break end
      table.remove(scan.queue, 1)
      scan.queued[ch.k] = nil
      local list = {}
      if ch.n > 0 then
        for _, ent in ipairs(surface.find_entities_filtered{area = area, force = force, type = SCAN_TYPES}) do
          -- (Only those standing in this cell: a building across the edge belongs to one cell. The game lists
          -- them in the same order on every peer; what's chosen from the cache is ordered by unit number.)
          local x, y = cell_of(ent.position)
          if x == ch.x and y == ch.y and ent.unit_number then list[#list + 1] = ent end
        end
        units = units - share
      end
      scan.cur = {x = ch.x, y = ch.y, k = ch.k, list = list, i = 1, out = {}}
    else
      local cur = scan.cur
      local ent = cur.list[cur.i]
      if not ent then
        cache[cur.k] = {at = game.tick, list = cur.out}
        scan.cur = nil
      else
        cur.i = cur.i + 1
        local entry, cost = nil, 1
        if ent.valid then entry, cost = classify(ent) end
        units = units - cost
        if entry then cur.out[#cur.out + 1] = entry end
      end
    end
  end
  return cells, units
end

-- control.lua's on_tick: advances the scans asked for, within the budget; nothing to do costs a lookup.
function M.tick()
  local d = storage.base_supply
  if not d then return end
  if not M.on() then
    M.drop()
    return
  end
  if game.tick % KEEP_TICKS == 0 then M.prune(d) end
  if not next(d.scans) then return end
  local keys = {}
  for k in pairs(d.scans) do keys[#keys + 1] = k end
  table.sort(keys)
  local cells, units = M.CELLS_PER_TICK, M.UNITS_PER_TICK
  for _, key in ipairs(keys) do
    local scan = d.scans[key]
    if #scan.queue == 0 and not scan.cur and game.tick - scan.asked > ASKED_TICKS then
      d.scans[key] = nil
    elseif units > 0 then
      cells, units = step(d, key, scan, cells, units)
    end
  end
end

-- Old cells and empty caches go.
function M.prune(d)
  for key, cache in pairs(d.cells) do
    for k, c in pairs(cache) do
      if c.at < game.tick - KEEP_TICKS then cache[k] = nil end
    end
    if next(cache) == nil and not d.scans[key] then d.cells[key] = nil end
  end
end

-- A source whose topology changed: its cell is scanned again next time.
function M.forget(entity)
  local d = storage.base_supply
  if not (d and entity and entity.valid) then return end
  local cache = d.cells[key_of(entity.surface, entity.force)]
  local c = cache and cache[cell_key(cell_of(entity.position))]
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

-- Every owner's goals on this surface (not cancelled): their areas, farms' harvest chests and belt lines'
-- fuel chests (as goals.fuel_chest reads them).
function M.reservations(surface)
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
        local line = goal.block and goal.block.belt
        if line and line.fuel_chest then spots[#spots + 1] = line.fuel_chest end
      end
    end
  end
  return {areas = areas, spots = spots}
end

-- (`p`: the entity's position when the caller has it.)
function M.reserved(entity, res, p)
  p = p or entity.position
  for _, a in ipairs(res.areas) do if in_box(p, a) then return true end end
  for _, s in ipairs(res.spots) do
    if math.abs((s.x or s[1]) - p.x) < 0.6 and math.abs((s.y or s[2]) - p.y) < 0.6 then return true end
  end
  return false
end
local reserved = M.reserved

-- An entry is off limits when it or (a belt tile) the chest it unloads into is reserved.
local function entry_reserved(entry, res)
  if #res.areas == 0 and #res.spots == 0 then return false end
  return reserved(entry.entity, res, entry.x and {x = entry.x, y = entry.y})
    or (entry.chest ~= nil and reserved(entry.chest, res, entry.cx and {x = entry.cx, y = entry.cy}))
end

---------------------------------------------------------------------------
-- Stock

local function inventory_of(entry)
  local inv = entry.inv
  if inv and inv.valid then return inv end
  local e = entry.entity
  if not e.valid then return nil end
  if entry.kind == "machine" then return e.get_output_inventory() end
  if entry.kind == "chest" then return e.get_inventory(defines.inventory.chest) end
end

local function stock(entry, item, quality, id)
  id = id or {name = item, quality = quality or "normal"}
  if entry.kind == "belt" then
    if not (entry.entity.valid and entry.chest.valid) then return 0 end
    local n = 0
    for i = 1, entry.entity.get_max_transport_line_index() do n = n + entry.entity.get_transport_line(i).get_item_count(id) end
    return n
  end
  local inv = inventory_of(entry)
  return inv and inv.get_item_count(id) or 0
end

-- The cached entries around the engineer (unordered: callers order what they choose), as {entry, d}; nil
-- while scanning. `skip`: unit numbers left out.
local function around(rec, skip)
  local e = rec.entity
  if not M.request(e.surface, e.force, e.position) then return nil end
  local cache = data().cells[key_of(e.surface, e.force)]
  local res = M.reservations(e.surface)
  local out = {}
  local r2 = M.RADIUS * M.RADIUS
  local pos = e.position
  local ex, ey = pos.x, pos.y
  -- (Force and topology were checked by the scan and are again before anything is taken. Cells out of range
  -- hold only entries out of range.)
  local x0, x1, y0, y1 = cell_bounds(pos)
  for cx = x0, x1 do for cy = y0, y1 do
    local c = cache[cell_key(cx, cy)]
    for _, entry in ipairs(c and c.list or {}) do
      if not (skip and skip[entry.unit]) then
        local x, y = entry.x, entry.y
        -- (Validity is read with the stock: an invalid entry has none.)
        if x then
          local d2 = (x - ex) * (x - ex) + (y - ey) * (y - ey)
          if d2 <= r2 and not entry_reserved(entry, res) then out[#out + 1] = {entry = entry, d = d2} end
        end
      end
    end
  end end
  return out
end
M.around = around

-- Whether `a` comes before `b` (nearer, then lower unit number).
local function before(a, b)
  if a.d ~= b.d then return a.d < b.d end
  return a.entry.unit < b.entry.unit
end

-- The source to take `item` from: the nearest whose stock past its floor covers `need`, else the one with
-- the most (ties: nearer, then lower unit number); machines and chests before belt tiles. Returns
-- {entity, unit, kind, avail, x, y} or nil, and "scanning" while the cache is cold. `skip`: unit numbers
-- left out (tried already, or an insert's own destination). `list`: around()'s answer when asking for
-- several items at once.
function M.find(rec, item, quality, need, skip, list)
  list = list or around(rec, skip)
  if not list then return nil, "scanning" end
  local best = {}
  local id = {name = item, quality = quality or "normal"}
  for _, c in ipairs(list) do
    local entry = c.entry
    if not (skip and skip[entry.unit]) then
      local avail = stock(entry, item, quality, id) - M.FLOOR[entry.kind]
      if avail > 0 then
        local tier = entry.kind == "belt" and 2 or 1
        local b = best[tier]
        local covers = avail >= need
        local better = not b
          or (covers and not b.covers)
          or (covers and b.covers and before(c, b.c))
          or (not covers and not b.covers and (avail > b.avail or (avail == b.avail and before(c, b.c))))
        if better then best[tier] = {c = c, entry = entry, avail = avail, covers = covers} end
      end
    end
  end
  local b = best[1] or best[2]
  if not b then return nil end
  local ent = b.entry.entity
  return {entity = ent, unit = b.entry.unit, kind = b.entry.kind, avail = b.avail, x = ent.position.x, y = ent.position.y}
end

-- How many of `item` the base could give now (past every floor), from the warm cache only: 0 while cold.
-- `skip`: unit numbers left out.
function M.available(rec, item, quality, skip)
  local list = around(rec, skip)
  if not list then return 0 end
  local n = 0
  local id = {name = item, quality = quality or "normal"}
  for _, c in ipairs(list) do
    n = n + math.max(0, stock(c.entry, item, quality, id) - M.FLOOR[c.entry.kind])
  end
  return n
end

-- What the base holds past its floors around the engineer, by item (observe, inventory): the `limit`
-- largest, or nil (and a scan asked for) while cold.
function M.surplus(rec, limit)
  local list = around(rec)
  if not list then return nil end
  table.sort(list, before)
  local by = {}
  for _, c in ipairs(list) do
    local entry = c.entry
    local contents
    if not entry.entity.valid then
      contents = {}
    elseif entry.kind == "belt" then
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
-- checked again first (the setting, the same building, force, surface, how it's fed, reservations of it
-- and of a belt tile's chest, stock); returns {taken, left, receipt}, or nil and why when anything changed
-- (the caller looks again).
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
  if entry_reserved(entry, M.reservations(ent.surface)) then return nil, "a goal reserves the " .. ent.name end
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

-- For tests: the sources around the engineer as {kind, name, x, y}, nearest first (nil while scanning).
function M.sources(rec)
  local list = around(rec)
  if not list then return nil end
  table.sort(list, before)
  local out = {}
  for _, c in ipairs(list) do
    if c.entry.entity.valid then
      local p = util.pos(c.entry.entity.position)
      out[#out + 1] = {kind = c.entry.kind, name = c.entry.entity.name, x = p.x, y = p.y}
    end
  end
  return out
end

return M
