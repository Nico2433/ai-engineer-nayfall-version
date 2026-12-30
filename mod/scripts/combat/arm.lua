-- The job kind `arm`: the list of an arming (what it fetches, then the equip step; a clear's own craft before it arms), run by the steps
-- kind, with its own end. `defense = "arm"` stays on the job: it is what the others ask of it.
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local job_chain = require("scripts.core.job_chain")

local M = {}

-- Every end of it, done or not. True when it said all there is to say.
local function finished(rec, job, ok, result)
  local d = rec.defense or {}
  rec.defense = d
  d.arm_done = game.tick
  if not job.then_job then return false end
  -- An arm that failed while another job waited for it: that job is named as lost, not left to vanish.
  if not ok then
    jobs.fail_waiting(rec, job.then_job, "arming failed first: " .. tostring(type(result) == "table" and result.message or result))
    return false
  end
  -- A job that armed first (`clear`) goes on once the loadout is fetched.
  job.then_job.armed = job.arm_report and job.arm_report.equipped
  jobs.go_on(rec, job.then_job)
  -- (A clear says it all itself; a follow or a come would lose the arm's result - the gear it missed - so that is told.)
  return job.then_job.kind == "clear"
end

jobs.kinds.arm = {start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick, finished = finished}

-- The lists that have a job kind of their own, by their tag. A save from before holds them as plain lists of steps.
local OWN_KIND = {arm = true}

function M.migrate()
  for _, id in ipairs(util.engineer_order()) do
    for _, job in ipairs(job_chain.jobs(storage.engineers[id])) do
      if job.kind == "steps" and OWN_KIND[job.defense] then job.kind = job.defense end
    end
  end
end

return M
