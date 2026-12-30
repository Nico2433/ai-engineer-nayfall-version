-- A spidertron's own targeting while engineers switch it: what its owner had set, however many hold it. A holder is
-- an engineer's defense (rec.defense.aim) or a member of a fleet job (its .fleet, the job waiting or not), each with {vehicle, was}.
local util = require("scripts.core.util")
local chain = require("scripts.core.job_chain")

local M = {}

local function holder(v, mine)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local aim = rec.defense and rec.defense.aim
    if aim and aim ~= mine and aim.vehicle == v then return aim end
    for _, job in ipairs(chain.jobs(rec)) do
      for _, m in ipairs(job.fleet or {}) do
        if m ~= mine and m.was ~= nil and m.vehicle == v then return m end
      end
    end
  end
end

-- Its own targeting, with a gunner and without, on or off: what a holder switches.
function M.set(v, on) v.vehicle_automatic_targeting_parameters = {auto_target_with_gunner = on, auto_target_without_gunner = on} end

-- What a new holder `mine` remembers as the owner's setting.
function M.owners(v, mine)
  local other = holder(v, mine)
  if other then return other.was end
  return v.vehicle_automatic_targeting_parameters
end

-- Holder `mine` is done with `v`: the owner's setting `was` goes back, unless somebody else still holds it.
function M.put_back(v, was, mine)
  if v.valid and not holder(v, mine) then v.vehicle_automatic_targeting_parameters = was end
end

return M
