-- A turret put down in a fight, and taken up again: a small procedure its askers use, not an engine (it asks the building, and the upkeep for the
-- rounds). Where to look for a spot, how many, with what, and whose the turret is afterwards are the asker's.
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local build_site = require("scripts.job.build_site")
local defense = require("scripts.combat.defense_shared")

local M = {}

-- Where a turret asked for at `p` goes: `p` or a place beside it (util.off_bodies) that can be built on, doesn't burn, covers no
-- body and is `fine` for the asker (optional). nil: none. `facing`: as util.off_bodies'.
function M.fits(e, name, p, facing, fine)
  local H = defense.h
  local function good(q) return (not fine or fine(q)) and H.burning(H.hazards_at(e.surface, q, 6), q, 2) == 0 end
  if good(p) and util.can_build(e.surface, e.force, name, p, 0) then return util.off_bodies(e.surface, e.force, name, p, facing, good) end
end

-- Puts `o.item` down as `o.name` at `o.at` facing `o.direction`, at once, and loads `o.ammo` (nil: none) into it, `o.each` of them
-- (a number, or a function of the turret as the game made it); `o.told`: the job the upkeep keeps it full for, or nil. The turret, or nil; "taken" after nil: the game had room for it and it isn't
-- there, so another mod took it.
function M.put(rec, o)
  local e = rec.entity
  local turret = build_site.place(rec, {name = o.name, position = o.at, force = e.force, direction = o.direction}, {item = o.item})
  if not turret then return nil, util.can_build(e.surface, e.force, o.name, o.at, 0) and "taken" or nil end
  if o.ammo and arms.ammo_inventory(turret) then
    defense.load_turret(rec, o.told, turret, o.ammo, type(o.each) == "function" and o.each(turret) or o.each)
  end
  return turret
end

-- The turrets of `list` back into the pack, in its order; `near`: only those in the hands' reach. Returns where each one taken
-- stood, and the entries left (one out of reach, one that can't be mined, one that is gone), for the asker to deal with.
function M.take_up(rec, list, near)
  local e = rec.entity
  local took, kept = {}, {}
  for _, t in ipairs(list) do
    local at = t.valid and t.position
    if at and (not near or e.can_reach_entity(t)) and e.mine_entity(t) then took[#took + 1] = at
    else kept[#kept + 1] = t end
  end
  return took, kept
end

return M
