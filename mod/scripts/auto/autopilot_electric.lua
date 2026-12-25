-- Electric drills replacing burner pairs: where an electric pair goes (epair_spot) and how loaded the power plant is (power_load).
--
-- Electric drills: once they're researched and there's power, each burner drill and furnace pair on iron
-- or copper is replaced by an electric drill feeding a stone furnace, with a pole on the power network:
-- the new pair is built first and the old one picked up after, so the base never has fewer pairs (and
-- the growth goals don't build burner ones again). Electric drills need no coal, so most refueling ends.

local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local cells = require("scripts.production.cells")
local goals = require("scripts.production.goals")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_place = require("scripts.auto.autopilot_place")
local ap_build = require("scripts.auto.autopilot_build")
local place_all = ap_place.place_all
local key = ap_core.key
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local poles = require("scripts.knowledge.poles")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local state = ap_core.state
local EDRILL = ap_steps.EDRILL
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local offsets = ap_layout.offsets
local rotate = ap_claims.rotate
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- An electric pair at p (the drill's center): the drill faces south into a furnace below it (or, for a
-- `chest` pair like the stone drill's, a chest where it drops), with a pole beside the drill.
local function epair_parts(p, kind)
  if kind == "chest" then
    local v = prototypes.entity[EDRILL].vector_to_place_result or {0, -2.3}
    local vx, vy = rotate(v, SOUTH)
    return {drill = p, chest = {x = math.floor(p.x + vx) + 0.5, y = math.floor(p.y + vy) + 0.5}, pole = {x = p.x + 2, y = p.y}}
  end
  return {drill = p, furnace = {x = p.x - 0.5, y = p.y + 2.5}, pole = {x = p.x + 2, y = p.y}}
end

-- Whether an electric pair fits at p: one kind of ore under the drill (enough of it), all three placeable.
local function epair_fits(surface, force, ore, p, kind)
  local parts = epair_parts(p, kind)
  local counts = jobs.drill_resources(surface, prototypes.entity[EDRILL], p)
  local name, n = next(counts)
  local out = parts.chest and can_place(surface, force, CHEST, parts.chest, NORTH) or (parts.furnace and can_place(surface, force, FURNACE, parts.furnace, NORTH))
  return name == ore and next(counts, name) == nil and n >= 12 and can_place(surface, force, EDRILL, p, SOUTH)
    and out and can_place(surface, force, POLE, parts.pole, NORTH)
end

-- A spot for the electric pair replacing `pair`, near it, and the poles that connect it to the network.
local function epair_spot(rec, w, pair)
  local s, e = state(rec), rec.entity
  local usable = poles.usable(e, rec)
  local network = cells.network_poles(e, pair.drill.position)
  if #network == 0 then return nil end
  local avoid = claims.keep_out(rec)
  local bases = util.enemy_bases(e.surface, pair.drill.position, 30 + util.NEST_CLEARANCE)
  local ax, ay = math.floor(pair.drill.position.x), math.floor(pair.drill.position.y)
  -- (The candidates lie within 20 of the drill, their parts a few tiles past that.)
  local taken = claims.round(avoid, geometry.box_around(pair.drill.position, 26))
  local function unclaimed(p)
    local parts = epair_parts(p, pair.kind)
    return claims.free(taken, geometry.box_around(parts.drill, 1.5)) and claims.free(taken, geometry.box_around(parts.pole, 0.5))
      and claims.free(taken, geometry.box_around(parts.chest or parts.furnace, parts.chest and 0.5 or 1))
  end
  for _, o in ipairs(offsets()) do
    local p = {x = ax + o[1] + 0.5, y = ay + o[2] + 0.5}
    if not s.skip[p.x .. "," .. p.y] and not util.base_near(bases, p) and epair_fits(e.surface, e.force, pair.ore, p, pair.kind) and unclaimed(p)
      and owner_clear(e.surface, e.force, p) then
      local parts = epair_parts(p, pair.kind)
      local nearest = network[1]
      for _, pole in ipairs(network) do
        if util.distance(pole.position, parts.pole) < util.distance(nearest.position, parts.pole) then nearest = pole end
      end
      -- (The way there stays off the ground the pair's own drill and chest or furnace are about to take.)
      local n = #avoid
      avoid[n + 1] = geometry.box_around(parts.drill, 1.5)
      avoid[n + 2] = geometry.box_around(parts.chest or parts.furnace, parts.chest and 0.5 or 1)
      local line, item = poles.way(e, usable, POLE, nearest.position, parts.pole, avoid)
      avoid[n + 1], avoid[n + 2] = nil, nil
      if line then
        parts.line, parts.line_item = line, item
        return parts
      end
    end
  end
end

-- place_all's answer for an electric pair `plan` (epair_spot's), its furnace's coal among the steps.
local function epair_build(rec, w, plan, label)
  local places = {}
  for _, p in ipairs(plan.line) do places[#places + 1] = {plan.line_item or POLE, {position = p}} end
  places[#places + 1] = {POLE, {position = plan.pole}}
  places[#places + 1] = {EDRILL, {position = plan.drill, direction = SOUTH}}
  if plan.chest then places[#places + 1] = {CHEST, {position = plan.chest}}
  else places[#places + 1] = {FURNACE, {position = plan.furnace}} end
  local fuel = plan.furnace and goals.carried_fuel(prototypes.entity[FURNACE], rec.entity, state(rec).home, 5)
  if plan.furnace and not fuel then return nil, label .. ": nothing that burns in a furnace can be had here" end
  local action, waiting, steps = place_all(rec, w, places, plan.furnace and {{fuel, 5}} or nil, label)
  if steps and plan.furnace then steps[#steps + 1] = {action = "insert", item = fuel, count = 5, x = plan.furnace.x, y = plan.furnace.y} end
  return action, waiting, steps
end

-- How much of what the power near `home` can produce is drawn (power.load); nil when nothing there produces.
local function power_load(e, home) return power.load(e.surface, e.force, home) end

-- More drills only while the engines have room for them (each electric drill takes 90 kW).
local MAX_LOAD = 0.6
-- The power plant grows once its engines run above this.
local GROW_LOAD = 0.75
-- Engines this loaded have nothing left to give: the network is short.
local FULL_LOAD = 0.95

-- chest for stone) next to the goal's others, on a pole line from the network.
-- The build order's electric pair step (build's late hook: `build` calls it once the coal belt runs).
ap_build.build_electric = function(rec, w, goal)
  local s, e = state(rec), rec.entity
  local load = power_load(e, s.home or e.position)
  if not load then return nil, "electric drills: waiting for power" end
  if load > MAX_LOAD then return nil, "electric drills: waiting for spare power (power at " .. math.floor(load * 100) .. "%)" end
  local anchor = w.first[key(goal)]
  if not anchor then
    local bases = util.enemy_bases(e.surface, s.home, 256 + util.NEST_CLEARANCE)
    anchor = jobs.nearest(e.surface, {goal.ore}, s.home, nil, 256, bases)
    if not anchor then return nil, "there's no " .. goal.ore .. " within 256 tiles that's safe from enemy nests", true end
  end
  local plan = epair_spot(rec, w, {drill = anchor, ore = goal.ore, kind = goal.kind})
  if not plan then return nil, "there's no room for an electric drill on " .. goal.ore .. " near the others", true end
  local action, waiting, steps = epair_build(rec, w, plan, goal.label)
  if not steps then return action, waiting end
  return {kind = "steps", args = {steps = steps}, describe = "building an electric " .. goal.label, goal = goal, spot = plan.drill}
end

function P.init(facade) M = facade end
P.epair_spot = epair_spot
P.epair_build = epair_build
P.power_load = power_load
P.MAX_LOAD = MAX_LOAD
P.GROW_LOAD = GROW_LOAD
P.FULL_LOAD = FULL_LOAD
return P
