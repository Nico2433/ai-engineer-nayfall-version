-- Supply, tier 2: the chests the owner gave the engineer (memory roles, a pinged spot) and the chests inside the places it was
-- told to remember (memory.place_chests). Lists and ranks only: what may be taken is still decided by jobs_chests.allowed_chests,
-- whose list is the base of this one; a chest only a place brings meets the same rule (the engineer's force, a chest, never a belt
-- line's fuel chest) plus what a chest nobody named needs: no sibling's, none a goal reserves. (One the owner named is theirs to
-- give, another engineer's too.) Neither brings the kit: held for arming, though an order of the owner's may take from it.
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.production.base_supply")
local memory = require("scripts.crew.memory")
local shared = require("scripts.job.jobs_shared")
require("scripts.job.jobs_chests") -- (defines the facade's allowed_chests and chest_group)
local jobs_supply = require("scripts.job.jobs_supply")

local P = {}
local TTL = 30 -- ticks a view is kept (rec.given_view); each chest is read again when it's reached

-- The given chests (entities, by unit number), one bounded query per place, kept for TTL ticks per engineer.
function P.list(rec)
  local e = rec.entity
  local v = rec.given_view
  if v and game.tick - v.tick < TTL and v.surface == e.surface.index then
    -- (Kept across ticks: what was destroyed meanwhile is dropped here, so no reader has to check.)
    for i = #v.list, 1, -1 do if not v.list[i].valid then table.remove(v.list, i) end end
    return v.list
  end
  local jobs = shared.facade
  local list, seen, kit = {}, {}, {}
  -- (The kit chest brings its row: the gear is kept there, never fuel.)
  for _, c in ipairs(memory.chests(rec, "kit")) do
    kit[c.unit_number] = true
    for _, g in ipairs(jobs.chest_group(c)) do kit[g.unit_number] = true end
  end
  for _, c in ipairs(jobs.allowed_chests(rec)) do
    if not kit[c.unit_number] and not seen[c.unit_number] then
      seen[c.unit_number] = true
      list[#list + 1] = c
    end
  end
  local res = base_supply.reservations(e.surface)
  for _, p in ipairs(rec.memory and rec.memory.places or {}) do
    if p.surface == e.surface.name then
      for _, c in ipairs(memory.place_chests(rec, p)) do
        local u = c.unit_number
        if u and not seen[u] and not kit[u] and c.valid and c.surface == e.surface and c.force == e.force
            and not base_supply.reserved(c, res) and not goals.fuel_chest(c) and not jobs_supply.siblings(rec, c) then
          seen[u] = true
          list[#list + 1] = c
        end
      end
    end
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  rec.given_view = {tick = game.tick, surface = e.surface.index, list = list}
  return list
end

-- What `chests` (a caller's list: the given ones, the kit's) hold: a row {name, quality, count, chest} for each name and quality in each,
-- in the chests' order; second, how many of `name` at `quality` (default normal) they hold together. THE one reading of chest contents
-- a plan is made from: what it finds at a quality, it fetches at that quality.
function P.holdings(chests)
  local rows, sums = {}, {}
  for _, c in ipairs(chests) do
    for _, s in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
      local q = type(s.quality) == "string" and s.quality or s.quality and s.quality.name or "normal"
      rows[#rows + 1] = {name = s.name, quality = q, count = s.count, chest = c}
      local key = s.name .. "/" .. q
      sums[key] = (sums[key] or 0) + s.count
    end
  end
  return rows, function(name, quality) return sums[name .. "/" .. (quality or "normal")] or 0 end
end

-- The nearest given chest holding `item` (then the lower unit number), not in `skip` (a set of unit numbers), with how many, or nil.
-- `total`: the sum over all of them.
function P.nearest(rec, item, quality, skip)
  local id = {name = item, quality = quality or "normal"}
  local pos = rec.entity.position
  local best, best_n, best_d, total = nil, 0, nil, 0
  for _, c in ipairs(P.list(rec)) do
    if c.valid and not (skip and skip[c.unit_number]) then
      local n = c.get_item_count(id)
      if n > 0 then
        total = total + n
        local d = util.distance(c.position, pos)
        if not best_d or d < best_d then best, best_n, best_d = c, n, d end
      end
    end
  end
  return best, best_n, total
end

return P
