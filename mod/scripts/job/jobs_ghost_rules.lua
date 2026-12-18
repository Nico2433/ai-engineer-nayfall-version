-- Job part, ghost rules: which ghosts the build job may take, their items, footprint, refusals.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.production.site")
local compat = require("scripts.compat.loader")
local jobs_walking = require("scripts.job.jobs_walking")
local check_safe = jobs_walking.check_safe
local jobs_policy = require("scripts.job.jobs_policy")
local home_of = jobs_policy.home_of

local P = {}

---------------------------------------------------------------------------
-- Ghosts (the build_ghosts tool): planned buildings and tiles of the engineer's force, from a pasted
-- blueprint or a planner mod, built like a player would: the item that places each one is got (held,
-- crafted, the engineer's own chests, gathered: autopilot's get_items through M.get_items, set by
-- tools.lua), then the ghost is revived, which keeps its direction, quality and settings (recipe, filters).
-- Only ghosts placed by the owner, a player who may talk to this engineer, or no player (last_user nil: a
-- script's or planner's ghost, or one whose player was removed from the save); never in a tower's planting
-- area, a goal's area, or where it would freeze without heat: those are reported. Each ghost is checked when
-- its turn comes (at most GHOST_CHECKS a tick), so a big blueprint never stalls a tick.

local GHOST_TYPES = {"entity-ghost", "tile-ghost"}
M.GHOST_TYPES = GHOST_TYPES

local GHOST_WAIT = 2 * 60 * 60     -- waiting this long for an item with nothing to do about it: skip its ghosts

local GHOST_TICKS = 5 * 60 * 60    -- one ghost taking longer than this (getting its item, walking): its item skipped

local GHOST_MAKING = 3 * 60 * 60   -- one job getting an item (a mine, a steps trip) running longer: its item skipped

local GHOST_JOB_TICKS = 30 * 60 * 60 -- the whole job: past this it ends with what's done (the rest left)

local GHOST_TRIES = 12             -- jobs to get an item without building any ghost of it: skipped

local GHOST_RETRY = 60             -- waiting (smelting, drills): look again this many ticks later

local GHOST_CHECKS = 20            -- ghosts checked (and skipped) at most a tick

-- Whether the engineer may build `ghost` for its owner: last_user nil (a script or planner mod's ghost, or
-- a player no longer in the save), the owner, or a player allowed to talk to this engineer (util.may_talk).
function M.ghost_allowed(rec, ghost, by_player)
  local user = ghost.last_user
  if not user then return true end
  if not by_player then return util.may_use(rec, user) end
  local index = user.index
  if by_player[index] == nil then by_player[index] = not not util.may_use(rec, user) end
  return by_player[index]
end

-- The item (name, count) that places a ghost, or nil.
function M.ghost_item(ghost)
  local place = ghost.ghost_prototype.items_to_place_this
  local first = place and place[1]
  return first and first.name, first and (first.count or 1)
end

local function ghost_foot(ghost)
  local p = ghost.position
  if ghost.type == "entity-ghost" then
    return site.footprint(ghost.ghost_prototype, p, util.direction_index(ghost.direction) or 0)
  end
  return {left_top = {x = p.x - 0.45, y = p.y - 0.45}, right_bottom = {x = p.x + 0.45, y = p.y + 0.45}}
end

-- The goal reservation the ghost is in (goals.reservation), read live, or nil.
function M.ghost_reserved(rec, ghost)
  return goals.reservation(rec, rec.entity.surface.name, ghost_foot(ghost))
end

-- Why a ghost can't be built here whatever the engineer holds (owner's intent and the planet), else nil.
-- `job.safe`: check_safe per chunk.
local function ghost_refusal(rec, job, ghost)
  if not M.ghost_allowed(rec, ghost) then return "placed by a player who can't use this engineer" end
  local e, p = rec.entity, ghost.position
  if not M.ghost_item(ghost) then return "no item places it" end
  local reserved = M.ghost_reserved(rec, ghost)
  if reserved then return reserved.why end
  if ghost.type == "entity-ghost" then
    local proto, dir = ghost.ghost_prototype, util.direction_index(ghost.direction) or 0
    if site.tower_refusal(e.surface, e.force, proto.name, p, dir) then return "in an agricultural tower's planting area" end
    if site.needs_heat(e.surface, proto) and not site.warm(e.surface, proto.name, p, dir)
        and not compat.heats(e.surface, proto.name, p) then
      return "it would freeze there: no heat source reaches it"
    end
  end
  local chunk = math.floor(p.x / 32) .. "," .. math.floor(p.y / 32)
  if job.safe[chunk] == nil then job.safe[chunk] = pcall(check_safe, rec, {x = math.floor(p.x / 32) * 32 + 16, y = math.floor(p.y / 32) * 32 + 16}) end
  if not job.safe[chunk] then return "too dangerous there (enemies)" end
end

-- `n` of `item` (normal quality) can't be had here: why (an import names who can bring it), else nil.
local function ghost_unobtainable(rec, item, n, ctx)
  local note = M.import_note and M.import_note(rec, item, n)
  if note then return note end
  local e = rec.entity
  ctx.reach = ctx.reach or reach.context(e.force, e.surface, home_of(rec))
  if not reach.makeable(ctx.reach, item) then return "no " .. item .. " to be had here (not makeable or found near home)" end
end

P.GHOST_CHECKS = GHOST_CHECKS
P.GHOST_JOB_TICKS = GHOST_JOB_TICKS
P.GHOST_MAKING = GHOST_MAKING
P.GHOST_RETRY = GHOST_RETRY
P.GHOST_TICKS = GHOST_TICKS
P.GHOST_TRIES = GHOST_TRIES
P.GHOST_TYPES = GHOST_TYPES
P.GHOST_WAIT = GHOST_WAIT
P.ghost_refusal = ghost_refusal
P.ghost_unobtainable = ghost_unobtainable

return P
