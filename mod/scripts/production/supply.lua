-- Supply: where can `item` be had, THE one choice. All that hold some are gathered - 1 own (the engineer's own buildings and the chests it
-- was given to build from or store in: jobs_own_stock), 2 given (the owner's chests, those inside the places it remembers:
-- supply_given, and a machine pinged for this order), 3 the force's production (base_supply, only with its map setting on) within its radius and its landing pads, 4 farther off:
-- its own chests past the first (`own`: an outpost's) and the force's anywhere on the surface (base_supply.far, the same setting) - and
-- supply_choice.lua says to which of them it goes, by what each brings and how far it is. The tiers' order only decides between about
-- equally good ones. Past base_supply.WALK (own, given) or base_supply's radius a place counts only when what it gives is worth the walk
-- (base_supply.worth). No storage of its own: tier 1 and 3 keep theirs (rec.own_view, base_supply's views), tier 2 rec.given_view.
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
local choice = require("scripts.production.supply_choice")
local feeders = require("scripts.core.feeders")
local marks = require("scripts.crew.marks")
local sorted = require("scripts.core.sorted")
local chest_spare = require("scripts.production.chest_spare")
local may_name = require("scripts.job.jobs_chests").may_name
local jobs = require("scripts.job.jobs_shared").facade
local jobs_own_stock = require("scripts.job.jobs_own_stock")

local P = {}
local LOOKS = 24 -- its own machines asked for their arms, in one look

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

-- What was given: the chests, and the machines pinged for this order.
local function given_places(rec)
  local out = {}
  for _, list in ipairs({supply_given.list(rec), jobs.given_machines(rec)}) do
    for _, m in ipairs(list) do out[#out + 1] = m end
  end
  return out
end

-- (Tiers 3 and 4 never count an own or given building: the shared sum leaves them out.)
local function apart(rec, skip)
  for _, c in ipairs(given_places(rec)) do skip[c.unit_number] = true end
  local own = rec.built or {}
  return setmetatable(skip, {__index = function(_, unit) return own[unit] ~= nil end})
end

-- The places for `need` of `item`, in the order it walks them from `opts.at` (default: where it stands), each {tier, entity, unit, inv, avail,
-- x, y, own (a far one of its own), kind and entry (the force's: base_supply's)}; whether they bring it all; whether the base is still being
-- looked through (not a shortage yet); and why the nearest chest holding it was refused, when none may be taken from. When not all of it can be
-- had: the fullest first, none far off. `opts`: exclude (a unit number or a set: never taken from), min_tier, max_tier (default 1 to 4). What is
-- farther than base_supply's radius is looked for only when nothing nearer brings it, and not gone to while the base is still being looked through
-- (`anyway`: that has taken long enough). `own_work`: not an explicit give, so what an order had it put in a chest stays there.
function P.plan(rec, item, quality, need, opts)
  opts = opts or {}
  quality = quality or "normal"
  local id, normal = {name = item, quality = quality}, quality == "normal"
  local min, max = opts.min_tier or 1, opts.max_tier or 4
  local here, skip = rec.entity.position, skipped(opts.exclude)
  local at, on = opts.at or here, base_supply.on()
  local list = {}
  -- (An own or given place; past NEAR only when it is worth the walk.)
  local function add(tier, m, far)
    local n, inv = holding(m, id)
    if n <= 0 or goals.fuel_chest(m) or opts.own_work and put_away.holds(rec, m, item) then return end
    if not base_supply.going(rec, m, item, need, n) then return end
    local p = m.position
    list[#list + 1] = {tier = tier, own = far, entity = m, unit = m.unit_number, inv = inv, avail = n, x = p.x, y = p.y,
      lag = choice.LAG[far and 1 or tier]}
  end
  -- (Its own machine that an arm empties is delivering what it makes: held back unless nothing else brings `need`, or a point of the request
  -- is on it. Asked only of those it would go to, LOOKS at most: with all of so many emptied by arms, so is the rest of the works. Who asks for
  -- its own tiers alone, `max_tier` 1 or 2, doesn't get it at all.)
  local delivering, asked, armed = {}, {}, 0
  local function choose()
    while true do
      local stops, covers, cost = base_supply.choose(list, need, at, item, quality)
      local held = false
      for _, c in ipairs(stops) do
        if c.tier == 1 and not c.own and not asked[c.unit] then
          asked[c.unit] = true
          if feeders.emptied(c.entity) and not marks.names(rec, c.entity) then held, armed, delivering[c.unit] = true, armed + 1, c end
        end
      end
      if held and armed >= LOOKS then
        for _, c in ipairs(list) do
          if c.tier == 1 and not asked[c.unit] and not containers.is_chest(c.entity.type) then asked[c.unit], delivering[c.unit] = true, c end
        end
      end
      if not held then return stops, covers, cost end
      for i = #list, 1, -1 do if delivering[list[i].unit] then table.remove(list, i) end end
    end
  end
  -- Nothing else brings it: with them, then.
  local function all_the_same(stops)
    if max < 3 or not next(delivering) then return stops, false end
    for _, unit in ipairs(sorted.keys(delivering)) do list[#list + 1] = delivering[unit] end
    delivering = {}
    return choose()
  end

  local own_list = jobs_own_stock.own_sources(rec)
  for _, m in ipairs(own_list) do
    if min <= 1 and m.valid and not skip[m.unit_number] and not base_supply.kit(rec, m) then add(1, m) end
  end
  local given = max >= 2 and given_places(rec) or {}
  for _, c in ipairs(own_list) do skip[c.unit_number] = true end
  for _, c in ipairs(given) do
    if min <= 2 and not skip[c.unit_number] then add(2, c) end
  end
  for _, c in ipairs(given) do skip[c.unit_number] = true end
  local far_skip = skipped(skip)
  apart(rec, skip)
  local looking = false
  if min <= 3 and max >= 3 and on then
    local held
    held, looking = base_supply.holders(rec, item, quality, need, skip, at)
    for _, c in ipairs(held) do c.tier, list[#list + 1] = 3, c end
  end
  local stops, covers, cost = choose()
  if covers and (cost <= base_supply.RADIUS or not looking and (max < 4 or not normal)) then return stops, true end
  if looking and not (covers and opts.anyway) then return stops, false, true end
  if max < 4 or not normal then
    if not covers then stops, covers = all_the_same(stops) end
    return stops, covers
  end

  local near, seen, why = #list, {}, nil
  for _, c in ipairs(list) do seen[c.unit] = true end
  local res = base_supply.reservations(rec.entity.surface)
  for _, type in ipairs({"container", "logistic-container"}) do
    for unit, c in pairs(by_type.of(rec, type)) do -- (the choice breaks ties by unit number: the order is no decision)
      if c.valid and not far_skip[unit] and c.get_item_count(id) > 0 and jobs_own_stock.own_ok(rec, c, res) and not base_supply.kit(rec, c) then
        add(4, c, true)
      end
    end
  end
  if on then
    local far
    far, why = base_supply.far(rec, item, need, skip)
    for _, c in ipairs(far) do
      if not seen[c.unit] then c.tier, list[#list + 1] = 4, c end
    end
  end
  if #list > near then
    local farther, all = choose()
    if all then return farther, true end
    for i = #list, 1, -1 do if list[i].tier == 4 then table.remove(list, i) end end
  end
  if not covers then stops, covers = all_the_same(stops) end
  return stops, covers, false, why
end

-- The source to go to first for `need` (default 1) of `item` (P.plan: an entry of its list; the fullest near one when not all of it can be had),
-- or nil and why the nearest chest holding it was refused, or "scanning" while the base is being looked through and nothing near brings it.
function P.find(rec, item, quality, need, opts)
  local stops, _, looking, why = P.plan(rec, item, quality, need or 1, opts)
  if looking then return "scanning" end
  return stops[1], stops[1] == nil and why or nil
end

-- The building it has or was given to go to first for `need` of `item` of `quality` (P.plan), one that keeps none of it for what it feeds, or
-- nil. On base_supply's table: build_ghosts asks it, and the job layer may not require this file.
local SOURCES = 12 -- most buildings looked at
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

-- The force's chest on the surface holding the most of `item` out of what planning counts (not own or given, nor, with the force's
-- production on, one within its radius that it may take from; a kit chest and what may not be named left out): {n, x, y, more, entity}, or
-- nil. And, with the production off, what machines within SUPPLY_RADIUS that are not its own hold ready: {n, name, x, y, entity} of the fullest, or nil.
function P.stocked(rec, item)
  local e, counted = rec.entity, {}
  local look = {}
  for _, list in ipairs({jobs_own_stock.own_sources(rec), given_places(rec)}) do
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
      if n > 0 and not counted[c.unit_number] and not base_supply.kit(rec, c) and may_name(rec, c, res) and
          not (radius and util.distance(c.position, e.position) <= radius and base_supply.may_take(rec, c, nil, look)) then
        holders = holders + 1
        if not best or n > best.n then best = {n = n, x = c.position.x, y = c.position.y, entity = c} end
      end
    end
  end
  if best then best.more = holders > 1 end
  if radius then return best end
  local fullest, most, total = nil, 0, 0
  for _, m in ipairs(e.surface.find_entities_filtered{type = {"furnace", "assembling-machine"}, force = e.force, position = e.position,
      radius = jobs_supply.SUPPLY_RADIUS}) do
    local n = holding(m, {name = item, quality = "normal"})
    if n > 0 and not counted[m.unit_number] and not base_supply.owned(rec, m) and may_name(rec, m, res) then
      total = total + n
      if n > most then fullest, most = m, n end
    end
  end
  return best, fullest and {n = total, name = fullest.name, x = fullest.position.x, y = fullest.position.y, entity = fullest}
end

-- How many a take of `item` from `m` may bring once it is there, its working stock included (kind_take), or nil: half of what a
-- machine has ready, or of what a chest has to spare.
function P.upto(rec, m, item)
  if not working_stock.raw(item) then return nil end
  if containers.is_chest(m.type) then return chest_spare.half(rec, m, item) end
  return math.floor(holding(m, {name = item, quality = "normal"}) / 2)
end

-- Appends to `steps` the takes that bring `left` more of `item`, planned from where the steps before them leave the engineer. Returns what no
-- source has, how many the steps bring, whether the base is still being looked through (not a shortage yet), why the nearest chest holding it
-- was refused, and from how many far chests together it comes (nil: not from several). `opts`: P.plan's.
-- Each is `more`: what it doesn't bring once it is there (the chest is gone, emptied, no longer allowed) is asked for again (kind_steps).
function P.take_steps(rec, item, left, steps, opts)
  opts = opts or {}
  if left <= 0 then return left, 0 end
  local last = steps[#steps]
  local at = last and (last.from or last.x and last) or nil
  local stops, covers, looking, why = P.plan(rec, item, "normal", left, {exclude = opts.exclude, max_tier = opts.max_tier, at = at, anyway = opts.anyway})
  if looking then return left, 0, true end
  if not covers then choice.route(stops, at or rec.entity.position) end
  local fetched, far = 0, 0
  for _, src in ipairs(stops) do
    local n = math.min(src.avail, left)
    if src.tier >= 3 and not src.own then
      -- (The force's: withdrawn by an errand, which reads it all again.)
      steps[#steps + 1] = {action = "collect", item = item, count = n, more = true, from = {x = src.x, y = src.y, unit = src.unit}}
    else
      steps[#steps + 1] = {action = "take", item = item, count = n, more = true, x = src.x, y = src.y, expect_unit = src.unit,
        upto = P.upto(rec, src.entity, item)}
    end
    if src.tier == 4 then far = far + 1 end
    left, fetched = left - n, fetched + n
  end
  return left, fetched, false, why, far > 1 and far or nil
end

return P
