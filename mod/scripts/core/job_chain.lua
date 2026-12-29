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

-- The first of the jobs under `job` (set aside, or waiting for it) that `fn` answers true for; else nil.
function M.under(job, fn)
  return (M.find({job = job}, function(j) return j ~= job and fn(j) end))
end

-- The same as a list.
function M.jobs(rec)
  local out = {}
  M.find(rec, function(job) out[#out + 1] = job end)
  return out
end

return M
