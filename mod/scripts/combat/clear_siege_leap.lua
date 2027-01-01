-- When a siege by leaps goes on: from a stand at the gun's full reach to the next one nearer, the turrets behind left standing.
-- Where the next stand is, clear_siege_spot says; putting it up and walking there is clear_siege's.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local defense = require("scripts.combat.defense")
local clear_walk = require("scripts.combat.clear_walk")
local siege_spot = require("scripts.combat.clear_siege_spot")

local STRIP = 3 -- tiles to each side of the straight line its walk may take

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

-- The support turrets that don't reach all that is left from where they are: taken up to go along (they go up again in one tick).
function M.bring(rec, job, left)
  local plan, drop = job.plan, {}
  if not (plan.support and job.siege.support) then return end
  for _, t in ipairs(job.siege.support) do
    local reaches = true
    for _, n in ipairs(left) do reaches = reaches and t.valid and util.distance(t.position, n.position) <= plan.support.range end
    if t.valid and not reaches then drop[#drop + 1] = t end
  end
  if drop[1] then clear_walk.pick_up(rec, job, true, drop) end
end

-- The support turrets in its hands' reach filled again from the pack: the upkeep does it only with an enemy near them.
function M.feed(rec, job)
  local e, sup = rec.entity, job.plan.support
  for _, t in ipairs(sup and job.siege.support or {}) do
    if t.valid and util.distance(e.position, t.position) <= e.reach_distance then defense.load_turret(rec, job, t, sup.ammo, sup.each) end
  end
end

-- The support sets the stand's distance, and from there it reaches nothing more: time to go on, though the gun still does.
function M.idle(job, left)
  local plan, up = job.plan, false
  if not (plan.support and plan.hold and plan.support.range < plan.range) then return false end
  for _, t in ipairs(job.siege.support or {}) do
    if t.valid then
      up = true
      for _, n in ipairs(left) do if siege_spot.gap(t.position, n.position, n) <= plan.support.range then return false end end
    end
  end
  return up
end

-- The next stand, to leap to now ({stand, at}); or nil and "wait" (something is near), "back" (the
-- oldest stand's turrets are wanted first) or nothing: no leap from here. `arm`: the reach it goes on for (the gun's).
function M.ready(rec, job, left, near, arm)
  local s, e, plan = job.siege, rec.entity, job.plan
  local last = s.stands and s.stands[#s.stands]
  if not (s.leaps and last) then return nil end
  if near then return nil, "wait" end
  if s.burnt and game.tick < s.look_at then return nil, "wait" end -- (burning ground: asked again twice a second)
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
  local burnt, longest = false, 0
  local function clear_way(p) -- (what a wave spat and died on burns for a while: not over that, by another side or later)
    local far = util.distance(e.position, p)
    local fires = defense.h.hazards_at(e.surface, geometry.toward(e.position, p, far / 2), far / 2 + 4, job.pool_reach)
    for _, f in ipairs(fires) do if type(f) ~= "table" then longest = math.max(longest, f.prototype.initial_lifetime or 0) end end
    for d = 0, far do
      if defense.h.burning(fires, geometry.toward(e.position, p, d), STRIP) > 0 then burnt = true return false end
    end
    return true
  end
  local to = siege_spot.leap_spot(e, left, job.stand, plan.proto, arm or plan.range, cover, plan.n, plan.hold, clear_way)
  -- (Pools die by themselves; what later spits feed may not: with no way in twice a pool's life, no leap, and the position
  -- moves the old way.)
  s.burnt = not to and burnt and (s.burnt or game.tick) or nil
  if s.burnt and game.tick - s.burnt < math.max(2 * longest, 600) then s.look_at = game.tick + 30 return nil, "wait" end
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
