-- Whether enemies are near enough to matter for what is to be done somewhere: the one engine that says so. Who asks names the
-- purpose, never a radius. A purpose's figure (tiles) is the least a unit or a nest counts at; a unit that shoots farther counts at
-- its own reach and AROUND. A worm or an enemy's gun counts at its own reach and AROUND alone: it stands where it stands.
-- The one place for these figures. What the vanilla enemies reach, read from their prototypes, to size them against: a biter or
-- spitter sees 30 and runs 9 to 18 tiles a second; a spitter shoots 13 to 16; a worm 25, 30, 38 or 48. A new question is a new
-- name here, with what its size covers.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local estimate = require("scripts.knowledge.calm_walk")
local threat = require("scripts.knowledge.threat")

local M = {}

M.stuck = 30 -- (walking, stuck) it gives the walk up sooner: within a biter's sight, they are on their way
M.turret = 35 -- a turret is reloaded or upgraded, and the turrets that fight beside it: past a biter's sight, short of a big worm
M.gear = 45 -- crafting, fetching, loading its own gun: 10 past a turret's, so there is time to finish; short of a behemoth worm
M.shelter = 40 -- (lightning) it goes for the rod's cover only with nothing this near
M.replace = 40 -- a mined-out or worn machine is replaced
M.turn_back = 40 -- a trip it started by itself turns back
M.chase = 40 -- enemies on it: a fetch or restock toward them is left off
M.mine = 24 -- a mine job stops: biters that see it, two seconds off
M.take = 48 -- it takes what it came for and goes on: nests and worms too, up to a behemoth worm's reach
M.corpse = 50 -- (walking through) no trip to the corpse past this: a herd 40 off the way is no way in
M.withdraw = 60 -- it leaves the fight: the widest a fight looks
M.give_back = 80 -- the kit is given back to the chest: nothing is urgent about it, so only when all is quiet

local STEP_BACK = 8 -- tiles between the spots tried short of a deadly one
local AROUND = 8 -- tiles past an enemy's own reach: the engineer's next steps, not the enemy's
-- (An artillery turret's reach is no matter of standing near: it would make every look a look at half the map.)
local ARMS = {"unit", "turret", "ammo-turret", "electric-turret", "fluid-turret"}

local function range_of(proto)
  local ok, ap = pcall(gunproto.attack, proto)
  return ok and ap and ap.range or 0
end

-- The farthest any of the game's units, worms and turrets reaches, AROUND with it: how wide a look has to be. From the prototypes,
-- so the same in every game of a set of mods.
local farthest
local function far()
  if not farthest then
    farthest = 0
    for _, t in ipairs(ARMS) do
      for _, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = t}}) do farthest = math.max(farthest, range_of(p)) end
    end
    farthest = farthest + AROUND
  end
  return farthest
end

-- The first hostile to `force` that counts at `at` for `purpose` (a name of M's), of `types` (default: all); nil: calm.
function M.foe(surface, force, at, purpose, types)
  local figure, moving, fixed = M[purpose], {}, {}
  for _, t in ipairs(types or enemies.HOSTILE_TYPES) do
    local list = enemies.is_gun(t) and t ~= "character" and fixed or moving
    list[#list + 1] = t
  end
  if moving[1] and enemies.any_near(surface, force, at, figure, moving) then return enemies.near(surface, force, at, figure, moving)[1] end
  local all = types or enemies.HOSTILE_TYPES
  if not enemies.any_near(surface, force, at, far(), all) then return nil end
  for _, f in ipairs(enemies.near(surface, force, at, far(), all)) do
    local range = range_of(f.prototype)
    if range > 0 and geometry.distance(f.position, at) <= range + AROUND and (not enemies.is_gun(f.type) or enemies.can_fire(f)) then
      return f
    end
  end
end

-- "safe", "risky" (something reaches it on the way) or "death" (it passes all it has, on the kindest assumptions) for a walk of the
-- body `e` to `to` as it is now; `back`: and out again. With the figures (calm_walk) when it isn't safe.
function M.walk(e, to, back)
  local from, seen = e.position, false
  local radius = math.max(M.corpse, far())
  -- (Cheap first: nobody within reach of any look along the way, no estimate.)
  local steps = math.max(1, math.ceil(geometry.distance(from, to) / radius))
  for i = 0, steps do
    local at = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    if enemies.any_near(e.surface, e.force, at, radius) then seen = true break end
  end
  if not seen then return "safe", {damage = 0, pool = e.health + threat.shield_of(e)} end
  local v = estimate(e, to, back, radius)
  if v.damage > v.pool then return "death", v end
  if v.damage > 0 or v.unknown > 0 or v.nests > 0 then return "risky", v end
  return "safe", v
end

-- Whether anything has changed since a trip with the figures `was` ended in death: what it would take or what it can.
function M.changed(was, now) return now.damage < was.damage * 0.9 or now.pool > was.pool * 1.1 end

-- What was seen on a way that isn't safe, in a line.
function M.seen(v)
  local parts = {}
  if v.units > 0 then parts[#parts + 1] = v.units .. " enemy units" end
  if v.guns > 0 then parts[#parts + 1] = v.guns .. " worms or turrets" end
  if v.nests > 0 then parts[#parts + 1] = v.nests .. " nests whose units aren't out yet" end
  if v.unknown > 0 then parts[#parts + 1] = v.unknown .. " enemies whose harm can't be read" end
  local near = v.nearest and (", the nearest (" .. v.nearest.name .. ") " .. math.floor(v.nearest.away) .. " tiles from there") or ""
  return table.concat(parts, " and ") .. near .. "; about " .. math.ceil(v.damage) .. " damage against its " .. math.floor(v.pool) .. " (seen now)"
end
M.WOULD_HELP = "armor, a vehicle, the nests cleared first (clear), or waiting for the units to go"

-- The farthest spot on the straight way to `to` that isn't death, or nil.
function M.short_of(e, to)
  local from = e.position
  local d = geometry.distance(from, to)
  for back = STEP_BACK, d, STEP_BACK do
    local t = 1 - back / d
    local at = {x = from.x + (to.x - from.x) * t, y = from.y + (to.y - from.y) * t}
    if M.walk(e, at) ~= "death" then return at end
  end
end

local function at(p) return math.floor(p.x) .. ", " .. math.floor(p.y) end

-- The answer to an order to go to `to`: where it goes, and the line the reply says when that isn't a safe way; nil and why not
-- when it is sure death. `short`: it may stop at the last spot short of one that is (a walk to look at something).
function M.ordered(e, to, short)
  local level, v = M.walk(e, to)
  if level == "safe" then return to end
  if level == "risky" then return to, "A risky way: " .. M.seen(v) end
  local spot = short and M.short_of(e, to)
  if spot and geometry.distance(spot, e.position) >= STEP_BACK then
    return spot, "I stop at " .. at(spot) .. ", short of " .. at(to) .. ": past it is sure death (" .. M.seen(v) .. ")"
  end
  return nil, at(to) .. " is sure death: " .. M.seen(v) .. ". What would make it possible: " .. M.WOULD_HELP
end

-- Where a trip that turns back goes: the nearest loaded turret of its own that it can walk to, else `from`, the way it came.
local REFUGE = 100
function M.refuge(e, from)
  local best, best_d
  for _, t in ipairs(e.surface.find_entities_filtered{position = e.position, radius = REFUGE, force = e.force, type = "ammo-turret"}) do
    local d = geometry.distance(t.position, e.position)
    if (not best_d or d < best_d) and enemies.can_fire(t) and M.walk(e, t.position) ~= "death" then best, best_d = t.position, d end
  end
  return best or from
end

-- On the way of an ordered walk (`job.from`: where it set out), looked at every LOOK ticks: asked again only when what is within
-- reach of it or of its end has changed. Nil: go on; else where to get back to, and why.
local LOOK = 30
function M.turns(e, job, to, back)
  if game.tick % LOOK ~= 0 then return nil end
  local radius = math.max(M.corpse, far())
  local n = #enemies.near(e.surface, e.force, e.position, radius) + #enemies.near(e.surface, e.force, to, radius)
  if n == (job.seen_n or 0) then return nil end
  job.seen_n = n
  if n == 0 then return nil end
  local level, v = M.walk(e, to, back)
  if level ~= "death" then return nil end
  return M.refuge(e, job.from), "Turned back: going on is sure death (" .. M.seen(v) .. ")"
end

-- The same where `entity` stands, for its force: yes or no.
function M.at(entity, purpose, types)
  return M.foe(entity.surface, entity.force, entity.position, purpose, types) ~= nil
end

return M
