-- When a siege by leaps goes on: from a stand at the gun's full reach to the next one nearer, the turrets behind left standing.
-- Where the next stand is, clear_siege_spot says; putting it up and walking there is clear_siege's.
local util = require("scripts.core.util")
local gunproto = require("scripts.core.gun_proto")
local clear_walk = require("scripts.combat.clear_walk")
local siege_spot = require("scripts.combat.clear_siege_spot")

local M = {}
local FILL_TICKS = 10 * 60 -- the turrets just put up are waited for this long to be full

local function filling(job, stand)
  for _, t in ipairs(stand.turrets) do
    if t.valid and t.get_inventory(defines.inventory.turret_ammo).get_item_count() < job.plan.each then return true end
  end
  return false
end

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
  if along[1] then clear_walk.pick_up(rec, job, false, along) end
end

-- The next stand, to leap to now ({stand, at}); or nil and "wait" (something is near, or the turrets are filling), "back" (the
-- oldest stand's turrets are wanted first) or nothing: no leap from here.
function M.ready(rec, job, left, near)
  local s, e, plan = job.siege, rec.entity, job.plan
  local last = s.stands and s.stands[#s.stands]
  if not (s.leaps and last) then return nil end
  if near then return nil, "wait" end
  if util.turret_spare(e, plan.tammo) > 0 and filling(job, last) then
    s.filling = s.filling or game.tick
    if game.tick - s.filling < FILL_TICKS then return nil, "wait" end
  end
  local cover = gunproto.attack(prototypes.entity[plan.proto]).range
  local to = siege_spot.leap_spot(e, left, job.stand, plan.proto, plan.range, cover, plan.n)
  if not to then return nil end
  if e.get_item_count(plan.turret) < plan.n and #s.stands > 1 then return nil, "back" end
  M.lighten(rec, job, to.first)
  if e.get_item_count(plan.turret) == 0 or util.turret_spare(e, plan.tammo) == 0 then return nil end
  return to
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
  if drop[1] then clear_walk.pick_up(rec, job, false, drop) end
end

return M
