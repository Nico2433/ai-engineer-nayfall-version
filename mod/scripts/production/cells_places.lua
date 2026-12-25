-- The places of a goal's plan: whether their ground is still free, and what of them still has to go up.
local goals = require("scripts.production.goals")
local lines = require("scripts.production.lines")
local belt_line = require("scripts.production.belt_line")
local fluid_line = require("scripts.production.fluid_line")
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local parts = require("scripts.production.parts")

local P = {}

function P.init(_, shared)
  local PASSABLE = shared.PASSABLE
  local block_places = shared.block_places
  local cell_tasks = shared.cell_tasks

  local function in_the_way(e, places)
    for _, pl in ipairs(places) do
      local proto, at = prototypes.item[pl[1]].place_result, pl[2]
      if not util.standing(e.surface, e.force, proto.name, at.position) and not e.surface.can_place_entity{name = proto.name,
          position = at.position, direction = at.direction, force = e.force, build_check_type = defines.build_check_type.manual} then
        local p = at.position
        for _, x in ipairs(geometry.in_the_way(e.surface, proto, p, geometry.direction_index(at.direction))) do
          if not PASSABLE[x.type] and x.type ~= "resource" and x.type ~= "item-entity"
              and not (x.type == proto.type and math.abs(x.position.x - p.x) < 0.1 and math.abs(x.position.y - p.y) < 0.1) then
            return x
          end
        end
      end
    end
  end
  shared.in_the_way = in_the_way

  -- The places of `goal`'s plan (a column, a line, a fluid line, an outpost), or nil.
  local function plan_places(rec, goal)
    local b, e = goal.block, rec.entity
    if goal.outpost then return goal.outpost.places end
    if not b then return nil end
    if b.belt then return belt_line.places(goal) end
    if b.direct then return lines.places(b) end
    if b.fluid then return fluid_line.places(b, e.surface, e.force, goal, rec) end
    return block_places(b, cell_tasks(goal))
  end

  -- Whether `goal` has a plan of places whose ground is still free.
  function goals.plan_fits(rec, goal)
    local places = plan_places(rec, goal)
    return places ~= nil and not in_the_way(rec.entity, places)
  end

  -- What still has to go up of `goal`'s plan, by item, but what a player took out; nil with no plan or nothing left of it.
  function goals.parts_left(rec, goal)
    local places, left, e = plan_places(rec, goal), {}, rec.entity
    for _, pl in ipairs(places and parts.filter(rec, goal, places) or {}) do
      if not parts.stands_at(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction) then
        left[pl[1]] = (left[pl[1]] or 0) + 1
      end
    end
    return next(left) and left or nil
  end
end

return P
