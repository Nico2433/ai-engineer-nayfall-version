-- What block_shape.lua is given for a goal hung from a bus: the recipes and machines the goal planner itself chooses
-- (goals.resolve, goals_rank) with the bus's lines as what is supplied, and the facts of them.
local sorted = require("scripts.core.sorted")
local goals = require("scripts.production.goals")
local facts = require("scripts.production.block_facts")
local columns = require("scripts.production.block_columns")
local search = require("scripts.production.goals_search")
local sources = require("scripts.knowledge.sources")

local M = {}

local RATE = 60 -- a minute: the choice of recipes doesn't depend on it

-- The recipes of a goal hung from a bus, chosen as goals.resolve does with the bus's lines as what is supplied, over several
-- ticks: a job for M.step, plain data. `carried`: {[item on a line] = anything}.
-- A tick's allowance: a search step costs STEP of it and every name a research path takes in one, and one that has to look over
-- the map ends the tick.
local WORK, STEP = 800, 100

function M.search(item, carried, force, surface, center)
  local supplied = {}
  for _, name in ipairs(sorted.keys(carried)) do supplied[name] = true end
  return {item = item, supplied = supplied, force = force.name, surface = surface.index, center = {x = center.x, y = center.y},
    pins = goals.new_pins(), paths = {}, unlocked = {}, item_unlocks = {},
    machine = {ctx = {memo = {}, cyclic = {}, supplied = supplied}, frames = {}, stack = {}, item = item,
      kind = not prototypes.item[item] and prototypes.fluid[item] and "fluid" or "item"}}
end

-- The plan from the finished search: {steps, machines} (block_shape's), or nil and why no block makes the item.
local function chosen(job, g, force)
  local item, m = job.item, job.machine
  g.choices = {[item .. "||" .. table.concat(sorted.keys(job.supplied), ",")] = {memo = m.ctx.memo, cyclic = m.ctx.cyclic}}
  local p = goals.resolve(g, item, RATE, {supplied = job.supplied})
  if p.blockers[1] then return nil, p.blockers[1].text end
  for _, r in ipairs(p.raw) do
    if not job.supplied[r.item] then return nil, item .. " takes " .. r.item .. ", which no line of the bus carries" end
  end
  local steps, machines = {}, {}
  for _, e in ipairs(p.recipes) do
    if e.kind == "fluid" or e.fluid or e.machine_type ~= "assembling-machine" then
      return nil, e.item .. " (recipe " .. e.recipe .. ") isn't made by an assembling machine from solids: not in a block yet"
    end
    -- (A block can't wait on research: the usual way researches first.)
    if not force.recipes[e.recipe].enabled then return nil, "the recipe " .. e.recipe .. " isn't researched yet" end
    steps[e.item] = facts.step(e.item, e.recipe, e.machine, force)
    machines[e.machine] = machines[e.machine] or facts.machine(e.machine)
  end
  if not steps[item] then return nil, "nothing makes " .. item .. " by recipe here" end
  local parts, why = columns.parts({product = item, steps = steps}, 1)
  if not parts then return nil, why end
  return {steps = steps, machines = machines}
end

-- A job's graph, kept while its table lives so the tools' caches in it are built once. It only answers from the job's pins, so a
-- peer that loaded mid-way and builds it again gets the same answers and makes the same searches of the map.
local graphs = setmetatable({}, {__mode = "k"})

-- One tick of it. Nil while it goes on; then the plan, or false and why.
function M.step(job)
  local force, surface = game.forces[job.force], game.surfaces[job.surface]
  local m = job.machine
  sources.pinned = job.pins
  local ok, a, b = pcall(function()
    local g = graphs[job]
    if not g then
      g = goals.game_graph(force, surface, job.center, nil, job.pins)
      g.paths, g.unlocked, g.item_unlocks = job.paths, job.unlocked, job.item_unlocks
      graphs[job] = g
    end
    -- (The first building is that tick's work. Told by the job, never by the cache: a peer that joined later builds its own
    -- and goes on in the same tick, as the others do.)
    if not job.built then
      job.built = true
      if not m.result then return nil end
    end
    if m.result then
      local plan, why = chosen(job, g, force)
      return plan or false, why
    end
    m.ctx.g, sources.cold_budget, g.work = g, {left = 1}, {left = WORK}
    while g.work.left > 0 do
      g.work.left = g.work.left - STEP
      local fine, err = pcall(search.advance, m)
      if not fine then
        if err == sources.YIELD then break end
        error(err, 0)
      end
      if m.result then break end
    end
  end)
  m.ctx.g, sources.cold_budget, sources.pinned = nil, nil, nil
  if not ok then error(a, 0) end
  return a, b
end

-- `opts`: {item, bus = {[item on a line] = items a second left, or true}, force, surface, center, pole (block_shape's), belt
-- (entity name), can (item name -> whether an inserter of it can be had; default: its recipe is enabled), rate (items a
-- second, or nil), found (M.step's plan; without it the recipes are chosen here, in one go)}. The spec for block_shape.start,
-- or nil and why.
function M.spec(opts)
  local force, item = opts.force, opts.item
  local left = {}
  for _, name in ipairs(sorted.keys(opts.bus)) do
    if type(opts.bus[name]) == "number" then left[name] = opts.bus[name] end
  end
  local found, why = opts.found
  if not found then
    if opts.bus[item] then return nil, item .. " is already a line of the bus" end
    local job = M.search(item, opts.bus, force, opts.surface, opts.center or force.get_spawn_position(opts.surface))
    repeat found, why = M.step(job) until found ~= nil
    if not found then return nil, why end
  end
  local can = opts.can or function(name)
    local r = force.recipes[name]
    return r ~= nil and r.enabled
  end
  return {goal = item, plan = {product = item, steps = found.steps}, left = left, rate = opts.rate,
    inserters = facts.inserters(force, can), lane = facts.lane_rate(prototypes.entity[opts.belt].belt_speed),
    machines = found.machines, pole = opts.pole}
end

return M
