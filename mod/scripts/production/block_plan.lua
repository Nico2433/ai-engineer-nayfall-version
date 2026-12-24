-- What block_shape.lua is given for a goal hung from a bus: the recipes and machines the goal planner itself chooses
-- (goals.resolve, goals_rank) with the bus's lines as what is supplied, and the facts of them.
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local proto = require("scripts.core.proto")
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

-- The solid items a bus would have to bring and doesn't, nearest the block's own recipes first: walking from the product
-- down the chosen recipes, the first ingredient of each branch that no assembling machine here would make (a plate, an ore).
-- "a (for b) and c", or nil: nothing missing, a fluid among them, or the product isn't an assembling machine's.
local function not_carried(job, p, force)
  local by = {}
  for _, e in ipairs(p.recipes) do by[e.item] = e end
  local function made(e) return e and e.kind ~= "fluid" and not e.fluid and e.machine_type == "assembling-machine" end
  local missing, seen, fluid = {}, {}, false
  local function walk(item)
    if seen[item] then return end
    seen[item] = true
    for _, i in ipairs(force.recipes[by[item].recipe].ingredients) do
      if job.supplied[i.name] then -- on the bus
      elseif i.type == "fluid" then fluid = true
      elseif made(by[i.name]) then walk(i.name)
      else missing[i.name] = item end
    end
  end
  if not made(by[job.item]) then return nil end
  walk(job.item)
  if fluid or not next(missing) then return nil end
  local out = {}
  for _, name in ipairs(sorted.keys(missing)) do
    out[#out + 1] = missing[name] == job.item and name or name .. " (for " .. missing[name] .. ")"
  end
  return table.concat(out, " and ")
end

-- The plan from the finished search: {steps, machines} (block_shape's), or nil, why no block makes the item, and true when
-- it is only for want of items the bus doesn't carry.
local function chosen(job, g, force)
  local item, m = job.item, job.machine
  g.choices = {[item .. "||" .. table.concat(sorted.keys(job.supplied), ",")] = {memo = m.ctx.memo, cyclic = m.ctx.cyclic}}
  local p = goals.resolve(g, item, RATE, {supplied = job.supplied})
  if p.blockers[1] then return nil, p.blockers[1].text end
  local lacks = not_carried(job, p, force)
  if lacks then return nil, item .. " takes " .. lacks .. ", which no line of the bus carries", true end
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

-- The assembling machines that make a recipe with `ins` solid ingredients, on power, standing on `surface`.
local function makes(recipe, ins, surface)
  local out = {}
  local categories = util.categories(recipe)
  for _, item in ipairs(proto.placing("assembling-machine")) do
    local e = prototypes.item[item].place_result
    if e.type == "assembling-machine" and not e.hidden and e.electric_energy_source_prototype and (e.ingredient_count or 0) >= ins
        and proto.surface_ok(e, surface) then
      for _, c in ipairs(categories) do
        if e.crafting_categories[c] then out[#out + 1] = {name = e.name, item = item, speed = e.get_crafting_speed("normal")} break end
      end
    end
  end
  table.sort(out, function(a, b)
    if a.speed ~= b.speed then return a.speed > b.speed end
    return a.name < b.name
  end)
  return out
end

-- The plan `found` (M.step's) with the machines that can be had (`tier`: goals.part_tier): a step whose machine can't takes
-- the fastest one that can. Returns it and, when a machine was changed, a sentence a change saying why. With none that
-- can, the planned one stays: the build waits for it and names what is missing.
function M.had(found, force, surface, tier)
  local steps, machines, notes, said = {}, {}, {}, {}
  for _, item in ipairs(sorted.keys(found.steps)) do
    local step = found.steps[item]
    local name, fact = step.machine, found.machines[step.machine]
    if fact.item and tier(fact.item) > 0 then
      for _, m in ipairs(makes(force.recipes[step.recipe], #step.ins, surface)) do
        if tier(m.item) == 0 then
          name = m.name
          break
        end
      end
    end
    if name == step.machine then
      steps[item], machines[name] = step, fact
    else
      steps[item], machines[name] = facts.step(item, step.recipe, name, force), facts.machine(name)
      local why = "the " .. step.machine .. " can't be had here"
      local r = force.recipes[fact.item]
      for _, i in ipairs(r and r.ingredients or {}) do
        if i.type == "item" and tier(i.name) > 0 then why = "there is no " .. i.name .. " for the " .. step.machine break end
      end
      local note = "With " .. name .. ": " .. why .. "."
      if not said[note] then said[note], notes[#notes + 1] = true, note end
    end
  end
  return {steps = steps, machines = machines}, notes[1] and table.concat(notes, " ") or nil
end

-- A job's graph, kept while its table lives so the tools' caches in it are built once. It only answers from the job's pins, so a
-- peer that loaded mid-way and builds it again gets the same answers and makes the same searches of the map.
local graphs = setmetatable({}, {__mode = "k"})

-- One tick of it. Nil while it goes on; then the plan, or false and why.
function M.step(job)
  local force, surface = game.forces[job.force], game.surfaces[job.surface]
  local m = job.machine
  sources.pinned = job.pins
  local ok, a, b, c = pcall(function()
    local g = graphs[job]
    if not g then
      g = goals.game_graph(force, surface, job.center, nil, job.pins, true)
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
      local plan, why, missing = chosen(job, g, force)
      return plan or false, why, missing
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
  return a, b, c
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
  local arms = facts.inserters(force, can)
  -- (No arm can be had: planned with what the force has, and the build waits for it.)
  if not arms[1] and opts.can then arms = facts.inserters(force, function(name) local r = force.recipes[name] return r ~= nil and r.enabled end) end
  return {goal = item, plan = {product = item, steps = found.steps}, left = left, rate = opts.rate,
    inserters = arms, lane = facts.lane_rate(prototypes.entity[opts.belt].belt_speed),
    machines = found.machines, pole = opts.pole}
end

return M
