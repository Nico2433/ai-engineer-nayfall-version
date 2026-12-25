-- Job part: who may cut the job the engineer is at. Whatever wants it now asks here and nowhere else (docs/decisions.md has the table):
--   hit, near      something hit its body; an enemy in reach before the first hit
--   vehicle_hit    the vehicle it sits in was hit
--   storm          lightning, while it is hurt
--   reload         a turret under attack is nearly dry
--   sally          something of ours is bitten and it can win there
--   queue, block   the next queued step; the job of a block hung from a bus
-- A player's words never ask: they cut (jobs.start). What only the asker knows (health, distances, a calm just begun) it looks at itself.
local job_chain = require("scripts.core.job_chain")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade

-- What a job is, by its kind, else by its `defense` tag. One that is in neither may be cut by all of them.
local KINDS = {clear = "fight", evade = "fight", shelter = "shelter", drive = "drive", travel = "trip", volley = "gun"}
local TAGS = {arm = "arming", arty = "gun", fortify = "gun", upkeep = "reload"}
-- What doesn't cut each.
local SPARED = {
  fight = {hit = true, near = true, vehicle_hit = true, storm = true, reload = true, sally = true},
  shelter = {storm = true, reload = true, sally = true},
  drive = {vehicle_hit = true, sally = true},
  trip = {sally = true},
  gun = {sally = true},
  arming = {reload = true, sally = true},
  reload = {reload = true},
}
-- These take the engineer's next free moment: only keep-busy's and the goals' own jobs give way, and those are decided again; a queued step
-- is a player's words, so a block's job, which the block starts again, gives way to it too.
local NEXT = {queue = true, block = true}

-- Whether `why` may have the engineer now, and what becomes of the job it is at: "free" (it is at nothing), "keep" (the job is set aside and
-- goes on after), "drop" (it is decided again); nil: it may not.
function M.may_break(rec, why)
  local job = rec.job
  if NEXT[why] then
    if rec.starter or rec.held_order then return nil end
    if not job then return "free" end
    return (job.auto or (why == "queue" and job.block)) and "drop" or nil
  end
  -- (In a vehicle's seat nothing is done on foot: only a hit on the vehicle itself has it drive off.)
  if rec.entity.vehicle and why ~= "vehicle_hit" then return nil end
  if not job then return "free" end
  -- (Spidertrons sent to fight are not its own fight: bitten where it stayed, it gets away, and the clear goes on after.)
  if job.fleet and (why == "hit" or why == "near") then return "keep" end
  local spared = SPARED[KINDS[job.kind] or TAGS[job.defense]]
  if spared and spared[why] then return nil end
  return "keep"
end

-- Whether a fight is among what it is at, also one set aside for a trip in the middle of it (a siege's).
function M.at_fight(rec)
  return job_chain.find(rec, function(job) return KINDS[job.kind] == "fight" end) ~= nil
end

return {}
