-- Something of ours bitten and the engineer can win: it sets its job aside, goes, kills, and goes back to it. The one owner of that
-- rule: the bites are noted here, the note to the model and the autopilot's turrets ask here.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local jobs_policy = require("scripts.job.jobs_policy")
local engineer = require("scripts.crew.engineer")
local crafts = require("scripts.job.crafts")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.combat.arms")
local defense = require("scripts.combat.defense")
local clear_estimate = require("scripts.combat.clear_estimate")
local clear_walk = require("scripts.combat.clear_walk")
local ap_core = require("scripts.auto.autopilot_core")

local CELL = 32                  -- bites this close are one place
local RECENT = 180               -- ticks: bites that stopped longer ago than this need nobody
local COVERED_AFTER = 240        -- where loaded turrets reach: only if the bites go on this long (seen at the next weighing)
local JUDGE_EVERY = 300          -- a place is weighed at most this often (it costs a few ms: one a tick)
local AGAIN = 2 * 3600           -- and not gone to again this soon, unless the last time killed something
local NEAR = 100                 -- tiles: nobody comes from farther
local RADIUS = 30                -- round the place: what is met, and no nest
local TURRET_REACH = 48
-- (A fight, a ride or a trip is not left for it.)
local BUSY = {clear = true, evade = true, drive = true, travel = true, ride = true, shelter = true, volley = true}

local M = {}

local function key_of(surface, force, p)
  return surface .. ":" .. force .. ":" .. math.floor(p.x / CELL) .. ":" .. math.floor(p.y / CELL)
end

-- A bite on `entity` (every one: nothing is searched here).
function M.on_bite(entity)
  local all = storage.sally or {}
  storage.sally = all
  local key = key_of(entity.surface.index, entity.force.index, entity.position)
  local s = all[key]
  if not s then s = {}; all[key] = s end
  if not s.last or game.tick - s.last > RECENT then
    s.first = game.tick
    -- (Whose it is, read once a wave: not every kind of thing has an owner to ask for.)
    local ok, user = pcall(function() return entity.last_user end)
    s.user = ok and user and user.index or nil
  end
  s.key, s.last, s.position, s.what = key, game.tick, util.pos(entity.position), entity.name
  s.surface, s.force = entity.surface.index, entity.force.index
end

-- Turrets of ours that can fire reach the place: they are given a while to deal with it.
local function covered(s)
  for _, t in ipairs(arms.defenders(game.surfaces[s.surface], game.forces[s.force], s.position, TURRET_REACH)) do
    local ap, inv = gunproto.attack(t.prototype), arms.ammo_inventory(t)
    local ammo = inv and inv[1].valid_for_read and inv[1].name or nil
    if ap and util.distance(t.position, s.position) <= arms.range_with(ap, ammo) then return true end
  end
  return false
end

-- Whether `rec` may leave what it does for the place.
local function free(rec, s)
  local e = rec.entity
  if not (e and e.valid and e.surface.index == s.surface and e.force.index == s.force) then return false end
  -- (Never out of a vehicle somebody put it in; not hurt; not after "stop", until it is asked for something again.)
  if e.vehicle or locate.aboard(rec) or e.health < e.max_health * 0.5 or rec.fall_back then return false end
  if (rec.defense and rec.defense.kit_on == false) or crafts.held(rec) or rec.starter or rec.held_order then return false end
  local job = rec.job
  if job and (BUSY[job.kind] or job.defense == "arm" or job.defense == "artillery" or job.defense == "evade") then return false end
  if util.distance(e.position, s.position) > NEAR then return false end
  if job and job.kind == "follow" then
    local them = jobs_policy.person(rec, job.player)
    if not (them and them.surface.index == s.surface and util.distance(them.position, s.position) <= NEAR) then return false end
  end
  return true
end

-- The one who goes, or nil: nobody free, no win, a nest there. The player's own engineer first, another's only when idle.
local function pick(s)
  local surface, force = game.surfaces[s.surface], game.forces[s.force]
  if not (surface and force) or enemies.any_near(surface, force, s.position, RADIUS, enemies.BASE_TYPES) then return nil end
  local best, best_rank, units
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if free(rec, s) then
      local own = s.user == nil or rec.owner == s.user
      if own or rec.job == nil then
        units = units or clear_estimate.roamers(rec.entity, s.position, RADIUS)
        if #units == 0 then return nil end
        local rank = util.distance(rec.entity.position, s.position) + (own and 0 or 10000)
        if (not best or rank < best_rank) and not clear_estimate.outmatched(rec, units) then best, best_rank = rec, rank end
      end
    end
  end
  return best, units and #units or 0
end

-- Not left to the turrets that reach it: none do, or the bites have gone on.
local function wanted(s) return s.last - s.first >= COVERED_AFTER or not covered(s) end

local function running(s)
  local rec = s.by and storage.engineers[s.by]
  return rec ~= nil and s.job ~= nil and rec.job == s.job
end
-- Gone to a moment ago without a kill: not again yet.
local function spent(s)
  return s.went ~= nil and game.tick - s.went < AGAIN and (s.job.killed or 0) == 0
end

-- `pick`, remembered: whoever asks within JUDGE_EVERY is answered from it.
local function weigh(s)
  local rec, n = pick(s)
  s.weighed, s.can, storage.sally_weighed = game.tick, rec ~= nil, game.tick
  return rec, n
end

-- Whether somebody can go to `s`; nil when not known yet (another place was weighed this tick).
local function can(s)
  if (not s.weighed or game.tick - s.weighed >= JUDGE_EVERY) and storage.sally_weighed ~= game.tick then weigh(s) end
  return s.can
end

local function announce(rec, job)
  if not job.aside then return end -- (idle: it just goes)
  local owner = locate.owner_player(rec)
  util.say(rec, {"", "Biters at the ", prototypes.entity[job.sally_what].localised_name, ": going, then back to: " .. tostring(job.aside.describe)},
    owner and owner.chat_color)
end

local function go(rec, s, n)
  local e = rec.entity
  local aside = rec.job and jobs.set_aside(rec, "sally")
  local job = clear_walk.hunt_job(s.position, n)
  -- (`defense = "evade"`: when it ends, what was set aside goes on. `urgent`: its robots being out doesn't hold it.)
  job.defense, job.aside, job.sally, job.sally_what, job.urgent, job.stage = "evade", aside, s.key, s.what, true, "sally_arm"
  job.describe = "hunting " .. n .. " biters at the " .. s.what .. " " .. serpent.line(util.pos(s.position))
  job.kind = "clear"
  rec.job = job
  engineer.halt(rec)
  jobs.log(rec, "sally", job)
  s.went, s.by, s.job, s.done = game.tick, rec.id, job, nil
  announce(rec, job)
  return e
end

-- Whether the autopilot leaves the place at `position` alone: somebody is on it, is about to be, or saw to it and nothing bit since.
function M.holds(surface, force, position)
  local s = (storage.sally or {})[key_of(surface, force, position)]
  if not s then return false end
  if running(s) then return true end
  if s.done and s.last <= s.done then return true end
  return not spent(s) and not s.done and can(s) ~= false -- (not known yet: the turrets wait)
end

-- Whether somebody goes to `entity` by itself (what the model is told of the bite).
function M.coming(entity)
  local s = (storage.sally or {})[key_of(entity.surface.index, entity.force.index, entity.position)]
  if not s then return false end
  return running(s) or (not spent(s) and wanted(s) and can(s) == true)
end

-- The hunt there is over without being fought: what was set aside for it goes on.
local function abandon(s)
  local rec = storage.engineers[s.by]
  rec.job = nil
  if not (rec.entity and rec.entity.valid) then return end
  engineer.halt(rec)
  if s.job.aside then jobs.resume(rec, s.job.aside) end
end

-- One place a pass: the due one with most at stake; the others wait for the next.
function M.tick()
  local all = storage.sally
  if not all then return end
  local first
  for key, s in pairs(all) do
    -- (A platform or a mod's surface can be deleted, a force merged away: whatever was to be done there is over.)
    if not (game.surfaces[s.surface] and game.forces[s.force]) then
      if running(s) then abandon(s) end
      all[key] = nil
    elseif game.tick - s.last > AGAIN then
      all[key] = nil
    elseif game.tick - s.last <= RECENT and not running(s) and not spent(s) and (not s.judged or game.tick - s.judged >= JUDGE_EVERY) then
      -- (What is at stake there: what of ours stands round it.)
      s.stake = game.surfaces[s.surface].count_entities_filtered{position = s.position, radius = 10, force = game.forces[s.force], limit = 50}
      if not first or s.stake > first.stake or (s.stake == first.stake and s.key < first.key) then first = s end
    end
  end
  if first then
    first.judged = game.tick
    if wanted(first) then
      local rec, n = weigh(first)
      if rec then go(rec, first, n) end
    end
  end
  if not next(all) then storage.sally, storage.sally_weighed = nil, nil end
end

defense.sally = M
ap_core.sally_holds = M.holds -- (the autopilot is loaded by combat: it can't require it back)
return M
