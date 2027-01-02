-- What block_shape.lua is given for a goal hung from a bus: the recipes and machines the goal planner itself chooses
-- (goals.resolve, goals_rank) with the bus's lines as what is supplied, and the facts of them.
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local proto = require("scripts.core.proto")
local goals = require("scripts.production.goals")
local facts = require("scripts.production.block_facts")
local columns = require("scripts.production.block_columns")

local M = {}

local RATE = 60 -- a minute: the choice of recipes doesn't depend on it

-- The recipes of a goal hung from a bus, chosen as goals.resolve does with the bus's lines as what is supplied, over several
-- ticks: a job for M.step, plain data (goals_planning's). `carried`: {[item on a line] = anything}.
function M.search(item, carried, force, surface, center, recipe)
  local job = goals.new_job(force, surface, center)
  job.item, job.supplied, job.recipe = item, {}, recipe
  for name in pairs(carried) do job.supplied[name] = true end -- (a set's copy: no order in it)
  return job
end

-- The solid items a bus would have to bring and doesn't, nearest the block's own recipes first: walking from the product
-- down the chosen recipes, the first ingredient of each branch that no assembling machine here would make (a plate, an ore).
-- {{name, of = what takes it (nil: the product itself)}}, or nil: nothing missing, a fluid among them, or the product isn't an assembling machine's.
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
    out[#out + 1] = {name = name, of = missing[name] ~= job.item and missing[name] or nil}
  end
  return out
end

-- The plan from the finished search: {steps, machines} (block_shape's), `cramped` on it when a block holds too many of its
-- parts (a reason: words/; block_aside's matter); or nil, why no block makes the item, and true when
-- it is only for want of items the bus doesn't carry.
local function chosen(job, g, force)
  local item = job.item
  local p = goals.resolve(g, item, RATE, {supplied = job.supplied, recipe = job.recipe})
  if p.blockers[1] then return nil, p.blockers[1].text end
  if job.recipe then
    local used = false
    for _, e in ipairs(p.recipes) do used = used or e.recipe == job.recipe end
    if not used then return nil, {code = "recipe_no_step", recipe = job.recipe, item = item} end
  end
  local lacks = not_carried(job, p, force)
  if lacks then return nil, {code = "bus_lacks", item = item, lacks = lacks}, true end
  for _, r in ipairs(p.raw) do
    if not job.supplied[r.item] then return nil, {code = "bus_lacks", item = item, lacks = {{name = r.item}}} end
  end
  local steps, machines = {}, {}
  for _, e in ipairs(p.recipes) do
    if e.kind == "fluid" or e.fluid or e.machine_type ~= "assembling-machine" then
      return nil, {code = "not_from_solids", item = e.item, recipe = e.recipe}
    end
    -- (A block can't wait on research: the usual way researches first.)
    if not force.recipes[e.recipe].enabled then return nil, {code = "recipe_unresearched", recipe = e.recipe} end
    steps[e.item] = facts.step(e.item, e.recipe, e.machine, force)
    machines[e.machine] = machines[e.machine] or facts.machine(e.machine)
  end
  if not steps[item] then return nil, {code = "no_recipe_makes", item = item} end
  local parts, why = columns.parts({product = item, steps = steps}, 1)
  -- (Wings make parts, not fewer items.)
  if not parts and why.code == "block_items_over" then return nil, why end
  return {steps = steps, machines = machines, cramped = not parts and why or nil}
end

-- Whether `machines` differ in size, which block_shape draws no block of.
local function mixed(machines)
  local first
  for _, m in pairs(machines) do
    if first and (m.w ~= first.w or m.h ~= first.h) then return true end
    first = first or m
  end
  return false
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
local function had(found, force, surface, tier, same_size)
  local steps, machines, notes, said = {}, {}, {}, {}
  for _, item in ipairs(sorted.keys(found.steps)) do
    local step = found.steps[item]
    local name, fact = step.machine, found.machines[step.machine]
    if fact.item and tier(fact.item) > 0 then
      for _, m in ipairs(makes(force.recipes[step.recipe], #step.ins, surface)) do
        local other = same_size and tier(m.item) == 0 and facts.machine(m.name)
        if tier(m.item) == 0 and (not other or other.w == fact.w and other.h == fact.h) then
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
      local r = handcraft.item_recipe(force, fact.item)
      for _, i in ipairs(r and r.ingredients or {}) do
        if i.type == "item" and tier(i.name) > 0 then why = "there is no " .. i.name .. " for the " .. step.machine break end
      end
      local note = "With " .. name .. ": " .. why .. "."
      if not said[note] then said[note], notes[#notes + 1] = true, note end
    end
  end
  return {steps = steps, machines = machines, aside = found.aside}, notes[1] and table.concat(notes, " ") or nil
end

-- (One size in, one size out: a machine of another size is taken only when all of `found` can stay of one.)
function M.had(found, force, surface, tier)
  local out, note = had(found, force, surface, tier)
  if mixed(out.machines) and not mixed(found.machines) then return had(found, force, surface, tier, true) end
  return out, note
end

-- One tick of it. Nil while it goes on; then the plan, or false and why. A plan of machines of different sizes is made
-- again with those a goal's column takes (3x3 at most), and stands as it was when there is none of one size.
function M.step(job)
  if job.again then
    local plan = goals.work_on(job.again, function(g) return (chosen(job.again, g, game.forces[job.force])) or false end)
    if plan == nil then return end
    return plan and not mixed(plan.machines) and plan or job.mixed
  end
  -- (One saved half-way by a version that kept it another way: begun again.)
  if not job.choices then
    local surface = game.surfaces[job.surface]
    local anew = M.search(job.item, job.supplied, game.forces[job.force], surface, job.center, job.recipe)
    for k in pairs(job) do job[k] = nil end
    for k, v in pairs(anew) do job[k] = v end
  end
  local found, why, missing = goals.work_on(job, function(g)
    local plan, why, missing = chosen(job, g, game.forces[job.force])
    return plan or false, why, missing
  end, true)
  if not (found and mixed(found.machines)) then return found, why, missing end
  job.mixed = found
  job.again = M.search(job.item, job.supplied, game.forces[job.force], game.surfaces[job.surface], job.center, job.recipe)
end

-- `opts`: {item, bus = {[item on a line] = items a second left, or true}, force, surface, center, pole (block_shape's), belt
-- (entity name), can (item name -> whether an inserter of it can be had; default: its recipe is enabled), rate, upto (items a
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
    if opts.bus[item] then return nil, {code = "already_line", item = item} end
    local job = M.search(item, opts.bus, force, opts.surface, opts.center or force.get_spawn_position(opts.surface))
    repeat found, why = M.step(job) until found ~= nil
    if not found then return nil, why end
  end
  local function unlocked(name) return handcraft.enabled_for(force, name) ~= nil end
  local can = opts.can or unlocked
  local arms = facts.inserters(force, can)
  -- (No arm can be had: planned with what the force has, and the build waits for it.)
  if not arms[1] and opts.can then arms = facts.inserters(force, unlocked) end
  return {goal = item, plan = {product = item, steps = found.steps, aside = found.aside}, left = left, rate = opts.rate, upto = opts.upto,
    inserters = arms, lane = facts.lane_rate(prototypes.entity[opts.belt].belt_speed),
    machines = found.machines, pole = opts.pole}
end

return M
