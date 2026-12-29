-- Defense look: the look over the base a fortify or an arm waits for before it calls anything missing.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local arms = require("scripts.knowledge.arms")
local M = require("scripts.combat.defense_shared")

local P = {}

-- Done once all that may be taken is known, or after LOOK_TICKS with what is known by then.
local LOOK_TICKS, LOOK_EVERY = 600, 15
jobs.kinds.look = {
  start = function() return {since = game.tick, describe = "looking over the base"} end,
  tick = function(rec, sub)
    if game.tick % LOOK_EVERY ~= 0 then return nil end
    return (game.tick - sub.since > LOOK_TICKS or not M.kit.at_hand(rec).looking) and {looked = true} or nil
  end,
}

-- Starts the look that a fortify with `args` waits for and says so; nil when there is nothing to wait for (looked through already, or in a
-- hurry with a turret in the pack).
function P.first(rec, args)
  local e = rec.entity
  local function packed(name) return util.turret_spare(e, name) end
  local turret = args.urgent and arms.item_for(e.force, "ammo-turret", packed, e)
  if args.looked or turret and packed(turret) > 0 or not M.kit.at_hand(rec).looking then return nil end
  local at = serpent.line(util.pos(args))
  local started = jobs.start(rec, "steps", {steps = {{action = "look"}}, tolerant = true, defense = "look",
    describe = "looking over the base for what fortifying " .. at .. " takes"})
  rec.job.looks_for = copies.shallow(args)
  rec.job.looks_for.looked = true
  started.note = "Then I plan the turrets and walls round " .. at .. " and build them; job_done says what stands, job_failed what is missing."
  return started
end

-- Starts the arm job with that look in front and says so; nil when the base is looked through already.
function P.arm_first(rec, args)
  if not M.kit.at_hand(rec).looking then return nil end
  local started = jobs.start(rec, "steps", {steps = {{action = "look"}, {action = "equip", tag = "arm", args = args, plan = true}}, tolerant = true,
    defense = "arm", describe = "looking over the base for what to arm myself with"})
  started.note = "Then I take what it has for me and equip it; job_done says what's equipped and what is missing. Nothing is missing until then."
  return started
end

-- That look is over (`job`, jobs.on_defense_finished): the fortify it was for.
function P.over(rec, job, ok, result)
  local started, res = false, result
  if ok then
    started, res = pcall(M.fortify_tool, rec, job.looks_for)
    if not started then util.unexpected("fortify", res) end
  end
  if not started then util.emit(rec.id, "job_failed", {job = job.describe, reason = tostring(type(res) == "table" and res.message or res)}) end
  return true
end

return P
