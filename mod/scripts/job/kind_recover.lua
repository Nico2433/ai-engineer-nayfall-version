-- Job part, job kind recover (the engineer's own corpses) and grab_corpse.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local danger = require("scripts.combat.danger")
local enemies = require("scripts.core.enemies")
local deaths = require("scripts.crew.deaths")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach

local P = {}

-- Walk to the engineer's corpse and take everything back (mining its own corpse, like a player). `force`:
-- the owner said to try even though it's dangerous. Turns back if the way gets deadly on the way.
-- `quiet` (with `corpse`, the entity): the mod started it by itself after a respawn, for that one corpse; its end is told without waking the AI.
-- An explicit one goes through ALL its own corpses still standing, the most valuable first, one after another (`all`), or takes the one
-- at x, y. Only what it left itself: `deaths.corpses` is the list; another player's or engineer's corpse is never in it.
-- Mines corpse `c` (its own, or another's picked up) and puts on what it can. Returns what the engineer really gained by it,
-- worn things too: what a full pack let fall to the ground isn't got back. nil: not mined.
function M.take_corpse(rec, c)
  local e = rec.entity
  local before = e.get_item_count()
  if not e.mine_entity(c, true) then return nil end
  local gained = e.get_item_count() - before -- (before anything is put on or into armour)
  if M.corpse_grabbed then
    local ok, err = pcall(M.corpse_grabbed, rec)
    if not ok then util.unexpected("arming from the corpse", err) end
  end
  return gained
end

-- The engineer's own corpse, once within reach (the nearest one): everything in it at once (mining a character corpse by script is one
-- tick), then M.corpse_grabbed (the best armor and guns put on). The walk to it, an evade reaction or a hit must not leave it standing
-- beside it. Returns the job's result, or nil when none is within reach.
function M.grab_corpse(rec)
  local e = rec.entity
  if not (e and e.valid and rec.corpses and #rec.corpses > 0) then return nil end
  local best, best_d
  for _, c in ipairs(rec.corpses) do
    if c.entity and c.entity.valid and c.entity.surface == e.surface and e.can_reach_entity(c.entity) then
      local d = util.distance(e.position, c.entity.position)
      if not best_d or d < best_d then best, best_d = c, d end
    end
  end
  if not best then return nil end
  local gained = M.take_corpse(rec, best.entity)
  if not gained then return nil end
  return {recovered = gained, inventory = util.contents(e.get_main_inventory()), grabbed_at_once = true}
end

-- How near a hostile unit may be before a trip the mod started by itself turns back.
local TURN_BACK = 40

-- The next corpse of an explicit trip: ranked, not `skipped`, its way not deadly unless `force`. Returns the entry, or nil and the
-- reason the first one was refused (nil when none is left at all).
local function next_corpse(rec, job)
  local e = rec.entity
  local why
  for _, c in ipairs(deaths.ranked(deaths.corpses(rec), e.surface, e.position)) do
    local key = c.position.x .. "," .. c.position.y
    if not (job.skipped or {})[key] then
      local a = not job.force and danger.assess_route(e.surface, e.position, c.entity.position, e.force) or {level = "safe"}
      -- (Risky is allowed: it is a grab in and out, within reach. Only a deadly way, a current threat, is refused.)
      if a.level ~= "deadly" then return c end
      job.skipped = job.skipped or {}
      job.skipped[key] = true
      why = why or ("Not started: the way to the corpse at " .. serpent.line(c.position) .. " is " .. danger.describe(a) ..
        ". Your owner decides: ask them, or, if they said to try anyway, get armed first (turrets, ammo, armor) and call recover_corpse with force true")
    end
  end
  return nil, why
end

local kind_recover = {
  start = function(rec, args)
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
      local a = not args.force and danger.assess_route(e.surface, e.position, c.entity.position, e.force)
      if a and a.level == "deadly" then
        util.fail("Not started: the way to the corpse at " .. serpent.line(c.position) .. " is " .. danger.describe(a) ..
          ". Your owner decides: ask them, or, if they said to try anyway, get armed first (turrets, ammo, armor) and call recover_corpse with force true")
      end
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
    local more = job.all and (#deaths.corpses(rec) - 1) or 0
    job.describe = "recovering the engineer's corpse at " .. serpent.line(job.target) .. (c.items and (" (" .. c.items .. " items)") or "") ..
      (more > 0 and (", then " .. more .. " more of its own") or "")
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not (job.corpse and job.corpse.valid) then
      -- Taken by the one grab (or gone): an explicit trip goes on to the next, or ends with what it got.
      local c = job.all and next_corpse(rec, job)
      if not c then
        if (job.taken or 0) > 0 then return {recovered = job.recovered, corpses = job.taken, left = #deaths.corpses(rec)} end
        util.fail("The corpse is gone")
      end
      job.corpse, job.target = c.entity, util.pos(c.entity.position)
    end
    if not job.force and game.tick % 60 == 0 then
      local a = danger.assess(e.surface, e.position, e.force)
      if a.level == "deadly" then util.fail("Turned back on the way to the corpse: " .. danger.describe(a)) end
    end
    -- The mod's own trip turns back when hostile units come near (a fight started or a herd walked in): the owner or the model decides then.
    if job.quiet and game.tick % 30 == 0 and enemies.any_near(e.surface, e.force, e.position, TURN_BACK, enemies.ROAMING_TYPES) then
      util.fail("Turned back on the way to the corpse: hostile units came near")
    end
    -- (Within reach is enough: grabbed and away, not walked up to and stood beside while the enemies come.)
    local got = M.grab_corpse(rec)
    if not got then
      if not approach(rec, job, job.target, 2) then return nil end
      got = M.grab_corpse(rec)
    end
    if not got then
      got = {recovered = M.take_corpse(rec, job.corpse) or 0, inventory = util.contents(e.get_main_inventory())}
    end
    job.taken, job.recovered = (job.taken or 0) + 1, (job.recovered or 0) + got.recovered
    if job.all then
      job.corpse = nil -- (the next tick goes on to the next corpse, or ends)
      return nil
    end
    -- (The grab takes the nearest own corpse in reach: when that wasn't the one asked for, the job goes on until it is taken.)
    if job.corpse.valid then return nil end
    got.recovered = job.recovered
    return got
  end,
}

P.kind_recover = kind_recover

return P
