-- The engineer's corpses hold what it carried. After respawning it goes back for them by itself, the most valuable first, when the way
-- is safe (danger.lua) and no hostile unit is near the corpse or the way, before the build order or anything else; one that isn't safe it
-- leaves for later (and tells the owner once). The list of its own corpses is `crew/deaths.lua`; the owner decides from there
-- (the recover_corpse tool: all of them one by one, or the one at x, y; `force` accepts risky routes, never deadly ones).
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local danger = require("scripts.combat.danger")
local enemies = require("scripts.core.enemies")
local deaths = require("scripts.crew.deaths")
local M = {}

local RECHECK = 60 * 60 -- ticks between checks of a corpse found unsafe (enemies move, turrets go up)
local ENEMY_NEAR = 50   -- tiles: a hostile unit this close to the corpse or to the way there stops the trip (they chase from further than 30)

local function tell(rec, text)
  local player = locate.owner_player(rec)
  if player and player.connected then gui.log(rec.id, rec.name or "Engineer", text, true) end
end

-- on_entity_died: where it died, for danger.lua and to find the corpse in on_post_entity_died.
function M.died(rec, entity, cause)
  danger.record_death(entity.surface, entity.position, cause)
  rec.dying = entity.unit_number
end

-- on_post_entity_died: the corpse the game left, kept in the list when it holds anything worth having (an empty-handed death
-- adds nothing, so the corpse with the real gear is still there to go back for).
function M.post_died(event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.dying and rec.dying == event.unit_number then
      rec.dying = nil
      for _, c in ipairs(event.corpses or {}) do
        if c.valid and c.type == "character-corpse" then deaths.add_corpse(rec, c) end
      end
    end
  end
end

-- Why the way to `c` isn't safe now, or nil: danger's route assessment, or hostile units near the corpse or the way.
local function unsafe(e, c)
  local a = danger.assess_route(e.surface, e.position, c.entity.position, e.force)
  local n = enemies.near_route(e.surface, e.force, e.position, c.entity.position, ENEMY_NEAR)
  -- (Danger's own count calls a few roaming units risky only, and looks 30 tiles; a herd 40 tiles off the corpse is no way in either.)
  if n > 0 then return {level = "deadly", reasons = {n .. " hostile units near the corpse or on the way (within " .. ENEMY_NEAR .. " tiles)"}} end
  if a.level ~= "safe" then return a end
end

-- Every 30 ticks, before the build order picks a job: start the trip back when the engineer is idle and it's safe: the most valuable
-- corpse whose way is clear; the others wait for the next time.
function M.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and not rec.job and not rec.corpse_forgotten and deaths.any(rec) then
      local list = deaths.ranked(deaths.corpses(rec), e.surface, e.position)
      local first = true
      for _, c in ipairs(list) do
        if game.tick >= (c.next_check or 0) then
          local a = unsafe(e, c)
          if not a then
            local ok, err = pcall(jobs.start, rec, "recover", {quiet = true, corpse = c.entity})
            if ok then
              tell(rec, "Going back for my corpse at " .. serpent.line(c.position) .. " (" .. c.items .. " items) to get my things back.")
              break
            end
            c.next_check = game.tick + RECHECK
            log("corpse recovery didn't start: " .. tostring(err))
          else
            c.next_check = game.tick + RECHECK
            if not c.warned then
              c.warned = true
              tell(rec, "My corpse at " .. serpent.line(c.position) .. " has my things, but getting there is " ..
                danger.describe(a) .. ". I'll leave it for now; tell me if I should arm myself and try.")
              -- (Told to the app for the best one only, and not at all in the middle of a fight: deaths.tick tells that once.)
              if first and not deaths.folding(rec) then util.emit(rec.id, "corpse_unsafe", {position = c.position, danger = danger.describe(a)}) end
            end
          end
        end
        first = false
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
    local c = job.corpse and deaths.find(rec, job.corpse)
    if c then c.next_check, c.warned = game.tick + RECHECK, true end
    tell(rec, "Didn't get to my corpse: " .. tostring(result) .. ". Tell me if I should arm myself and try.")
    util.emit(rec.id, "corpse_failed", {reason = result})
  end
end

return M
