-- The engineer's corpse holds everything it carried. After respawning it goes back for it by itself when the
-- way is safe (danger.lua), before the build order or anything else; when it isn't, it tells the owner once
-- and carries on with other work. The owner decides from there (the recover_corpse tool, `force` to try anyway).
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local danger = require("scripts.combat.danger")
local M = {}

local RECHECK = 60 * 60 -- ticks between checks of a corpse found unsafe (enemies move, turrets go up)

local function tell(rec, text)
  local player = locate.owner_player(rec)
  if player and player.connected then gui.log(rec.id, rec.name or "Engineer", text, true) end
end

-- on_entity_died: where it died, for danger.lua and to find the corpse in on_post_entity_died.
function M.died(rec, entity, cause)
  danger.record_death(entity.surface, entity.position, cause)
  rec.dying = entity.unit_number
end

-- on_post_entity_died: the corpse the game left.
function M.post_died(event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.dying and rec.dying == event.unit_number then
      rec.dying = nil
      for _, c in ipairs(event.corpses or {}) do
        if c.valid and c.type == "character-corpse" then
          -- A newer death's corpse replaces the older one in what it goes back for (the older stays on the map).
          rec.corpse = {entity = c, position = util.pos(c.position), surface = c.surface.name}
        end
      end
    end
  end
end

-- Every 30 ticks, before the build order picks a job: start the trip back when the engineer is idle and it's safe.
function M.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local c, e = rec.corpse, rec.entity
    if c and e and e.valid and not rec.job and game.tick >= (c.next_check or 0) then
      if not (c.entity and c.entity.valid) then
        rec.corpse = nil
      elseif c.entity.surface ~= e.surface then
        c.next_check = game.tick + RECHECK
      else
        local a = danger.assess_route(e.surface, e.position, c.entity.position, e.force)
        if a.level == "safe" then
          local ok, err = pcall(jobs.start, rec, "recover", {quiet = true})
          if ok then tell(rec, "Going back for my corpse at " .. serpent.line(c.position) .. " to get my things back.")
          else c.next_check = game.tick + RECHECK; log("corpse recovery didn't start: " .. tostring(err)) end
        else
          c.next_check = game.tick + RECHECK
          if not c.warned then
            c.warned = true
            tell(rec, "My corpse at " .. serpent.line(c.position) .. " has my things, but getting there is " ..
              danger.describe(a) .. ". I'll leave it for now; tell me if I should arm myself and try.")
            util.emit(rec.id, "corpse_unsafe", {position = c.position, danger = danger.describe(a)})
          end
        end
      end
    end
  end
end

-- A trip started by the mod (quiet) ending: told to the owner and, without waking the AI, to the app.
jobs.on_quiet_finished = function(rec, job, ok, result)
  if ok then
    tell(rec, "Got my things back from my corpse (" .. tostring(result.recovered) .. " items).")
    util.emit(rec.id, "corpse_recovered", {recovered = result.recovered})
  else
    local c = rec.corpse
    if c then c.next_check, c.warned = game.tick + RECHECK, true end
    tell(rec, "Didn't get to my corpse: " .. tostring(result) .. ". Tell me if I should arm myself and try.")
    util.emit(rec.id, "corpse_failed", {reason = result})
  end
end

return M
