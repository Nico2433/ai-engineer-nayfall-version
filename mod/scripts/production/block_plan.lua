-- What block_shape.lua is given for a goal hung from a bus: the recipes and machines the goal planner itself chooses
-- (goals.resolve, goals_rank) with the bus's lines as what is supplied, and the facts of them.
local sorted = require("scripts.core.sorted")
local goals = require("scripts.production.goals")
local facts = require("scripts.production.block_facts")
local columns = require("scripts.production.block_columns")

local M = {}

local RATE = 60 -- a minute: the choice of recipes doesn't depend on it

-- Whether a block could make `item` from the items on a bus, before anything is measured: true, or nil and why.
function M.check(rec, item, carried, center)
  local e = rec.entity
  local spec, why = M.spec{item = item, bus = carried, force = e.force, surface = e.surface, center = center,
    belt = "transport-belt"}
  if not spec then return nil, why end
  local parts, reason = columns.parts(spec.plan, 1)
  if not parts then return nil, reason end
  return true
end

-- `opts`: {item, bus = {[item on a line] = items a second left, or true}, force, surface, center, pole (block_shape's),
-- belt (entity name), can (item name -> whether an inserter of it can be had; default: its recipe is enabled), rate
-- (items a second, or nil)}. The spec for block_shape.start, or nil and why.
function M.spec(opts)
  local force, item = opts.force, opts.item
  local supplied, left = {}, {}
  for _, name in ipairs(sorted.keys(opts.bus)) do
    supplied[name] = true
    if type(opts.bus[name]) == "number" then left[name] = opts.bus[name] end
  end
  if supplied[item] then return nil, item .. " is already a line of the bus" end
  local p = goals.resolve(goals.game_graph(force, opts.surface, opts.center), item, RATE, {supplied = supplied})
  if p.blockers[1] then return nil, p.blockers[1].text end
  for _, r in ipairs(p.raw) do
    if not supplied[r.item] then return nil, item .. " takes " .. r.item .. ", which no line of the bus carries" end
  end
  local steps, machines = {}, {}
  for _, e in ipairs(p.recipes) do
    if e.kind == "fluid" or e.fluid or e.machine_type ~= "assembling-machine" then
      return nil, e.item .. " (recipe " .. e.recipe .. ") isn't made by an assembling machine from solids: not in a block yet"
    end
    steps[e.item] = facts.step(e.item, e.recipe, e.machine, force)
    machines[e.machine] = machines[e.machine] or facts.machine(e.machine)
  end
  if not steps[item] then return nil, "nothing makes " .. item .. " by recipe here" end
  local can = opts.can or function(name)
    local r = force.recipes[name]
    return r ~= nil and r.enabled
  end
  return {goal = item, plan = {product = item, steps = steps}, left = left, rate = opts.rate, inserters = facts.inserters(force, can),
    lane = facts.lane_rate(prototypes.entity[opts.belt].belt_speed), machines = machines, pole = opts.pole}
end

return M
