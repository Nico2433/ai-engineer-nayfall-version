-- Supply: where can `item` be had near the engineer, in tiers: 1 own (its own buildings and the chests it was given to build from or
-- store in: jobs_own_stock), 2 given (the owner's chests and the chests inside the places it remembers: supply_given), 3 the force's
-- production (base_supply, only with its map setting on). Within a tier the nearest, then the lower unit number. No storage of its
-- own: tier 1 and 3 keep theirs (rec.own_view, base_supply's views), tier 2 rec.given_view.
-- Who owns what: tier 1's own_ok and tier 2's jobs_chests.allowed_chests decide what may be taken; tier 3's rules are base_supply's.
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.production.base_supply")
local memory = require("scripts.crew.memory")
local supply_given = require("scripts.production.supply_given")
local jobs_machines = require("scripts.job.jobs_machines")
local jobs_supply = require("scripts.job.jobs_supply")
local jobs_own_stock = require("scripts.job.jobs_own_stock")

local P = {}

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
    if m.valid and not skip[m.unit_number] and memory.role_of(rec, m) ~= "kit" then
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

-- The source to take `need` (a hint: the nearest holding any is chosen) of `item` from, or nil, or "scanning" while only tier 3's
-- view is being made. {tier, entity, inv, avail, x, y, unit, kind (tier 3: base_supply's), entry}. `opts`: exclude (a unit number or
-- a set: never taken from), max_tier (default 3). Tier 3 is asked only with base_supply's setting on; its finds are withdrawn by it.
function P.find(rec, item, quality, need, opts)
  opts = opts or {}
  quality = quality or "normal"
  local id = {name = item, quality = quality}
  local skip = skipped(opts.exclude)
  local max = opts.max_tier or 3
  local res = base_supply.reservations(rec.entity.surface)
  local own = jobs_own_stock.own_sources(rec)
  local function pack(tier, m, n, inv)
    return {tier = tier, entity = m, inv = inv, avail = n, x = m.position.x, y = m.position.y, unit = m.unit_number}
  end
  local m, n, inv = nearest(rec, own, id, skip, function(c) return not jobs_supply.siblings(rec, c) end)
  if m then return pack(1, m, n, inv) end
  if max < 2 then return nil end
  for _, c in ipairs(own) do skip[c.unit_number] = true end
  m, n = supply_given.nearest(rec, item, quality, skip)
  if m then return pack(2, m, n, m.get_inventory(defines.inventory.chest)) end
  if max < 3 or not base_supply.on() then return nil end
  -- (Tier 3 never counts an own or given building: the shared sum leaves them out.)
  for _, c in ipairs(supply_given.list(rec)) do skip[c.unit_number] = true end
  for unit in pairs(rec.built or {}) do skip[unit] = true end
  local src, why = base_supply.find(rec, item, quality, need or 1, skip)
  if src then
    src.tier = 3
    return src
  end
  return why
end

-- How many of `item` the tiers hold together (tier 3: past its floors; 0 while its view is being made).
function P.available(rec, item, quality, opts)
  opts = opts or {}
  quality = quality or "normal"
  local id = {name = item, quality = quality}
  local skip = skipped(opts.exclude)
  local n, seen = 0, {}
  for _, m in ipairs(jobs_own_stock.own_sources(rec)) do
    seen[m.unit_number] = true
    if m.valid and not skip[m.unit_number] and memory.role_of(rec, m) ~= "kit" and not goals.fuel_chest(m) then n = n + (holding(m, id)) end
  end
  local _, _, given = supply_given.nearest(rec, item, quality, setmetatable({}, {__index = function(_, u) return skip[u] or seen[u] end}))
  n = n + given
  if base_supply.on() then
    local out = setmetatable({}, {__index = function(_, u) return skip[u] or seen[u] or (rec.built or {})[u] ~= nil end})
    for _, c in ipairs(supply_given.list(rec)) do out[c.unit_number] = true end
    n = n + base_supply.available(rec, item, quality, out)
  end
  return n
end

-- Takes up to `need` of `item` from `src` (find's), the engineer beside it. Tier 3 is base_supply's; tiers 1 and 2 are checked
-- again (the same building, force and surface, still allowed: tier 1 by own_ok, tier 2 by the given list) and the items moved the
-- way a take does. Returns {taken, left, item, from, at, receipt} or nil and why.
function P.withdraw(rec, src, item, quality, need)
  if src.tier == 3 then return base_supply.withdraw(rec, src, item, quality, need) end
  quality = quality or "normal"
  local e, m = rec.entity, src.entity
  if not (m and m.valid and m.unit_number == src.unit) then return nil, "the source is gone" end
  if m.force ~= e.force or m.surface ~= e.surface then return nil, "the source changed hands" end
  if jobs_supply.siblings(rec, m) or goals.fuel_chest(m) or memory.role_of(rec, m) == "kit" then return nil, "the " .. m.name .. " isn't for taking from" end
  local allowed = false
  if src.tier == 1 then
    allowed = jobs_own_stock.own_ok(rec, m, base_supply.reservations(e.surface, true))
  else
    for _, c in ipairs(supply_given.list(rec)) do if c == m then allowed = true; break end end
  end
  if not allowed then return nil, "the " .. m.name .. " isn't one to take from any more" end
  local have = holding(m, {name = item, quality = quality})
  local main = e.get_main_inventory()
  local want = math.min(need, have)
  if main then want = math.min(want, main.get_insertable_count({name = item, quality = quality})) end
  if want <= 0 then
    return nil, have > 0 and ("no room in the inventory for " .. item) or ("no " .. item .. " left there")
  end
  local kept = jobs_machines.take_out(e, m, item, want, quality)
  local left = holding(m, {name = item, quality = quality})
  local p = util.pos(m.position)
  return {taken = kept, left = left, item = item, from = "the " .. m.name, at = p,
    receipt = "Took " .. kept .. " " .. item .. " from the " .. m.name .. " at (" .. p.x .. "," .. p.y .. "); " .. left .. " remain"}
end

return P
