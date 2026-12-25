-- Lightning (Fulgora, and any modded planet with it): at night a character in the open is struck, and a few strikes close together
-- kill it. Healthy, it goes on working through it; what it does about it:
--   * its kit has a rod or two there (kit_stock.lua `rods`), and working in the open while lightning strikes it puts one beside itself;
--   * hurt while it strikes - by a bolt or anything else - it sets its job aside and takes cover until healed: a rod in hand goes up,
--     where there is ground for it, else it walks under the nearest attractor within REACH, else it stays where it is and makes a rod if it can.
-- Coverage is the attractor's own range (prototype); which planets have lightning, and when, is copied from the data stage.
local util = require("scripts.core.util")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local build_site = require("scripts.job.build_site")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.job.crafts")
local proto = require("scripts.core.proto")
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local M = {}

local LOOK = 64          -- attractors looked for around a spot (no attractor reaches farther)
local REACH = 100        -- how far it walks to one when hurt: a longer way is in the open for as long as healing takes
local SHELTER_LIMIT = 3 * 3600
local HURT, HEALED = 0.7, 0.9 -- of its health: below the first (a bolt takes 0.4) it takes cover, from the second it goes on
local NO_WAY = 1800      -- ticks before a shelter it couldn't walk to is tried again
M.KIT_RODS = 2           -- rods the kit carries where lightning strikes
local QUIET = 600        -- ticks without a strike before going back to work
local OPEN_WALK = 30     -- tiles: further than this with no rod in hand is better walked after dawn

local function lightning(surface)
  local md = prototypes.mod_data["ai-engineer-storms"]
  local planet = surface.planet and surface.planet.name
  return md and planet and md.data[planet] or nil
end
function M.stormy(surface) return lightning(surface) ~= nil end

-- Whether lightning strikes now: in the dark half, between dusk and dawn (daytime 0 is noon), unless its planet has it otherwise.
function M.strikes(surface)
  local l, t = lightning(surface), surface.daytime
  if not l then return false end
  if t >= surface.dusk and t <= surface.dawn then return l.night > 0 end
  return l.day > 0
end

-- Whether a walk of its own from where `e` stands to `to` had better wait for dawn: lightning strikes now and stops by day,
-- there is no rod in hand, and the way is a long one.
function M.waits_for_dawn(e, to)
  local l = lightning(e.surface)
  if not (l and l.day == 0 and M.strikes(e.surface)) or util.distance(e.position, to) <= OPEN_WALK then return false end
  for _, name in ipairs(M.rod_items()) do
    if e.get_item_count(name) > 0 then return false end
  end
  return true
end

local function hurt(e) return e.health < e.max_health * HURT end

function M.covered(surface, position)
  for _, a in ipairs(surface.find_entities_filtered{position = position, radius = LOOK, type = "lightning-attractor"}) do
    if util.distance(a.position, position) <= a.prototype.get_attraction_range_elongation(a.quality) then return true end
  end
  return false
end

local items
function M.rod_items()
  if not items then
    items = proto.item_names(function(_, placed) return placed and placed.type == "lightning-attractor" end)
  end
  return items
end

function M.is_rod(name)
  local placed = prototypes.item[name] and prototypes.item[name].place_result
  return placed ~= nil and placed.type == "lightning-attractor"
end

local function held_rod(e)
  for _, name in ipairs(M.rod_items()) do
    if e.get_item_count(name) > 0 then return name end
  end
end

-- The rod for the kit where lightning strikes: one it holds, else one it can make by hand (a collector is a machine's work), or nil.
function M.kit_rod(e)
  if not M.stormy(e.surface) then return nil end
  local held = held_rod(e)
  if held then return held end
  for _, name in ipairs(M.rod_items()) do
    if handcraft.can(e, name) then return name end
  end
end

local function craftable_rod(rec)
  for _, name in ipairs(M.rod_items()) do
    if crafts.available(rec, name, "care") > 0 then return name end
  end
end

-- Puts a held attractor beside the engineer, near enough to cover it.
function M.put_rod(rec)
  local e = rec.entity
  local item = held_rod(e)
  if not item then return false end
  local proto = prototypes.item[item].place_result
  local spots = {}
  for _, r in ipairs({2, 3, 4, 5}) do
    for _, o in ipairs({{1, 0}, {0, 1}, {-1, 0}, {0, -1}, {1, 1}, {-1, 1}, {-1, -1}, {1, -1}}) do
      spots[#spots + 1] = {x = math.floor(e.position.x + o[1] * r) + 0.5, y = math.floor(e.position.y + o[2] * r) + 0.5}
    end
  end
  -- (Among ruins, or by the oil: the nearest free place it can build at.)
  spots[#spots + 1] = e.surface.find_non_colliding_position(proto.name, e.position, e.build_distance - 1, 0.5, true)
  -- (The rod stays: off claimed ground, unless there is no room for it anywhere else.)
  local claimed = claims.claimed_in(rec, geometry.box_around(e.position, e.build_distance + 1))
  for _, avoid in ipairs({claimed, false}) do
    for _, p in ipairs(spots) do
      if not (avoid and avoid(proto, p)) and util.can_build(e.surface, e.force, proto.name, p, 0) then
        local rod = build_site.place(rec, {name = proto.name, position = p, force = e.force}, {item = item})
        if rod then
          if not avoid and claimed(proto, p) then claims.say_taken(rec, proto.name, p) end
          rec.storm = rec.storm or {}
          rec.storm.rods = (rec.storm.rods or 0) + 1
          return true
        end
      end
    end
  end
  return false
end

-- Whether a rod is being made for it now (or has just been ordered).
local function start_crafting_rod(rec)
  for _, name in ipairs(M.rod_items()) do
    -- (Waiting behind a craft that can't be interrupted, it doesn't keep the engineer out in the storm.)
    if crafts.pending(rec, name) then return crafts.running(rec, name) end
  end
  local name = craftable_rod(rec)
  if not name then return false end
  crafts.order(rec, {recipe = name, count = 1, by = "care", quiet = true}) -- (survival: allowed while automatic crafting is stopped)
  return crafts.running(rec, name)
end

-- The nearest cover within REACH: an attractor or, with a rod in hand, ground it can go up on. Returns where, and what it is.
local function cover(e)
  local best, best_d, what
  for _, a in ipairs(e.surface.find_entities_filtered{position = e.position, radius = REACH, type = "lightning-attractor"}) do
    local d = util.distance(a.position, e.position)
    if not best_d or d < best_d or (d == best_d and (a.unit_number or 0) < (best.unit_number or 0)) then best, best_d = a, d end
  end
  if best then best, what = best.position, "under the " .. best.name end
  local rod = held_rod(e)
  local ground = rod and e.surface.find_non_colliding_position(prototypes.item[rod].place_result.name, e.position, best_d or REACH, 1, true)
  if ground then return ground, "by a rod of mine" end
  return best, what
end

-- The walk to cover can't be made: said to the log, and not tried again at once.
local function no_way(rec, err)
  util.unexpected("walking out of a storm", err)
  rec.storm = rec.storm or {}
  rec.storm.no_way = game.tick + NO_WAY
  return {sheltered = false, note = util.words(err)}
end

jobs.kinds.shelter = {
  start = function(_, args) return args end,
  tick = function(rec, job)
    local e = rec.entity
    local surface = e.surface
    local covered = job.covered
    local looked = game.tick % 30 == 0 or covered == nil
    if looked then
      covered = M.covered(surface, e.position)
      job.covered = covered
    end
    if game.tick - job.started > SHELTER_LIMIT or not M.strikes(surface) then return {sheltered = covered, health = math.floor(e.health)} end
    if not covered then
      -- A rod in hand beats a walk, a walk beats making one out in the storm. (Looked for every half second: also on the way.)
      if looked and M.put_rod(rec) then job.covered = nil; return nil end
      local at, what
      if looked and not job.current then at, what = cover(e) end
      if at then
        local ok, walk = pcall(jobs.kinds.walk.start, rec, {x = at.x, y = at.y})
        if not ok then return no_way(rec, walk) end
        job.current = walk
        job.describe = "sheltering from lightning " .. what .. " at " .. serpent.line(util.pos(at))
      end
      if job.current then
        local ok, done = pcall(jobs.kinds.walk.tick, rec, job.current)
        if not ok then return no_way(rec, done) end
        if done then job.current = nil end
        return nil
      end
      -- (Nothing in reach to go under: it stays where it is until healed, and makes a rod there if it can.)
      if looked and not start_crafting_rod(rec) then
        job.describe = "hurt, with lightning about and nothing to go under in reach: healing before I go on"
      end
    elseif job.current then
      job.current = nil
      engineer.halt(rec)
    end
    if e.health >= e.max_health * HEALED and game.tick - (job.struck or -QUIET) > QUIET then return {sheltered = covered, health = math.floor(e.health)} end
    return nil
  end,
}

-- Hurt while lightning strikes: what it does waits until it is healed, under cover. (Not while it flees or fights: that comes first.)
local function shelter(rec, struck)
  local job = rec.job
  if job and job.kind == "shelter" then
    job.struck = struck or job.struck
  elseif jobs.may_break(rec, "storm") then
    jobs.over(rec, "shelter", {kind = "shelter", defense = "evade", started = game.tick, struck = struck,
      describe = struck and "struck by lightning: taking shelter" or "hurt, with lightning about: taking shelter until healed"})
  else return false end
  return true
end

-- A strike on the engineer (control.lua's damage handler, only where the surface has lightning).
function M.struck(character)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character and not e.vehicle then
      rec.storm = rec.storm or {}
      rec.storm.struck = game.tick
      rec.storm.strikes = (rec.storm.strikes or 0) + 1
      -- (Its shields or armor took it: it goes on.)
      if not hurt(e) then return end
      if not shelter(rec, game.tick) then return end
      if game.tick - (rec.storm.told or -3600) >= 3600 then
        rec.storm.told = game.tick
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "engineer_attacked", {attacker = "lightning", health = math.floor(e.health), max_health = math.floor(e.max_health),
          position = util.pos(e.position), attackers = 0, reaction = "sheltering", armed = guns and not guns.is_empty() or false,
          note = "Lightning: putting up a lightning rod or going under one until I'm healed; the current job waits and goes on afterwards."})
      end
    end
  end
end

-- Hurt, it takes cover; healthy and working in the open while lightning strikes, it puts up a rod beside itself and goes on.
function M.tick(rec, e)
  if e.vehicle or not M.strikes(e.surface) then return end
  if rec.job and (rec.job.kind == "shelter" or rec.job.kind == "evade") then return end
  if hurt(e) and game.tick >= (rec.storm and rec.storm.no_way or 0) and not enemies.any_near(e.surface, e.force, e.position, 40, enemies.ROAMING_TYPES) then
    shelter(rec)
    return
  end
  if e.walking_state.walking or M.covered(e.surface, e.position) then return end
  if not M.put_rod(rec) and not rec.job then start_crafting_rod(rec) end
end

return M
