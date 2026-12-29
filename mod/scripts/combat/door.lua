-- The door: the job an order waits in until the base can be counted (job/look), then the call runs as it was made, by who
-- made it, with what waited behind it behind it still.
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local look = require("scripts.job.look")
local base_supply = require("scripts.job.base_supply")
local defense = require("scripts.combat.defense")
local clear = require("scripts.combat.clear")

local LOOK_EVERY = 15
local NOT_ALL = "the base round here wasn't all read in time: what it holds beyond that isn't counted"

local RUNS = {
  arm = function(rec, args) return defense.arm_up(rec, args) end,
  fortify = function(rec, args) return defense.fortify_tool(rec, args) end,
  clear = function(rec, args)
    -- (An attack that began while it looked.)
    local why = args.force ~= true and defense.attack_refusal(rec, args, "clear")
    if why then util.fail("Not started: " .. why .. ". Fortify or fight first; pass force true only if you must go anyway.") end
    return clear.tool(rec, args)
  end,
}

jobs.kinds.door = {
  start = function(_, a) return {defense = a.defense, describe = a.describe, door = {run = a.run, args = a.args, asker = a.asker}} end,
  tick = function(rec, job)
    if game.tick % LOOK_EVERY ~= 0 or not base_supply.look_over(rec) then return nil end
    local door, all = job.door, base_supply.ready(rec)
    local next, ok, out = jobs.hand_over(rec, job, function()
      return util.as(rec, door.asker, function() local ok, out = look.again(rec, RUNS[door.run], rec, door.args) if not ok then error(out, 0) end return out end)
    end)
    if next then
      next.not_all_read = not all and NOT_ALL or nil
      return nil
    end
    -- (It started no job: this one ends with what it said.)
    if not ok then error(out, 0) end
    if type(out) == "table" then
      out.not_all_read = not all and NOT_ALL or nil
      job.arm_report = out
    end
    return out or {looked = true}
  end,
}
