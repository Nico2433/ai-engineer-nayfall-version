-- Something of ours bitten and the engineer can win: it sets its job aside, goes, kills, and goes back to it. The one owner of that
-- rule: the bites are noted here, the note to the model and the autopilot's turrets ask here.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local job_chain = require("scripts.core.job_chain")
local stopped = require("scripts.crew.stopped")
local jobs_policy = require("scripts.job.jobs_policy")
local gunproto = require("scripts.core.gun_proto")
local calm = require("scripts.knowledge.calm")
local arms = require("scripts.knowledge.arms")
local defense = require("scripts.combat.defense")
local calm = require("scripts.knowledge.calm")
local clear_estimate = require("scripts.combat.clear_estimate")
local match = require("scripts.combat.match")
local clear_walk = require("scripts.combat.clear_walk")

local CELL = 32                  -- bites this close are one place
local RECENT = 180               -- ticks: bites that stopped longer ago than this need nobody
local COVERED_AFTER = 240        -- where loaded turrets reach: only if the bites go on this long (seen at the next weighing)
local JUDGE_EVERY = 300          -- a place is weighed at most this often (it costs a few ms: one a tick)
local AGAIN = 2 * 3600           -- and not gone to again this soon, unless the last time killed something
local NEAR = 100                 -- tiles: nobody comes from farther
local RADIUS = 30                -- round the place: what is met, and no nest
local TURRET_REACH = 48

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

-- Whether `rec` may leave what it does for the place (`other`: what is bitten there is another player's). False with why, in the
-- words the model is told.
local function free(rec, s, other)
  local e = rec.entity
  if not (e and e.valid and e.surface.index == s.surface and e.force.index == s.force) then return false, "it isn't where I am" end
  -- (Hurt: it doesn't ask.)
  if e.health < e.max_health * 0.5 then return false, "I'm hurt" end
  local job = rec.job
  if not jobs.may_break(rec, "sally", other) then
    if stopped.holds(rec, "sally") then return false, "I was stopped, and until a new message or Autopilot turned on I only do what I'm asked" end
    if rec.defense and rec.defense.kit_on == false then return false, "my own errands are switched off (defense kit)" end
    if locate.aboard(rec) or e.vehicle then return false, "I'm aboard a vehicle" end
    return false, (other and "it's another player's and " or "") .. "I'm busy" .. (job and job.describe and (": " .. tostring(job.describe)) or "")
  end
  local far = util.distance(e.position, s.position)
  -- (Out on an errand of its own that says where it set out from: that near the place it comes back too, where the way isn't death.)
  local from = job and job.errand_from
  if far > NEAR and not (from and util.distance(from, s.position) <= NEAR and calm.walk(e, s.position) ~= "death") then return false, "it's " .. math.floor(far) .. " tiles off and I go " .. NEAR .. " at most" end
  if job and job.kind == "follow" then
    local them = jobs_policy.person(rec, job.player)
    if not (them and them.surface.index == s.surface and util.distance(them.position, s.position) <= NEAR) then
      return false, "I'm following someone who isn't near it"
    end
  end
  return true
end

-- The one who goes, or nil: nobody free, no win, a nest there. The player's own engineer first, another's only when idle.
local function pick(s)
  local surface, force = game.surfaces[s.surface], game.forces[s.force]
  if not (surface and force) or enemies.any_near(surface, force, s.position, RADIUS, enemies.BASE_TYPES) then return nil end
  local best, best_rank, units
  util.each_engineer("the sally look", function(rec)
    local own = s.user == nil or rec.owner == s.user
    if free(rec, s, not own) then
      units = units or clear_estimate.fired_at(rec.entity, clear_estimate.roamers(rec.entity, s.position, RADIUS))
      if #units == 0 then return true end
      local rank = util.distance(rec.entity.position, s.position) + (own and 0 or 10000)
      if (not best or rank < best_rank) and match.meets(rec, units, "apart") and calm.walk(rec.entity, s.position) ~= "death" then best, best_rank = rec, rank end
    end
  end)
  return best, units and #units or 0
end

-- Not left to the turrets that reach it: none do, or the bites have gone on.
local function wanted(s) return s.last - s.first >= COVERED_AFTER or not covered(s) end

local function running(s)
  local rec = s.by and storage.engineers[s.by]
  -- (A hunt set aside, by a retreat or a reaction, is still on it.)
  return rec ~= nil and s.job ~= nil and job_chain.find(rec, function(job) return job == s.job end) ~= nil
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
  local job = clear_walk.hunt_job(s.position, n)
  -- (`defense = "sally"`: an errand of its own, nobody's order. `urgent`: its robots being out doesn't hold it.)
  job.defense, job.sally, job.sally_what, job.urgent, job.stage = "sally", s.key, s.what, true, "sally_arm"
  job.describe = "hunting " .. n .. " biters at the " .. s.what .. " " .. serpent.line(util.pos(s.position))
  -- (What bites there, not what lives at a nest farther off: that one ended the hunt as "a survivor that ran to its nest".)
  job.kind, job.hunt_radius = "clear", RADIUS
  jobs.over(rec, "sally", job)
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

-- The hunt noted for where `entity` stands, if any.
local function hunt_at(entity)
  return (storage.sally or {})[key_of(entity.surface.index, entity.force.index, entity.position)]
end
-- Whether somebody goes to `entity` by itself (what the model is told of the bite).
function M.coming(entity)
  local s = hunt_at(entity)
  if not s then return false end
  return running(s) or (not spent(s) and wanted(s) and can(s) == true)
end

-- Why `rec` doesn't go by itself to `entity`, for the note that says it could take them; nil: nothing of its own keeps it (the
-- turrets there get their while first).
function M.why_not(rec, entity)
  local s = hunt_at(entity)
  if not s then return nil end
  local ok, why = free(rec, s, not (s.user == nil or rec.owner == s.user))
  if not ok then return why end
  if spent(s) then return "I went there a moment ago and killed nothing" end
  return nil
end

-- The hunt there is over without being fought: what was set aside for it goes on.
local function abandon(s)
  jobs.abandon(storage.engineers[s.by])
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
return M
