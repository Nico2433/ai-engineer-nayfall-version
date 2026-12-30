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

-- `v` is about to be destroyed or mined: its ghost and its item keep the setting it has then, so the owner's goes back first.
function M.leaves(v)
  local held = v.type == "spider-vehicle" and holder(v)
  if held then v.vehicle_automatic_targeting_parameters = held.was end
end

-- A spidertron fires by itself by its own targeting, switched by the engineer while it uses one: off where its rockets would reach
-- what is ours. What its owner had set is remembered the first time and put back once the engineer is done with it.
function M.restore(rec)
  local aim = rec.defense and rec.defense.aim
  if not aim then return end
  -- (Forgotten once it is put back: tried again by the next look.)
  local ok, err = pcall(M.put_back, aim.vehicle, aim.was, aim)
  if ok then rec.defense.aim = nil else util.unexpected("putting back a spidertron's aim", err) end
end

-- Whether it is at work with spidertron `v`, so that its aim is the engineer's to switch: in its seat, or clearing or driving. (The clock
-- below gives back one such a job has no part in.)
function M.at_work(rec, v)
  local job = rec.job
  return rec.entity.vehicle == v or job ~= nil and (job.kind == "clear" or job.kind == "drive")
end

-- The engineer switches `v`'s aim; false with a vehicle whose targeting can't be read or set.
function M.switch(rec, v, on)
  rec.defense = rec.defense or {}
  if not (rec.defense.aim and rec.defense.aim.vehicle == v) then
    M.restore(rec)
    local ok, was = pcall(M.owners, v)
    if not ok then return false end
    rec.defense.aim = {vehicle = v, was = was}
  end
  return (pcall(M.set, v, on))
end

-- Its clock: done with a spidertron - out of its seat, and no job under way with it -, the owner's setting goes back.
function M.tick()
  util.each_engineer("the spidertron's aim", function(rec)
    local e = rec.entity
    local aim = rec.defense and rec.defense.aim
    if aim and not chain.uses(rec.job, aim.vehicle) and not (e and e.valid and e.vehicle == aim.vehicle) then M.restore(rec) end
  end)
end

return M
