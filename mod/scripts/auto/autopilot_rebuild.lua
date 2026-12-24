-- What enemies destroyed of keep-busy's own works (ore lines, coal belt, power plant, labs, their poles) is put back, before anything
-- new is built. production/parts.lua knows what is down and who took it: what a player took out by hand stays out, and is said once.
-- Poles, the plant and what brings it coal go first, a trip at a time. A part whose spot something else of the engineer's has taken
-- meanwhile isn't tried over and over: a pole goes up beside it, anything else is left out and said.

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local danger = require("scripts.combat.danger")
local parts = require("scripts.production.parts")
local by_type = require("scripts.core.built")
local ap_core = require("scripts.auto.autopilot_core")
local ap_place = require("scripts.auto.autopilot_place")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local ap_steam = require("scripts.auto.autopilot_steam")
local ap_coal = require("scripts.auto.autopilot_coal")
local ap_science = require("scripts.auto.autopilot_science")
local P = {}

local TRIP = 20 -- parts a trip (a steps job's most)
-- What everything else runs on. (A belt that carried fuel goes with them, `part.fuel`, and the coal belt as planned.)
local POWER = {["electric-pole"] = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, boiler = true, generator = true}

-- The works of a save from before they were kept: the engineer's own standing parts of what was planned, and, once the starting base has
-- stood whole, what is missing of it where nothing else stays. (Poles on the way to them are in no plan, and a boiler row planned may
-- never have been built: of those all that stand and are no goal's.)
local function adopt(rec)
  local s, e = ap_core.state(rec), rec.entity
  local works = {works = true, status = "BUILT", owner = rec.id, surface = e.surface.name, parts = {}}
  s.works = works
  local plan, coal, lab = s.ore_plan, s.coal_line, s.lab_spot
  local function take(places, whole)
    for _, pl in ipairs(places or {}) do
      local ent = util.standing(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position)
      if ent then
        if (rec.built or {})[ent.unit_number] then parts.bind(rec.id, works, ent) end
      elseif whole and not ap_footprint.taken(rec, {pl[1], pl[2].position, pl[2].direction}) then
        parts.plan(rec.id, works, pl)
      end
    end
  end
  take(s.plant and s.plant.boiler and ap_steam.first_places(s.plant), s.done_told)
  take(coal and ap_coal.coal_places(coal), s.done_told and not s.skipped.coal_belt)
  take(lab and ap_science.lab_places(lab), s.done_told)
  take(plan and plan.places, plan and plan.done)
  take(s.science_spot and s.science_spot.places) -- (built or not by its own count)
  for unit, x in pairs(by_type.here(rec)) do
    if x.valid and POWER[x.type] and not (storage.parts and storage.parts.units[unit]) then parts.bind(rec.id, works, x) end
  end
  return works
end

-- The tiles of what brings the plant its coal.
local function coal_tiles(s)
  local out = {}
  for _, pl in ipairs(s.coal_line and ap_coal.coal_places(s.coal_line) or {}) do out[parts.tile_key(pl[2].position)] = true end
  return out
end

-- Of `places` those the engineer holds the item of: what is there goes up without waiting for the rest.
local function held(e, places)
  local out, left = {}, {}
  for _, pl in ipairs(places) do
    local item = pl[1]
    left[item] = left[item] or e.get_item_count(item)
    if left[item] > 0 then out[#out + 1], left[item] = pl, left[item] - 1 end
  end
  return #out > 0 and out or nil
end

-- One trip for `places`, nearest first: the action, or nil and why it waits.
local function trip(rec, w, places)
  table.sort(places, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.key < b.key
  end)
  for i = #places, TRIP + 1, -1 do places[i] = nil end
  local action, waiting, steps = ap_place.place_all(rec, w, places, nil, "rebuilding")
  if not steps then return action, waiting end
  steps = ap_footprint.clear_way(rec, steps, places)
  for i = #steps, TRIP + 1, -1 do steps[i] = nil end
  return {kind = "steps", args = {steps = steps}, describe = "putting back what was destroyed", info = {works = true}}
end

-- Nil, or the action putting back the next of what is down (and why it waits).
function P.rebuild(rec, w)
  local s, e = ap_core.state(rec), rec.entity
  local works = s.works or adopt(rec)
  if works.surface ~= e.surface.name then return nil end
  local lost = parts.lost(works)
  if #lost == 0 then return nil end
  local surface, force = e.surface, e.force
  local coal, first, rest, left = coal_tiles(s), {}, {}, {}
  local near = {} -- (whether it is too dangerous there, by chunk)
  for _, x in ipairs(lost) do
    local key, part = x[1], x[2]
    local p, item = {x = part.x, y = part.y}, prototypes.entity[part.name].items_to_place_this[1].name
    local standing = util.standing(surface, force, part.name, p)
    local dir = (part.dir or 0) / 4
    local chunk = math.floor(p.x / 32) .. "," .. math.floor(p.y / 32)
    if near[chunk] == nil then near[chunk] = danger.assess(surface, p, force).level == "deadly" end
    if standing then
      parts.bind(rec.id, works, standing)
    elseif part.type == "mining-drill" and next(jobs.drill_resources(surface, prototypes.entity[part.name], p)) == nil then
      parts.drop(works, key) -- (nothing left under it)
    elseif not near[chunk] then
      local stays = ap_footprint.taken(rec, {item, p, dir})
      local to = stays and part.type == "electric-pole" and ap_footprint.pole_swap(e, {position = p}, {})
      if stays then
        parts.drop(works, key)
        if to then p = to else left[#left + 1] = part.name .. " at " .. geometry.short_text(p) .. " (" .. stays.name .. " stands there)" end
      end
      if to or not stays then
        local list = (POWER[part.type] or part.fuel or coal[key]) and first or rest
        list[#list + 1] = {item, {position = p, direction = dir, recipe = part.recipe, belt_type = part.belt_type}, d = util.distance(p, e.position), key = key}
        if to then parts.plan(rec.id, works, list[#list]) end
      end
    end
  end
  if #left > 0 then ap_core.tell(rec, "Not put back, something else has the spot now: " .. table.concat(left, ", ") .. ".") end
  local ready = held(e, first) or held(e, rest)
  if ready then return trip(rec, w, ready) end
  local action, waiting
  for _, places in ipairs({first, rest}) do
    if #places > 0 and not action then
      local why
      action, why = trip(rec, w, places)
      waiting = waiting or why
    end
  end
  return action, waiting
end

-- Says what a player took out of the works, once.
function P.news(rec)
  local works = ap_core.state(rec).works
  local text = works and parts.works_news(works)
  if text then ap_core.tell(rec, text:sub(1, 1):upper() .. text:sub(2) .. ".") end
end

return P
