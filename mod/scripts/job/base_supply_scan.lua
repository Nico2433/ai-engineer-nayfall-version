-- base_supply, discovery: the incremental scan of CELL-tile squares (tick, prune, forget, touch; cells are queued by the views). Installed on
-- base_supply's table by base_supply.lua (`install(M, H)`; H: its local helpers), so nothing here requires it back.
local sorted = require("scripts.core.sorted")

local KEEP_TICKS = 3600 -- cached cells older than this are dropped
local SCAN_TYPES = {"furnace", "assembling-machine", "container", "logistic-container", "agricultural-tower", "mining-drill"}
local WITH_BELTS = {"furnace", "assembling-machine", "container", "logistic-container", "agricultural-tower", "mining-drill", "transport-belt"}
local feeders = require("scripts.core.feeders")
local containers = require("scripts.core.containers")

return function(M, H)
local key_of, cell_key, cell_of, classify = H.key_of, H.cell_key, H.cell_of, H.classify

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
      if #scan.queue == 0 then break end
      if cells <= 0 then break end
      local ch = scan.queue[1]
      local c = M.CELL
      local area = {{ch.x * c, ch.y * c}, {ch.x * c + c, ch.y * c + c}}
      if not ch.n then
        -- (A belt is a source only where an arm unloads it into a chest: with none within an arm's span the cell's belts, most of what a
        -- base is made of, aren't read.)
        local span = feeders.span()
        ch.belts = surface.count_entities_filtered{area = {{area[1][1] - span, area[1][2] - span}, {area[2][1] + span, area[2][2] + span}},
          force = force, type = containers.CHEST_TYPES, limit = 1} > 0
        ch.n = surface.count_entities_filtered{area = area, force = force, type = ch.belts and WITH_BELTS or SCAN_TYPES}
        units, cells = units - 2, cells - 1
      end
      -- (Listed in a tick of its own when it wouldn't fit what's left of this one.)
      local share = math.ceil(ch.n / 2)
      if ch.n > 0 and share > units and units < M.UNITS_PER_TICK - 2 then break end
      table.remove(scan.queue, 1)
      scan.queued[ch.k] = nil
      local list = {}
      if ch.n > 0 then
        for _, ent in ipairs(surface.find_entities_filtered{area = area, force = force, type = ch.belts and WITH_BELTS or SCAN_TYPES}) do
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
    if #scan.queue == 0 and not scan.cur and game.tick - scan.asked > M.ASKED_TICKS then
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
  for unit, by in pairs(d.taken or {}) do
    for key, h in pairs(by) do
      if H.settled(h, key) then by[key] = nil end
    end
    if next(by) == nil then d.taken[unit] = nil end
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
