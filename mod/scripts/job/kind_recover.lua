-- Job part, job kind recover (the engineer's own corpses) and grab_corpse.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local job_chain = require("scripts.core.job_chain")
local geometry = require("scripts.core.geometry")
local danger = require("scripts.knowledge.danger")
local enemies = require("scripts.core.enemies")
local deaths = require("scripts.crew.deaths")
local jobs_walking = require("scripts.job.jobs_walking")
local how_near = require("scripts.knowledge.calm")
local stopped = require("scripts.crew.stopped")
local approach = jobs_walking.approach

-- The trip is over but for the way back (jobs_walking.turn_back). One with nowhere to go back to (begun before a load of an older
-- version, with no turret near) ends on the spot.
local function back(rec, job, why)
  local spot = how_near.refuge(rec.entity, job.set_out or job.from)
  if not spot then util.fail(why) end
  jobs_walking.turn_back(job, spot, why)
end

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

-- Walk to the engineer's corpse and take everything back (mining its own corpse, like a player). `force`:
-- the owner said to try even though it's dangerous. Turns back if the way gets deadly on the way.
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

-- How near a hostile unit may be before a trip the mod started by itself turns back.

-- Why an ordered trip to the corpse `c` isn't begun, or nil; with the figures it was judged by. Sure death is refused to anybody, and
-- what a forced trip died of isn't gone for again until something changed. An arming under way is waited for: the way is asked
-- again as it sets out (calm.turns).
local function refused(rec, c, force, armed)
  local e, at = rec.entity, c.entity.position
  -- (Arming under way: judged again once armed, but what it reads now is said with the reply.)
  if M.arming(rec) and not armed then
    local no, _, warning = refused(rec, c, force, true)
    local now = no and ("As I am now: " .. no:gsub("^Not started: ", "")) or warning
    return nil, nil, now and ("I judge the trip again once I'm armed, and may refuse it then. " .. now) or nil
  end
  local level, v = how_near.walk(e, at, true)
  local left = deaths.seconds_left(c)
  local lasts = left and (". The corpse lasts " .. math.ceil(left / 60) .. " more minutes") or ""
  if level == "death" then
    return "Not started: the trip to the corpse at " .. serpent.line(c.position) .. " is sure death (" .. how_near.seen(v) ..
      "). What would make it possible: " .. how_near.would_help(v) .. lasts, v
  end
  if c.tried and level ~= "safe" and not how_near.changed(c.tried, v) then
    return "Not started: I died on that very trip and nothing it goes by has changed (" .. how_near.seen(v) .. "). What would make it possible: " ..
      how_near.would_help(v) .. lasts, v
  end
  if not force then
    local a = danger.assess_route(e.surface, e.position, at, e.force)
    if a.level == "deadly" then
      return "Not started: the way to the corpse at " .. serpent.line(c.position) .. " is " .. danger.describe(a) ..
        ". Your owner decides: ask them; recover_corpse with force true goes by a risky way, never into sure death" .. lasts, v
    end
  end
  if force then
    local a = danger.assess_route(e.surface, e.position, at, e.force)
    if a.level == "deadly" then return nil, v, "Going by force: the way is " .. danger.describe(a) end
  end
  return nil, v, level == "risky" and ("A risky way: " .. how_near.seen(v)) or nil
end

-- The next corpse of an explicit trip: ranked, not `skipped`, and not `refused`. Returns the entry, or nil and the reason the first one
-- was refused (nil when none is left at all).
local function next_corpse(rec, job)
  local e = rec.entity
  local why
  for _, c in ipairs(deaths.ranked(deaths.corpses(rec), e.surface, e.position)) do
    local key = c.position.x .. "," .. c.position.y
    if not (job.skipped or {})[key] then
      local no, odds, warning = refused(rec, c, job.force)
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
  start = function(rec, args)
    if not args.quiet then stopped.asked(rec, "corpse") end -- (asked for: what a stop held is let go)
    local e = rec.entity
    local job = {force = args.force or nil, quiet = args.quiet or nil}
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
      local no, odds, warning = refused(rec, c, args.force)
      if no then util.fail(no) end
      job.odds, job.warning = odds, warning
    else
      local all = deaths.corpses(rec)
      if #all == 0 then util.fail("There's no corpse of the engineer to recover") end
      if #deaths.ranked(all, e.surface, e.position) == 0 then util.fail("The corpses are on another surface") end
      local why
      c, why = next_corpse(rec, job)
      if not c then util.fail(why) end
      job.all, job.taken, job.recovered = true, 0, 0
    end
    job.corpse, job.target = c.entity, util.pos(c.entity.position)
    -- (Where it goes back to with no turret near. `set_out`: an ordered walk, judged on the way too by calm.turns.)
    job[args.quiet and "from" or "set_out"] = util.pos(e.position)
    local more = job.all and (#deaths.corpses(rec) - 1) or 0
    job.describe = "recovering the engineer's corpse at " .. serpent.line(job.target) .. (c.items and (" (" .. c.items .. " items)") or "") ..
      (more > 0 and (", then " .. more .. " more of its own") or "")
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (One that waited for the arming wasn't judged when asked: it is now, as it sets out.)
    local waited = not job.quiet and not job.odds and job.corpse and job.corpse.valid and deaths.find(rec, job.corpse)
    if waited then
      local no, odds, warning = refused(rec, waited, job.force)
      if no then util.fail(no) end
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
    if not (job.force or job.turned) and game.tick % 60 == 0 then
      local a = danger.assess(e.surface, e.position, e.force)
      if a.level == "deadly" then return back(rec, job, "Turned back on the way to the corpse: " .. danger.describe(a)) end
    end
    -- The mod's own trip turns back when hostile units come near (a fight started or a herd walked in): the owner or the model decides then.
    if job.quiet and not job.turned and game.tick % 30 == 0 and how_near.at(e, "turn_back", enemies.ROAMING_TYPES, true) then
      return back(rec, job, "Turned back on the way to the corpse: hostile units came near")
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
