-- Job part, job kind recover (the engineer's own corpses) and grab_corpse.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local job_chain = require("scripts.core.job_chain")
local geometry = require("scripts.core.geometry")
local deaths = require("scripts.crew.deaths")
local jobs_walking = require("scripts.job.jobs_walking")
local how_near = require("scripts.knowledge.calm")
local words = require("scripts.words.init")
local stopped = require("scripts.crew.stopped")
local gui = require("scripts.ui.gui")
local approach = jobs_walking.approach

local P = {}

-- What is put on straight from a corpse, into the worn slot when that is free.
local GEAR = {armor = defines.inventory.character_armor, gun = defines.inventory.character_guns, ammo = defines.inventory.character_ammo}

-- Takes what the engineer has room for of that corpse: armor, guns and ammo first (and puts on the best: a worn armor brings its
-- slots), then the rest. What doesn't fit stays in the corpse, still remembered: nothing is left lying on the ground.
function M.take_corpse(rec, corpse)
  local e = rec.entity
  local from, pack = corpse.get_inventory(defines.inventory.character_corpse), e.get_main_inventory()
  local all, entry = from.get_item_count(), deaths.find(rec, corpse)
  local function move(gear)
    for i = 1, #from do
      local stack = from[i]
      if stack.valid_for_read and (not gear or GEAR[stack.type]) then
        if gear then util.move_stack(stack, e.get_inventory(GEAR[stack.type])) end
        util.move_stack(stack, pack)
      end
    end
  end
  local function arm()
    if not M.corpse_grabbed then return end
    local ok, err = pcall(M.corpse_grabbed, rec)
    if not ok then util.unexpected("arming from the corpse", err) end
  end
  move(true)
  arm()
  move(false)
  arm()
  local left, stays = from.get_item_count(), nil
  if left > 0 then
    local names = {}
    for _, x in ipairs(from.get_contents()) do names[#names + 1] = x.count .. " " .. x.name end
    stays = "Not all of it fits my pack: " .. table.concat(names, ", ", 1, math.min(#names, 6)) .. (#names > 6 and " and more" or "") ..
      " stay in my corpse at " .. geometry.short_text(corpse.position) .. ". It needs room: empty some of my pack and call recover_corpse again."
  elseif corpse.valid then
    e.mine_entity(corpse, true)
  end
  if entry then entry.full = stays and true or nil end
  return {recovered = all - left, left_in_corpse = stays and left or nil, needs_room = stays, inventory = util.contents(pack)}
end

-- Walk to the engineer's corpse and take everything back (mining its own corpse, like a player). Turns back on the way by
-- knowledge/calm (jobs_walking.approach).
-- `quiet` (with `corpse`, the entity): the mod started it by itself after a respawn, for that one corpse; its end is told without waking the AI.
-- An explicit one goes through ALL its own corpses still standing, the most valuable first, one after another (`all`), or takes the one
-- at x, y. Only what it left itself: `deaths.corpses` is the list; another player's or engineer's corpse is never in it.
-- The engineer's own corpse, once within reach (the nearest one): everything in it at once (mining a character corpse by script is one
-- tick), then M.corpse_grabbed (the best armor and guns put on). The walk to it, an evade reaction or a hit must not leave it standing
-- beside it. Returns the job's result, or nil when none is within reach.
function M.grab_corpse(rec)
  local e = rec.entity
  if not (e and e.valid and rec.corpses and #rec.corpses > 0) then return nil end
  local no_room = e.get_main_inventory().count_empty_stacks() == 0
  local best, best_d
  for _, c in ipairs(rec.corpses) do
    if c.entity and c.entity.valid and c.entity.surface == e.surface and not (c.full and no_room) and e.can_reach_entity(c.entity) then
      local d = util.distance(e.position, c.entity.position)
      if not best_d or d < best_d then best, best_d = c, d end
    end
  end
  if not best then return nil end
  local got = M.take_corpse(rec, best.entity)
  got.grabbed_at_once = true
  return got, best
end

-- A grab made under their teeth (events_combat) is the trip's: without this it found the corpse gone and said it had failed.
function M.grab_under_fire(rec)
  local got, which = M.grab_corpse(rec)
  if not got then return end
  job_chain.find(rec, function(job)
    if job.kind == "recover" and job.target and util.distance(job.target, which.position) < 1 then
      job.taken, job.recovered = (job.taken or 0) + 1, (job.recovered or 0) + got.recovered
    end
  end)
end

-- Why an ordered trip to the corpse `c` isn't begun (knowledge/calm.may, a trip), a reason, or nil; with the figures it was judged by and the line
-- the reply says of a risky way. An arming under way is waited for: the way is asked again as it sets out (the job's tick).
local function refused(rec, c, armed)
  local e = rec.entity
  -- (Arming under way: judged again once armed, but what it reads now is said with the reply.)
  if M.arming(rec) and not armed then
    local no, _, warning = refused(rec, c, true)
    local now = no and {code = "as_now", because = no} or warning
    return nil, nil, now and words.say({code = "judge_again", because = now}) or nil
  end
  local trip = how_near.may(e, c.entity.position, "trip", {asked = true, died = c.tried})
  local v, why = trip.v, trip.words
  if trip.go then return nil, v, why end
  if trip.code == "death" then why = {code = "corpse_trip", spot = serpent.line(c.position), because = why} end
  return {code = "trip_blocked", because = why, help = how_near.help(v), left = deaths.seconds_left(c)}, v
end

-- A refusal of `refused`'s ends the order, or the trip, in its words.
local function fail(no) util.fail(words.say({code = "not_started", because = no})) end

-- The next corpse of an explicit trip: ranked, not `skipped`, and not `refused`. Returns the entry, or nil and the reason the first one
-- was refused (nil when none is left at all).
local function next_corpse(rec, job)
  local e = rec.entity
  local why
  for _, c in ipairs(deaths.ranked(deaths.corpses(rec), e.surface, e.position)) do
    local key = c.position.x .. "," .. c.position.y
    if not (job.skipped or {})[key] then
      local no, odds, warning = refused(rec, c)
      if not no then
        job.odds, job.warning = odds, warning or job.warning
        return c
      end
      job.skipped = job.skipped or {}
      job.skipped[key] = true
      why = why or no
    end
  end
  return nil, why
end

local kind_recover = {
  -- A trip started by the mod (quiet) ending: told in the window and, without waking the AI, to the app. One that was ordered
  -- ends as every job does.
  finished = function(rec, job, ok, result)
    if not job.quiet then return end
    if ok and result.needs_room then
      gui.tell(rec, result.needs_room)
      if result.recovered > 0 then util.emit(rec.id, "corpse_recovered", {recovered = result.recovered, note = result.needs_room, told_owner = true})
      else util.emit(rec.id, "corpse_failed", {reason = result.needs_room, told_owner = true}) end
    elseif ok then
      gui.tell(rec, {"ai-engineer-chat.corpse-got", result.recovered})
      util.emit(rec.id, "corpse_recovered", {recovered = result.recovered, told_owner = true})
    else
      local c = job.corpse and deaths.find(rec, job.corpse)
      if c then
        local gun = job.turned and job.turned.gun or job.no and job.no.code == "gun" and job.no.by
        c.next_check, c.warned, c.gun = game.tick + deaths.RECHECK, true, gun and {x = gun.x, y = gun.y} or nil
      end
      gui.tell(rec, {"ai-engineer-chat.corpse-missed", tostring(result)})
      util.emit(rec.id, "corpse_failed", {reason = result, told_owner = true})
    end
    return true
  end,
  start = function(rec, args)
    if not args.quiet then stopped.asked(rec, "corpse") end -- (asked for: what a stop held is let go)
    local e = rec.entity
    local job = {quiet = args.quiet or nil, odds = args.odds} -- (the mod's own is judged before it starts)
    local c
    if args.quiet then
      c = args.corpse and deaths.find(rec, args.corpse)
      if not (c and c.entity.valid) then util.fail("There's no corpse of the engineer to recover") end
      if c.entity.surface ~= e.surface then util.fail("The corpse is on " .. c.entity.surface.name .. ", another surface") end
    elseif args.x ~= nil or args.y ~= nil then
      if type(args.x) ~= "number" or type(args.y) ~= "number" then util.fail("x and y must both be numbers") end
      deaths.corpses(rec)
      c = deaths.at(rec, {x = args.x, y = args.y}, 6, e.surface)
      if not c then util.fail("None of the engineer's own corpses is at " .. serpent.line({x = args.x, y = args.y}) .. " (the corpses of other players are never taken)") end
      if c.entity.surface ~= e.surface then util.fail("The corpse is on " .. c.entity.surface.name .. ", another surface") end
      local no, odds, warning = refused(rec, c)
      if no then fail(no) end
      job.odds, job.warning = odds, warning
    else
      local all = deaths.corpses(rec)
      if #all == 0 then util.fail("There's no corpse of the engineer to recover") end
      if #deaths.ranked(all, e.surface, e.position) == 0 then util.fail("The corpses are on another surface") end
      local why
      c, why = next_corpse(rec, job)
      if not c then fail(why) end
      job.all, job.taken, job.recovered = true, 0, 0
    end
    job.corpse, job.target = c.entity, util.pos(c.entity.position)
    -- (Judged on the way too, by calm.turns, and where it goes back to with no turret near.)
    job.set_out = util.pos(e.position)
    local more = job.all and (#deaths.corpses(rec) - 1) or 0
    job.describe = "recovering the engineer's corpse at " .. serpent.line(job.target) .. (c.items and (" (" .. c.items .. " items)") or "") ..
      (more > 0 and (", then " .. more .. " more of its own") or "")
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (A trip of its own saved by an older version kept that place under another name.)
    job.set_out, job.from = job.set_out or job.from, nil
    -- (One that waited for the arming wasn't judged when asked: it is now, as it sets out.)
    local waited = not job.quiet and not job.odds and job.corpse and job.corpse.valid and deaths.find(rec, job.corpse)
    if waited then
      local no, odds, warning = refused(rec, waited)
      if no then fail(no) end
      job.odds, job.warning = odds, warning or job.warning
    end
    local there = job.corpse and job.corpse.valid and job.corpse.surface
    -- (Turned back, it is on its way back whatever becomes of the corpse: approach ends the job there. It still takes what it passes.)
    if there ~= e.surface and not job.turned then
      -- Taken by the one grab, gone, or left behind on another surface: an explicit trip goes on to the next one here, or ends
      -- with what it got.
      local c = job.all and next_corpse(rec, job)
      if not c then
        if (job.taken or 0) > 0 then
          return {recovered = job.recovered, corpses = job.taken, left = #deaths.corpses(rec), needs_room = job.stays and table.concat(job.stays, " ")}
        end
        util.fail(there and ("The corpse is on " .. there.name .. ", another surface") or "The corpse is gone")
      end
      job.corpse, job.target, job.walk = c.entity, util.pos(c.entity.position), nil
    end
    -- (Within reach is enough: grabbed and away, not walked up to and stood beside while the enemies come.)
    local got, which = M.grab_corpse(rec)
    if not got then
      if not approach(rec, job, job.target, 2) then return nil end
      got, which = M.grab_corpse(rec)
    end
    if not got then
      which = deaths.find(rec, job.corpse)
      got = M.take_corpse(rec, job.corpse)
    end
    job.taken, job.recovered = (job.taken or 0) + 1, (job.recovered or 0) + got.recovered
    if got.needs_room then
      job.stays = job.stays or {}
      job.stays[#job.stays + 1] = got.needs_room
      -- (Left with things in it: an explicit trip goes on to the others, not back to this one.)
      if which then
        job.skipped = job.skipped or {}
        job.skipped[which.position.x .. "," .. which.position.y] = true
      end
    end
    if job.all then
      job.corpse = nil -- (the next tick goes on to the next corpse, or ends)
      return nil
    end
    -- (The grab takes the nearest own corpse in reach: when that wasn't the one asked for, the job goes on until it is taken.)
    if job.corpse.valid and not (which and which.entity == job.corpse) then return nil end
    got.recovered, got.needs_room = job.recovered, job.stays and table.concat(job.stays, " ")
    return got
  end,
}

P.kind_recover = kind_recover

return P
