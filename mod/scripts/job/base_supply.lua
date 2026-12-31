-- Using the base: taking what the engineer needs from its force's automated
-- production, behind the map setting `ai-engineer-use-force-production` (off: nothing here runs, and the
-- cache is dropped).
--
-- Sources, within RADIUS tiles of the engineer, on its surface and of its force (the engineer's own
-- buildings, `rec.built`, are its own tier in jobs.lua; here they count like anyone's):
-- - machines: a furnace's or assembler's output inventory, an agricultural tower's harvest inventory;
-- - chests: containers, and logistic chests that give (providers, storage, a buffer with no request), that are part of the works: an
--   inserter or a loader fills them, a same-force mining drill's drop position lands on them (its `drop_position`; one that can't be read rules the chest out), or an inserter or a loader takes from
--   them. One that something takes from keeps half for what draws on it (H.keep), and all of the ammo or fuel an inserter brings from
--   it to a turret or a burner. One that nothing fills and nothing empties is a loose chest: a source too, the last one
--   (supply_choice.pick), and named when taken from. What robots are on their way to take
--   from a logistic chest isn't counted; a chest that asks for things (a requester, a buffer with requests) is never a source.
--   Inserters are looked for as far as they reach, and farther where a mod lets players move their ends (core/feeders.lua);
-- - belts: only a terminal belt tile unloaded by an inserter into a chest nothing takes from (the chest first).
-- - burner drills that feed each other round a ring: the fuel in them past what keeps them running (kind "ring");
-- - belts a drill feeds while they are backed up to it (the drill waits for room): half of what lies on the tiles by that drill
--   (kind "line"), so that what comes down the belt thins out for a few seconds and never stops.
--   Rings and lines an engineer built are its own (auto's get_coal takes from them): never counted here.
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
local feeders = require("scripts.core.feeders")
local core_proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local working_stock = require("scripts.job.working_stock")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local choice = require("scripts.knowledge.supply_choice")
local by_type = require("scripts.core.built")

local M = {}

M.SETTING = "ai-engineer-use-force-production"
M.RADIUS = choice.NEAR
M.TTL = 60
M.CELL = 8
M.CELLS_PER_TICK = 8
M.UNITS_PER_TICK = 12
M.DRILL_REACH = 5 -- a drill centre is within this many tiles of what it drops on (the biggest drills are 5x5)
-- Left in each source: a few in a chest, one in a result slot or on a belt tile.
-- (A line's half is kept by `on_belt`; five coal keep a burner drill going, as in the engineer's own loops.)
M.FLOOR = {chest = 5, machine = 1, belt = 1, pad = 0, ring = 5, line = 0}
M.MAX_AGE = 600 -- a cell older than TTL is scanned again but still served meanwhile, up to this age
M.ASKED_TICKS = 600 -- a scan, or a view being made, that nobody asked about for this long is dropped
M.VIEW_TTL = 60 -- an engineer's view (its entries in range) is rebuilt after this long, or once it moves
M.VIEW_CELLS = 40 -- cells (and a cell's worth per 4 entries) put into views a tick, in all


function M.on()
  return settings.global[M.SETTING].value == true
end

-- The force's other engineers (a set of ids) who draw on the same stock as `rec`: none unless the force's production is shared.
function M.sharers(rec)
  local out = {}
  if not M.on() then return out end
  for id, other in pairs(storage.engineers) do
    local e = other.entity
    if id ~= rec.id and e and e.valid and e.force == rec.entity.force then out[id] = true end
  end
  return out
end

-- Whether a block may tap a bus nobody pinged: it takes what the base makes.
function M.may_tap() return M.on() end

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
function M.setting_changed(name)
  if name == M.SETTING and not M.on() then M.drop() end
end

local function key_of(surface, force) return surface.index .. "|" .. force.index end
-- (A number: cells span at most ±262144 on any axis on a 2M-tile map.)
local function cell_key(cx, cy) return cx * 1048576 + cy end
local function cell_of(p) return math.floor(p.x / M.CELL), math.floor(p.y / M.CELL) end

local tiles_of, on_tiles, inserters_around = feeders.tiles, feeders.on, feeders.around

-- What draws on a chest by the arms `taking` from it: {turret = it feeds one, burns = the fuel categories of the burners it feeds}. (What
-- a loader or a belt carries on isn't followed.)
local function drawn_by(taking)
  local out = {}
  for _, arm in ipairs(taking) do
    for _, to in ipairs(feeders.into(arm)) do
      if to.type == "ammo-turret" or to.type == "artillery-turret" then out.turret = true end
      for cat in pairs(to.burner and to.burner.fuel_categories or {}) do
        out.burns = out.burns or {}
        out.burns[cat] = true
      end
    end
  end
  return out
end

-- Whether a chest is part of the base's works (see the top of the file); the units it cost; when something takes from it, what
-- draws on it (drawn_by); and whether it is a loose one (nothing fills or empties it).
local function chest_ok(chest)
  if not containers.is_chest(chest.type) or containers.hands_off(chest) or containers.asks(chest) then return false, 1 end
  local x0, y0, x1, y1 = tiles_of(chest)
  local surface = chest.surface
  -- (Searched around the chest, not its cell: a long inserter across a chunk edge counts.)
  local list, looked = inserters_around(surface, x0, y0, x1, y1)
  local fed, taking, cost = false, {}, 2 + looked + #list
  for _, ins in ipairs(list) do
    if on_tiles(ins.pickup_position, x0, y0, x1, y1) then taking[#taking + 1] = ins end
    fed = fed or on_tiles(ins.drop_position, x0, y0, x1, y1)
  end
  local drawn = #taking > 0
  for _, loader in ipairs(feeders.loaders(chest)) do
    if loader.loader_type == "output" then drawn = true else fed = true end
  end
  if drawn then return true, cost + #taking, drawn_by(taking) end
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
  return false, cost, nil, true
end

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
      local chest = belt.surface.find_entities_filtered{position = ins.drop_position, type = containers.CHEST_TYPES, force = belt.force}[1]
      cost = cost + 1
      if chest then
        local ok, c, drawn = chest_ok(chest)
        cost = cost + c
        if ok and not drawn then return chest, cost end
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
-- And back: the name, and the quality when it isn't normal. Only base_supply* knows a key: what it gives out names the two apart.
local function key_item(key)
  local name, quality = key:match("^([^/]+)/(.+)$")
  return name or key, quality
end

-- The tiles of a line by `drill`: the one it drops on and those after it up to the next drill's, going by its own width.
local function line_tiles(drill, belt)
  local out = {belt}
  for _ = 2, drill.prototype.tile_width do
    local next_ones = out[#out].belt_neighbours.outputs
    local on = #next_ones == 1 and next_ones[1]
    if not on or on.type ~= "transport-belt" or on == belt then break end
    out[#out + 1] = on
  end
  return out
end

-- Calls `each(line)` for every lane of an entry's belt tiles.
local function lanes(entry, each)
  for _, tile in ipairs(entry.tiles or {entry.entity}) do
    if tile.valid then
      for i = 1, tile.get_max_transport_line_index() do each(tile.get_transport_line(i)) end
    end
  end
end

-- What an entry holds now, as {item key = count}: its snapshot, taken when it's scanned and updated when it's
-- read again (find's chosen candidates, withdrawals). Decisions read snapshots; what's chosen is read live.
local function snapshot(entry)
  local out = {}
  local contents
  if entry.kind == "belt" or entry.kind == "line" then
    contents = {}
    lanes(entry, function(line)
      for _, st in ipairs(line.get_contents()) do
        if entry.tiles then st.count = math.floor(st.count / 2) end
        contents[#contents + 1] = st
      end
    end)
  else
    local inv = entry.inv
    contents = inv and inv.valid and inv.get_contents() or {}
  end
  for _, st in ipairs(contents) do
    local k = item_key(st.name, st.quality)
    out[k] = (out[k] or 0) + st.count
  end
  if entry.kind == "chest" and entry.entity.type == "logistic-container" then
    for k, n in pairs(out) do -- (each by itself: no order in it)
      local name, quality = k:match("^([^/]+)/(.+)$")
      out[k] = math.max(0, n - containers.promised(entry.entity, name or k, quality))
    end
  end
  return out
end

local function entry_of(kind, entity, inv, chest, drill, tiles)
  local p = entity.position
  local entry = {kind = kind, entity = entity, unit = entity.unit_number, x = p.x, y = p.y, inv = inv, chest = chest,
    cx = chest and chest.position.x, cy = chest and chest.position.y, drill = drill, tiles = tiles}
  entry.stock = snapshot(entry)
  return entry
end

-- Whether burner drill `drill` is one of a ring, each dropping into the next and the last into the first; and the units it cost.
local RING = 16
local function in_ring(drill)
  local cur = drill
  for n = 1, RING do
    cur = cur.drop_target
    if not (cur and cur.valid and cur.type == "mining-drill" and cur.burner) then return false, n end
    if cur == drill then return n > 1, n end
  end
  return false, RING
end

-- A drill's source: its fuel in a ring, or the backed-up belt it feeds (one entry a tile: its drill with the lowest number).
local function drill_source(drill)
  local to = drill.drop_target
  if not (to and to.valid) then return nil, 1 end
  if to.type == "mining-drill" then
    if not drill.burner then return nil, 1 end
    local ring, cost = in_ring(drill)
    local fuel = ring and not by_type.anyones(drill) and drill.get_fuel_inventory()
    -- (Not for one or two coal: as many to give as it keeps, like the engineer's own loops.)
    if not fuel or fuel.get_item_count() < 2 * M.FLOOR.ring then return nil, cost + 1 end
    return entry_of("ring", drill, fuel), cost + 1
  end
  if to.type ~= "transport-belt" or drill.status ~= defines.entity_status.waiting_for_space_in_destination then return nil, 1 end
  if by_type.anyones(to) then return nil, 2 end
  local cost = 2
  for _, other in ipairs(drill.surface.find_entities_filtered{type = "mining-drill", force = drill.force, position = to.position, radius = M.DRILL_REACH}) do
    cost = cost + 1
    if other.unit_number < drill.unit_number and other.drop_target == to then return nil, cost end
  end
  local tiles = line_tiles(drill, to)
  return entry_of("line", to, nil, nil, drill, tiles), cost + #tiles
end

local function classify(entity)
  local t = entity.type
  if t == "mining-drill" then return drill_source(entity) end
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
  if containers.is_chest(t) then
    local ok, cost, drawn, loose = chest_ok(entity)
    local entry = (ok or loose) and entry_of("chest", entity, entity.get_inventory(defines.inventory.chest)) or nil
    if entry then entry.drawn, entry.loose = drawn, loose end
    return entry, cost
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

-- Every owner's goals on this surface (not cancelled): their blocks' areas, belt lines' fuel chests and what each
-- kind reserves besides (goal_kinds), as plain bounds and points. `chests`: the area's ground, but not its
-- output chest (goals don't share that one as they do a column's). Worked out once a tick per
-- surface (storage.base_supply.res); `fresh`: read now (the final check before anything is taken), and the
-- memo with it.
function M.reservations(surface, fresh)
  local d = storage.base_supply
  local memo = d and d.res
  if not fresh and memo and memo.tick == game.tick and memo.surface == surface.index then return memo.value end
  local areas, spots = {}, {}
  local name = surface.name
  local function area(a, chests)
    if not a then return end
    local l, t, r, b = bounds(a)
    if l then areas[#areas + 1] = {l, t, r, b, chests = chests} end
  end
  local function spot(p)
    if p then spots[#spots + 1] = {p.x or p[1], p.y or p[2]} end
  end
  for goal in ledger.each() do
    if not goal.surface or goal.surface == name then
      local block, reserves = goal.block, goal_kinds.of(goal).reserves
      if block then
        area(block.area)
        spot(block.belt and block.belt.fuel_chest)
      end
      if reserves then reserves(goal, area, spot) end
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
  if entry.kind == "ring" then return e.get_fuel_inventory() end
  if entry.kind == "pad" then return e.get_inventory(defines.inventory.cargo_landing_pad_main) end
end

-- The live count (API reads), kept in the entry's snapshot too.
local function stock(entry, item, quality, id)
  id = id or {name = item, quality = quality or "normal"}
  local n = 0
  if entry.kind == "line" then
    lanes(entry, function(line) n = n + math.floor(line.get_item_count(id) / 2) end)
  elseif entry.kind == "belt" then
    if entry.chest.valid then lanes(entry, function(line) n = n + line.get_item_count(id) end) end
  else
    local inv = inventory_of(entry)
    n = inv and inv.get_item_count(id) or 0
    if entry.kind == "chest" then n = math.max(0, n - containers.promised(entry.entity, item, quality)) end
  end
  if entry.stock then M.set_snapshot(entry.stock, item_key(item, quality), n) end
  return n
end

-- Whether an inserter brings item `name` out of the chest of `entry` to a turret as its ammo, or to a burner as its fuel.
local function feeds(entry, name)
  local drawn, proto = entry.drawn, prototypes.item[name]
  return drawn ~= nil and (drawn.turret and proto.type == "ammo" or drawn.burns and core_proto.burns(proto, drawn.burns)) or false
end

-- What is kept of the takes of `key` (item_key) from a chest something takes from, written at a take only (drew): {out = what the engineers
-- took and hadn't come back, left = what lay there after the last take, entity = the chest}, or nil.
local function taken_of(entry, key)
  local by = (data().taken or {})[entry.unit]
  return by and by[key]
end

-- How much of that is still out with `have` there now: what is there past `left` came back.
local function out_of(h, have) return h and math.max(0, h.out - math.max(0, have - h.left)) or 0 end

-- Whether nothing is out of what `h` was kept for: its chest is gone, or it all came back (or a mod took the item away), or the works have used
-- up what was left there (no more than the stack that always stays): they would have used what was taken by now, and what is brought is new.
local function settled(h, key)
  local name, quality = key_item(key)
  quality = quality or "normal"
  if not (h.entity.valid and prototypes.item[name] and prototypes.quality[quality]) then return true end
  local have = h.entity.get_item_count{name = name, quality = quality}
  return have <= prototypes.item[name].stack_size or out_of(h, have) == 0
end

-- How many of the `have` of `key` stay in a chest something takes from, for what it feeds: half, and a stack at least, of what would lie
-- there had no engineer taken any. THE one answer, for whoever asks: a chest of the force's (keep), an engineer's own, a given one or a
-- goal's (chest_spare).
local function share(entry, key, have)
  local name = key:match("^[^/]+")
  return math.max(prototypes.item[name].stack_size, math.ceil((have + out_of(taken_of(entry, key), have)) / 2))
end
function M.share(chest, item, quality, have)
  return share({unit = chest.unit_number}, (not quality or quality == "normal") and item or (item .. "/" .. quality), have)
end

-- How many of the `have` of `key` in a source stay there: its floor; of a chest something takes from, its share, or all of the ammo and
-- fuel an arm brings from it to a turret or a burner.
local function keep(entry, key, have)
  if not entry.drawn then return M.FLOOR[entry.kind] end
  if feeds(entry, key:match("^[^/]+")) then return have end
  return share(entry, key, have)
end

-- `n` of the `have` of `key` were taken from a source just now.
local function drew(entry, key, have, n)
  if not entry.drawn or n <= 0 then return end
  local d = data()
  d.taken = d.taken or {}
  local by = d.taken[entry.unit] or {}
  d.taken[entry.unit] = by
  by[key] = {out = out_of(by[key], have) + n, left = have - n, entity = entry.entity}
end

-- Changes a snapshot's count.
function M.set_snapshot(st, key, n)
  st[key] = n
end

---------------------------------------------------------------------------
-- Withdrawal

local function describe(entry)
  if entry.kind == "chest" then return entry.loose and "the loose chest" or entry.drawn and "the chest" or "the output chest" end
  if entry.kind == "belt" then return "the end of the belt" end
  if entry.kind == "line" then return "the belt the drills fill" end
  if entry.kind == "pad" then return "the landing pad" end
  return "the " .. entry.entity.name
end

local shared -- (the parts' helpers, below)

-- The source with number `from.unit` at `from` {x, y, unit}, chosen when a trip was planned, as find gives one, or nil when it is gone.
-- (What it is by now is for withdraw to refuse. A belt is a source by the drill that fills it.)
function M.source_at(rec, from)
  local e = rec.entity
  for _, m in ipairs(e.surface.find_entities_filtered{position = {from.x, from.y}, radius = 0.5, force = e.force}) do
    if m.unit_number == from.unit then
      local entry = classify(m)
      if not entry and m.type == "transport-belt" then
        for _, drill in ipairs(e.surface.find_entities_filtered{type = "mining-drill", force = e.force, position = m.position, radius = M.DRILL_REACH}) do
          if drill.drop_target == m then entry = entry or classify(drill) end
        end
      end
      return {entity = m, unit = from.unit, kind = entry and entry.kind or "chest", entry = entry}
    end
  end
end

-- Takes up to `need` of `item` (or its working stock of it) from the source `src` (from find), the engineer beside it. Everything is
-- checked again first (the setting, the same building, force, surface, how it's fed, reservations of it
-- and of a belt tile's chest, stock); returns {taken, left, receipt}, or nil and why when anything changed
-- (the caller looks again).
function M.withdraw(rec, src, item, quality, need)
  quality = quality or "normal"
  if not M.on() then return nil, {code = "production_off"} end
  local ent, e = src.entity, rec.entity
  if not (ent and ent.valid and ent.unit_number == src.unit) then return nil, {code = "source_gone"} end
  if ent.force ~= e.force or ent.surface ~= e.surface then return nil, {code = "source_changed_hands"} end
  local drill = src.entry and src.entry.drill
  if drill and not drill.valid then return nil, {code = "drill_gone"} end
  local entry, why = shared.source(rec, ent, drill, nil, item)
  if entry and entry.kind ~= src.kind or why and (why.code == "take_storage" or why.code == "take_requested") then
    M.forget(ent)
    return nil, {code = "not_output_now", name = ent.name, at = util.pos(ent.position)}
  end
  if not entry then return nil, {code = "may_not_take", name = ent.name, at = util.pos(ent.position), because = why} end
  local have = stock(entry, item, quality)
  -- (The cached entry's snapshot follows what's really there, so later decisions don't count it again.)
  local cached = src.entry and src.entry.stock
  if cached then M.set_snapshot(cached, item_key(item, quality), have) end
  local floor = shared.keep(entry, item_key(item, quality), have)
  if entry.kind == "pad" then floor = M.pad_keep(ent, item) end
  -- (Beside it anyway, it fills up with a raw material: out of the half of what lies there past the floor.)
  local load = quality == "normal" and working_stock.load(rec, item, need, math.floor((have - floor) / 2)) or need
  local want = math.min(load, have - floor)
  local main = e.get_main_inventory()
  local id = {name = item, quality = quality}
  if main then want = math.min(want, main.get_insertable_count(id)) end
  if want <= 0 then
    if have > floor then return nil, {code = "no_room_for", item = item} end
    return nil, entry.drawn and {code = "drawn_down", n = have, item = item} or {code = "only_left", n = have, item = item}
  end
  -- (The source's own stacks, each item's state kept; what doesn't fit stays.)
  local kept = shared.draw(rec, entry, item, quality, want)
  drew(entry, item_key(item, quality), have, kept)
  local left = stock(entry, item, quality)
  if cached then M.set_snapshot(cached, item_key(item, quality), left) end
  local p = util.pos(ent.position)
  return {taken = kept, left = left, item = item, from = describe(entry), at = p, loose = entry.loose,
    receipt = "Took " .. kept .. " " .. item .. " from " .. describe(entry) .. " at (" .. p.x .. "," .. p.y .. "); " .. left .. " remain"}
end


-- The scan (base_supply_scan.lua) and the views and queries (base_supply_view.lua) add their functions to M,
-- given the local helpers they share.
shared = {lanes = lanes, inventory_of = inventory_of, data = data, key_of = key_of, cell_key = cell_key, cell_of = cell_of, classify = classify,
  item_key = item_key, key_item = key_item, entry_reserved = entry_reserved, stock = stock, feeds = feeds, keep = keep, drew = drew, settled = settled}
require("scripts.job.base_supply_scan")(M, shared)
require("scripts.job.base_supply_view")(M, shared)
require("scripts.job.base_supply_pads")(M, shared)
require("scripts.job.base_supply_hand")(M, shared)

return M
