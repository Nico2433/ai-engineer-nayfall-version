-- Job part, job kind recover (the engineer's corpse) and grab_corpse.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local danger = require("scripts.combat.danger")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach

local P = {}

-- Walk to the engineer's corpse and take everything back (mining its own corpse, like a player). `force`:
-- the owner said to try even though it's dangerous. Turns back if the way gets deadly on the way.
-- `quiet`: the mod started it by itself after a respawn; its end is told without waking the AI.
-- The engineer's own corpse, once within reach: everything in it at once (mining a character corpse by script is one tick), then
-- M.corpse_grabbed (the best armor and guns put on). The walk to it, an evade reaction or a hit must not leave it standing beside it.
-- Returns the job's result, or nil when it isn't within reach (or there is none).
function M.grab_corpse(rec)
  local c, e = rec.corpse, rec.entity
  if not (c and c.entity and c.entity.valid and e and e.valid) or c.entity.surface ~= e.surface then return nil end
  if util.distance(e.position, c.entity.position) > e.reach_distance - 0.5 then return nil end
  local before = e.get_main_inventory().get_item_count()
  if not e.mine_entity(c.entity, true) then return nil end
  rec.corpse = nil
  if M.corpse_grabbed then pcall(M.corpse_grabbed, rec) end
  return {recovered = e.get_main_inventory().get_item_count() - before, inventory = util.contents(e.get_main_inventory()), grabbed_at_once = true}
end

local kind_recover = {
  start = function(rec, args)
    local c = rec.corpse
    if not (c and c.entity and c.entity.valid) then rec.corpse = nil; util.fail("There's no corpse of the engineer to recover") end
    if c.entity.surface ~= rec.entity.surface then util.fail("The corpse is on " .. c.entity.surface.name .. ", another surface") end
    if not args.force then
      local a = danger.assess_route(rec.entity.surface, rec.entity.position, c.entity.position)
      -- (Risky is allowed: it is a grab in and out, within reach. Only a deadly way, a current threat, is refused.)
      if a.level == "deadly" then
        util.fail("Not started: the way to the corpse at " .. serpent.line(util.pos(c.entity.position)) .. " is " ..
          danger.describe(a) .. ". Your owner decides: ask them, or, if they said to try anyway, get armed first " ..
          "(turrets, ammo, armor) and call recover_corpse with force true")
      end
    end
    return {target = util.pos(c.entity.position), force = args.force or nil, quiet = args.quiet or nil,
      describe = "recovering the engineer's corpse at " .. serpent.line(util.pos(c.entity.position))}
  end,
  tick = function(rec, job)
    local c = rec.corpse
    if not (c and c.entity and c.entity.valid) then rec.corpse = nil; util.fail("The corpse is gone") end
    local e = rec.entity
    if not job.force and game.tick % 60 == 0 then
      local a = danger.assess(e.surface, e.position)
      if a.level == "deadly" then util.fail("Turned back on the way to the corpse: " .. danger.describe(a)) end
    end
    -- (Within reach is enough: grabbed and away, not walked up to and stood beside while the enemies come.)
    local got = M.grab_corpse(rec)
    if got then return got end
    if not approach(rec, job, job.target, 2) then return nil end
    got = M.grab_corpse(rec)
    if got then return got end
    local before = e.get_main_inventory().get_item_count()
    e.mine_entity(c.entity, true)
    rec.corpse = nil
    return {recovered = e.get_main_inventory().get_item_count() - before, inventory = util.contents(e.get_main_inventory())}
  end,
}

P.kind_recover = kind_recover

return P
