-- Claims on the ground: overlaps and boxes, the planned areas (plan_changed, planned_areas, claims, planned_all) and place_box/footprint_clash for what a step is about to place.

local util = require("scripts.core.util")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local bus = require("scripts.production.bus")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local POLE = ap_core.POLE
local LAB = ap_core.LAB
local EAST = ap_core.EAST
local WEST = ap_core.WEST
local state = ap_core.state
local ASSEMBLER = ap_steps.ASSEMBLER
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local function overlaps(a, b)
  return a.left_top.x < b.right_bottom.x and b.left_top.x < a.right_bottom.x and a.left_top.y < b.right_bottom.y
    and b.left_top.y < a.right_bottom.y
end
local function box_at(p, half) return {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}} end

-- A vector turned clockwise `dir` quarter turns (directions 0-3 from north; y grows southward).
local function rotate(v, dir)
  local x, y = v.x or v[1], v.y or v[2]
  for _ = 1, dir do x, y = -y, x end
  return x, y
end

local function wire_reach()
  local p = prototypes.entity[POLE]
  local ok, v = pcall(function() return p.get_max_wire_distance() end)
  if ok and v then return v end
  return p.max_wire_distance or 7.5
end

local SIDES = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}
local function grow(box, by)
  return {left_top = {x = box.left_top.x - by, y = box.left_top.y - by},
    right_bottom = {x = box.right_bottom.x + by, y = box.right_bottom.y + by}}
end

-- The area the power plant grows into (from its plan; else around the steam engine), which nothing else
-- is built in: poles are cheap, so the lab and its assembler go outside it, on a line of poles.
local function plant_room(s, engine)
  if s.plant and s.plant.room and engine.valid and util.distance(s.plant.steam_engine.position, engine.position) < 1 then
    return s.plant.room
  end
  return grow(engine.bounding_box, 8)
end

-- The plant's room and the strip it grows into (power.growth_area): what the lab and science stay out of.
local function keep_clear(s, engine)
  local room = plant_room(s, engine)
  if s.plant and room == s.plant.room then return power.growth_area(s.plant) end
  return room
end

-- The box around a list of places ({item, {position}}), assemblers and labs 3x3.
local function places_box(places)
  local box
  for _, pl in ipairs(places) do
    local half = (pl[1] == ASSEMBLER or pl[1] == LAB) and 1.5 or 0.5
    local p = pl[2].position
    if not box then
      box = {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
    else
      box.left_top.x, box.left_top.y = math.min(box.left_top.x, p.x - half), math.min(box.left_top.y, p.y - half)
      box.right_bottom.x, box.right_bottom.y = math.max(box.right_bottom.x, p.x + half), math.max(box.right_bottom.y, p.y + half)
    end
  end
  return box
end

-- Areas planned but maybe not built yet, kept clear of other building: the science units, the smelting
-- area, and the main bus with its sub-factories (unless `without_bus`: they're what's built there). Until
-- the ore lines are built, also each of their parts outside the smelting area (field belts, drills, poles
-- and the belts to the trunk), or a goal's column can go up across a planned belt.
-- The tiles a planned part ({item, {position, direction 0-3}}) takes, turned with it (a splitter is 2x1).
function P.place_box(pl)
  local proto = prototypes.entity[prototypes.item[pl[1]].place_result.name]
  local hw, hh = (proto.tile_width or 1) / 2, (proto.tile_height or 1) / 2
  if pl[2].direction == EAST or pl[2].direction == WEST then hw, hh = hh, hw end
  local p = pl[2].position
  return {left_top = {x = p.x - hw, y = p.y - hh}, right_bottom = {x = p.x + hw, y = p.y + hh}}
end

-- The build order's science unit or ore plan (what planned_areas gives) was set, dropped or finished: the surface's layout revision
-- moves, so a row of machines being checked slot by slot starts its check again with the plan as it is now.
local function plan_changed(rec)
  goals.bump(rec.entity.surface.name)
end
P.plan_changed = plan_changed

-- With `surface` (a name): only the plans made on it (a plan without one, from an older save, counts).
local function planned_areas(s, without_bus, surface, default)
  local out = {}
  -- (A plan from an older save carries no surface: it is the one its engineer's body stands on, or died on, `default`.)
  local function here(plan) return not (surface and plan) or (plan.surface or default or surface) == surface end
  if s.science_spot and s.science_spot.places and here(s.science_spot) then out[#out + 1] = places_box(s.science_spot.places) end
  if s.ore_plan and s.ore_plan.box and here(s.ore_plan) then out[#out + 1] = s.ore_plan.box end
  local plan = here(s.ore_plan) and s.ore_plan
  for _, pl in ipairs(plan and not plan.done and plan.box and plan.places or {}) do
    local p, sb = pl[2].position, plan.box
    if not (p.x > sb.left_top.x and p.x < sb.right_bottom.x and p.y > sb.left_top.y and p.y < sb.right_bottom.y) then
      out[#out + 1] = M.place_box(pl)
    end
  end
  local g = not without_bus and here(s.ore_plan) and bus.geometry(s.ore_plan, true)
  if g then out[#out + 1] = bus.area(g) end
  return out
end

-- Whether any part of `places` ({item, {position}} as built) lies on a claim of anyone else's (M.claims): why, or nil. Used
-- for a footprint as a whole, poles and pipes included, right before it is published or built.
function P.footprint_clash(rec, places)
  local claims = M.claims(rec)
  for _, pl in ipairs(places) do
    local proto = prototypes.item[pl[1]] and prototypes.item[pl[1]].place_result
    local cb = proto and proto.collision_box
    local half = cb and math.max(math.abs(cb.left_top.x), math.abs(cb.left_top.y), math.abs(cb.right_bottom.x), math.abs(cb.right_bottom.y)) or 0.5
    local p = pl[2].position
    local box = {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
    for _, c in ipairs(claims) do
      if overlaps(c, box) then return "has a " .. pl[1] .. " at " .. serpent.line(util.pos(p)) .. " on another plan's or goal's ground" end
    end
  end
  return nil
end

-- Everything claimed on the engineer's surface by anyone else's plans: every goal's areas, and the other engineers' plant room,
-- science unit, ore plan and bus.
function P.claims(rec)
  local out = goals.areas_on(rec.entity.surface.name)
  for _, box in ipairs(cells.sibling_areas(rec, false, planned_areas)) do out[#out + 1] = box end
  return out
end

-- The build order's own planned areas and every other engineer's on this surface (their plant room, science unit, ore plan,
-- bus): what a new plan, a publication or a parked stash keeps out of.
function P.planned_all(rec, without_bus)
  local out = planned_areas(state(rec), without_bus)
  for _, box in ipairs(cells.sibling_areas(rec, without_bus, planned_areas)) do out[#out + 1] = box end
  return out
end

function P.init(facade) M = facade end
P.overlaps = overlaps
P.box_at = box_at
P.rotate = rotate
P.wire_reach = wire_reach
P.SIDES = SIDES
P.grow = grow
P.plant_room = plant_room
P.keep_clear = keep_clear
P.plan_changed = plan_changed
P.planned_areas = planned_areas
return P
