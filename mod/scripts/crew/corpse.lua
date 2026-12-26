-- The engineer's corpses hold what it carried. After respawning it goes back for them by itself, the most valuable first, when the way
-- is safe (danger.lua) and no hostile unit is near the corpse or the way, before the build order or anything else; one that isn't safe it
-- leaves for later (and tells the owner once). The list of its own corpses is `crew/deaths.lua`; the owner decides from there
-- (the recover_corpse tool: all of them one by one, or the one at x, y; `force` accepts risky routes, never deadly ones).
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local danger = require("scripts.knowledge.danger")
local enemies = require("scripts.core.enemies")
local deaths = require("scripts.crew.deaths")
local lightning = require("scripts.core.lightning")
local M = {}

local RECHECK = 60 * 60 -- ticks between checks of a corpse found unsafe (enemies move, turrets go up)
local DAWN_RECHECK = 10 * 60 -- ticks between looks while a trip waits for the lightning to stop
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
-- adds nothing, so the corpse with the real gear is still there to go back for), and the death told with what became of it.
function M.post_died(event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.dying and rec.dying == event.unit_number then
      rec.dying = nil
      local entry
      for _, c in ipairs(event.corpses or {}) do
        if c.valid and c.type == "character-corpse" then entry = deaths.add_corpse(rec, c) or entry end
      end
      local told, fate = rec.dying_told, deaths.fate(game.surfaces[event.surface_index].name, entry) -- (no key of the save)
      if told then
        rec.dying_told = nil
        util.emit(rec.id, "engineer_died", {position = told.position, surface = told.surface, cause = told.cause,
          note = deaths.note(fate, rec.corpse_held)})
        if rec.corpse_held and fate.kind == "ground" then tell(rec, {"ai-engineer-chat.corpse-held"}) end
      else
        deaths.fold_fate(rec, fate)
      end
    end
  end
end

-- Why the way to its things at `position` (a corpse, a chest) isn't safe now, or nil: hostile units near them or the way first (short segments of the route), and only
-- when there are none danger's own assessment of the route.
function M.unsafe(e, position)
  local n = enemies.near_route(e.surface, e.force, e.position, position, ENEMY_NEAR)
  -- (Danger's own count calls a few roaming units risky only, and looks 30 tiles; a herd 40 tiles off the corpse is no way in either.)
  if n > 0 then return {level = "deadly", reasons = {n .. " hostile units near the corpse or on the way (within " .. ENEMY_NEAR .. " tiles)"}} end
  local a = danger.assess_route(e.surface, e.position, position, e.force)
  if a.level ~= "safe" then return a end
end

-- Whether a corpse is due a trip's look (one it had to leave things in waits until the pack has room again). jobs_break asks too: what
-- comes after the corpse in its order waits for that look, which takes the engineer or puts the corpse off.
function jobs.corpse_due(rec)
  if rec.corpse then return true end -- (an older save's single record: `deaths.corpses` takes it in)
  local no_room
  for _, c in ipairs(rec.corpses or {}) do
    if c.entity and c.entity.valid and game.tick >= (c.next_check or 0) then
      if not c.full then return true end
      if no_room == nil then no_room = rec.entity.get_main_inventory().count_empty_stacks() == 0 end
      if not no_room then return true end
    end
  end
  return false
end

-- Every 30 ticks, before the build order picks a job: start the trip back when the engineer is idle and it's safe: the most valuable
-- corpse that is due, one a pass (one route assessment at most); the others wait for the next time.
function M.tick()
  util.each_engineer("the corpse look", function(rec)
    local e = rec.entity
    if e and e.valid and jobs.may_break(rec, "corpse") and jobs.corpse_due(rec) then
      local list = deaths.ranked(deaths.corpses(rec), e.surface, e.position)
      local no_room = e.get_main_inventory().count_empty_stacks() == 0
      for i, c in ipairs(list) do
        -- (One it had to leave things in waits until the pack has room again.)
        if game.tick >= (c.next_check or 0) and not (c.full and no_room) then
          -- (Not through a night of lightning with no rod: that is how it came to lie there.)
          if lightning.waits_for_dawn(e, c.entity.position) then
            c.next_check = game.tick + DAWN_RECHECK
            if not c.waits then
              c.waits = true
              tell(rec, "My corpse at " .. geometry.short_text(c.position) .. " has my things. Lightning is striking and I have no rod: I'll go after dawn.")
            end
            break
          end
          local a = M.unsafe(e, c.entity.position)
          if not a then
            local ok, err = pcall(jobs.start, rec, "recover", {quiet = true, corpse = c.entity})
            if not ok then util.unexpected("job recover", err) end
            if ok then
              tell(rec, "Going back for my corpse at " .. geometry.short_text(c.position) .. " (" .. c.items .. " items) to get my things back.")
            else
              c.next_check = game.tick + RECHECK
              log("corpse recovery didn't start: " .. tostring(err))
            end
          else
            c.next_check = game.tick + RECHECK
            if not c.warned then
              c.warned = true
              tell(rec, "My corpse at " .. geometry.short_text(c.position) .. " has my things, but getting there is " ..
                danger.describe(a) .. ". I'll leave it for now; tell me if I should arm myself and try.")
              -- (Told to the app for the best one only, and not at all in the middle of a fight: deaths.tick tells that once.)
              if i == 1 and not deaths.folding(rec) then util.emit(rec.id, "corpse_unsafe", {position = c.position, danger = danger.describe(a)}) end
            end
          end
          break
        end
      end
    end
  end)
end

-- A trip started by the mod (quiet) ending: told to the owner and, without waking the AI, to the app.
jobs.on_quiet_finished = function(rec, job, ok, result)
  if ok and result.needs_room then
    tell(rec, result.needs_room)
    if result.recovered > 0 then util.emit(rec.id, "corpse_recovered", {recovered = result.recovered, note = result.needs_room})
    else util.emit(rec.id, "corpse_failed", {reason = result.needs_room}) end
  elseif ok then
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
