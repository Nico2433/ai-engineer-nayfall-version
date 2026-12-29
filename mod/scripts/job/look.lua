-- The wait in front of an order that needs the base counted: a `door` job (combat/door.lua) stands there until the look over it
-- is over, then what was asked runs.
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local base_supply = require("scripts.job.base_supply")

local M = {}
local inside -- the unit whose call is being run again (set and cleared within that call)

-- Starts the wait in front of `run` (one of combat/door's) with `args` and says so; nil when there is nothing to wait for.
function M.wait(rec, run, args, defense, describe, note)
  if inside == rec.entity.unit_number or base_supply.ready(rec) then return nil end
  local started = jobs.start(rec, "door", {run = run, args = copies.shallow(args), defense = defense, describe = describe, asker = util.asker(rec)})
  started.note = note
  return started
end

-- `fn(...)`, pcall'ed, as the call that waited: it doesn't wait again, though not all may have been read in time.
function M.again(rec, fn, ...)
  inside = rec.entity.unit_number
  local ok, out = pcall(fn, ...)
  inside = nil
  return ok, out
end

-- A save of 0.2.80 caught in its look: that job waits at the door now. It can run twice.
local function move(job)
  if type(job) ~= "table" then return end
  local first = job.kind == "steps" and job.steps and job.steps[1]
  if first and first.action == "look" then
    job.door = job.looks_for and {run = "fortify", args = job.looks_for} or {run = "arm", args = job.steps[2].args}
    job.kind, job.steps, job.index, job.current, job.looks_for, job.tolerant = "door", nil, nil, nil, nil, nil
  end
  move(job.aside)
  move(job.aside_upkeep)
  move(job.then_job)
end
function M.migrate()
  for _, id in ipairs(util.engineer_order()) do move(storage.engineers[id].job) end
end

return M
