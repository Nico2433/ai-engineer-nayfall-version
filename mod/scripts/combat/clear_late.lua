-- Nests and worms that go up on the ground a clear's order named (`job.ground`) after its list was made: found by one more
-- look before the job is done, taken on or said to stand; their deaths are counted with the job's kills.
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local job_chain = require("scripts.core.job_chain")
local clear_scan = require("scripts.combat.clear_scan")
local alive, counts, groups, targets = clear_scan.alive, clear_scan.counts, clear_scan.groups, clear_scan.targets

-- What stands on that ground and is on none of the job's lists.
local function unlisted(e, job)
  local g = job.ground
  if not g or e.surface.index ~= g.surface then return {} end
  local known, out = {}, {}
  for _, t in ipairs(alive(job.all)) do known[t.unit_number] = true end
  for _, t in ipairs(targets(e, {x = g.x, y = g.y}, g.r, g.charted, g.polluted)) do
    if not known[t.unit_number] and e.force.is_enemy(t.force) then out[#out + 1] = t end
  end
  return out
end

-- A nest or worm died (events_combat): one of that ground on no list of the job's is counted with its kills.
local function fell(entity)
  for _, rec in pairs(storage.engineers or {}) do
    local e = rec.entity
    local job = job_chain.find(rec, function(j) return j.ground ~= nil end) -- (only a clear asked for has one)
    local g = job and job.ground
    if g and e and e.valid and entity.surface.index == g.surface and e.force.is_enemy(entity.force)
      and util.distance(entity.position, g) <= g.r then
      local listed = false
      for _, t in ipairs(job.all) do if t.valid and t.unit_number == entity.unit_number then listed = true break end end
      if not listed then
        local key = entity.type == "unit-spawner" and "felled_nests" or "felled_worms"
        job[key] = (job[key] or 0) + 1
      end
    end
  end
end

-- A group found after the job began is its own from here on (`how`: what brought it in, for what `pick` says if it can't).
local function take(job, group, how)
  group.followed = how
  job.groups[#job.groups + 1] = group
  for _, t in ipairs(group) do job.all[#job.all + 1] = t end
  local spawners = counts(group)
  job.total, job.spawners = job.total + #group, job.spawners + spawners
  job.followed = (job.followed or 0) + 1
end

-- One more look before the job is done: a settling party can found nests and worms there after the list was made. Each round
-- takes all that stands at that moment, so another needs something that went up during the fight just fought; past LOOKS of
-- them the place is being settled faster than it is cleared, and that is said instead of going on.
local LOOKS = 3
-- Returns true when something was taken on (go on with `pick`); else false and what to report as left, if anything.
-- (`choose`: clear_estimate's, handed in: requiring it here would come round to clear_walk, which requires this.)
local function last_look(rec, job, choose)
  local fresh = unlisted(rec.entity, job)
  if #fresh == 0 then return false end
  if (job.looks or 0) >= LOOKS then
    return false, words.say({code = "settled_again", at = util.pos(fresh[1].position), rounds = LOOKS})
  end
  local taken, left = false, nil
  for _, group in ipairs(groups(fresh, rec.entity.position)) do
    local plan, why, lacks = choose(rec, job, group)
    if plan or lacks then
      take(job, group, "settled")
      taken = true
    else
      left = left or words.say({code = "settled_left", at = util.pos(group[1].position), because = why and words.say(why)})
    end
  end
  if not taken then return false, left end
  job.looks = (job.looks or 0) + 1
  return true
end

return {unlisted = unlisted, fell = fell, take = take, last_look = last_look}
