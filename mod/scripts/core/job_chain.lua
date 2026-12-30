-- Everything an engineer is at: the job it does (`rec.job`) and the ones that wait on it. A job waits in one of these places:
--   job.aside         under an evade, a shelter or a sally: goes on when that is over
--   job.aside_upkeep  under the reload of a turret that is under attack
--   job.then_job      behind the arming (or the making) it needs first
--   rec.held_order    the owner's order, while a refuelling trip for it runs
-- (`rec.starter` is no job yet: an order waiting for its drills, {order, task}.)
-- Only job/jobs.lua writes these; whoever asks "is it still at ...?" reads them here, so a job under another one is never overlooked.
local M = {}

local UNDER = {"aside", "aside_upkeep", "then_job"}

-- Calls `fn(job, holder, key)` for each, the one it does first; stops at the first true. Returns that job, its holder and the key.
function M.find(rec, fn)
  local function look(holder, key)
    local job = holder[key]
    if not job then return nil end
    if fn(job, holder, key) then return job, holder, key end
    for _, under in ipairs(UNDER) do
      local found, h, k = look(job, under)
      if found then return found, h, k end
    end
  end
  local found, holder, key = look(rec, "job")
  if found then return found, holder, key end
  return look(rec, "held_order")
end

-- The first job of `kind` under `job` (set aside, or waiting for it); else nil.
function M.under(job, kind)
  return (M.find({job = job}, function(j) return j ~= job and j.kind == kind end))
end

-- The same as a list.
function M.jobs(rec)
  local out = {}
  M.find(rec, function(job) out[#out + 1] = job end)
  return out
end

-- Whether `job` has vehicle `v` in hand: called, sent, walked to or driven by it.
function M.uses(job, v)
  -- (A clear job's chosen vehicle is in its plan until it gives it up.)
  if job and (job.members or job.fleet) then
    for _, m in ipairs(job.members or job.fleet) do
      if m.vehicle == v and not m.ended then return true end
    end
  end
  return job ~= nil and (job.vehicle == v or (type(job.plan) == "table" and job.plan.vehicle == v and not job.abandoned)
    or M.uses(job.current, v))
end

return M
