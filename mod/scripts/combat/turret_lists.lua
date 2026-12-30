-- The ends of the lists for turrets and artillery: each a job kind, run by the steps kind, with its own end. Procedure: the engines
-- (combat/defense_upkeep, combat/defense_artillery) answer, and here it is told and the next job started. `defense` stays on the job: it
-- is what the others ask of it.
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local words = require("scripts.words.init")
local M = require("scripts.combat.defense_shared")
local ammo_count = require("scripts.combat.defense_ammo").ammo_count

-- The turrets' lists (loading them, better ammo, a reload under attack): no word to the model.
jobs.kinds.upkeep = {
  start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick,
  shows = "steps", was = {tag = "upkeep"},
  finished = function(rec, job)
    local d = rec.defense or {}
    rec.defense = d
    -- (A step that can't be done waits longer each time in a row, up to a minute: never the same walk every few seconds for ever.)
    d.skips = job.skipped and #job.skipped > 0 and (d.skips or 0) + 1 or nil
    if d.skips then d.next_upkeep = game.tick + math.min(600 * 2 ^ (d.skips - 1), 3600) end
    jobs.go_on(rec, job.aside_upkeep)
    return true
  end,
}

-- The artillery's: loading guns before a volley, and bringing one up.
jobs.kinds.arty = {
  start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick,
  shows = "steps", was = {tag = "arty"},
  finished = function(rec, job, ok, result)
    local n = 0
    for _, a in ipairs(M.artillery_of(rec.entity)) do n = n + ammo_count(a) end
    local out = {shells_in_the_artillery = n}
    -- (Placed and loaded by the tool's own plan: a volley of flares, which says how it ended as its own job.)
    if ok and job.then_fire and job.then_fire.volley then
      local why = M.start_volley(rec, job.then_fire, job)
      if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
      return true
    end
    -- (fortify's gun is up: the turrets and walls round it.)
    if ok and job.then_fortify then
      local round, why = job.then_fortify, nil
      for _, s in ipairs(job.skipped or {}) do
        if s.tag == "artillery" then why = {code = "artillery_not_placed", because = M.short(s.why)} end
      end
      if not why then
        local started, res = pcall(M.fortify_tool, rec, round)
        if not started then
          util.unexpected("fortify", res)
          why = {code = "artillery_unfortified", at = {x = round.x, y = round.y}, because = tostring(type(res) == "table" and res.message or res)}
        end
      end
      if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = words.say(why)}) end
      return true
    end
    if ok and job.then_fire then
      local fired, res = pcall(M.artillery, rec, {mode = "fire", x = job.then_fire.x, y = job.then_fire.y, count = job.then_fire.count})
      if not fired then util.unexpected("artillery", res) end
      out.fired = fired and res or nil
      out.not_fired = (not fired) and tostring(type(res) == "table" and res.message or res) or nil
    end
    util.emit(rec.id, ok and "job_done" or "job_failed", {job = job.describe, result = ok and out or nil, reason = (not ok) and result or nil})
    return true
  end,
}

-- A fortify round a gun with a volley waiting for it (M.start_volley): the turrets are up, or were not, and it starts with how that went.
jobs.kinds.fortify_fire = {
  start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick,
  shows = "steps", was = {tag = "fortify", holds = "then_fire"},
  finished = function(rec, job, ok)
    local fire = job.then_fire
    local r = ok and jobs.defense_result(rec, job) or {}
    fire.held = {turrets_loaded = r.turrets_loaded or 0, ammo_put_in = r.ammo_put_in, skipped = r.skipped_total, not_built = (not ok) and "the fortify job failed" or nil}
    local why = M.start_volley(rec, fire, job)
    if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
    return true
  end,
}
