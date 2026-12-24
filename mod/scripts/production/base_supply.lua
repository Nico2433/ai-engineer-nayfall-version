-- Using the base: taking what the engineer needs from its force's automated
-- production, behind the map setting `ai-engineer-use-force-production` (off: nothing here runs, and the
-- cache is dropped).
--
-- Sources, within RADIUS tiles of the engineer, on its surface and of its force (the engineer's own
-- buildings, `rec.built`, are its own tier in jobs.lua; here they count like anyone's):
-- - machines: a furnace's or assembler's output inventory, an agricultural tower's harvest inventory;
-- - chests: plain containers fed by an inserter from a same-force machine, tower or belt, or that a same-force
--   mining drill's drop position lands on (its `drop_position`; one that can't be read rules the chest out). An inserter picking up
--   from the chest (any force, even idle), a feeder taking from anything else, a loader beside it, or no
--   feeder at all rule it out. Logistic containers never count. Inserters are looked for as far as they
--   reach, and to MAX_REACH where a mod lets players move their ends (see inserters_around);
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
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")

local M = {}

M.SETTING = "ai-engineer-use-force-production"
M.RADIUS = 64
M.TTL = 60
M.CELL = 8
M.CELLS_PER_TICK = 8
M.UNITS_PER_TICK = 12
M.DRILL_REACH = 5 -- a drill centre is within this many tiles of what it drops on (the biggest drills are 5x5)
M.MAX_REACH = 6 -- an inserter whose ends a player can move (a mod's custom vectors) is looked for this far (tiles)
M.FAR_REACH = 32 -- and one that throws further by itself, by its name, up to this far
-- Left in each source: a few in a chest, one in a result slot or on a belt tile.
M.FLOOR = {chest = 5, machine = 1, belt = 1, pad = 0}
M.MAX_AGE = 600 -- a cell older than TTL is scanned again but still served meanwhile, up to this age
M.VIEW_TTL = 60 -- an engineer's view (its entries in range) is rebuilt after this long, or once it moves
M.VIEW_CELLS = 40 -- cells (and a cell's worth per 4 entries) put into views a tick, in all

local FEEDER_TYPES = {"furnace", "assembling-machine", "agricultural-tower", "transport-belt", "underground-belt", "splitter"}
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

-- How far inserters reach (pickup or drop, tiles), from prototypes only: the same on every peer, worked out
-- once per load (the stated exception to "no state outside storage", like reach.lua's tables). `near`: the
-- box all of them are looked for in; `far` and `names`: the few that reach past MAX_REACH.
local REACH
local function reach()
  if REACH then return REACH end
  local near, far, names = 0, 0, {}
  for name, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "inserter"}}) do
    local pick, drop = p.inserter_pickup_position, p.inserter_drop_position
    local most = 0
    for _, v in ipairs({pick or {}, drop or {}}) do
      most = math.max(most, math.abs(v.x or v[1] or 0), math.abs(v.y or v[2] or 0))
    end
    most = math.ceil(most + 0.5)
    if p.allow_custom_vectors or not (pick and drop) then most = math.max(most, M.MAX_REACH) end
    if most > M.MAX_REACH then
      far, names[#names + 1] = math.max(far, math.min(most, M.FAR_REACH)), name
    else
      near = math.max(near, most)
    end
  end
  REACH = {near = near, far = far, names = names}
  return REACH
end

-- The inserters (`force`'s, or anyone's) that may pick up from or drop onto the tiles x0, y0 .. x1, y1; their
-- real ends are read from each (`on_tiles`). And the units the search cost.
local function inserters_around(surface, x0, y0, x1, y1, force)
  local r = reach()
  local function within(d, names)
    return surface.find_entities_filtered{area = {{x0 - d, y0 - d}, {x1 + 1 + d, y1 + 1 + d}}, type = "inserter", name = names, force = force}
  end
  local list = within(r.near)
  if #r.names == 0 then return list, 1 end
  for _, ins in ipairs(within(r.far, r.names)) do list[#list + 1] = ins end
  return list, 2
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

-- Whether a plain chest qualifies as production output (see the top of the file); and the units it cost.
local function chest_ok(chest)
  if chest.type ~= "container" or containers.hands_off(chest) then return false, 1 end
  local x0, y0, x1, y1 = tiles_of(chest)
  local surface = chest.surface
  local cost = 2
  if surface.count_entities_filtered{area = {{x0 - 1, y0 - 1}, {x1 + 2, y1 + 2}}, type = LOADER_TYPES, limit = 1} > 0 then return false, cost end
  local fed = false
  -- (Searched around the chest, not its cell: a long inserter across a chunk edge counts.)
  local list, looked = inserters_around(surface, x0, y0, x1, y1)
  cost = cost + looked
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
  if fed then return true, cost end
  -- A same-force mining drill dropping straight into the chest.
  local d = M.DRILL_REACH
  local drills = surface.find_entities_filtered{area = {{x0 - d, y0 - d}, {x1 + 1 + d, y1 + 1 + d}}, type = "mining-drill", force = chest.force}
  cost = cost + 1
  for _, drill in ipairs(drills) do
    cost = cost + 1
    local ok, drop = pcall(function() return drill.drop_position end)
    if not ok or not drop then return false, cost end
    if on_tiles(drop, x0, y0, x1, y1) then return true, cost end
  end
  return false, cost
end

-- Whether a chest is one the base's production fills (else somebody keeps it by hand).
function M.fed(chest) return (chest_ok(chest)) end

-- A terminal belt tile unloaded by an inserter into a qualifying chest: that chest (else nil), and the cost.
local function belt_chest(belt)
  local n = belt.belt_neighbours
  if n and n.outputs and #n.outputs > 0 then return nil, 1 end
  local x0, y0 = math.floor(belt.position.x), math.floor(belt.position.y)
  local list, looked = inserters_around(belt.surface, x0, y0, x0, y0, belt.force)
  local cost = 1 + looked
  for _, ins in ipairs(list) do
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
  if t == "agricultural-tower" then
    local inv = entity.get_inventory(defines.inventory.agricultural_tower_output)
    return inv and entry_of("machine", entity, inv) or nil, 1
  end
  if t == "cargo-landing-pad" then
    -- (Its own rules only: what unloads it is the factory it was brought for.)
    if entity.prototype.has_flag("no-automated-item-removal") then return nil, 1 end
    return entry_of("pad", entity, entity.get_inventory(defines.inventory.cargo_landing_pad_main)), 1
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

---------------------------------------------------------------------------
-- Reservations: what no engineer takes from here

-- An area's bounds (either form goals use).
local function bounds(a)
  local lt, rb = a.left_top or a[1], a.right_bottom or a[2]
  if not (lt and rb) then return nil end
  return lt.x or lt[1], lt.y or lt[2], rb.x or rb[1], rb.y or rb[2]
end

-- Every owner's goals on this surface (not cancelled): their areas, farms' harvest chests and belt lines'
-- fuel chests (as goals.fuel_chest reads them), as plain bounds and points; of a block hung from a bus, its
-- ground but not its output chest (`chests`: goals don't share that one as they do a column's). An outpost's
-- chest is a source like any other, so its ground isn't here, on purpose. Worked out once a tick per
-- surface (storage.base_supply.res); `fresh`: read now (the final check before anything is taken), and the
-- memo with it.
function M.reservations(surface, fresh)
  local d = storage.base_supply
  local memo = d and d.res
  if not fresh and memo and memo.tick == game.tick and memo.surface == surface.index then return memo.value end
  local areas, spots = {}, {}
  local owners = sorted.keys(storage.goals or {})
  local name = surface.name
  local function area(a, chests)
    if not a then return end
    local l, t, r, b = bounds(a)
    if l then areas[#areas + 1] = {l, t, r, b, chests = chests} end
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
        for _, box in ipairs(goal.hung and goal.hung.boxes or {}) do area(box, true) end
      end
    end
  end
  -- (A number that changes with them: views made under other reservations are made again.)
  -- A revision counter that moves only when the reservations' text does (a sum of coordinates could collide).
  local stamp = 0
  if d then
    local parts = {}
    for _, a in ipairs(areas) do parts[#parts + 1] = (a.chests and "c" or "a") .. a[1] .. "," .. a[2] .. "," .. a[3] .. "," .. a[4] end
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

local function reserved_xy(x, y, res, chest)
  for _, a in ipairs(res.areas) do
    if not (chest and a.chests) and x >= a[1] and x <= a[3] and y >= a[2] and y <= a[4] then return true end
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
  return reserved_xy(p.x, p.y, res, containers.is_chest(entity.type))
end

-- An entry is off limits when it or (a belt tile) the chest it unloads into is reserved.
local function entry_reserved(entry, res, in_cell)
  if res.none then return false end
  if in_cell and reserved_xy(entry.x, entry.y, res, entry.kind == "chest") then return true end
  return entry.cx ~= nil and reserved_xy(entry.cx, entry.cy, res)
end

---------------------------------------------------------------------------
-- Stock

local function inventory_of(entry)
  local inv = entry.inv
  if inv and inv.valid then return inv end
  local e = entry.entity
  if not e.valid then return nil end
  if entry.kind == "machine" then
    if e.type == "agricultural-tower" then return e.get_inventory(defines.inventory.agricultural_tower_output) end
    return e.get_output_inventory()
  end
  if entry.kind == "chest" then return e.get_inventory(defines.inventory.chest) end
  if entry.kind == "pad" then return e.get_inventory(defines.inventory.cargo_landing_pad_main) end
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

---------------------------------------------------------------------------
-- Withdrawal

local function describe(entry)
  if entry.kind == "chest" then return "the output chest" end
  if entry.kind == "belt" then return "the end of the belt" end
  if entry.kind == "pad" then return "the landing pad" end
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
  if entry.kind == "pad" then floor = M.pad_keep(ent, item) end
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


-- The scan (base_supply_scan.lua) and the views and queries (base_supply_view.lua) add their functions to M,
-- given the local helpers they share.
local shared = {data = data, key_of = key_of, cell_key = cell_key, cell_of = cell_of, classify = classify,
  item_key = item_key, entry_reserved = entry_reserved, stock = stock}
require("scripts.production.base_supply_scan")(M, shared)
require("scripts.production.base_supply_view")(M, shared)
require("scripts.production.base_supply_pads")(M, shared)

return M
