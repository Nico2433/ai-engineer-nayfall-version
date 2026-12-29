-- Supply, tier 2: the chests the owner gave the engineer (memory roles, a pinged spot) and the chests inside the places it was
-- told to remember, as jobs_chests.given_chests lists them, kept a moment and ranked, without the kit: that is held for arming, though an
-- order of the owner's may take from it.
local base_supply = require("scripts.job.base_supply")
local shared = require("scripts.job.jobs_shared")
local sorted = require("scripts.core.sorted")
require("scripts.job.jobs_chests") -- (defines the facade's given_chests and chest_group)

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
  local list = {}
  for _, c in ipairs(jobs.given_chests(rec)) do
    if not base_supply.kit(rec, c) then list[#list + 1] = c end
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

-- What a plan that takes normal ones only leaves of a better quality, of the items `is_wanted(name)` says: {{name, quality, count}, ...}
-- by name and quality. Looked at: `chests` (a caller's list) and the base's stock beside them, as far as it has been looked through.
function P.better(rec, chests, is_wanted)
  local found, counted = {}, {}
  for _, c in ipairs(chests) do counted[c.unit_number] = true end
  local function add(name, quality, n)
    if quality == "normal" or n <= 0 or not is_wanted(name) then return end
    found[name] = found[name] or {}
    found[name][quality] = (found[name][quality] or 0) + n
  end
  for _, s in ipairs(base_supply.surplus(rec, math.huge) or {}) do
    if s.quality then add(s.item, s.quality, base_supply.available(rec, s.item, s.quality, counted)) end
  end
  for _, s in ipairs((P.holdings(chests))) do add(s.name, s.quality, s.count) end
  local out = {}
  for _, name in ipairs(sorted.keys(found)) do
    for _, quality in ipairs(sorted.keys(found[name])) do out[#out + 1] = {name = name, quality = quality, count = found[name][quality]} end
  end
  return out
end

return P
