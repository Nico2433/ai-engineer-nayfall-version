-- The places of a goal's plan: whether their ground is still free, and what of them still has to go up.
local goals = require("scripts.production.goals")
local lines = require("scripts.production.lines")
local belt_line = require("scripts.production.belt_line")
local fluid_line = require("scripts.production.fluid_line")
local geometry = require("scripts.core.geometry")
local parts = require("scripts.knowledge.parts")
local ground = require("scripts.job.ground")

local P = {}

function P.init(_, shared)
  local block_places = shared.block_places
  local cell_tasks = shared.cell_tasks

  -- The first thing on a place of a goal's plan that GROUND says takes its ground, or nil.
  local function in_the_way(rec, places)
    for _, pl in ipairs(places) do
      local at = pl[2]
      local by = ground.at(rec, {name = prototypes.item[pl[1]].place_result.name, position = at.position,
        direction = geometry.direction_index(at.direction)}, "goal").by
      if by then return by.entity end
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

  -- Whether something still stands where a goal that stood said it does (goals_shared: ground_words).
  function goals.still_taken(rec, goal)
    local places = {}
    for i, x in ipairs(goal.ground.facts) do places[i] = {x.item, {position = {x = x.x, y = x.y}, direction = x.direction}} end
    return in_the_way(rec, places) ~= nil
  end

  -- Whether `goal` has a plan of places whose ground is still free.
  function goals.plan_fits(rec, goal)
    local places = plan_places(rec, goal)
    return places ~= nil and not in_the_way(rec, places)
  end

  -- Whether a part of `goal`'s plan still has to go up where a `name` at `position` would take `foot`: not the very one it has
  -- planned there, nor one a player took out.
  function goals.part_ahead(rec, goal, name, position, foot)
    local places, e = goal and plan_places(rec, goal), rec.entity
    for _, pl in ipairs(places or {}) do
      local planned, at = prototypes.item[pl[1]].place_result, pl[2]
      local own = planned.name == name and math.abs(at.position.x - position.x) < 0.1 and math.abs(at.position.y - position.y) < 0.1
      if not (own or parts.removed_at(goal, at.position)) and not parts.served(e.surface, e.force, planned.name, at.position,
            geometry.direction_index(at.direction))
          and geometry.overlaps(geometry.footprint(planned, at.position, geometry.direction_index(at.direction) or 0), foot) then
        return true
      end
    end
    return false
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
