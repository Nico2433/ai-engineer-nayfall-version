-- Claims on the ground for the build order (what they are: production/claims.lua): boxes and helpers, the plan-changed mark,
-- place_box/footprint_clash for what a step is about to place.

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local ap_core = require("scripts.auto.autopilot_core")
local poles = require("scripts.knowledge.poles")
local claims = require("scripts.production.claims")
local POLE = ap_core.POLE
local state = ap_core.state
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local overlaps, box_at = geometry.overlaps, geometry.box_around

-- A vector turned clockwise `dir` quarter turns (directions 0-3 from north; y grows southward).
local function rotate(v, dir)
  local x, y = v.x or v[1], v.y or v[2]
  for _ = 1, dir do x, y = -y, x end
  return x, y
end

local function wire_reach() return poles.wire_of(POLE) end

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

-- The build order's science unit or ore plan (claims.planned) was set, dropped or finished: the surface's layout revision
-- moves, so a row of machines being checked slot by slot starts its check again with the plan as it is now.
local function plan_changed(rec)
  goals.bump(rec.entity.surface.name)
end
P.plan_changed = plan_changed

-- Whether any part of `places` ({item, {position}} as built) lies on a claim of anyone else's: why, or nil. Used
-- for a footprint as a whole, poles and pipes included, right before it is published or built.
function P.footprint_clash(rec, places)
  local taken = claims.keep_out(rec, {without_plan = true, without_plant = true})
  for _, pl in ipairs(places) do
    local proto = prototypes.item[pl[1]] and prototypes.item[pl[1]].place_result
    local cb = proto and proto.collision_box
    local half = cb and math.max(math.abs(cb.left_top.x), math.abs(cb.left_top.y), math.abs(cb.right_bottom.x), math.abs(cb.right_bottom.y)) or 0.5
    local p = pl[2].position
    local box = geometry.box_around(p, half)
    for _, c in ipairs(taken) do
      if overlaps(c, box) then return "has a " .. pl[1] .. " at " .. serpent.line(util.pos(p)) .. " on another plan's or goal's ground" end
    end
  end
  return nil
end

-- Every goal's ground and the other engineers' plans. For block_site (another lane's file), which calls it: everything else
-- asks production/claims.lua.
function P.claims(rec)
  local out = goals.areas_on(rec.entity.surface.name)
  for _, box in ipairs(claims.others(rec)) do out[#out + 1] = box end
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
P.place_box = claims.place_box
return P
