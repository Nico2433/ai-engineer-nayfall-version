-- What an order had it put into a chest (`rec.put_away`, by unit number): its own work leaves it there, only an explicit give or take
-- takes it. Never of a chest something fills by itself: what a drill or an arm brings isn't put away, and the chest would stay shut.
local drills = require("scripts.core.drills")
local feeders = require("scripts.core.feeders")

local M = {}

-- Whether a loader or an arm takes from or puts into `chest`: nothing is put there on its own judgement, whatever role it has (what
-- it left would go out on the belt). An `insert` ordered at a spot stays as told.
function M.worked(chest)
  local arms, loaders = feeders.giving(chest, chest.force)
  if arms[1] or loaders[1] then return true end
  arms, loaders = feeders.taking(chest, chest.force)
  return arms[1] ~= nil or loaders[1] ~= nil
end

function M.filled_by_itself(chest)
  if drills.feeders(chest)[1] then return true end
  local arms, loaders = feeders.giving(chest, chest.force)
  return arms[1] ~= nil or loaders[1] ~= nil
end

function M.mark(rec, chest, item)
  if M.filled_by_itself(chest) then return end
  rec.put_away = rec.put_away or {}
  local at = rec.put_away[chest.unit_number] or {chest = chest, items = {}}
  rec.put_away[chest.unit_number] = at
  at.items[item] = true
end

-- Whether the `item` in `chest` is to be left there.
function M.holds(rec, chest, item)
  local at = rec.put_away and rec.put_away[chest.unit_number]
  return at ~= nil and at.items[item] == true and not M.filled_by_itself(chest)
end

-- The chest of unit `unit` was taken down and `chest` put back for it: what is left alone there stays so in the new one.
function M.moved(rec, unit, chest)
  local at = rec.put_away and rec.put_away[unit]
  if not at then return end
  rec.put_away[unit] = nil
  at.chest = chest
  rec.put_away[chest.unit_number] = at
end

-- The chests, by unit number, whose `item` is to be left there: what a search for a source passes by.
function M.units(rec, item)
  local out = {}
  for unit, at in pairs(rec.put_away or {}) do -- (into a set: the order is no decision)
    if at.chest.valid and M.holds(rec, at.chest, item) then out[unit] = true end
  end
  return out
end

-- Forgets an item once its chest holds none of it, or is gone.
function M.prune(rec)
  for unit, at in pairs(rec.put_away or {}) do -- (only removals: the order is no decision)
    for name in pairs(at.items) do
      if not (at.chest.valid and at.chest.get_item_count(name) > 0) then at.items[name] = nil end
    end
    if not next(at.items) then rec.put_away[unit] = nil end
  end
end

-- The chest on its surface holding `item` that is left alone, the lowest unit number's, and how many it has; or nil.
function M.kept_back(rec, item)
  local best
  for unit, at in pairs(rec.put_away or {}) do -- (the lowest unit number: the order is no decision)
    local here = at.chest.valid and at.chest.surface == rec.entity.surface
    if here and at.chest.get_item_count(item) > 0 and M.holds(rec, at.chest, item) and (not best or unit < best) then best = unit end
  end
  if not best then return nil end
  local chest = rec.put_away[best].chest
  return chest, chest.get_item_count(item)
end

return M
