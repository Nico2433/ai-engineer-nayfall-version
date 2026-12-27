-- Which turrets guard a place of ours and which stand out in the open (left from a fight): a turret guards when something of
-- ours that works or stores stands near it today, or the places guarded (guard_places) say it holds one. What the engineer says of turrets comes from here
-- (defense status, find, pick_up, deconstruct), so it doesn't pack the base's guards as a fight's leftovers.
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local poles = require("scripts.knowledge.poles")
local copies = require("scripts.core.copy")
local places_guarded = require("scripts.knowledge.guard_places")

local M = {}

local COVER = 15 -- tiles: a turret this near a thing of ours stands by it
local PLACE = 32 -- what is this near a place already named is part of it
-- (Not poles, belts, pipes or walls: those run out to where nothing is.)
local WORKS = copies.shallow(poles.SOURCES)
for _, t in ipairs({"mining-drill", "furnace", "assembling-machine", "lab", "boiler", "accumulator", "offshore-pump",
    "rocket-silo", "roboport", "radar", "container", "logistic-container"}) do
  WORKS[#WORKS + 1] = t
end

local function name_of(thing)
  local ore = thing.type == "mining-drill" and thing.mining_target
  return ore and (ore.name .. " drills") or thing.name
end

-- What `turret` guards, {position, name}: the nearest thing of ours it stands by, else the guarded place it holds (what stood
-- there is gone, or it faces a nest; no name then); nil out in the open.
local function beside(turret)
  local best, best_d
  for _, x in ipairs(turret.surface.find_entities_filtered{force = turret.force, position = turret.position, radius = COVER, type = WORKS}) do
    local d = util.distance(x.position, turret.position)
    if not best_d or d < best_d then best, best_d = x, d end
  end
  if best then return {position = best.position, name = name_of(best)} end
  local place = places_guarded.holding(turret)
  return place and {position = place.position}
end

-- Adds `turret` to the place of `places` near `at`, or a new one.
local function add(places, turret, at, name)
  for _, p in ipairs(places) do
    if p.surface == turret.surface.name and util.distance(p.at, at) <= PLACE then
      p.n = p.n + 1
      return
    end
  end
  places[#places + 1] = {surface = turret.surface.name, at = util.pos(at), name = name, n = 1}
end

-- {places guarded, spots out in the open}, each {surface, at, name (a place's), n}.
function M.of(turrets)
  local guarded, open = {}, {}
  for _, t in ipairs(turrets) do
    local thing = t.valid and beside(t)
    if thing then add(guarded, t, thing.position, thing.name) elseif t.valid then add(open, t, t.position) end
  end
  return guarded, open
end

local function where(p) return "(" .. math.floor(p.at.x) .. "," .. math.floor(p.at.y) .. ")" end

local function list(places)
  local out = {}
  for _, p in ipairs(places) do out[#out + 1] = p.n .. " " .. (p.name and ("by the " .. p.name .. " at ") or "at ") .. where(p) end
  return table.concat(out, ", ")
end

-- The words for `turrets`: {guarding = ..., in_the_open = ...}, each nil when there are none.
function M.words(turrets)
  local guarded, open = M.of(turrets)
  return {
    guarding = #guarded > 0 and ("guarding the base: " .. list(guarded)) or nil,
    in_the_open = #open > 0 and ("by nothing of ours (put down for fights): " .. list(open)) or nil,
  }
end

-- The places left without a turret once those of `going` are taken (and what is marked for deconstruction); nil when none.
function M.left_bare(going)
  local gone, bare = {}, {}
  for _, t in ipairs(going) do gone[t.unit_number] = true end
  for _, t in ipairs(going) do
    local thing = arms.DEFENDER_SET[t.type] and beside(t)
    if thing then
      local covered = false
      for _, other in ipairs(arms.defenders(t.surface, t.force, thing.position, COVER)) do
        covered = covered or not (gone[other.unit_number] or other.to_be_deconstructed())
      end
      if not covered then add(bare, t, thing.position, thing.name) end
    end
  end
  if #bare == 0 then return nil end
  local out = {}
  for _, p in ipairs(bare) do out[#out + 1] = "the " .. (p.name or "guarded spot") .. " at " .. where(p) end
  return "no turret left guarding " .. table.concat(out, ", ") .. " (done as asked: tell your owner)"
end

return M
