-- What a block that holds too many parts does about it (the reasons of columns and of the shape): which of them it makes in
-- wings beside it, else which of them, on the bus, would do. Over several ticks, a step of one search each, kept with the
-- block as plain data. It answers about the shape alone: what the lines have to spare is asked with the block's full size.
local block_plan = require("scripts.production.block_plan")
local block_shape = require("scripts.production.block_shape")
local poles = require("scripts.knowledge.poles")

local M = {}

local MOST = 1000 -- steps for all the sets of wings together; the most a recipe that fitted took was 317
local spec_of -- (block_build's: the spec of the block's plan with what can be had, given by init)
function M.init(hooks) spec_of = hooks.spec end

-- Whether the reason `why` is one about the parts, for a bus somebody pointed at or asked for, that nobody has looked into.
function M.wanted(b, why)
  if b.auto or why == nil or why.tried or (b.found and b.found.aside) then return false end
  return why.made ~= nil or why.code == "feeders_dont_fit"
end

-- The made parts the final machines take, each alone, then each pair: what wings may make.
local function sets(b)
  local plan, made, out = b.found.steps, {}, {}
  for _, i in ipairs(plan[b.goal].ins) do
    if plan[i.name] then made[#made + 1] = i.name end
  end
  for i = 1, #made do out[#out + 1] = {made[i]} end
  for i = 1, #made do
    for j = i + 1, #made do out[#out + 1] = {made[i], made[j]} end
  end
  return out
end

-- The search for a block refused with `why` (b.found: its plan). `made`: the parts to try on the bus if no wings do.
function M.start(b, why) return {sets = sets(b), n = 1, steps = 0, made = why.made or {why.item}, k = 1, good = {}} end

-- A step of the wings: nil while it goes on, true when no set is left to try, else the set that gives a block.
local function wings(a, b, rec)
  local set = a.sets[a.n]
  if not set or a.steps >= MOST then
    a.cut = set ~= nil or nil -- (not all were tried)
    return true
  end
  if not a.shape then
    local ready, spec = spec_of(b, rec, {bus = {}})
    if not ready then return end
    if not spec then
      a.cut = true
      return true
    end
    local top = spec.plan.steps[b.goal]
    local aside = {}
    for k, item in ipairs(set) do aside[k] = {item = item} end
    spec.plan.aside, spec.rate = aside, top.yield * top.per_s -- (one final machine's)
    a.shape = block_shape.start(spec)
    return
  end
  a.steps = a.steps + 1
  if not block_shape.step(a.shape) then return end
  if a.shape.block then return a.shape.spec.plan.aside end
  a.shape, a.n = nil, a.n + 1
end

local function next_part(a, because) a.k, a.plan, a.shape, a.because = a.k + 1, nil, nil, because end

-- The parts put on the bus in try `a.k`: each alone, then, where none of them alone does, all at once. Nil: no try left.
local function trial(a)
  if a.made[a.k] then return {a.made[a.k]} end
  if a.k == #a.made + 1 and a.made[2] and not a.good[1] then return a.made end
end

-- A step of the bus: nil while it goes on; then true: a.good the parts one of which on the bus lets a block fit, a.all that
-- it takes more than one of them, a.because what stops it with all of them there.
local function on_the_bus(a, b, rec)
  local e = rec.entity
  local items = trial(a)
  if not items then return true end
  if a.shape then
    if block_shape.step(a.shape) then
      if a.shape.block then
        if items[2] then a.all = true else a.good[#a.good + 1] = items[1] end
      end
      next_part(a, a.shape.why)
    end
    return
  end
  if not a.plan then
    local carried = {}
    for _, name in ipairs(items) do carried[name] = true end
    for _, l in ipairs(b.bus.lines) do
      for _, name in pairs(l.lanes) do carried[name] = true end
    end
    a.plan = block_plan.search(b.goal, carried, e.force, e.surface, b.mark, b.recipe)
    return
  end
  local found, why = block_plan.step(a.plan)
  if found == nil then return end
  local spec
  if found then
    spec, why = block_plan.spec{item = b.goal, bus = {}, force = e.force, surface = e.surface, center = b.mark, belt = b.names.belt,
      found = found, pole = poles.facts(prototypes.entity[b.names.pole], "normal")}
  end
  if spec then a.plan, a.shape = nil, block_shape.start(spec) else next_part(a, why) end
end

-- A tick of it. Nil while it goes on; then {aside = {{item}}}, the parts to make in wings, or {good = {item}}, those one of
-- which on the bus would do, `all` when it takes more than one, `because` what stops it with all there, `cut` when not every
-- set of wings was tried.
function M.step(a, b, rec)
  if not a.tried then
    local got = wings(a, b, rec)
    if not got then return end
    if got ~= true then return {aside = got} end
    a.tried, a.shape = true, nil
    return
  end
  if on_the_bus(a, b, rec) then return {good = a.good, all = a.all, because = a.because, cut = a.cut} end
end

return M
