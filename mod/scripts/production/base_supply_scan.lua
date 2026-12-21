-- base_supply, discovery: the incremental scan of CELL-tile squares (request, tick, prune, forget, touch). Installed on
-- base_supply's table by base_supply.lua (`install(M, H)`; H: its local helpers), so nothing here requires it back.
local sorted = require("scripts.core.sorted")

local ASKED_TICKS = 600 -- a scan nobody asked about for this long is dropped
local KEEP_TICKS = 3600 -- cached cells older than this are dropped
local SCAN_TYPES = {"furnace", "assembling-machine", "container", "transport-belt", "agricultural-tower"}

return function(M, H)
local data, key_of, cell_key, cell_of, classify = H.data, H.key_of, H.cell_key, H.cell_of, H.classify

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
  local keys = sorted.keys(d.scans)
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
end
