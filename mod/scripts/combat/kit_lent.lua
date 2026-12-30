-- Gear borrowed for a job and owed back (a siege's support turrets and their rounds): who lends, what of it is still on the body,
-- and where it goes. `rec.defense.lent`, by item: {count, had (on the engineer before), chest (it came from)}; written here alone.
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local stopped = require("scripts.crew.stopped")

local M = require("scripts.combat.kit_shared")

-- Notes, before it is fetched, that `count` of `item` out of `chest` are to go back.
function M.lend(rec, item, count, chest)
  rec.defense = rec.defense or {}
  rec.defense.lent = rec.defense.lent or {}
  local l = rec.defense.lent[item] or {count = 0, had = rec.entity.get_item_count(item)}
  l.count, l.chest = l.count + count, chest
  rec.defense.lent[item] = l
end

-- The job over, what it was lent goes back (kit.tick asks, the kit on or off): once it is at nothing, nothing coming at it and
-- no Stop holding (enemies merely about don't keep it: a clear that failed leaves it standing by them), by the stow every put-back takes, to the chest it came from, else where gear goes. Only what of it is still on the
-- engineer: the rest (spent, left standing, lost with the body) is forgotten.
function M.return_lent(rec, e, d)
  if stopped.holds(rec, "kit") or jobs.may_break(rec, "loan") ~= "free" or M.chased(rec) then return false end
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
