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
local util = require("scripts.core.util")

local M = {}

M.SETTING = "ai-engineer-use-force-production"
M.RADIUS = 64
M.TTL = 60
M.CELL = 8
M.CELLS_PER_TICK = 8
M.UNITS_PER_TICK = 12
M.MAX_REACH = 6 -- inserters reaching further than this (tiles) make chests fail closed
-- Left in each source: a few in a chest, one in a result slot or on a belt tile.
M.FLOOR = {chest = 5, machine = 1, belt = 1}
local ASKED_TICKS = 600 -- a scan nobody asked about for this long is dropped
M.MAX_AGE = 600 -- a cell older than TTL is scanned again but still served meanwhile, up to this age
M.VIEW_TTL = 60 -- an engineer's view (its entries in range) is rebuilt after this long, or once it moves
M.VIEW_CELLS = 40 -- cells (and a cell's worth per 4 entries) put into views a tick, in all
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
  if surface.count_entities_filtered{area = {{x0 - 1, y0 - 1}, {x1 + 2, y1 + 2}}, type = LOADER_TYPES, limit = 1} > 0 then return false, cost end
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
        or surface.count_entities_filtered{position = ins.pickup_position, type = FEEDER_TYPES, force = chest.force, limit = 1} == 0 then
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
-- (Item keys of stock snapshots: the name for normal quality, "name/quality" otherwise.)
local function item_key(name, quality)
  return (quality == nil or quality == "normal") and name or (name .. "/" .. quality)
end
M.item_key = item_key

-- What an entry holds now, as {item key = count}: its snapshot, taken when it's scanned and updated when it's
-- read again (find's chosen candidates, withdrawals). Decisions read snapshots; what's chosen is read live.
local function snapshot(entry)
  local out = {}
  local contents
  if entry.kind == "belt" then
    contents = {}
    if entry.entity.valid then
      for i = 1, entry.entity.get_max_transport_line_index() do
        for _, st in ipairs(entry.entity.get_transport_line(i).get_contents()) do contents[#contents + 1] = st end
      end
    end
  else
    local inv = entry.inv
    contents = inv and inv.valid and inv.get_contents() or {}
  end
  for _, st in ipairs(contents) do
    local k = item_key(st.name, st.quality)
    out[k] = (out[k] or 0) + st.count
  end
  return out
end

local function entry_of(kind, entity, inv, chest)
  local p = entity.position
  local entry = {kind = kind, entity = entity, unit = entity.unit_number, x = p.x, y = p.y, inv = inv, chest = chest,
    cx = chest and chest.position.x, cy = chest and chest.position.y}
  entry.stock = snapshot(entry)
  return entry
end
local function classify(entity)
  local t = entity.type
  if t == "furnace" or t == "assembling-machine" then
    local inv = entity.get_output_inventory()
    -- A machine with no recipe (an assembler's get_recipe() is nil; a furnace has none current and no previous one) and
    -- nothing in its output makes and holds nothing to take: the owner's heat-sink dummies were most of a base's candidates.
    -- One whose output still holds items (a recipe taken off it) stays.
    if inv.is_empty() and entity.get_recipe() == nil and (t ~= "furnace" or entity.previous_recipe == nil) then return nil, 1 end
    return entry_of("machine", entity, inv), 1
  end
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
        M.touch(d, key, cur.x, cur.y)
        scan.cur = nil
      else
        cur.i = cur.i + 1
        local entry, cost = nil, 1
        if ent.valid then entry, cost = classify(ent) end
        units = units - cost - (entry and 1 or 0) -- (an entry's stock snapshot)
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
  if d.views and next(d.views) then M.build_views(d) end
  if not next(d.scans) then return end
  local keys = {}
  for k in pairs(d.scans) do keys[#keys + 1] = k end
  table.sort(keys)
  local cells, units = M.CELLS_PER_TICK, M.UNITS_PER_TICK
  -- (Round robin: the scan after the one that last had work goes first, so with several forces and surfaces asking, the
  -- first key never takes the whole budget every tick.)
  local first = 1
  for i, key in ipairs(keys) do
    if d.scan_last and key > d.scan_last then first = i break end
  end
  for k = 0, #keys - 1 do
    local key = keys[(first - 1 + k) % #keys + 1]
    local scan = d.scans[key]
    if #scan.queue == 0 and not scan.cur and game.tick - scan.asked > ASKED_TICKS then
      d.scans[key] = nil
    elseif units > 0 then
      local c0, u0 = cells, units
      cells, units = step(d, key, scan, cells, units)
      -- (Only a scan that did something takes the turn: one waiting on something never holds the others back.)
      if cells < c0 or units < u0 then d.scan_last = key end
    end
  end
end

-- Old cells, empty caches and views nobody asked about lately go.
function M.prune(d)
  for unit, v in pairs(d.views or {}) do
    if game.tick - v.asked > KEEP_TICKS then d.views[unit] = nil end
  end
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
  local key = key_of(entity.surface, entity.force)
  local cache = d.cells[key]
  local k = cell_key(cell_of(entity.position))
  local c = cache and cache[k]
  if c then c.at = -1 end
  -- (A scan of that cell under way would store what it read before: it starts that cell again.)
  local scan = d.scans[key]
  if scan and scan.cur and scan.cur.k == k then scan.cur = nil end
  -- (No view is served with it meanwhile: they're all made again, once the cell has been scanned.)
  d.views = {}
end

-- A cell changed (scanned, forgotten): the views covering it are made again (and served meanwhile).
function M.touch(d, key, cx, cy)
  for _, v in pairs(d.views or {}) do
    if v.key == key and cx >= v.x0 and cx <= v.x1 and cy >= v.y0 and cy <= v.y1 then v.stale = true end
  end
end

---------------------------------------------------------------------------
-- Reservations: what no engineer takes from here

-- An area's bounds (either form goals use).
local function bounds(a)
  local lt, rb = a.left_top or a[1], a.right_bottom or a[2]
  if not (lt and rb) then return nil end
  return lt.x or lt[1], lt.y or lt[2], rb.x or rb[1], rb.y or rb[2]
end

-- Every owner's goals on this surface (not cancelled): their areas, farms' harvest chests and belt lines'
-- fuel chests (as goals.fuel_chest reads them), as plain bounds and points. Worked out once a tick per
-- surface (storage.base_supply.res); `fresh`: read now (the final check before anything is taken), and the
-- memo with it.
function M.reservations(surface, fresh)
  local d = storage.base_supply
  local memo = d and d.res
  if not fresh and memo and memo.tick == game.tick and memo.surface == surface.index then return memo.value end
  local areas, spots = {}, {}
  local owners = {}
  for owner in pairs(storage.goals or {}) do owners[#owners + 1] = owner end
  table.sort(owners)
  local name = surface.name
  local function area(a)
    if not a then return end
    local l, t, r, b = bounds(a)
    if l then areas[#areas + 1] = {l, t, r, b} end
  end
  local function spot(p)
    if p then spots[#spots + 1] = {p.x or p[1], p.y or p[2]} end
  end
  for _, owner in ipairs(owners) do
    for _, goal in ipairs(storage.goals[owner].list or {}) do
      if goal.status ~= "CANCELLED" and (not goal.surface or goal.surface == name) then
        local block, farm = goal.block, goal.farm
        if block then
          area(block.area)
          spot(block.belt and block.belt.fuel_chest)
        end
        if farm then
          area(farm.area)
          spot(farm.site and farm.site.chest)
        end
      end
    end
  end
  -- (A number that changes with them: views made under other reservations are made again.)
  -- A revision counter that moves only when the reservations' text does (a sum of coordinates could collide).
  local stamp = 0
  if d then
    local parts = {}
    for _, a in ipairs(areas) do parts[#parts + 1] = "a" .. a[1] .. "," .. a[2] .. "," .. a[3] .. "," .. a[4] end
    for _, sp in ipairs(spots) do parts[#parts + 1] = "s" .. sp[1] .. "," .. sp[2] end
    local sig = table.concat(parts, ";")
    d.res_sigs = d.res_sigs or {}
    local last = d.res_sigs[surface.index]
    if not (last and last.sig == sig) then
      d.res_rev = (d.res_rev or 0) + 1
      last = {sig = sig, rev = d.res_rev}
      d.res_sigs[surface.index] = last
    end
    stamp = last.rev
  end
  local value = {areas = areas, spots = spots, none = #areas == 0 and #spots == 0, stamp = stamp}
  if d then d.res = {tick = game.tick, surface = surface.index, value = value} end
  return value
end

local function reserved_xy(x, y, res)
  for _, a in ipairs(res.areas) do
    if x >= a[1] and x <= a[3] and y >= a[2] and y <= a[4] then return true end
  end
  for _, sp in ipairs(res.spots) do
    if math.abs(sp[1] - x) < 0.6 and math.abs(sp[2] - y) < 0.6 then return true end
  end
  return false
end

-- (`p`: the entity's position when the caller has it.)
function M.reserved(entity, res, p)
  if res.none then return false end
  p = p or entity.position
  return reserved_xy(p.x, p.y, res)
end

-- Whether anything reserved touches a cell (else its entries need no check of their own).
local function cell_reserved(cx, cy, res)
  if res.none then return false end
  local c = M.CELL
  local l, t, r, b = cx * c - 1, cy * c - 1, cx * c + c + 1, cy * c + c + 1
  for _, a in ipairs(res.areas) do
    if a[1] <= r and a[3] >= l and a[2] <= b and a[4] >= t then return true end
  end
  for _, sp in ipairs(res.spots) do
    if sp[1] >= l and sp[1] <= r and sp[2] >= t and sp[2] <= b then return true end
  end
  return false
end

-- An entry is off limits when it or (a belt tile) the chest it unloads into is reserved.
local function entry_reserved(entry, res, in_cell)
  if res.none then return false end
  if in_cell and reserved_xy(entry.x, entry.y, res) then return true end
  return entry.cx ~= nil and reserved_xy(entry.cx, entry.cy, res)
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

-- The live count (API reads), kept in the entry's snapshot too.
local function stock(entry, item, quality, id)
  id = id or {name = item, quality = quality or "normal"}
  local n = 0
  if entry.kind == "belt" then
    if entry.entity.valid and entry.chest.valid then
      for i = 1, entry.entity.get_max_transport_line_index() do n = n + entry.entity.get_transport_line(i).get_item_count(id) end
    end
  else
    local inv = inventory_of(entry)
    n = inv and inv.get_item_count(id) or 0
  end
  if entry.stock then M.set_snapshot(entry.stock, item_key(item, quality), n) end
  return n
end

-- Changes a snapshot's count.
function M.set_snapshot(st, key, n)
  st[key] = n
end

-- Puts a cell in its scan's queue (a view found it missing or older than TTL); `first`: a missing one, which
-- a view waits for, goes to the front.
local function enqueue(d, key, v, ch, first)
  local scan = d.scans[key]
  if not scan then
    scan = {surface = v.surface, force = v.force, queue = {}, queued = {}}
    d.scans[key] = scan
  end
  scan.asked = game.tick
  if #scan.queue == 0 and not scan.cur then scan.round_start, scan.round_end = game.tick, nil end
  if scan.cur and scan.cur.k == ch.k then return end
  if scan.queued[ch.k] then
    -- (Queued at the back before it went missing: moved to the front, once.)
    if not first or scan.queued[ch.k] == "first" then return end
    for i, q in ipairs(scan.queue) do
      if q.k == ch.k then table.remove(scan.queue, i) break end
    end
  end
  scan.queued[ch.k] = first and "first" or true
  if first then table.insert(scan.queue, 1, ch) else scan.queue[#scan.queue + 1] = ch end
end

-- Advances the view `v` being made (v.build) by up to `budget` cells (a cell per 4 entries counted too);
-- what's left of the budget. A view is every cached entry in range of where the engineer stood (not
-- reserved, with its squared distance), made across ticks; cells older than TTL are used (up to MAX_AGE)
-- and scanned again, missing or forgotten ones scanned and the view started again once they're there.
local floor = math.floor
local function build_step(d, v, budget)
  local b = v.build
  local cache = d.cells[v.key] or {}
  d.cells[v.key] = cache
  local now = game.tick
  local stale, oldest = now - M.TTL, now - M.MAX_AGE
  local C, R = M.CELL, M.RADIUS
  local r2 = R * R
  local px, py = v.x, v.y
  local res, none = v.res, v.res.none
  local es, ds = b.e, b.d
  while budget > 0 do
    local cx, cy = b.cx, b.cy
    if cx > v.x1 then
      if b.missing then
        -- (Again once the missing cells have been scanned.)
        v.build = {cx = v.x0, cy = v.y0, n = 0, e = {}, d = {}, keys = {}, wait = now + 10}
      else
        v.cur, v.build = {n = b.n, e = es, d = ds, keys = b.keys, built = now}, nil
      end
      return budget
    end
    budget = budget - 1
    local lx, ly = cx * C, cy * C
    local nx = px < lx and lx or (px > lx + C and lx + C or px)
    local ny = py < ly and ly or (py > ly + C and ly + C or py)
    if (nx - px) * (nx - px) + (ny - py) * (ny - py) <= r2 then
      local k = cell_key(cx, cy)
      local c = cache[k]
      local at = c and c.at
      local missing = not at or at < 0 or at <= oldest
      if missing or at <= stale then enqueue(d, v.key, v, {x = cx, y = cy, k = k}, missing) end
      if missing then
        b.missing = true
      else
        local list = c.list
        local m = #list
        if m > 0 then
          budget = budget - floor(m / 4)
          local in_cell = not none and cell_reserved(cx, cy, res)
          local n = b.n
          local keys, FL = b.keys, M.FLOOR
          for i = 1, m do
            local entry = list[i]
            local x, y = entry.x, entry.y
            if x then
              local ddx, ddy = x - px, y - py
              local d2 = ddx * ddx + ddy * ddy
              if d2 <= r2 and (none or not entry_reserved(entry, res, in_cell)) then
                n = n + 1
                es[n], ds[n] = entry, d2
                -- (Indexed by what it holds past its floor, so a decision looks only at the holders.)
                local floor_n = FL[entry.kind]
                for k, cnt in pairs(entry.stock or {}) do
                  if cnt > floor_n then
                    local h = keys[k]
                    if not h then h = {} keys[k] = h end
                    h[#h + 1] = n
                  end
                end
              end
            end
          end
          b.n = n
        end
      end
    end
    if cy < v.y1 then b.cy = cy + 1 else b.cx, b.cy = cx + 1, v.y0 end
  end
  return budget
end

-- control.lua's on_tick (through M.tick): the views being made, VIEW_CELLS a tick in all, by unit number.
function M.build_views(d)
  local units = {}
  for unit, v in pairs(d.views) do
    if not (game.surfaces[v.surface] and game.forces[v.force]) then d.views[unit] = nil
    elseif v.build then units[#units + 1] = unit end
  end
  table.sort(units)
  -- (Round robin: the view after the one that last had the budget goes first, so a view that takes long never holds the
  -- others back, whatever engineer it is.)
  local first = 1
  for i, unit in ipairs(units) do
    if d.view_last and unit > d.view_last then first = i break end
  end
  local budget = M.VIEW_CELLS
  for k = 0, #units - 1 do
    local unit = units[(first - 1 + k) % #units + 1]
    local v = d.views[unit]
    if not (v.build.wait and game.tick < v.build.wait) then
      d.view_last = unit
      budget = build_step(d, v, budget)
      if budget <= 0 then break end
    end
  end
end

-- The engineer's view {n, e = entries, d = squared distances} (unordered: callers order what they choose
-- by distance, then unit number), or nil while the first one for where it stands is being made (then
-- it's asked for: M.build_views). Kept while the engineer stays where it is under the same reservations;
-- made again in the background (and served meanwhile) after VIEW_TTL ticks or once a cell in it changes,
-- up to MAX_AGE. So a decision only reads it.
local function around(rec)
  local ent = rec.entity
  local pos = ent.position
  local px, py = pos.x, pos.y
  local d = data()
  local now = game.tick
  d.views = d.views or {}
  local unit = ent.unit_number
  local v = d.views[unit]
  local key = key_of(ent.surface, ent.force)
  local all = M.reservations(ent.surface)
  if v and v.x == px and v.y == py and v.key == key and v.stamp == all.stamp then
    v.asked = now
    local cur = v.cur
    if cur and now - cur.built < M.MAX_AGE then
      if not v.build and (v.stale or now - cur.built >= M.VIEW_TTL) then
        v.stale, v.build = nil, {cx = v.x0, cy = v.y0, n = 0, e = {}, d = {}, keys = {}}
      end
      return cur
    end
    if v.build then return nil end
  end
  -- (Only reservations touching the window around the engineer matter here.)
  local C, R = M.CELL, M.RADIUS
  local res = {areas = {}, spots = {}}
  local wl, wt, wr, wb = px - R - C, py - R - C, px + R + C, py + R + C
  for _, a in ipairs(all.areas) do
    if a[1] <= wr and a[3] >= wl and a[2] <= wb and a[4] >= wt then res.areas[#res.areas + 1] = a end
  end
  for _, sp in ipairs(all.spots) do
    if sp[1] >= wl and sp[1] <= wr and sp[2] >= wt and sp[2] <= wb then res.spots[#res.spots + 1] = sp end
  end
  res.none = #res.areas == 0 and #res.spots == 0
  local x0, y0 = floor((px - R) / C), floor((py - R) / C)
  d.views[unit] = {x = px, y = py, key = key, stamp = all.stamp, surface = ent.surface.index, force = ent.force.index, res = res,
    asked = now, x0 = x0, x1 = floor((px + R) / C), y0 = y0, y1 = floor((py + R) / C),
    build = {cx = x0, cy = y0, n = 0, e = {}, d = {}, keys = {}}}
  return nil
end
M.around = around

-- Whether the engineer's view is ready (asking for it when it isn't).
function M.ready(rec)
  return around(rec) ~= nil
end

local VERIFY = 4 -- candidates read live at most per find

-- The source to take `item` from: the nearest whose stock past its floor covers `need`, else the one with
-- the most (ties: nearer, then lower unit number); machines and chests before belt tiles. Chosen in one pass
-- over the view's holders of the item (view.keys, made with the view) by their snapshots; the choice is read
-- live (its snapshot updated) and, when it has none past its floor any more, the next is chosen (VERIFY reads
-- at most). Returns {entity, unit, kind, avail, x, y, entry} or nil, and "scanning" while the view is being
-- made. `skip`: unit numbers left out (tried already, or an insert's own destination). `view`: around()'s.
function M.find(rec, item, quality, need, skip, view)
  view = view or around(rec)
  if not view then return nil, "scanning" end
  local key = item_key(item, quality)
  local list = view.keys and view.keys[key]
  if not list then return nil end
  local id = {name = item, quality = quality or "normal"}
  local FL, es, ds = M.FLOOR, view.e, view.d
  local gone = {}
  for _ = 1, VERIFY do
    -- (Per tier, 1 machines and chests, 2 belt tiles: index, what's past the floor, whether it covers the need.)
    local i1, a1, c1, i2, a2, c2
    for _, i in ipairs(list) do
      local entry = es[i]
      local cnt = entry.stock[key]
      if cnt then
        local kind = entry.kind
        local avail = cnt - FL[kind]
        local unit = entry.unit
        if avail > 0 and not (skip and skip[unit]) and not gone[unit] then
          local covers = avail >= need
          local belt = kind == "belt"
          local j, ja, jc
          if belt then j, ja, jc = i2, a2, c2 else j, ja, jc = i1, a1, c1 end
          local better
          if not j then
            better = true
          elseif covers then
            better = not jc or ds[i] < ds[j] or (ds[i] == ds[j] and unit < es[j].unit)
          elseif not jc then
            better = avail > ja or (avail == ja and (ds[i] < ds[j] or (ds[i] == ds[j] and unit < es[j].unit)))
          end
          if better then
            if belt then i2, a2, c2 = i, avail, covers else i1, a1, c1 = i, avail, covers end
          end
        end
      end
    end
    local pick = i1 or i2
    if not pick then return nil end
    local entry = es[pick]
    local avail = stock(entry, item, quality, id) - FL[entry.kind]
    if avail > 0 and entry.entity.valid then
      return {entity = entry.entity, unit = entry.unit, kind = entry.kind, avail = avail, x = entry.x, y = entry.y, entry = entry}
    end
    gone[entry.unit] = true
  end
  return nil
end

-- How many of `item` the base could give (past every floor), from the view's snapshots of its holders: 0
-- while the view is being made. `skip`: unit numbers left out.
function M.available(rec, item, quality, skip)
  local view = around(rec)
  if not view then return 0 end
  local key = item_key(item, quality)
  local list = view.keys and view.keys[key]
  if not list then return 0 end
  local FL, es = M.FLOOR, view.e
  local n = 0
  for _, i in ipairs(list) do
    local entry = es[i]
    local cnt = entry.stock[key]
    if cnt and cnt > FL[entry.kind] and not (skip and skip[entry.unit]) then n = n + cnt - FL[entry.kind] end
  end
  return n
end

-- The view's indices nearest first (nearer, then lower unit number).
local function ordered(view)
  local idx = {}
  for i = 1, view.n do idx[i] = i end
  local es, ds = view.e, view.d
  table.sort(idx, function(a, b)
    if ds[a] ~= ds[b] then return ds[a] < ds[b] end
    return es[a].unit < es[b].unit
  end)
  return idx
end

-- What the base holds past its floors around the engineer, by item (observe and inventory, tool calls
-- only), from the snapshots: the `limit` largest, or nil (and a scan asked for) while cold.
function M.surplus(rec, limit)
  local view = around(rec)
  if not view then return nil end
  local by, order = {}, {}
  for _, i in ipairs(ordered(view)) do
    local entry = view.e[i]
    for k, count in pairs(entry.stock or {}) do
      local n = count - M.FLOOR[entry.kind]
      if n > 0 then
        local b = by[k]
        if not b then
          -- (Nearest first: the first seen is the nearest.)
          b = {item = k, count = 0, sources = 0, nearest = util.pos({x = entry.x, y = entry.y})}
          by[k] = b
          order[#order + 1] = b
        end
        b.count, b.sources = b.count + n, b.sources + 1
      end
    end
  end
  table.sort(order, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.item < b.item
  end)
  return {table.unpack(order, 1, math.min(#order, limit or 8))}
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
  if entry_reserved(entry, M.reservations(ent.surface, true), true) then return nil, "a goal reserves the " .. ent.name end
  local have = stock(entry, item, quality)
  -- (The cached entry's snapshot follows what's really there, so later decisions don't count it again.)
  local cached = src.entry and src.entry.stock
  if cached then M.set_snapshot(cached, item_key(item, quality), have) end
  local floor = M.FLOOR[entry.kind]
  local want = math.min(need, have - floor)
  local main = e.get_main_inventory()
  local id = {name = item, quality = quality}
  if main then want = math.min(want, main.get_insertable_count(id)) end
  if want <= 0 then
    if have > floor then return nil, "no room in the inventory for " .. item end
    return nil, "only " .. have .. " " .. item .. " left there"
  end
  -- (The source's own stacks, each item's state kept; what doesn't fit stays.)
  local kept = 0
  if entry.kind == "belt" then
    for i = 1, ent.get_max_transport_line_index() do
      if kept < want then kept = kept + util.move_off_line(ent.get_transport_line(i), main, item, quality, want - kept) end
    end
  else
    kept = util.move_items(inventory_of(entry), main, item, quality, want)
  end
  local left = stock(entry, item, quality)
  if cached then M.set_snapshot(cached, item_key(item, quality), left) end
  local p = util.pos(ent.position)
  return {taken = kept, left = left, item = item, from = describe(entry), at = p,
    receipt = "Took " .. kept .. " " .. item .. " from " .. describe(entry) .. " at (" .. p.x .. "," .. p.y .. "); " .. left .. " remain"}
end

-- For tests: the sources around the engineer as {kind, name, x, y}, nearest first (nil while scanning).
function M.sources(rec)
  local view = around(rec)
  if not view then return nil end
  local out = {}
  for _, i in ipairs(ordered(view)) do
    local entry = view.e[i]
    if entry.entity.valid then
      local p = util.pos(entry.entity.position)
      out[#out + 1] = {kind = entry.kind, name = entry.entity.name, x = p.x, y = p.y}
    end
  end
  return out
end

return M
