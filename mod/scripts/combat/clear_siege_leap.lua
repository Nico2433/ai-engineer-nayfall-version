-- When a siege by leaps goes on: from a stand at the gun's full reach to the next one nearer, the turrets behind left standing.
-- Where the next stand is, clear_siege_spot says; putting it up and walking there is clear_siege's.
local util = require("scripts.core.util")
local gunproto = require("scripts.core.gun_proto")
local defense = require("scripts.combat.defense")
local clear_walk = require("scripts.combat.clear_walk")
local siege_spot = require("scripts.combat.clear_siege_spot")

local M = {}

-- The farthest half of the last stand's turrets from `first`, never all of them: they go along.
local function rear(stand, first)
  local up = {}
  for _, t in ipairs(stand.turrets) do if t.valid then up[#up + 1] = t end end
  table.sort(up, function(a, b)
    local da, db = util.distance(a.position, first), util.distance(b.position, first)
    if da ~= db then return da > db end
    return a.unit_number < b.unit_number
  end)
  for i = #up, math.floor(#up / 2) + 1, -1 do up[i] = nil end
  return up
end

-- With too few in the pack to put a stand up: the rear half of the last one goes along, the rest stays.
function M.lighten(rec, job, first)
  local last = job.siege.stands and job.siege.stands[#job.siege.stands]
  if not last or rec.entity.get_item_count(job.plan.turret) >= math.min(job.plan.n, 3) then return end
  local along = rear(last, first)
  if along[1] then clear_walk.pick_up(rec, job, true, along) end
end

-- The old support turrets that reach nothing left from where they are: taken up to go along.
function M.bring(rec, job, left)
  local plan, drop = job.plan, {}
  if not (plan.support and job.siege.support) then return end
  for _, t in ipairs(job.siege.support) do
    local reaches = false
    for _, n in ipairs(left) do reaches = reaches or t.valid and util.distance(t.position, n.position) <= plan.support.range end
    if t.valid and not reaches then drop[#drop + 1] = t end
  end
  if drop[1] then clear_walk.pick_up(rec, job, true, drop) end
end

-- The next stand, to leap to now ({stand, at}); or nil and "wait" (something is near), "back" (the
-- oldest stand's turrets are wanted first) or nothing: no leap from here.
function M.ready(rec, job, left, near)
  local s, e, plan = job.siege, rec.entity, job.plan
  local last = s.stands and s.stands[#s.stands]
  if not (s.leaps and last) then return nil end
  if near then return nil, "wait" end
  -- (Filled by its own hands before it goes, at every stand they reach: the upkeep fills only with an enemy near, and a leap
  -- needs none. Each with its own rounds, as written when it was put down: a support turret's are not the gun turrets'.)
  local function fill()
    for i = #s.stands, 1, -1 do -- (the last first: it has the first call on the rounds)
      for _, t in ipairs(s.stands[i].turrets) do
        local own = t.valid and job.loads and job.loads[t.unit_number]
        if own and util.distance(e.position, t.position) <= e.reach_distance then defense.load_turret(rec, job, t, own.ammo, own.each) end
      end
    end
  end
  local cover = gunproto.attack(prototypes.entity[plan.proto]).range
  local to = siege_spot.leap_spot(e, left, job.stand, plan.proto, plan.range, cover, plan.n, plan.hold)
  local back = to and e.get_item_count(plan.turret) < plan.n and #s.stands > 1
  -- (What goes along is taken up first: no rounds are put into it for the ones that stay to go without.)
  if to and not back then
    M.lighten(rec, job, to.first)
    M.bring(rec, job, left)
  end
  fill()
  if not to then return nil end
  if back then return nil, "back" end
  if e.get_item_count(plan.turret) == 0 or util.turret_spare(e, plan.tammo) == 0 then return nil end
  return to
end

return M
