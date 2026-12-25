-- Supply: where can `item` be had near the engineer, in tiers: 1 own (its own buildings and the chests it was given to build from or
-- store in: jobs_own_stock), 2 given (the owner's chests and the chests inside the places it remembers: supply_given), 3 the force's
-- production (base_supply, only with its map setting on) within its radius, 4 farther off, the nearest of its own chests past that
-- (`own`: an outpost's) and the force's anywhere on the surface (base_supply.far, the same setting) that alone holds what's
-- needed and is worth the walk (base_supply.worth). Within a tier the nearest, then the lower unit number. No storage of its
-- own: tier 1 and 3 keep theirs (rec.own_view, base_supply's views), tier 2 rec.given_view.
-- Who owns what: tier 1's own_ok and tier 2's jobs_chests.allowed_chests decide what may be taken; tier 3's rules are base_supply's.
local util = require("scripts.core.util")
local put_away = require("scripts.core.put_away")
local shared = require("scripts.job.jobs_shared")
local containers = require("scripts.core.containers")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.production.base_supply")
local supply_given = require("scripts.production.supply_given")
local by_type = require("scripts.core.built")
local jobs_supply = require("scripts.job.jobs_supply")
local working_stock = require("scripts.job.working_stock")
local chest_spare = require("scripts.production.chest_spare")
local may_name = require("scripts.job.jobs_chests").may_name
local jobs_own_stock = require("scripts.job.jobs_own_stock")

local P = {}

local SOURCES = 12 -- most sources one item is taken from

-- (What `m` holds of the item, and the inventory it comes out of: a machine's output, a chest's contents.)
local function holding(m, id)
  local inv = m.get_output_inventory() or m.get_inventory(defines.inventory.chest)
  return inv and inv.get_item_count(id) or 0, inv
end

-- A set of unit numbers from `exclude` (a unit number or a set of them), a copy: the tiers add their own to it.
local function skipped(exclude)
  local out = {}
  if type(exclude) == "table" then
    for u in pairs(exclude) do out[u] = true end -- (a set: the copy's order is no decision)
  elseif exclude then
    out[exclude] = true
  end
  return out
end

-- The nearest of `list` (entities) holding the item that `ok` accepts: {entity, inv, n}, and the units seen holding it.
local function nearest(rec, list, id, skip, ok)
  local pos = rec.entity.position
  local best, best_n, best_inv, best_d, best_u
  for _, m in ipairs(list) do
    if m.valid and not skip[m.unit_number] and not base_supply.kit(rec, m) then
      local n, inv = holding(m, id)
      if n > 0 and not goals.fuel_chest(m) and ok(m) then
        local d = util.distance(m.position, pos)
        if not best_d or d < best_d or (d == best_d and m.unit_number < best_u) then
          best, best_n, best_inv, best_d, best_u = m, n, inv, d, m.unit_number
        end
      end
    end
  end
  return best, best_n, best_inv
end

-- (Tiers 3 and 4 never count an own or given building: the shared sum leaves them out.)
local function apart(rec, skip)
  for _, c in ipairs(supply_given.list(rec)) do skip[c.unit_number] = true end
  local own = rec.built or {}
  return setmetatable(skip, {__index = function(_, unit) return own[unit] ~= nil end})
end

-- The source to take `need` (a hint: the nearest holding any is chosen) of `item` from, or nil, or "scanning" while only tier 3's
-- view is being made. {tier, entity, inv, avail, x, y, unit, kind (tier 3: base_supply's), entry}. `opts`: exclude (a unit number or
-- a set: never taken from), max_tier (default 4), own_work (not an explicit give: what was put away stays). Tier 3 is asked only with base_supply's setting on; its finds are withdrawn by it.
function P.find(rec, item, quality, need, opts)
  opts = opts or {}
  quality = quality or "normal"
  local id = {name = item, quality = quality}
  local skip = skipped(opts.exclude)
  local max, min = opts.max_tier or 4, opts.min_tier or 1
  local function pack(tier, m, n, inv)
    return {tier = tier, entity = m, inv = inv, avail = n, x = m.position.x, y = m.position.y, unit = m.unit_number}
  end
  local own_list = jobs_own_stock.own_sources(rec)
  if min <= 1 then
    local m, n, inv = nearest(rec, own_list, id, skip, function(c) return not jobs_supply.siblings(rec, c) end)
    if m then return pack(1, m, n, inv) end
  end
  if max < 2 then return nil end
  for _, c in ipairs(own_list) do skip[c.unit_number] = true end
  if min <= 2 then
    local m, n = supply_given.nearest(rec, item, quality, skip)
    if m then return pack(2, m, n, m.get_inventory(defines.inventory.chest)) end
  end
  if max < 3 then return nil end
  if not base_supply.on() then return max >= 4 and quality == "normal" and P.own_far(rec, item, need or 1, skip, opts.own_work) or nil end
  local passed = skipped(skip)
  apart(rec, skip)
  local src, why
  if min <= 3 then src, why = base_supply.find(rec, item, quality, need or 1, skip) end
  if src then
    src.tier = 3
    return src
  end
  if why or max < 4 or quality ~= "normal" then return why end
  -- (Why the nearest chest holding it was refused, when none may be taken from, comes second.)
  local far, refused = base_supply.far(rec, item, need or 1, skip)
  if far then far.tier, far.x, far.y = 4, far.entity.position.x, far.entity.position.y end
  local own, own_d = P.own_far(rec, item, need or 1, passed, opts.own_work)
  if own and not (far and util.distance(far, rec.entity.position) <= own_d) then return own end
  return far, refused
end

-- The nearest building it has or was given that holds `item` of `quality` and keeps none of it for what it feeds, or nil. On
-- base_supply's table: build_ghosts asks it, and the job layer may not require this file.
function base_supply.source_near(rec, item, quality, need)
  local used, spare = {}, chest_spare.counter(rec)
  for _ = 1, SOURCES do
    local src = P.find(rec, item, quality, need, {max_tier = 2, exclude = used})
    if type(src) ~= "table" then return nil end
    used[src.unit] = true
    local m = src.entity
    -- (What is asked for is the part itself to a chest given to build from, as to get_items: not kept for a belt.)
    local given = shared.facade.given(rec, m)
    if not base_supply.barred(rec, m) and base_supply.may_take(rec, m) and spare(m, item, true, given, quality) > 0 then return m end
  end
end

-- The nearest of the engineer's own chests past where tier 1 looks that alone holds `need` and is worth the walk, as `find`
-- gives it, and how far it is; or nil. With the force's production on or off: it is its own.
function P.own_far(rec, item, need, skip, own_work)
  local e = rec.entity
  local res, full = base_supply.reservations(e.surface), nil
  local best, best_d
  for unit, c in pairs(by_type.of(rec, "container")) do -- (the nearest, then the lower unit number: the order is no decision)
    local n = c.valid and not skip[unit] and c.get_item_count(item) or 0
    if n >= need and jobs_own_stock.own_ok(rec, c, res) and not base_supply.kit(rec, c) and not (own_work and put_away.holds(rec, c, item)) then
      full = full or working_stock.load(rec, item, need, math.huge)
      local d = util.distance(c.position, e.position)
      local avail = d > jobs_supply.SUPPLY_RADIUS and base_supply.worth(item, need, full, n, d)
      if avail and (not best_d or d < best_d or d == best_d and unit < best.unit) then
        best_d = d
        best = {tier = 4, own = true, entity = c, inv = c.get_inventory(defines.inventory.chest), avail = avail, unit = unit,
          x = c.position.x, y = c.position.y}
      end
    end
  end
  return best, best_d
end

-- The force's chest on the surface holding the most of `item` out of what planning counts (not own or given, and with the
-- force's production on not within its radius; a kit chest and what may not be named left out): {n, x, y, more, own}, or nil. And, with
-- the production off, what machines within SUPPLY_RADIUS that are not its own hold ready: {n, name, x, y} of the fullest, or nil.
function P.stocked(rec, item)
  local e, counted = rec.entity, {}
  for _, list in ipairs({jobs_own_stock.own_sources(rec), supply_given.list(rec)}) do
    for _, c in ipairs(list) do
      if c.valid then counted[c.unit_number] = true end
    end
  end
  local radius = base_supply.on() and base_supply.RADIUS
  local best, holders = nil, 0
  local res = base_supply.reservations(e.surface)
  for _, type in ipairs({"container", "logistic-container"}) do
    for _, c in ipairs(base_supply.standing(e.surface, e.force, type)) do
      local n = c.get_item_count(item)
      if n > 0 and not counted[c.unit_number] and not (radius and util.distance(c.position, e.position) <= radius) and
          not base_supply.kit(rec, c) and may_name(rec, c, res) then
        holders = holders + 1
        if not best or n > best.n then best = {n = n, x = c.position.x, y = c.position.y, own = base_supply.owned(rec, c)} end
      end
    end
  end
  if best then best.more = holders > 1 end
  if radius then return best end
  local fullest, most, total = nil, 0, 0
  for _, m in ipairs(e.surface.find_entities_filtered{type = {"furnace", "assembling-machine"}, force = e.force, position = e.position,
      radius = jobs_supply.SUPPLY_RADIUS}) do
    local n = holding(m, {name = item, quality = "normal"})
    if n > 0 and not base_supply.owned(rec, m) and may_name(rec, m, res) then
      total = total + n
      if n > most then fullest, most = m, n end
    end
  end
  return best, fullest and {n = total, name = fullest.name, x = fullest.position.x, y = fullest.position.y}
end

-- How many a take of `item` from `m` may bring once it is there, its working stock included (kind_take), or nil: half of what a
-- machine has ready, or of what a chest has to spare.
function P.upto(rec, m, item)
  if not working_stock.raw(item) then return nil end
  if containers.is_chest(m.type) then return chest_spare.half(rec, m, item) end
  return math.floor(holding(m, {name = item, quality = "normal"}) / 2)
end

-- Appends to `steps` the takes that bring `left` more of `item`. Returns what no source has, how many the steps bring,
-- whether the base is still being looked through (not a shortage yet), why the nearest chest holding it was refused, and from
-- how many far chests together the rest comes (nil: none).
function P.take_steps(rec, item, left, steps)
  local used, fetched = {}, 0
  for _ = 1, SOURCES do
    if left <= 0 then break end
    local src, why = P.find(rec, item, "normal", left, {exclude = used})
    if type(src) ~= "table" then
      local several = src ~= "scanning" and base_supply.on() and base_supply.far_several(rec, item, left,
        apart(rec, skipped(used)))
      if not several then return left, fetched, src == "scanning", why end
      for _, c in ipairs(several) do
        local p = c.entity.position
        steps[#steps + 1] = {action = "collect", item = item, count = c.avail, from = {x = p.x, y = p.y, unit = c.unit}}
      end
      return 0, fetched + left, false, nil, #several
    end
    used[src.unit] = true
    local n = math.min(src.avail or left, left)
    if src.tier >= 3 and not src.own then
      -- (The force's production is an errand of its own, which keeps looking until it has the count; a far chest it
      -- is told about.)
      steps[#steps + 1] = {action = "collect", item = item, count = left, from = src.tier == 4 and {x = src.x, y = src.y, unit = src.unit} or nil}
      n = left
    else
      steps[#steps + 1] = {action = "take", item = item, count = n, x = src.x, y = src.y, expect_unit = src.unit,
        upto = P.upto(rec, src.entity, item)}
    end
    left, fetched = left - n, fetched + n
  end
  return left, fetched
end

return P
