-- Lightning (Fulgora, and any modded planet with it): at night a character in the open is struck, and a few strikes close together
-- kill it (found by a test: hand-gathering scrap 185 tiles from home). What it does about it:
--   * working in the open at night, it puts a lightning rod beside itself (one it carries, or one it can craft from what it has);
--   * struck with no rod to be had, it sets its job aside, walks under the nearest lightning attractor, heals and goes on.
-- Coverage is the attractor's own range (prototype); which planets have lightning is copied from the data stage.
local util = require("scripts.core.util")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local build_site = require("scripts.job.build_site")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.job.crafts")
local proto = require("scripts.core.proto")
local M = {}

local LOOK = 64          -- attractors looked for around a spot (no attractor reaches farther)
local SHELTER_LIMIT = 3 * 3600
local HEALED = 0.9
M.KIT_RODS = 2           -- rods the kit carries where lightning strikes
local QUIET = 600        -- ticks without a strike before going back to work

function M.stormy(surface)
  local md = prototypes.mod_data["ai-engineer-storms"]
  local planet = surface.planet and surface.planet.name
  return md ~= nil and planet ~= nil and md.data[planet] ~= nil
end

-- Lightning strikes in the dark half: between dusk and dawn (daytime 0 is noon).
function M.night(surface)
  local t = surface.daytime
  return t >= surface.dusk and t <= surface.dawn
end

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
  -- (The rod stays: off claimed ground, unless there is no room for it anywhere else.)
  local claimed = claims.claimed_in(rec, geometry.box_around(e.position, 8))
  for _, avoid in ipairs({claimed, false}) do
    for _, r in ipairs({2, 3, 4, 5}) do
      for _, o in ipairs({{1, 0}, {0, 1}, {-1, 0}, {0, -1}, {1, 1}, {-1, 1}, {-1, -1}, {1, -1}}) do
        local p = {x = math.floor(e.position.x + o[1] * r) + 0.5, y = math.floor(e.position.y + o[2] * r) + 0.5}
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

local function nearest_attractor(e)
  local best, best_d
  for _, a in ipairs(e.surface.find_entities_filtered{type = "lightning-attractor"}) do
    local d = util.distance(a.position, e.position)
    if not best_d or d < best_d or (d == best_d and (a.unit_number or 0) < (best.unit_number or 0)) then best, best_d = a, d end
  end
  return best, best_d
end

jobs.kinds.shelter = {
  start = function(_, args) return args end,
  tick = function(rec, job)
    local e = rec.entity
    local surface = e.surface
    local covered = job.covered
    if game.tick % 30 == 0 or covered == nil then
      covered = M.covered(surface, e.position)
      job.covered = covered
    end
    if game.tick - job.started > SHELTER_LIMIT or not M.night(surface) then return {sheltered = covered, health = math.floor(e.health)} end
    if not covered then
      -- A rod beats a walk.
      if M.put_rod(rec) then job.covered = nil; return nil end
      if start_crafting_rod(rec) then return nil end
      if not job.current then
        local a = nearest_attractor(e)
        if not a then
          if game.tick - job.struck > QUIET then return {sheltered = false, note = "no lightning rod and no attractor on this surface"} end
          return nil
        end
        local ok, walk = pcall(jobs.kinds.walk.start, rec, {x = a.position.x, y = a.position.y})
        if not ok then
          util.unexpected("walking out of a storm", walk)
          return {sheltered = false, note = util.words(walk)}
        end
        job.current = walk
        job.describe = "sheltering from lightning under the " .. a.name .. " at " .. serpent.line(util.pos(a.position))
      end
      local ok, done = pcall(jobs.kinds.walk.tick, rec, job.current)
      if not ok then
        util.unexpected("walking out of a storm", done)
        return {sheltered = false, note = util.words(done)}
      end
      if done then job.current = nil end
      return nil
    end
    if job.current then
      job.current = nil
      engineer.halt(rec)
    end
    if e.health >= e.max_health * HEALED and game.tick - job.struck > QUIET then return {sheltered = true, health = math.floor(e.health)} end
    return nil
  end,
}

-- A strike on the engineer (control.lua's damage handler, only where the surface has lightning).
function M.struck(character)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character and not e.vehicle then
      rec.storm = rec.storm or {}
      rec.storm.struck = game.tick
      rec.storm.strikes = (rec.storm.strikes or 0) + 1
      if M.covered(e.surface, e.position) or M.put_rod(rec) then return end
      if rec.job and rec.job.kind == "shelter" then
        rec.job.struck = game.tick
      elseif not (rec.job and rec.job.kind == "evade") then
        jobs.over(rec, "shelter", {kind = "shelter", defense = "evade", started = game.tick, struck = game.tick,
          describe = "struck by lightning: taking shelter"})
      end
      if game.tick - (rec.storm.told or -3600) >= 3600 then
        rec.storm.told = game.tick
        local guns = e.get_inventory(defines.inventory.character_guns)
        util.emit(rec.id, "engineer_attacked", {attacker = "lightning", health = math.floor(e.health), max_health = math.floor(e.max_health),
          position = util.pos(e.position), attackers = 0, reaction = "sheltering", armed = guns and not guns.is_empty() or false,
          note = "Lightning at night: putting up a lightning rod or going under one; the current job waits and goes on afterwards."})
      end
    end
  end
end

-- Before being struck: working in the open at night, it puts up a rod beside itself.
function M.tick(rec, e)
  if e.vehicle or not M.stormy(e.surface) or not M.night(e.surface) then return end
  if rec.job and (rec.job.kind == "shelter" or rec.job.kind == "evade") then return end
  if e.walking_state.walking or M.covered(e.surface, e.position) then return end
  if not M.put_rod(rec) and not rec.job then start_crafting_rod(rec) end
end

return M
