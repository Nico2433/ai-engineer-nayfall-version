-- Gear borrowed for a job and owed back (a siege's support turrets and their rounds): who lends, what of it is still on the body,
-- and where it goes. `rec.defense.lent`, by item: {count, had (on the engineer before), chest (it came from)}; written here alone.
local sorted = require("scripts.core.sorted")

local M = require("scripts.combat.kit_shared")

-- Notes, before it is fetched, that `count` of `item` out of `chest` are to go back.
function M.lend(rec, item, count, chest)
  rec.defense = rec.defense or {}
  rec.defense.lent = rec.defense.lent or {}
  local l = rec.defense.lent[item] or {count = 0, had = rec.entity.get_item_count(item)}
  l.count, l.chest = l.count + count, chest
  rec.defense.lent[item] = l
end

-- What was lent goes back before other gear (kit_stock's idle give-back asks), by the same stow: to the chest it came from, else
-- where gear goes.
-- Only what of it is still on the engineer: the rest (spent, left standing, lost with the body) is forgotten.
function M.give_back_lent(rec, e, d)
  local items, origin = {}, {}
  for _, item in ipairs(sorted.keys(d.lent)) do
    local l = d.lent[item]
    local n = math.min(l.count, e.get_item_count(item) - l.had)
    if n > 0 then
      items[#items + 1] = {item = item, count = n}
      if l.chest and l.chest.valid then origin[#origin + 1] = l.chest end
    end
  end
  d.lent = nil
  if not items[1] then return false end
  return M.stow(rec, {items = items, kit = true, first = origin}).items ~= nil
end
