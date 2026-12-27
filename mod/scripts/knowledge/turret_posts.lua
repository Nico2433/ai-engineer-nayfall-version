-- Which turrets guard a place of ours and which stand out in the open (left from a fight), told from what stands today: a
-- turret guards when something of ours that works or stores is near it. What the engineer says of turrets comes from here
-- (defense status, find, pick_up, deconstruct), so it doesn't pack the base's guards as a fight's leftovers.
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local poles = require("scripts.knowledge.poles")
local copies = require("scripts.core.copy")

local M = {}

local COVER = 15 -- tiles: a turret this near a thing of ours stands by it
local PLACE = 32 -- what is this near a place already named is part of it
-- (Not poles, belts, pipes or walls: those run out to where nothing is.)
local WORKS = copies.shallow(poles.SOURCES)
for _, t in ipairs({"mining-drill", "furnace", "assembling-machine", "lab", "boiler", "accumulator", "offshore-pump",
    "rocket-silo", "roboport", "radar", "container", "logistic-container"}) do
  WORKS[#WORKS + 1] = t
end

-- The nearest thing of ours that `turret` stands by; nil out in the open.
local function beside(turret)
  local best, best_d
  for _, x in ipairs(turret.surface.find_entities_filtered{force = turret.force, position = turret.position, radius = COVER, type = WORKS}) do
    local d = util.distance(x.position, turret.position)
    if not best_d or d < best_d then best, best_d = x, d end
  end
  return best
end

local function name_of(thing)
  local ore = thing.type == "mining-drill" and thing.mining_target
  return ore and (ore.name .. " drills") or thing.name
end

-- What names a place: what matters most there, machines and drills before labs and power, before chests. (Poles and pipes
-- are no part of one.)
local RANK = {["mining-drill"] = 1, furnace = 1, ["assembling-machine"] = 1, ["rocket-silo"] = 1, container = 3,
  ["logistic-container"] = 3}

local function by_unit(a, b) return a.unit_number < b.unit_number end

-- Sets the place's name, and the spot it is said to be at: the thing of the highest rank by any of its turrets, the
-- nearest to its middle among equals.
local function call(place)
  local best, rank, near
  for _, t in ipairs(place.turrets) do
    for _, x in ipairs(t.surface.find_entities_filtered{force = t.force, position = t.position, radius = COVER, type = WORKS}) do
      local r, d = RANK[x.type] or 2, util.distance(x.position, place.anchor)
      if not best or r < rank or r == rank and (d < near or d == near and x.unit_number < best.unit_number) then
        best, rank, near = x, r, d
      end
    end
  end
  place.at, place.name = util.pos(best and best.position or place.anchor), best and name_of(best)
end

-- The places the turrets of `force` on `surface` guard, from all of them, so that a place has one name whichever are asked
-- about: every turret, and by unit number the place it guards.
local function places_of(surface, force)
  local all = surface.find_entities_filtered{force = force, type = arms.DEFENDER_TYPES}
  table.sort(all, by_unit)
  local places, of = {}, {}
  for _, t in ipairs(all) do
    local thing = beside(t)
    if thing then
      local place
      for _, p in ipairs(places) do
        if util.distance(p.anchor, thing.position) <= PLACE then place = p; break end
      end
      if not place then
        place = {anchor = thing.position, turrets = {}}
        places[#places + 1] = place
      end
      place.turrets[#place.turrets + 1] = t
      of[t.unit_number] = place
    end
  end
  for _, p in ipairs(places) do call(p) end
  return all, of
end

-- Counts one of `turret` for `place` into `list`.
local function count(list, seen, place)
  if not seen[place] then
    seen[place] = {at = place.at, name = place.name, n = 0}
    list[#list + 1] = seen[place]
  end
  seen[place].n = seen[place].n + 1
end

-- {places guarded, spots out in the open}, each {at, name (a place's), n}.
function M.of(turrets)
  local guarded, open, seen, known = {}, {}, {}, {}
  for _, t in ipairs(turrets) do
    if t.valid then
      local key = t.surface.name .. ":" .. t.force.name
      if not known[key] then known[key] = select(2, places_of(t.surface, t.force)) end
      local place = known[key][t.unit_number]
      if place then
        count(guarded, seen, place)
      else
        local spot
        for _, p in ipairs(open) do
          if p.surface == t.surface.name and util.distance(p.at, t.position) <= PLACE then spot = p; break end
        end
        if spot then spot.n = spot.n + 1 else open[#open + 1] = {surface = t.surface.name, at = util.pos(t.position), n = 1} end
      end
    end
  end
  return guarded, open
end

local function where(p) return "(" .. math.floor(p.at.x) .. "," .. math.floor(p.at.y) .. ")" end

local function list(places)
  local out = {}
  for _, p in ipairs(places) do out[#out + 1] = p.n .. " " .. (p.name and ("by the " .. p.name .. " at ") or "at ") .. where(p) end
  return table.concat(out, ", ")
end

-- What else of `asker`'s force guards where it is: the loaded turrets that aren't among `turrets`, whoever put them down.
local function others(turrets, asker)
  local mine = {}
  for _, t in ipairs(turrets) do if t.valid then mine[t.unit_number] = true end end
  local all, of = places_of(asker.surface, asker.force)
  local out, seen, n = {}, {}, 0
  for _, t in ipairs(all) do
    local place = not mine[t.unit_number] and of[t.unit_number]
    if place and arms.can_fire(t) then
      count(out, seen, place)
      n = n + 1
    end
  end
  return n > 0 and (n .. " more, not mine: " .. list(out)) or nil
end

-- The words for `turrets` (the asker's own), {guarding, in_the_open}, and for the rest of the force's where `asker`
-- (the engineer's entity) is, {others}; each nil when there are none.
function M.words(turrets, asker)
  local guarded, open = M.of(turrets)
  return {
    guarding = #guarded > 0 and ("guarding the base: " .. list(guarded)) or nil,
    in_the_open = #open > 0 and ("by nothing of ours (put down for fights): " .. list(open)) or nil,
    others = others(turrets, asker),
  }
end

-- The places left without a turret once those of `going` are taken (and what is marked for deconstruction); nil when none.
function M.left_bare(going)
  local gone, bare, seen = {}, {}, {}
  for _, t in ipairs(going) do
    if t.unit_number then gone[t.unit_number] = true end -- (a tree, a rock and what lies on the ground have none)
  end
  local function stays(other) return not (gone[other.unit_number] or other.to_be_deconstructed()) end
  local known = {}
  for _, t in ipairs(going) do
    local thing = arms.DEFENDER_SET[t.type] and beside(t)
    if thing then
      local key = t.surface.name .. ":" .. t.force.name
      if not known[key] then known[key] = select(2, places_of(t.surface, t.force)) end
      local place = known[key][t.unit_number]
      local covered = false
      for _, other in ipairs(arms.defenders(t.surface, t.force, thing.position, COVER)) do
        covered = covered or stays(other)
      end
      -- (Nor is a place left bare while a loaded turret of it stands.)
      for _, other in ipairs(place.turrets) do covered = covered or stays(other) and arms.can_fire(other) end
      if not covered then count(bare, seen, place) end
    end
  end
  if #bare == 0 then return nil end
  local out = {}
  for _, p in ipairs(bare) do out[#out + 1] = "the " .. (p.name or "guarded spot") .. " at " .. where(p) end
  return "no turret left guarding " .. table.concat(out, ", ") .. " (done as asked: tell your owner)"
end

return M
