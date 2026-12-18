-- Goals: what the engineer works toward, planned from the game's own recipes and tech tree instead of a
-- hand-written plan. "Automate electronic-circuit at 15/min" becomes tasks: research, supplies,
-- power, machines to build and a check that they really make it. The goals and their tasks are kept in
-- the save with stable ids, so asking again never duplicates them, and their status is read from the
-- world: a task is done when the game shows it (research done, machines placed, output measured), never
-- because a build job ran. cells.lua does the building.
--
-- Who a goal is for decides when it runs: the owner's goals (PLAYER) run whether keep-busy is on or off;
-- keep-busy's own (AUTONOMOUS) only while it's on, and pause when it's turned off.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local plan = require("scripts.knowledge.plan")
local sources = require("scripts.knowledge.sources")
local lines = require("scripts.production.lines")
local fluid_line = require("scripts.production.fluid_line")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local frame = require("scripts.core.frame")
local site = require("scripts.production.site")
local salvage = require("scripts.production.salvage")
local milestones = require("scripts.auto.milestones")
local M = {}

local DEFAULT_RATE = 15 -- per minute
local MAX_DEPTH = 12
local EVAL_TICKS = 120
-- Output is measured over a minute, and has to reach this share of the goal's rate.
local VERIFY_TICKS, VERIFY_SHARE = 60 * 60, 0.8
-- Items the cells get from the burner base (or by hand) instead of from machines of their own, when they're
-- makeable where the goal is (M.supplied_here): Lignumis has no iron, so its plates aren't assumed.
M.SUPPLIED = {["iron-plate"] = true, ["copper-plate"] = true, coal = true, stone = true, wood = true}
-- How long an import lasts: the owner is asked for this many minutes of the goal's rate.
local IMPORT_MINUTES = 10
-- A plant source's text (step E): goals harvest grown plants and wait for growing ones, but nothing plants or
-- replants a farm yet, so no goal claims a self-running planting line.
-- How long, in game seconds, wild plants must cover a goal's rate before harvesting them counts as a source.
local PLANT_HORIZON = 1800
local FARM_RETRY = 216000 -- a farm or seed goal for an item is tried once an hour
local FARM_RETRY_FAILED = 18000 -- a farm that couldn't be added is tried again after five minutes
-- Supplied raws smelted by hand from wild plants: a farm is added when they won't cover this much (game seconds), well short of the 30 minutes
-- a goal that plans them itself asks (the farm costs a tower, fuel and plates).
local FARM_HORIZON = 300
local function harvest_text(plant) return "harvested from existing " .. plant .. " near home (nothing plants or replants them)" end

-- M.SUPPLIED without `except`, keeping only what this surface's base can supply (`g`, a game graph): what
-- reach finds makeable (g.rctx, the graph's per-call context), or a resource patch this surface has (g.source
-- "mine": its map generation places it, or it's near home) giving it, or smelted into it by a smelting
-- recipe that works here (from a patch or a wild plant). So Nauvis's plates are supplied even with no ore near home; Lignumis's and
-- Fulgora's aren't (rocks, plants and ruins don't count here: reach covers those near home).
local SMELTING = {smelting = true}
function M.supplied_here(g, except)
  local names = {}
  for k in pairs(M.SUPPLIED) do names[#names + 1] = k end
  table.sort(names)
  local out = {}
  local function patch(item)
    local s = g.source(item)
    return s ~= nil and s.kind == "mine"
  end
  for _, k in ipairs(names) do
    if k ~= except then
      local ok = reach.makeable(g.rctx, k) or patch(k)
      if not ok then
        for _, name in ipairs(sources.smelted_by(k)) do
          local r = prototypes.recipe[name]
          -- (Or what a wild plant near home gives, smelted by hand: Obsidiax's plates from rock bacteria. Before the recipe is researched
          -- too, or a goal asked at the start planned the plates as furnaces of its own column, four machines with no warm room for them.)
          local from = r and #r.ingredients == 1 and g.source(r.ingredients[1].name)
          if r and not r.hidden and util.crafted_by(r, SMELTING) and reach.surface_ok(r, g.rctx.surface)
              and (patch(r.ingredients[1].name) or (from and from.plant)) then
            ok = true
            break
          end
        end
      end
      if ok then out[k] = true end
    end
  end
  return out
end
-- What a cell is built from (besides its machine), so research for them is planned too.
M.CELL_PARTS = {"small-electric-pole", "inserter", "wooden-chest"}
-- Science packs, in order: keep-busy automates the next one it doesn't make yet.
local LADDER = {"automation-science-pack", "logistic-science-pack", "mall", "military-science-pack", "chemical-science-pack",
  "production-science-pack", "utility-science-pack"}
-- The mall: what the engineer builds with, each made in an assembler filling a chest it takes them from
-- (the ones whose recipes are unlocked when it's planned), MALL_RATE per minute each.
M.MALL = {"transport-belt", "inserter", "small-electric-pole", "pipe", "underground-belt", "splitter", "long-handed-inserter",
  "electric-mining-drill", "stone-furnace", "assembling-machine-1"}
local MALL_RATE = 2

---------------------------------------------------------------------------
-- Planning: an AND/OR search over a recipe graph. An item can be made by any of its recipes (OR); a
-- recipe needs all of its ingredients, its unlocking research, a machine and a surface it works on (AND).
-- The graph is the loaded game's (game_graph) or a small made-up one for tests (fixture_graph), so the
-- search itself never touches the game.

local function append_unique(list, seen, items)
  for _, x in ipairs(items) do
    if not seen[x] then seen[x] = true; list[#list + 1] = x end
  end
end

-- Unresearched technologies up to and including `name`, prerequisites first.
local function tech_path(g, name, out, seen, stack, blockers)
  local t = g.tech(name)
  if not t then blockers[#blockers + 1] = {code = "UNKNOWN_TECH", what = name, text = "no technology " .. name}; return end
  if t.researched or seen[name] then return end
  if stack[name] then blockers[#blockers + 1] = {code = "CYCLE", what = name, text = name .. " needs itself"}; return end
  stack[name] = true
  for _, pre in ipairs(t.prerequisites) do tech_path(g, pre, out, seen, stack, blockers) end
  stack[name] = nil
  seen[name] = true
  out[#out + 1] = name
end

-- The research that unlocks a recipe: the shortest path among the technologies that unlock it.
local function unlock_research(g, recipe)
  local best
  for _, tech in ipairs(g.unlocks(recipe)) do
    local out, blockers = {}, {}
    tech_path(g, tech, out, {}, {}, blockers)
    if not best or #blockers < #best.blockers or (#blockers == #best.blockers and #out < #best.research) then
      best = {research = out, blockers = blockers, tech = tech}
    end
  end
  return best
end

-- The research that lets the engineer have `item` at all: machines and cell parts are hand-crafted, so
-- they need a recipe unlocked, not a production line (which would be circular: assemblers make the
-- circuits that assemblers are made of).
local function unlock_item(ctx, item)
  local g = ctx.g
  local best
  for _, name in ipairs(g.producers(item)) do
    if g.enabled(name) then return {research = {}, blockers = {}, size = 0} end
    local u = unlock_research(g, name)
    if u and (not best or #u.blockers < #best.blockers or (#u.blockers == #best.blockers and #u.research < #best.research)) then
      best = {research = u.research, blockers = u.blockers, size = 0}
    end
  end
  return best or {research = {}, blockers = {{code = "RECIPE_LOCKED", what = item, text = "no research left unlocks " .. item}}, size = 0}
end

local function score(o) return {#o.blockers, #o.research, o.renamed and 1 or 0, o.size} end
local function better(a, b)
  local sa, sb = score(a), score(b)
  for i = 1, #sa do
    if sa[i] ~= sb[i] then return sa[i] < sb[i] end
  end
  return false
end

local function merge(into, from)
  append_unique(into.research, into.research_seen, from.research)
  into.blocker_seen = into.blocker_seen or {}
  for _, b in ipairs(into.blockers) do into.blocker_seen[b.code .. ":" .. b.what] = true end
  for _, b in ipairs(from.blockers) do
    local k = b.code .. ":" .. b.what
    if not into.blocker_seen[k] then into.blocker_seen[k] = true; into.blockers[#into.blockers + 1] = b end
  end
  into.size = into.size + (from.size or 0)
  if from.cyclic then into.cyclic = true end
end

-- An item that can't be had here (no source, nothing that works here makes it) but another planet has:
-- what's below it becomes one NEEDS_IMPORT of it (the owner brings plates, not ore), the highest such
-- item in the chain winning; never the goal's own item (depth 0). Below an item this surface does give
-- another way (Fulgora's plates from scrap), an import isn't asked for: it stays a missing source.
-- Only graphs with `import` (the game's, or a fixture's `imports`) do this. `best` is returned as is
-- when nothing changes; blockers are copied, never edited (other choices share them).
local function imported(ctx, item, depth, best)
  local g = ctx.g
  if not g.import then return best end
  if not best.blockers[1] then return best end
  local imports_below = false
  for _, b in ipairs(best.blockers) do
    if b.code == "NEEDS_IMPORT" then imports_below = true end
  end
  local planets = depth > 0 and g.import(item)
  if planets then
    return {source = {kind = "import", planets = planets, text = "brought by your owner (found on " .. table.concat(planets, ", ") .. ")"},
      research = {}, size = 0, import = planets,
      blockers = {{code = "NEEDS_IMPORT", what = item, item = item, planets = planets, text = "needs " .. item}}}
  end
  if imports_below and g.native(item) then
    local o = {}
    for k, v in pairs(best) do o[k] = v end
    o.blockers = {}
    for _, b in ipairs(best.blockers) do
      o.blockers[#o.blockers + 1] = (b.code ~= "NEEDS_IMPORT" or b.fuel) and b or {code = "NO_SOURCE", what = b.what,
        text = "no " .. b.what .. " on " .. g.planet .. " (" .. item .. " comes here another way the engineer can't automate yet)"}
    end
    return o
  end
  return best
end

-- A fluid from a tile of it here with an offshore pump that takes it: a raw source (the pump, like a machine,
-- only needs its recipe unlocked: it's hand-crafted). Nil when no tile of it is here; a NO_PUMP blocker when
-- no pump takes it. Of several pumps, the one needing the least (blockers, research), then the first by item.
local function pumped(ctx, fluid)
  local p = ctx.g.pumps and ctx.g.pumps(fluid)
  if not (p and p.present) then return nil end
  local best
  for _, c in ipairs(p.candidates) do
    local o = {source = {kind = "pump", fluid = fluid, pump_item = c.pump_item, pump_entity = c.pump_entity,
      text = "pumped by " .. (c.pump_entity:find("^[aeiou]") and "an " or "a ") .. c.pump_entity .. " from " .. fluid .. " tiles"}, research = {}, research_seen = {}, blockers = {}, size = 0}
    if not c.unlocked then merge(o, unlock_item(ctx, c.pump_item)) end
    o.research_seen = nil
    if not best or better(o, best) then best = o end
  end
  return best or {research = {}, blockers = {{code = "NO_PUMP", what = fluid, text = "no offshore pump here takes " .. fluid ..
    (#p.other > 0 and (" (" .. table.concat(p.other, ", ") .. " only pump other fluids)") or "")}}, size = 0}
end

-- The best way to get `item` (`kind` "fluid" for a fluid, else an item): {recipe or source, research,
-- blockers, size}. Memoized (by kind and name) unless a cycle shaped it (the same item can be fine when
-- reached another way). A fluid is never supplied, acquired as an item or imported: a fluid resource (crude
-- oil) is mined, a tile of it pumped, else it's made by a recipe.
local function choose(ctx, item, stack, depth, kind)
  local g = ctx.g
  local fluid = kind == "fluid"
  local key = fluid and ("fluid:" .. item) or item
  if ctx.memo[key] then return ctx.memo[key] end
  if not fluid and ctx.supplied[item] then return {supplied = true, research = {}, blockers = {}, size = 0} end
  local source = g.source(item, kind)
  if source then
    local o = {source = source, research = {}, blockers = {}, size = 0}
    ctx.memo[key] = o
    return o
  end
  local pump = fluid and pumped(ctx, item) or nil
  if pump and not pump.blockers[1] then
    ctx.memo[key] = pump
    return pump
  end
  if stack[key] then
    return {research = {}, blockers = {{code = "CYCLE", what = item, text = item .. " is needed to make itself"}}, size = 0, cyclic = true}
  end
  if depth > MAX_DEPTH then
    return {research = {}, blockers = {{code = "TOO_DEEP", what = item, text = item .. " is too many steps away"}}, size = 0}
  end
  stack[key] = true
  local best
  local candidates = ctx.only and ctx.only[item] and {ctx.only[item]} or g.producers(item, kind)
  for _, name in ipairs(candidates) do
    local r = g.recipe(name)
    local o = {recipe = name, research = {}, research_seen = {}, blockers = {}, size = 1, renamed = name ~= item}
    if not g.enabled(name) then
      local unlock = unlock_research(g, name)
      if unlock then
        merge(o, {research = unlock.research, blockers = unlock.blockers})
      else
        o.blockers[#o.blockers + 1] = {code = "RECIPE_LOCKED", what = name, text = "no research left unlocks the recipe " .. name}
      end
    end
    local ok, why = g.surface_ok(name)
    if not ok then o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = name, text = name .. " can't be made here: " .. why} end
    local machine, unfit = g.machine(r.category, name)
    if not machine and unfit and unfit.why == "surface" then
      o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes works here: " .. unfit.name .. " can't, " .. tostring(unfit.text)}
    elseif not machine and unfit and unfit.why == "fuel" then
      o.blockers[#o.blockers + 1] = {code = "NO_FUEL", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes can run here: nothing obtainable here fuels the " .. unfit.name}
    elseif not machine and unfit and unfit.why == "steam" then
      o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes can be built into a goal yet: the " .. unfit.name .. " runs on steam piped to it (a boiler, water and pipes), which goals don't build"}
    elseif not machine and unfit then
      -- (Machines make the category, but none has a fluid box for each of the recipe's fluids.)
      o.blockers[#o.blockers + 1] = {code = "NO_FLUID_INPUT", what = name, text = "no machine for " .. r.category ..
        " recipes takes the fluids " .. name .. " uses (" .. unfit.name .. " has no fluid box for them)"}
    elseif not machine then
      o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = r.category, text = "no machine makes " .. r.category .. " recipes"}
    elseif machine.no_fuel then
      local nf = machine.no_fuel
      local why = nf.name .. " needs " .. (#nf.categories > 0 and table.concat(nf.categories, " or ") or "its") ..
        " fuel; none obtainable here yet"
      -- Fuel another planet has: the owner is asked for it (NEEDS_IMPORT, `fuel`: kept as an import whatever
      -- the item it fuels is, see imported), else it stays NO_FUEL.
      local fuel = g.fuel_import and g.fuel_import(nf)
      o.blockers[#o.blockers + 1] = fuel and {code = "NEEDS_IMPORT", what = fuel.item, item = fuel.item, planets = fuel.planets,
        fuel = nf.name, per_machine = fuel.per_machine, why = why, hint = fuel.hint, text = "needs " .. fuel.item}
        or {code = "NO_FUEL", what = nf.name, text = why .. (g.fuel_hint and g.fuel_hint(nf) or ""),
          plan = g.fuel_plan and g.fuel_plan(nf) or nil}
    elseif not machine.unlocked and machine.item then
      merge(o, unlock_item(ctx, machine.item))
    end
    for _, i in ipairs(r.ingredients) do merge(o, choose(ctx, i.name, stack, depth + 1, i.type)) end
    if not best or better(o, best) then best = o end
  end
  stack[key] = nil
  -- (A tile of the fluid with no pump for it: that blocker, unless a recipe does better.)
  if pump and (not best or better(pump, best)) then best = pump end
  if not best then
    -- (A fluid a resource gives, with no well of it within reach of home: that is said, apart from a fluid nothing here makes.)
    local wells = fluid and ctx.g.wells and ctx.g.wells(item)
    best = wells and {research = {}, blockers = {{code = "NO_WELL", what = item, text = "no " .. wells .. " well within reach of home gives " .. item ..
        " (no recipe or " .. item .. " tiles do either)"}}, size = 0}
      or {research = {}, blockers = {{code = "NO_SOURCE", what = item, text = fluid and
      ("no recipe, resource or " .. item .. " tiles near home give " .. item) or ("no recipe or resource makes " .. item)}}, size = 0}
  end
  best.alternatives = #candidates > 1 and candidates or nil
  -- (Also after a cycle: whether an item is an import doesn't depend on the way it was reached. Never a fluid.)
  if not fluid then best = imported(ctx, item, depth, best) end
  if not best.cyclic then ctx.memo[key] = best end
  return best
end

-- The entry of recipe `name` (making `item`, of `kind`) in ctx.made, made when it is not there yet.
local function made_entry(ctx, name, item, kind)
  local entry = ctx.made[name]
  if entry then return entry end
  local r = ctx.g.recipe(name)
  -- (Its fluids, for the executor: the fluid ingredients' names, how many item ingredients, any fluid product.)
  local fluid_in, items_in, fluid_out, items_list = {}, 0, false, {}
  -- (The recipe as the graph has it, real or a test's: what each fluid takes a craft and what a craft yields in items, byproducts
  -- too, for sizing a row against the pump and one inserter.)
  local fluid_amount, out_items = {}, 0
  -- (Typed: every ingredient and product as {name, kind, amount}, for the stage graph.)
  local ins, outs = {}, {}
  for _, i in ipairs(r.ingredients) do
    ins[#ins + 1] = {name = i.name, kind = i.type == "fluid" and "fluid" or "item", amount = i.amount}
    if i.type == "fluid" then fluid_in[#fluid_in + 1] = i.name; fluid_amount[i.name] = i.amount
    else items_in = items_in + 1; items_list[#items_list + 1] = {name = i.name, amount = i.amount} end
  end
  for _, p in ipairs(r.products) do
    outs[#outs + 1] = {name = p.name, kind = p.type == "fluid" and "fluid" or "item",
      amount = (p.amount or ((p.amount_min or 1) + (p.amount_max or 1)) / 2) * (p.probability or 1)}
    if p.type == "fluid" then fluid_out = true
    else out_items = out_items + (p.amount or (((p.amount_min or 1) + (p.amount_max or 1)) / 2)) * (p.probability or 1) end
  end
  entry = {recipe = name, item = item, kind = kind == "fluid" and "fluid" or nil, rate = 0, crafts = 0, category = r.category,
    energy = r.energy, fluid = r.fluid, ingredients = #r.ingredients,
    fluid_in = #fluid_in > 0 and fluid_in or nil, items_in = items_in, items_list = items_list, fluid_out = fluid_out or nil,
    fluid_amount = fluid_amount, out_items = out_items, ins = ins, outs = outs}
  ctx.made[name] = entry
  ctx.made_order[#ctx.made_order + 1] = name
  return entry
end

-- Adds what it takes to make `rate` per minute of `item` (`kind` "fluid" for a fluid) along the chosen
-- recipes: ctx.made (recipes, upstream first) and ctx.raw (supplies, keyed like choose's memo).
local function expand(ctx, item, rate, stack, kind)
  local o = choose(ctx, item, {}, 0, kind)
  local key = kind == "fluid" and ("fluid:" .. item) or item
  if not o.recipe or stack[key] then
    if not ctx.raw[key] then
      ctx.raw[key] = {item = item, rate = 0, source = o.source, supplied = o.supplied, fluid = kind == "fluid" or nil}
      ctx.raw_order[#ctx.raw_order + 1] = key
    end
    ctx.raw[key].rate = ctx.raw[key].rate + rate
    return
  end
  local r = ctx.g.recipe(o.recipe)
  local crafts = rate / math.max(plan.makes(r, item), 0.001)
  stack[key] = true
  for _, i in ipairs(r.ingredients) do expand(ctx, i.name, crafts * i.amount, stack, i.type) end
  stack[key] = nil
  local entry = made_entry(ctx, o.recipe, item, kind)
  entry.alternatives = entry.alternatives or o.alternatives
  entry.rate, entry.crafts = entry.rate + rate, entry.crafts + crafts
end

-- The goals whose output chests give an item, on `surface` (a name), of `owner` (nil: every owner's), by item: {owner, goal (id), chests = {positions}}, in
-- owner and goal order. A cells goal's or a belt line's outputs (`block.outputs`, its own item), a fluid line's, an outpost's
-- chest: the chests of goals that exist and aren't cancelled or blocked (a paused one's chest still holds its stock).
function M.suppliers(surface, owner)
  local out = {}
  local owners = {}
  for o in pairs(storage.goals or {}) do if owner == nil or o == owner then owners[#owners + 1] = o end end
  table.sort(owners)
  for _, o in ipairs(owners) do
    for _, goal in ipairs(storage.goals[o].list) do
      if goal.surface == surface and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" then
        local chests = {}
        local item = goal.item
        if goal.outpost and goal.outpost.chest then
          chests[1], item = goal.outpost.chest, goal.outpost.product or item
        else
          for _, op in ipairs(goal.block and goal.block.outputs or {}) do
            if op.chest then chests[#chests + 1] = op.chest end
          end
        end
        if #chests > 0 and item and goal.item ~= "mall" then
          local list = out[item] or {}
          list[#list + 1] = {engineer = o, goal = goal.id, chests = chests}
          out[item] = list
        end
      end
    end
  end
  return out
end

local function round(x) return math.floor(x * 10 + 0.5) / 10 end

-- Co-products of fluid recipes (docs/plans/fluids-complex.md commit 7): a recipe that makes fluids beside the one asked for (advanced oil
-- processing: heavy and light oil beside petroleum gas) makes them in the same crafts, so they have to go somewhere or the machine stops.
-- Every fluid some recipe of the plan makes must be taken by one that uses it. A fluid nothing uses is given a consumer from the recipes
-- that take it and make only fluids the plan already has (cracking: heavy into light, light into petroleum gas), the crafts of the
-- recipes that can change solved so that every fluid balances to nothing (what is made is what is used: a tank holds a startup, not a surplus),
-- and the water they take is a raw like any other. With no consumer, or no solution, the goal is refused before anything is built:
-- NO_OUTLET, "No sustainable outlet for <fluid>: X units/s surplus"; a ring of recipes feeding each other is UNSUPPORTED_LOOP.
-- Rates are per minute inside, like the entries'.
local BALANCE_MAX = 4 -- recipes added to take co-products
local function net_per_craft(e)
  local n = {}
  for _, o in ipairs(e.outs or {}) do if o.kind == "fluid" then n[o.name] = (n[o.name] or 0) + o.amount end end
  for _, i in ipairs(e.ins or {}) do if i.kind == "fluid" then n[i.name] = (n[i.name] or 0) - i.amount end end
  return n
end

-- Solves A x = b (n by n, Gauss with partial pivoting); nil when singular.
local function solve_linear(A, b)
  local n = #b
  for c = 1, n do
    local best = c
    for r = c + 1, n do if math.abs(A[r][c]) > math.abs(A[best][c]) then best = r end end
    if math.abs(A[best][c]) < 1e-9 then return nil end
    A[c], A[best], b[c], b[best] = A[best], A[c], b[best], b[c]
    for r = c + 1, n do
      local f = A[r][c] / A[c][c]
      for k = c, n do A[r][k] = A[r][k] - f * A[c][k] end
      b[r] = b[r] - f * b[c]
    end
  end
  local x = {}
  for r = n, 1, -1 do
    local sum = b[r]
    for k = r + 1, n do sum = sum - A[r][k] * x[k] end
    x[r] = sum / A[r][r]
  end
  return x
end

local function balance_coproducts(ctx, goal_item, goal_rate, research, seen, blockers)
  local g = ctx.g
  local function entries() local out = {} for _, name in ipairs(ctx.made_order) do out[#out + 1] = ctx.made[name] end return out end
  local function totals()
    local made, used = {}, {}
    for _, e in ipairs(entries()) do
      for _, o in ipairs(e.outs or {}) do if o.kind == "fluid" then made[o.name] = (made[o.name] or 0) + o.amount * e.crafts end end
      for _, i in ipairs(e.ins or {}) do if i.kind == "fluid" then used[i.name] = (used[i.name] or 0) + i.amount * e.crafts end end
    end
    return made, used
  end
  local made, used = totals()
  local surplus, names = {}, {}
  for f, m in pairs(made) do
    if f ~= goal_item and m - (used[f] or 0) > 1e-6 then surplus[f] = m - (used[f] or 0); names[#names + 1] = f end
  end
  if #names == 0 then return end
  table.sort(names)
  local function no_outlet(f)
    blockers[#blockers + 1] = {code = "NO_OUTLET", what = f, text = "No sustainable outlet for " .. f .. ": " .. util.per_s(surplus[f] or 0) ..
      " units/s surplus (nothing the engineer can build takes it and makes only fluids this goal uses)"}
  end
  -- The producers of the surplus (their crafts can change) and the recipes added to take it.
  local unknown, added = {}, {}
  for _, e in ipairs(entries()) do
    for _, o in ipairs(e.outs or {}) do
      if o.kind == "fluid" and surplus[o.name] then unknown[e.recipe] = true end
    end
  end
  -- Consumers, one at a time, for every fluid some recipe makes that no recipe takes.
  local function fluids_in_plan()
    local set = {}
    for _, e in ipairs(entries()) do
      for _, o in ipairs(e.outs or {}) do if o.kind == "fluid" then set[o.name] = true end end
      for _, i in ipairs(e.ins or {}) do if i.kind == "fluid" then set[i.name] = true end end
    end
    return set
  end
  for _ = 1, BALANCE_MAX + #names do
    local m2, u2 = totals()
    local todo
    local list = {}
    for f in pairs(m2) do list[#list + 1] = f end
    table.sort(list)
    for _, f in ipairs(list) do
      if not todo and f ~= goal_item then
        local taken = false
        for _, e in ipairs(entries()) do for _, i in ipairs(e.ins or {}) do if i.kind == "fluid" and i.name == f then taken = true end end end
        if not taken then todo = f end
      end
    end
    if not todo then break end
    if #added >= BALANCE_MAX then no_outlet(todo) return end
    local present = fluids_in_plan()
    local pick
    for _, name in ipairs(g.consumers and g.consumers(todo) or {}) do
      if not pick and not ctx.made[name] then
        local r = g.recipe(name)
        local ok, fluid_out = true, false
        for _, pr in ipairs(r.products) do
          if pr.type ~= "fluid" or not present[pr.name] or pr.name == todo then ok = false else fluid_out = true end
        end
        local unlock = ok and fluid_out and not g.enabled(name) and unlock_research(g, name) or nil
        if ok and fluid_out and (g.enabled(name) or (unlock and #unlock.blockers == 0)) then pick = name end
      end
    end
    if not pick then no_outlet(todo) return end
    local r = g.recipe(pick)
    local first = r.products[1]
    local entry = made_entry(ctx, pick, first.name, "fluid")
    added[#added + 1] = pick
    unknown[pick] = true
    if not g.enabled(pick) then
      local u = unlock_research(g, pick)
      append_unique(research, seen, u.research)
    end
  end
  -- A ring of recipes feeding each other isn't a layout of one isolated net per edge.
  local list = entries()
  local maker = {}
  for _, e in ipairs(list) do for _, o in ipairs(e.outs or {}) do if o.kind == "fluid" then maker[o.name] = maker[o.name] or {}; table.insert(maker[o.name], e.recipe) end end end
  local state = {}
  local function visit(name)
    if state[name] == 1 then return true end
    if state[name] == 2 then return false end
    state[name] = 1
    for _, i in ipairs(ctx.made[name].ins or {}) do
      if i.kind == "fluid" then for _, from in ipairs(maker[i.name] or {}) do if from ~= name and visit(from) then return true end end end
    end
    state[name] = 2
    return false
  end
  for _, e in ipairs(list) do
    if visit(e.recipe) then
      blockers[#blockers + 1] = {code = "UNSUPPORTED_LOOP", what = e.recipe, text = "its fluids go round in a ring of recipes (" .. e.recipe ..
        " among them), which isn't built (one isolated net from each output to one input)"}
      return
    end
  end
  -- The crafts that balance: one equation for every fluid the changeable recipes make (made minus used is nothing), one unknown for each.
  local cols, eqs = {}, {}
  for _, e in ipairs(list) do if unknown[e.recipe] then cols[#cols + 1] = e end end
  local eset = {}
  for _, e in ipairs(cols) do for _, o in ipairs(e.outs or {}) do if o.kind == "fluid" and not eset[o.name] then eset[o.name] = true; eqs[#eqs + 1] = o.name end end end
  table.sort(eqs)
  if #eqs ~= #cols then
    blockers[#blockers + 1] = {code = "UNSUPPORTED_LOOP", what = cols[1] and cols[1].recipe or goal_item, text = #cols .. " recipes take up " .. #eqs ..
      " co-product fluids: the balance isn't one crafts count for each, which isn't built"}
    return
  end
  local A, b = {}, {}
  for r, f in ipairs(eqs) do
    A[r] = {}
    for c, e in ipairs(cols) do A[r][c] = net_per_craft(e)[f] or 0 end
    local fixed = 0
    for _, e in ipairs(list) do if not unknown[e.recipe] then fixed = fixed + (net_per_craft(e)[f] or 0) * e.crafts end end
    -- (The fluid the goal asks for is what is left over: its rate.)
    b[r] = -fixed + (f == goal_item and goal_rate or 0)
  end
  local x = solve_linear(A, b)
  local bad = not x
  for _, v in ipairs(x or {}) do if v < -1e-6 then bad = true end end
  if bad then no_outlet(names[1]) return end
  for c, e in ipairs(cols) do
    e.crafts = math.max(0, x[c])
    local first = (g.recipe(e.recipe).products[1])
    local makes = plan.makes(g.recipe(e.recipe), e.item)
    e.rate = e.crafts * math.max(makes, 0)
  end
  -- What the recipes now take of fluids nothing in the plan makes: water for the refinery and the crackers, the crude oil: raws, resized.
  made, used = totals()
  local rawsets = {}
  for f, u in pairs(used) do
    if not made[f] then
      local key = "fluid:" .. f
      if not ctx.raw[key] then expand(ctx, f, 0, {}, "fluid") end
      rawsets[key] = u
      -- (What the added recipes need to have: the source of each raw fluid, its research and blockers.)
      local o = choose(ctx, f, {}, 0, "fluid")
      append_unique(research, seen, o.research)
      local listed = {}
      for _, bl in ipairs(blockers) do listed[bl.code .. ":" .. bl.what] = true end
      for _, bl in ipairs(o.blockers) do
        if not listed[bl.code .. ":" .. bl.what] then blockers[#blockers + 1] = bl end
      end
    end
  end
  for key, u in pairs(rawsets) do ctx.raw[key].rate = u end
  ctx.flows = {}
  local all = {}
  for f in pairs(fluids_in_plan()) do all[#all + 1] = f end
  table.sort(all)
  for _, f in ipairs(all) do ctx.flows[#ctx.flows + 1] = {fluid = f, made = made[f] or 0, used = used[f] or 0} end
end

-- Plans `rate` per minute of `item`: {recipes (upstream first, with machine counts), raw, research
-- (prerequisites first), blockers, trace}. `opts.recipe` picks the target's recipe; `opts.supplied` are
-- items taken as given; `opts.parts` are items to build with (their research is planned too).
function M.resolve(g, item, rate, opts)
  opts = opts or {}
  local ctx = {g = g, memo = {}, made = {}, made_order = {}, raw = {}, raw_order = {}, supplied = opts.supplied or {},
    only = opts.recipe and {[item] = opts.recipe} or nil}
  -- (A name that's only a fluid is planned as one.)
  local kind = g.kind and g.kind(item) or "item"
  local top = choose(ctx, item, {}, 0, kind)
  local research, seen = {}, {}
  local blockers = {}
  for _, b in ipairs(top.blockers) do blockers[#blockers + 1] = b end
  append_unique(research, seen, top.research)
  local trace = {}
  if top.recipe then
    expand(ctx, item, rate, {}, kind)
    -- (The fluids its recipes make beside it: taken, or the goal refused.)
    balance_coproducts(ctx, item, rate, research, seen, blockers)
  elseif not top.blockers[1] and top.source and (top.source.kind == "gather" or top.source.kind == "chop") and g.rctx then
    -- Only by hand here (ruins, rocks, plants, trees): which, and what research by doing would automate it.
    -- (Plants are "harvested from existing", the rest "collected by hand".)
    local plants, other = {}, {}
    local function note(name)
      local list = prototypes.entity[name].type == "plant" and plants or other
      list[#list + 1] = name
    end
    local n = 0
    for _, src in ipairs(sources.of(item)) do
      if not src.resource and n < 3 and reach.present(g.rctx, src.name) then n = n + 1; note(src.name) end
    end
    if n == 0 then note(top.source.entity) end
    local hint = g.doing_hint and g.doing_hint(function(i) return i == item end)
    local ways = {}
    if #plants > 0 then ways[#ways + 1] = harvest_text(table.concat(plants, ", ")) end
    if #other > 0 then ways[#ways + 1] = "collected by hand from " .. table.concat(other, ", ") .. " here" end
    local how = table.concat(ways, " and ")
    blockers[#blockers + 1] = {code = "NOT_MADE", what = item, text = item .. " is " .. how ..
      ", so it can't be a goal yet; to automate it: " .. (hint or "nothing here makes it by machine yet") ..
      ". For some now, call give (or insert) with it and its count"}
  elseif not top.blockers[1] and g.rctx and reach.plant_hint(g.rctx, item) then
    -- (Plant-sourced here, with no drillable deposit near home: farmed or harvested.)
    blockers[#blockers + 1] = {code = "NOT_MADE", what = item, text = sources.plant_text(item, reach.plant_hint(g.rctx, item))}
  elseif not top.blockers[1] then
    blockers[#blockers + 1] = {code = "NOT_MADE", what = item, text = item .. (top.supplied
      and " comes from drills and furnaces (keep-busy's build order grows those), not assemblers" or
      (top.source and top.source.kind == "pump" and " is pumped, not made" or " is mined, not made")) ..
      -- (A fluid can't be given or carried: no give/insert hint.)
      (kind == "fluid" and ", so it can't be a goal" or
        ", so it can't be a goal. For some now, call give (or insert) with it and its count: that builds drills for it if it needs them")}
  end
  local recipes = {}
  for _, name in ipairs(ctx.made_order) do
    local e = ctx.made[name]
    local machine = g.machine(e.category, name)
    if machine then
      e.machine = machine.name
      e.machine_type = machine.type
      e.exact = e.crafts * e.energy / (60 * machine.speed)
      e.count = math.max(1, math.ceil(e.exact - 0.001))
      if not machine.unlocked and machine.item then append_unique(research, seen, unlock_item(ctx, machine.item).research) end
    end
    recipes[#recipes + 1] = e
    trace[#trace + 1] = e.item .. ": recipe " .. name .. (e.alternatives and (" (of " .. table.concat(e.alternatives, ", ") .. ")") or "") ..
      ", " .. util.rate_text(e.rate) .. (e.count and (" in " .. e.count .. " " .. e.machine) or "")
  end
  -- (The fluids that are made and used inside the plan: what a craft of each recipe makes beside the item asked for goes to the recipes that take it.)
  for _, fl in ipairs(ctx.flows or {}) do
    if fl.made > 0 and fl.used > 0 then
      trace[#trace + 1] = fl.fluid .. ": " .. util.per_s(fl.made) .. " units/s made, " .. util.per_s(fl.used) .. " used"
    end
  end
  for _, part in ipairs(opts.parts or {}) do
    local o = unlock_item(ctx, part)
    append_unique(research, seen, o.research)
    for _, b in ipairs(o.blockers) do blockers[#blockers + 1] = b end
  end
  local raw = {}
  local plant_notes = {}
  for _, key in ipairs(ctx.raw_order) do
    local r = ctx.raw[key]
    -- Wild plants are a finite patch: harvesting existing ones feeds the plan only when the plants standing near home cover PLANT_HORIZON of the
    -- rate (so many items over 30 game minutes, from what each plant gives); else NO_SOURCE naming the shortfall and how to plant them. The count
    -- stops at what is needed (sources.count_near, cached), so a plan costs one bounded scan per plant kind.
    local src = r.source
    if src and src.plant and g.rctx and not r.supplied and not r.fluid then
      local per_plant = math.max(sources.yield(src.entity, r.item), 0.01)
      local items = r.rate / 60 * PLANT_HORIZON
      local needed = math.max(1, math.ceil(items / per_plant))
      local have = sources.count_near(g.rctx.surface, "plants:" .. src.entity, {src.entity}, g.rctx.center, needed)
      -- (A farm goal of the engineer's for it: its tower plants and harvests again, so the wild plants aren't all there is.)
      if have < needed and not (opts.farmed and opts.farmed[r.item]) then
        local hint = reach.plant_hint(g.rctx, r.item)
        local way = hint and (hint.tower_unlocked and ("build a " .. hint.tower .. " and plant " .. hint.seed .. " (the farm step: `goal` for " .. hint.seed .. ")")
          or ("research agriculture and build a " .. hint.tower .. " to plant " .. hint.seed))
          or "research agriculture and build an agricultural tower to plant it"
        local text = "only " .. have .. " " .. src.entity .. " near home, " ..
          util.per_s(r.rate) .. "/s of " .. r.item .. " needs " .. needed .. " for " .. math.floor(PLANT_HORIZON / 60) .. " min: " .. way
        if have > 0 and hint then
          -- Some stand and a tower could plant more later (research, the parts): not a reason to refuse the goal. It harvests what there is,
          -- plans the research toward the farm, and the farm is added once it can be (`plant_notes`, M.add and watch_wild).
          plant_notes[#plant_notes + 1] = {item = r.item, rate = r.rate, entity = src.entity, text = text}
          trace[#trace + 1] = "wild " .. r.item .. " won't last: " .. text
        else
          blockers[#blockers + 1] = {code = "NO_SOURCE", what = r.item, plant_short = r.rate, text = text}
        end
      end
    end
    raw[#raw + 1] = r
    trace[#trace + 1] = r.item .. ": " .. util.rate_text(r.rate) .. " " .. (r.supplied and "from the base" or
      (r.source and r.source.text) or "with no source")
  end
  for _, t in ipairs(research) do trace[#trace + 1] = "research " .. t end
  -- Items with no way to get them (deeper than the chosen recipe) are blockers too.
  local listed = {}
  for _, b in ipairs(blockers) do listed[b.code .. ":" .. b.what] = true end
  for _, e in ipairs(recipes) do
    local o = ctx.memo[e.kind == "fluid" and ("fluid:" .. e.item) or e.item] or choose(ctx, e.item, {}, 0, e.kind)
    for _, b in ipairs(o.blockers) do
      if not listed[b.code .. ":" .. b.what] then listed[b.code .. ":" .. b.what] = true; blockers[#blockers + 1] = b end
    end
  end
  -- What to ask the owner for: IMPORT_MINUTES at the rate it's needed (or opts.amount, a one-off).
  local ask_owner
  for i, b in ipairs(blockers) do
    if b.code == "NEEDS_IMPORT" and b.fuel then
      -- Fuel for IMPORT_MINUTES of the burners it fuels.
      local machines = 0
      for _, e in ipairs(recipes) do
        if e.machine == b.fuel then machines = machines + (e.count or 1) end
      end
      local count = b.per_machine * math.max(1, machines)
      b = {code = b.code, what = b.what, item = b.item, planets = b.planets, count = count, fuel = b.fuel,
        text = b.why .. ": " .. imports.ask_text(b.what, g.planet or "this planet", count, b.planets) .. ", then ask me again" ..
          (b.hint and ("; or " .. b.hint) or "")}
      blockers[i] = b
      ask_owner = ask_owner or {item = b.what, count = count, planets = b.planets}
    elseif b.code == "NEEDS_IMPORT" then
      local need = ctx.raw[b.what] and ctx.raw[b.what].rate or rate
      local count = opts.amount or math.max(1, math.ceil(need * IMPORT_MINUTES - 0.001))
      b = {code = b.code, what = b.what, item = b.item, planets = b.planets, count = count,
        -- (Planning doesn't count what the owner brought yet: the goal is asked for again once it's there.)
        text = imports.ask_text(b.what, g.planet or "this planet", count, b.planets) .. ", then ask me again"}
      blockers[i] = b
      ask_owner = ask_owner or {item = b.what, count = count, planets = b.planets}
    end
  end
  -- A burner nothing here fuels yet, with a recipe giving what it burns (Obsidiax's cubes): not a blocker. The goal researches the way
  -- to that recipe when it is by action, or when the goal already does lab research (`fuel` says which); it is made where its machine is
  -- and the burners are fed from it (autopilot's hand smelting and maintenance).
  local has_lab = false
  for _, t in ipairs(research) do
    local tech = g.tech and g.tech(t)
    if tech and not tech.trigger then has_lab = true end
  end
  local fuel_made
  -- (Its research goes first: the plates its recipes give more of are what the rest of the research is smelted from.)
  local lead, lead_seen = {}, {}
  for i = #blockers, 1, -1 do
    local b = blockers[i]
    local plan = b.code == "NO_FUEL" and b.plan
    if plan and (plan.by_action or has_lab) then
      table.remove(blockers, i)
      append_unique(lead, lead_seen, plan.by_action and plan.plan or plan.research)
      fuel_made = fuel_made or {}
      fuel_made[#fuel_made + 1] = {machine = b.what, fuel = plan.fuel, recipe = plan.recipe}
      trace[#trace + 1] = b.what .. " burns " .. plan.fuel .. ": made by " .. plan.recipe .. " (research " .. table.concat(plan.research, ", ") .. ")"
      for _, t in ipairs(plan.plan or plan.research) do trace[#trace + 1] = "research " .. t end
    end
  end
  if #lead > 0 then
    local rest = {}
    for _, t in ipairs(research) do
      if not lead_seen[t] then rest[#rest + 1] = t end
    end
    for k in ipairs(research) do research[k] = nil end
    for _, t in ipairs(lead) do research[#research + 1] = t; seen[t] = true end
    for _, t in ipairs(rest) do research[#research + 1] = t end
  end
  for _, b in ipairs(blockers) do trace[#trace + 1] = "blocked: " .. b.text end
  return {item = item, rate = rate, recipe = top.recipe, fuel_made = fuel_made, plant_notes = plant_notes, alternatives = top.alternatives, recipes = recipes, raw = raw,
    research = research, blockers = blockers, trace = trace, ask_owner = ask_owner, flows = ctx.flows}
end

-- The loaded game's recipes and technologies, for one force on one surface. Raw sources are what this
-- surface has (placed by its map generation, or near `center`, default the spawn), and imports what it
-- can't give but other planets do: asked of reach and imports.lua afresh (one memo per graph), never of
-- world.lua's cached facts. `g.rctx` is that reach context, for the caller's own makeable questions.
function M.game_graph(force, surface, center, at_hand)
  center = center or force.get_spawn_position(surface)
  local rctx = reach.context(force, surface, center)
  local chk = imports.checker(force, surface, center, rctx)
  local mgs = surface.map_gen_settings
  -- (With the surface: a burner machine counts only when something obtainable here fuels it. For a fluid line's
  -- machine also a fuel at hand (`at_hand`, a set of items the engineer holds or a starter chest has: Obsidiax's
  -- obsidian cubes for its ice foundry); never for other recipes, whose machines would burn that up and stop.)
  local ctx = plan.context(force, surface)
  local hctx = ctx
  if at_hand and ctx.fuel_ok then
    hctx = plan.context(force, surface)
    local base = hctx.fuel_ok
    hctx.fuel_ok = function(p)
      if base(p) then return true end
      local burner = reach.burner(p)
      for name in pairs(at_hand) do
        if reach.burns(burner, name) then return true end
      end
      return false
    end
  end
  -- The same without the fuel check, to tell "only unfuelable burners make this" (NO_FUEL) apart.
  local plain = plan.context(force)
  local unlocks = {}
  for name, tech in pairs(prototypes.technology) do
    for _, effect in ipairs(tech.effects or {}) do
      if effect.type == "unlock-recipe" then
        unlocks[effect.recipe] = unlocks[effect.recipe] or {}
        table.insert(unlocks[effect.recipe], name)
      end
    end
  end
  for _, list in pairs(unlocks) do table.sort(list) end
  local found, machines, unfit = {}, {}, {}
  local g = {rctx = rctx, planet = chk.planet, import = chk.import, native = chk.native, elsewhere = chk.elsewhere}
  g.kind = function(name) return not prototypes.item[name] and prototypes.fluid[name] and "fluid" or "item" end
  -- Electricity the engineer can't supply here: no power source near home (evaluate's POWER) and no water
  -- tiles for the steam it builds (Obsidiax). Asked only when a category has both burners and other machines.
  local no_power
  local function unpowered()
    if no_power == nil then
      no_power = #M.power_sources(surface, force, center) == 0 and not g.pumps("water").present
    end
    return no_power
  end
  ctx.unpowered, hctx.unpowered = unpowered, unpowered
  -- (Recipes making it as that kind: an item and a fluid may share a name.)
  g.producers = function(item, kind)
    local want = kind == "fluid" and "fluid" or "item"
    local out = {}
    for _, r in ipairs(ctx.index[item] or {}) do
      local makes = false
      for _, p in ipairs(r.products) do
        if p.name == item and (p.type == "fluid") == (want == "fluid") then makes = true end
      end
      if makes then out[#out + 1] = r.name end
    end
    table.sort(out)
    return out
  end
  -- (The recipes taking `fluid` as an ingredient, by name: for a fluid some recipe makes that nothing in the plan uses.)
  g.consumers = function(fluid)
    local out = {}
    for name, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-fluid", elem_filters = {{filter = "name", name = fluid}}}}) do
      if not r.hidden then out[#out + 1] = name end
    end
    table.sort(out)
    return out
  end
  g.recipe = function(name)
    local r = prototypes.recipe[name]
    local fluid = false
    for _, x in ipairs(r.ingredients) do if x.type == "fluid" then fluid = true end end
    for _, x in ipairs(r.products) do if x.type == "fluid" then fluid = true end end
    -- Of several categories, the one whose machine plan.recipe_machine picks (the first with a buildable
    -- machine, else the first with any machine, in the recipe's order).
    local _, category = plan.recipe_machine(ctx, r)
    return {name = name, ingredients = r.ingredients, products = r.products, category = category, energy = r.energy, fluid = fluid}
  end
  g.enabled = function(name)
    local r = force.recipes[name]
    return r ~= nil and r.enabled
  end
  g.surface_ok = function(name) return reach.surface_ok(prototypes.recipe[name], surface) end
  g.unlocks = function(name)
    local out = {}
    for _, t in ipairs(unlocks[name] or {}) do
      local tech = force.technologies[t]
      if tech and tech.enabled and not tech.researched then out[#out + 1] = t end
    end
    return out
  end
  g.tech = function(name)
    local t = force.technologies[name]
    if not t then return nil end
    local pre = {}
    for n in pairs(t.prerequisites) do pre[#pre + 1] = n end
    table.sort(pre)
    local trigger = t.prototype.research_trigger
    return {name = name, prerequisites = pre, researched = t.researched, trigger = trigger and plan.trigger_text(trigger)}
  end
  -- Only what this surface has: an entity dropping it that its map generation places or that's near home
  -- (an earlier breakdown stage counts, reach.present). A resource first, else trees, rocks, ruins, plants.
  -- A fluid (`kind` "fluid") only from a resource (crude oil); tiles of it are g.pumps'.
  g.source = function(item, kind)
    local fluid = kind == "fluid"
    local key = fluid and ("fluid:" .. item) or item
    if found[key] == nil then
      local s = false
      do
        -- (Resources by any product, fluids too: crude oil is a resource's fluid, not in sources.of.)
        for _, name in ipairs(imports.protos().resources[item] or {}) do
          if imports.placed(mgs, name) or reach.present(rctx, name) then
            local res = prototypes.entity[name]
            local miner = plan.miner_for(ctx, res.resource_category)
            s = {kind = "mine", entity = name, miner = miner and miner.name, text = "mined from " .. name}
            break
          end
        end
        local other
        for _, src in ipairs((s or fluid) and {} or sources.of(item)) do
          if not src.resource and (imports.placed(mgs, src.name) or reach.present(rctx, src.name)) then
            other = src
            break
          end
        end
        if not s and other then
          local kind = prototypes.entity[other.name].type
          -- (Plants: the executor harvests grown ones and waits for growing ones; nothing plants or replants them.)
          s = kind == "tree" and {kind = "chop", entity = other.name, text = "chopped from trees"}
            or kind == "plant" and {kind = "gather", plant = true, entity = other.name, text = harvest_text(other.name)}
            or {kind = "gather", entity = other.name, text = "gathered from " .. other.name}
        end
      end
      found[key] = s
    end
    return found[key] or nil
  end
  -- The resource that gives `fluid` (a name), when one does, whether or not a well is here: for the NO_WELL blocker.
  g.wells = function(fluid)
    local names = imports.protos().resources[fluid]
    return names and names[1] or nil
  end
  -- Tiles giving `fluid` (placed by this surface's map generation or near home) and the offshore pumps for
  -- it (reach.pumps_for): {present, candidates, other}.
  g.pumps = function(fluid)
    local p = reach.pumps_for(rctx, fluid)
    local present = p.near
    local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
    for _, t in ipairs(not present and tiles and imports.protos().fluid_tiles[fluid] or {}) do
      if tiles[t] then present = true; break end
    end
    return {present = present, candidates = p.candidates, other = p.other}
  end
  -- The machine for `category`; with `recipe` (a name), one with a fluid box for each of its fluids. Nil and
  -- {name, why, text} when machines make the category but none can be used here (see below).
  g.machine = function(category, recipe)
    local proto_r = recipe and prototypes.recipe[recipe]
    local key = proto_r and plan.recipe_fluids(proto_r) and (category .. "|" .. recipe) or category
    if machines[key] == nil then
      -- (A fluid recipe's machine may burn a fuel at hand: hctx.)
      local c = key ~= category and hctx or ctx
      local m = plan.machine_for(c, category, proto_r)
      -- Every machine the force can build now for this is a burner nothing obtainable here fuels (Fulgora's
      -- stone furnace at the start): say so (NO_FUEL) rather than plan research for one that isn't a burner.
      local no_fuel
      if c.fuel_ok then
        local any = m
        if not (m and m.built) then
          local built = plan.machine_for(plain, category, proto_r)
          if built and built.built and built.proto.burner_prototype then any = built end
        end
        -- (Also machine_for's unfuelled burner where there's no electricity.)
        if any and any.proto.burner_prototype and not c.fuel_ok(any.proto) then
          local cats = {}
          for c in pairs(any.proto.burner_prototype.fuel_categories or {}) do cats[#cats + 1] = c end
          table.sort(cats)
          no_fuel = {name = any.proto.name, categories = cats, energy = any.proto.energy_usage or 0}
          -- (The burner itself: with fuel brought it works, and no research toward another machine is planned.)
          m = any
        end
      end
      -- None here: why, when machines make the category at all ({name, why}): none has the recipe's fluid boxes
      -- ("fluid"), or the one that does can't work on this surface ("surface", with the reason) or burns
      -- nothing obtainable here ("fuel"). Nil: no machine makes the category.
      if not m then
        local fits = plan.machine_for(plain, category, proto_r)
        if fits then
          local ok, why = reach.surface_ok(fits.proto, surface)
          unfit[key] = ok and {name = fits.proto.name, why = "fuel"} or {name = fits.proto.name, why = "surface", text = why}
        elseif key ~= category then
          local any = plan.machine_for(plain, category)
          unfit[key] = any and {name = any.proto.name, why = "fluid"} or nil
        end
        -- (Only machines that run on piped steam make it: Lignumis's steam assembler.)
        if not unfit[key] then
          local piped = plan.piped_for(category)
          unfit[key] = piped and {name = piped, why = "steam"} or nil
        end
      end
      local item = m and m.proto.items_to_place_this and m.proto.items_to_place_this[1]
      machines[key] = m and {name = m.proto.name, type = m.proto.type, speed = plan.crafting_speed(m.proto),
        unlocked = m.built, item = item and item.name, no_fuel = no_fuel} or false
    end
    if machines[key] then return machines[key] end
    return nil, unfit[key]
  end
  -- Research by doing within reach now (prerequisites done, a mine-entity trigger whose entity is near home
  -- or placed by this surface's map generation) that unlocks a recipe making something `want` accepts:
  -- "mine fulgoran-ruin-vault to unlock recycling". Technologies by name; nil when there's none.
  g.doing_hint = function(want)
    local names = {}
    for name, tech in pairs(force.technologies) do
      if tech.enabled and not tech.researched then names[#names + 1] = name end
    end
    table.sort(names)
    for _, name in ipairs(names) do
      local tech = force.technologies[name]
      local trigger = tech.prototype.research_trigger
      local ready = trigger ~= nil and trigger.type == "mine-entity"
      for _, pre in pairs(ready and tech.prerequisites or {}) do
        if not pre.researched then ready = false end
      end
      -- (2.1 lists `entities`; one `entity` before. The first by name that's here.)
      local entity
      if ready then
        local list = {}
        for _, x in pairs(trigger.entities or {trigger.entity}) do list[#list + 1] = type(x) == "table" and x.name or x end
        table.sort(list)
        for _, n in ipairs(list) do
          if not entity and (imports.placed(mgs, n) or reach.present(rctx, n)) then entity = n end
        end
      end
      if entity then
        for _, effect in ipairs(tech.prototype.effects or {}) do
          local r = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
          for _, p in ipairs(r and r.products or {}) do
            if p.type == "item" and want(p.name) then return "mine " .. entity .. " to unlock " .. name end
          end
        end
      end
    end
  end
  -- For burner `nf` nothing here fuels yet: the way to a fuel it burns that is the least research away (Obsidiax: the
  -- foundry's bacteria recipes give obsidian cubes). {recipe, fuel, research (its technologies, prerequisites first),
  -- first (what the first of them asks, or nil), by_action (every one of them a research trigger: no lab, no packs),
  -- plan (the technologies of every recipe giving that fuel that costs no more and is by action too, to be researched)}, or nil.
  local fuel_plans = {}
  g.fuel_plan = function(nf)
    if fuel_plans[nf.name] ~= nil then return fuel_plans[nf.name] or nil end
    local burner, best, found = reach.burner(prototypes.entity[nf.name]), nil, {}
    local function by_action(list)
      for _, t in ipairs(list) do
        local tech = g.tech(t)
        if not (tech and tech.trigger) then return false end
      end
      return true
    end
    for _, f in ipairs(reach.fuels()) do
      for _, name in ipairs(reach.burns(burner, f.name) and g.producers(f.name) or {}) do
        local u = not g.enabled(name) and g.surface_ok(name) and unlock_research(g, name)
        if u and not u.blockers[1] and u.research[1] then
          local c = {recipe = name, fuel = f.name, research = u.research}
          found[#found + 1] = c
          if not best or #c.research < #best.research or (#c.research == #best.research and name < best.recipe) then best = c end
        end
      end
    end
    if not best then fuel_plans[nf.name] = false; return nil end
    best.first = g.tech(best.research[1]).trigger
    best.by_action = by_action(best.research)
    -- (Every recipe of that fuel as near, by action: Obsidiax's iron and copper bacteria both give cubes and plates.)
    best.plan = {}
    local seen = {}
    append_unique(best.plan, seen, best.research)
    for _, c in ipairs(found) do
      if best.by_action and c.fuel == best.fuel and #c.research <= #best.research and by_action(c.research) then
        append_unique(best.plan, seen, c.research)
      end
    end
    fuel_plans[nf.name] = best
    return best
  end
  -- The same as text after the NO_FUEL blocker, or "".
  g.fuel_hint = function(nf)
    local best = g.fuel_plan(nf)
    if not best then return "" end
    return " (the recipe " .. best.recipe .. " gives " .. best.fuel .. ": research " .. table.concat(best.research, ", ") ..
      (best.first and ("; first: " .. best.first) or "") .. ", then ask for this again)"
  end
  -- A fuel to ask the owner for when nothing here fuels burner `nf` (g.machine's no_fuel): one it burns that
  -- can't be made here now (whatever this planet gives later: Fulgora's coal synthesis) but another planet
  -- gives; a mined resource's first (coal), then ones that don't spoil, then by fuel value and name.
  -- {item, planets, per_machine (IMPORT_MINUTES of one machine at full use), hint} or nil.
  g.fuel_import = function(nf)
    if not chk.elsewhere then return nil end
    local cats = {}
    for _, c in ipairs(nf.categories) do cats[c] = true end
    local best, best_rank
    for _, f in ipairs(reach.fuels()) do
      local fits = false
      for _, c in ipairs(f.categories) do if cats[c] then fits = true end end
      local planets = fits and not reach.makeable(rctx, f.name) and chk.elsewhere(f.name)
      if planets and #planets > 0 then
        local it = prototypes.item[f.name]
        local rank = ((imports.protos().resources[f.name] or {})[1] ~= nil and 0 or 2) + ((it.get_spoil_ticks() or 0) > 0 and 1 or 0)
        -- (reach.fuels is by fuel value, then name: the first of the best rank wins.)
        if not best or rank < best_rank then best, best_rank = {item = f.name, planets = planets, value = f.value}, rank end
        if rank == 0 then break end
      end
    end
    if not best then return nil end
    best.per_machine = math.max(1, math.ceil(nf.energy * 60 * 60 * IMPORT_MINUTES / best.value - 0.001))
    best.hint = g.doing_hint(function(item) return reach.burns(prototypes.entity[nf.name].burner_prototype, item) end)
    return best
  end
  return g
end

-- A made-up graph for tests: {recipes = {{name, ingredients, products, category, energy, enabled}} (an
-- ingredient or product is {name, amount, type} or [name, amount, type], type "item" by default or "fluid"),
-- technologies = {{name, prerequisites, unlocks, researched}}, sources = {item names}, fluid_sources = {fluids
-- mined from a resource}, fluids = {names that are only fluids}, tiles = {fluids with tiles here}, pumps =
-- {{name, item, fluid (its filter; none takes any), unlocked}}, fluid_miner = the drill entity of the fluid sources, machines = {category = machine or [machines]}
-- with machine = {name, speed, unlocked, item, type, inputs, outputs} (inputs/outputs: fluid box filters, "*"
-- for any), wrong_surface = {recipe names}}.
function M.fixture_graph(f)
  local recipes, techs, unlocks, producers, sources, wrong = {}, {}, {}, {}, {}, {}
  for _, r in ipairs(f.recipes or {}) do
    local function list(xs)
      local out = {}
      for _, x in ipairs(xs or {}) do out[#out + 1] = {name = x.name or x[1], amount = x.amount or x[2] or 1, type = x.type or x[3] or "item"} end
      return out
    end
    recipes[r.name] = {name = r.name, ingredients = list(r.ingredients), products = list(r.products), category = r.category or "crafting",
      energy = r.energy or 1, enabled = r.enabled == true}
    recipes[r.name].fluid = plan.recipe_fluids(recipes[r.name]) ~= nil
    for _, p in ipairs(recipes[r.name].products) do
      local uses = false
      for _, i in ipairs(recipes[r.name].ingredients) do if i.name == p.name then uses = true end end
      local key = (p.type == "fluid" and "fluid:" or "") .. p.name
      if not uses then
        producers[key] = producers[key] or {}
        table.insert(producers[key], r.name)
      end
    end
  end
  for _, list in pairs(producers) do table.sort(list) end
  for _, t in ipairs(f.technologies or {}) do
    techs[t.name] = {name = t.name, prerequisites = t.prerequisites or {}, researched = t.researched == true}
    table.sort(techs[t.name].prerequisites)
    for _, r in ipairs(t.unlocks or {}) do
      unlocks[r] = unlocks[r] or {}
      table.insert(unlocks[r], t.name)
    end
  end
  for _, s in ipairs(f.sources or {}) do sources[s] = {kind = "mine", text = "mined"} end
  -- (`fluid_miner`: the drill entity of the fluid resources, so the executor can plan a pumpjack for them.)
  for _, s in ipairs(f.fluid_sources or {}) do sources["fluid:" .. s] = {kind = "mine", text = "mined", miner = f.fluid_miner, entity = f.fluid_miner and "crude-oil" or nil} end
  local only_fluids, tiles = {}, {}
  for _, n in ipairs(f.fluids or {}) do only_fluids[n] = true end
  for _, n in ipairs(f.tiles or {}) do tiles[n] = true end
  for _, r in ipairs(f.wrong_surface or {}) do wrong[r] = true end
  local machines = f.machines or {crafting = {name = "assembler", speed = 1, unlocked = true}}
  local function boxes(m)
    local out = {}
    for _, x in ipairs(m.inputs or {}) do out[#out + 1] = {kind = "input", filter = x ~= "*" and x or nil} end
    for _, x in ipairs(m.outputs or {}) do out[#out + 1] = {kind = "output", filter = x ~= "*" and x or nil} end
    return out
  end
  -- imports = {item = {planets}}: items this surface can't give that those planets do; native = {items}:
  -- items it gives some other way (no import asked for below them). Without `imports`, no import logic.
  local elsewhere, native = f.imports, {}
  for _, n in ipairs(f.native or {}) do native[n] = true end
  local import = elsewhere and function(item)
    local p = not native[item] and elsewhere[item]
    return p and #p > 0 and p or nil
  end or nil
  return {
    planet = f.planet or "this planet",
    import = import,
    native = function(item) return native[item] == true end,
    elsewhere = function(item) return elsewhere and elsewhere[item] or {} end,
    kind = function(name) return only_fluids[name] and "fluid" or "item" end,
    producers = function(item, kind) return producers[(kind == "fluid" and "fluid:" or "") .. item] or {} end,
    recipe = function(name) return recipes[name] end,
    consumers = function(fluid)
      local out = {}
      for name, r in pairs(recipes) do
        for _, i in ipairs(r.ingredients) do if i.type == "fluid" and i.name == fluid then out[#out + 1] = name; break end end
      end
      table.sort(out)
      return out
    end,
    enabled = function(name) return recipes[name].enabled end,
    surface_ok = function(name) return not wrong[name], "wrong surface" end,
    unlocks = function(name)
      local out = {}
      for _, t in ipairs(unlocks[name] or {}) do if not techs[t].researched then out[#out + 1] = t end end
      return out
    end,
    tech = function(name) return techs[name] end,
    source = function(item, kind) return sources[(kind == "fluid" and "fluid:" or "") .. item] end,
    pumps = function(fluid)
      local out = {present = tiles[fluid] == true, candidates = {}, other = {}}
      for _, p in ipairs(f.pumps or {}) do
        if p.fluid and p.fluid ~= fluid then out.other[#out.other + 1] = p.item or p.name
        else
          out.candidates[#out.candidates + 1] = {fluid = fluid, pump_item = p.item or p.name, pump_entity = p.name, unlocked = p.unlocked ~= false}
        end
      end
      return out
    end,
    -- (Of a category's machines in order, the first with fluid boxes for the recipe's fluids.)
    machine = function(category, recipe)
      local list = machines[category]
      if not list then return nil end
      if list.name then list = {list} end
      local fl = recipe and recipes[recipe] and plan.recipe_fluids(recipes[recipe])
      for _, m in ipairs(list) do
        if not fl or plan.boxes_fit(boxes(m), fl) then
          return {name = m.name, type = m.type or "assembling-machine", speed = m.speed or 1, unlocked = m.unlocked ~= false, item = m.item}
        end
      end
      return nil, list[1] and {name = list[1].name, why = "fluid"}
    end,
  }
end

---------------------------------------------------------------------------
-- The ledger: storage.goals[engineer id] = {next = n, list = {goal, ...}}. Goal ids (g1, ...) are the engineer's own.

local function ledger(id)
  storage.goals = storage.goals or {}
  storage.goals[id] = storage.goals[id] or {next = 1, list = {}}
  return storage.goals[id]
end

function M.list(id) return ledger(id).list end

-- A goal another module made (outposts: goal.outpost): given its id here, its tasks' ids, and put in the ledger.
function M.add_custom(rec, goal)
  local book = ledger(rec.id)
  goal.id = "g" .. book.next
  book.next = book.next + 1
  for _, t in ipairs(goal.tasks) do
    t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
    t.parent, t.status = goal.id, "AVAILABLE"
  end
  book.list[#book.list + 1] = goal
  M.touch(goal, rec.id)
  return goal
end

-- The areas goals take on the map, for anything else looking for room: each goal's block (column or line) and
-- each farm's planting area (from when its site is chosen: its tower may not stand yet). Cancelled ones aside
-- unless `cancelled` (their buildings stay: stash keeps out of them too).
-- With `surface` (a name), only that surface's goals'.
local function add_areas(out, list, cancelled, surface)
  for _, goal in ipairs(list) do
    if (cancelled or goal.status ~= "CANCELLED") and (not surface or goal.surface == surface) then
      -- (A fluid line's block has a box per part and run of pipe, and its pairing lanes' ends; older ones, one box.)
      if goal.block and goal.block.boxes then
        for _, box in ipairs(goal.block.boxes) do out[#out + 1] = box end
      elseif goal.block and goal.block.area then out[#out + 1] = goal.block.area end
      if goal.farm and goal.farm.area then out[#out + 1] = goal.farm.area end
      -- (An outpost: its parts' box, and each pole of its connecting line on its own.)
      for _, box in ipairs(goal.outpost and goal.outpost.boxes or {}) do out[#out + 1] = box end
    end
  end
end

-- Where a goal's buildings are: the middle of the biggest box it takes, or nil (memory.lua's places follow it).
function M.site(goal)
  local boxes = {}
  add_areas(boxes, {goal}, true)
  local best, size
  for _, b in ipairs(boxes) do
    local x0, y0 = b.left_top and b.left_top.x or b[1][1], b.left_top and b.left_top.y or b[1][2]
    local x1, y1 = b.right_bottom and b.right_bottom.x or b[2][1], b.right_bottom and b.right_bottom.y or b[2][2]
    local n = (x1 - x0) * (y1 - y0)
    if not size or n > size then best, size = {x = (x0 + x1) / 2, y = (y0 + y1) / 2}, n end
  end
  return best
end

function M.areas(owner, cancelled, surface)
  local out = {}
  add_areas(out, ledger(owner).list, cancelled, surface)
  return out
end

-- The areas of every owner's goals on `surface` (a name), in owner order: what a new layout must keep out of, whoever
-- asked for the others.
function M.areas_on(surface, cancelled)
  local out = {}
  local owners = {}
  for o in pairs(storage.goals or {}) do owners[#owners + 1] = o end
  table.sort(owners)
  for _, o in ipairs(owners) do add_areas(out, storage.goals[o].list, cancelled, surface) end
  return out
end

-- A building a player or robot mined: when it's a part of a goal's fluid line, recorded as removed by the owner
-- (fluid_line.part_removed), so it isn't put back (control.lua's mined handler).
-- Whether `entity` is a belt line's fuel chest (any goal's, any origin, not cancelled): nothing takes from it but
-- the line (jobs' give and collecting, other goals' stock).
-- Also a farm's seed loop: its fuel chests, and its assembler (the seeds there are the tower's).
function M.fuel_chest(entity)
  if not (entity and entity.valid and (containers.is_chest(entity.type)
      or entity.type == "assembling-machine")) then return false end
  local p = entity.position
  -- (An assembler is only ever a seed loop's: no belt or outpost chests to look through for one.)
  local assembler = entity.type == "assembling-machine"
  for _, book in pairs(storage.goals or {}) do
    for _, goal in ipairs(book.list) do
      local loop = goal.status ~= "CANCELLED" and goal.surface == entity.surface.name and goal.farm and goal.farm.loop
      for _, part in ipairs(loop and loop.parts or {}) do
        if (part.role == "assembler" or (not assembler and part.fuel))
            and math.abs(part.position.x - p.x) < 0.1 and math.abs(part.position.y - p.y) < 0.1 then
          return true
        end
      end
      local L = not assembler and goal.status ~= "CANCELLED" and goal.block and goal.block.belt
      local at = L and L.fuel_chest
      if at and goal.surface == entity.surface.name and math.abs(at.x - p.x) < 0.1 and math.abs(at.y - p.y) < 0.1 then return true end
      -- (A mining outpost's burner lanes' chests.)
      local chests = not assembler and goal.outpost and goal.outpost.fuel_chests
      if chests and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
        for _, c in ipairs(chests) do
          if math.abs(c.x - p.x) < 0.1 and math.abs(c.y - p.y) < 0.1 then return true end
        end
      end
    end
  end
  return false
end

-- The unit number of the tower whose seed loop (farm.lua) has a part, or the tower itself, named `name` at p, among
-- this engineer's farms: those parts may stand in that tower's planting area, and are fed by their own arms.
function M.loop_tower(rec, name, p)
  local surface = rec.entity.surface.name
  local function at(q) return math.abs(q.x - p.x) < 0.1 and math.abs(q.y - p.y) < 0.1 end
  for _, goal in ipairs(M.list(rec.id)) do
    local F = goal.farm
    if F and F.loop and F.site and goal.status ~= "CANCELLED" and goal.surface == surface then
      if name == F.entity and at(F.site.tower) then return F.unit end
      for _, part in ipairs(F.loop.parts) do
        if at(part.position) and prototypes.item[part.item].place_result.name == name then return F.unit end
      end
      -- (A harvest inserter and chest already there aren't among the parts.)
      if (at(F.site.inserter) and name == prototypes.item[F.inserter].place_result.name)
        or (at(F.site.chest) and name == prototypes.item[F.chest].place_result.name) then return F.unit end
    end
  end
end

-- The underground pairs' lanes of every owner's fluid lines on `surface` (a name), not cancelled: {axis, line, lo, hi,
-- cat}, what a new pair keeps off (a compatible end on the same line within reach would pair with it).
function M.lanes_on(surface, cancelled, near)
  if near and not cancelled then return M.lanes_near(surface, near) end
  local out = {}
  local owners = {}
  for o in pairs(storage.goals or {}) do owners[#owners + 1] = o end
  table.sort(owners)
  for _, o in ipairs(owners) do
    for _, goal in ipairs(storage.goals[o].list) do
      local b = goal.block
      if b and b.fluid and (cancelled or goal.status ~= "CANCELLED") and goal.surface == surface then
        for _, F in ipairs(fluid_line.fluids(b)) do
          for _, g in ipairs(F.grounds or {}) do
            -- (With `near` ({x0, y0, x1, y1}, tiles): the lanes whose line and span reach it.)
            local x = g.axis == "x"
            if not near or ((x and g.line >= near.y0 and g.line <= near.y1 and g.hi >= near.x0 and g.lo <= near.x1)
                or (not x and g.line >= near.x0 and g.line <= near.x1 and g.hi >= near.y0 and g.lo <= near.y1)) then
              out[#out + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}}
            end
          end
        end
      end
    end
  end
  return out
end

-- Every owner's fluid lines' claimed tiles on `surface` (fluid_line.claims), not cancelled, as "x,y" keys.
function M.fluid_claims(surface, cancelled, near)
  if near and not cancelled then return M.claims_near(surface, near) end
  local out = {}
  local owners = {}
  for o in pairs(storage.goals or {}) do owners[#owners + 1] = o end
  table.sort(owners)
  for _, o in ipairs(owners) do
    for _, goal in ipairs(storage.goals[o].list) do
      local b = goal.block
      if b and b.fluid and (cancelled or goal.status ~= "CANCELLED") and goal.surface == surface then
        for _, F in ipairs(fluid_line.fluids(b)) do
          for _, k in ipairs(fluid_line.claims(F, near)) do out[#out + 1] = k end
        end
      end
    end
  end
  return out
end

-- A counter per surface (kept in storage) that moves whenever what goals reserve there does, and the index of those reservations
-- by chunk (32 tiles), kept in storage and updated in place for the one goal that changed: `touch(goal)` is called whenever a
-- goal is added, its layout (block, an outpost's boxes, a farm's area) is set or cleared, or it is cancelled; every owner's, every
-- kind. A search that checks a layout over several calls reads `layout_rev` at each and starts again when it moved; a question
-- about one place (boxes, fluid claims, pairs' lanes) reads the chunks round it, never every goal on the surface.
-- idx = {boxes = {chunk = {{g, box}}}, claims = {chunk = {{g, x, y}}}, lanes = {chunk = {lane}}, by_goal = {key = {b = {chunks},
-- c = {chunks}, l = {chunks}}}}, a goal's key "owner:id".
local CHUNK = 32
local function chunk_range(x0, y0, x1, y1)
  return math.floor(x0 / CHUNK), math.floor(y0 / CHUNK), math.floor(x1 / CHUNK), math.floor(y1 / CHUNK)
end

-- What a goal reserves, the way add_areas, fluid_claims and lanes_on read it: its boxes, its fluid line's claimed tiles, its pairs' lanes.
local function goal_parts(goal)
  local boxes, claims, lanes, outlets = {}, {}, {}, {}
  local b = goal.block
  if b and b.boxes then
    for _, box in ipairs(b.boxes) do boxes[#boxes + 1] = box end
  elseif b and b.area then boxes[#boxes + 1] = b.area end
  if goal.farm and goal.farm.area then boxes[#boxes + 1] = goal.farm.area end
  for _, box in ipairs(goal.outpost and goal.outpost.boxes or {}) do boxes[#boxes + 1] = box end
  if b and b.fluid then
    for slot, F in ipairs(fluid_line.fluids(b)) do
      -- (A tank's body and the tiles its connections open onto: what an entity built, turned or removed there changes.)
      if F.outlet then outlets[#outlets + 1] = {slot = slot, boxes = fluid_line.outlet_boxes(F)} end
      for _, k in ipairs(fluid_line.claims(F)) do
        local x, y = k:match("^(-?%d+),(-?%d+)$")
        claims[#claims + 1] = {x = tonumber(x), y = tonumber(y)}
      end
      for _, g in ipairs(F.grounds or {}) do
        lanes[#lanes + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}}
      end
    end
  end
  return boxes, claims, lanes, outlets
end

local function add_entry(index, chunks, c, entry)
  local list = index[c] or {}
  list[#list + 1] = entry
  index[c] = list
  chunks[#chunks + 1] = c
end

local function index_goal(idx, key, goal)
  local boxes, claims, lanes, outlets = goal_parts(goal)
  local held = {b = {}, c = {}, l = {}, o = {}}
  for _, out in ipairs(outlets) do
    local x0, y0, x1, y1 = 1e9, 1e9, -1e9, -1e9
    for _, bx in ipairs(out.boxes) do
      x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y)
      x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y)
    end
    local cx0, cy0, cx1, cy1 = chunk_range(x0, y0, x1, y1)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do add_entry(idx.outlets, held.o, cx .. "," .. cy, {g = key, slot = out.slot, boxes = out.boxes}) end
    end
  end
  for _, box in ipairs(boxes) do
    local cx0, cy0, cx1, cy1 = chunk_range(box.left_top.x, box.left_top.y, box.right_bottom.x, box.right_bottom.y)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do add_entry(idx.boxes, held.b, cx .. "," .. cy, {g = key, box = box}) end
    end
  end
  for _, c in ipairs(claims) do
    add_entry(idx.claims, held.c, math.floor(c.x / CHUNK) .. "," .. math.floor(c.y / CHUNK), {g = key, x = c.x, y = c.y})
  end
  for _, lane in ipairs(lanes) do
    lane.g = key
    local x0, y0, x1, y1
    if lane.axis == "x" then x0, y0, x1, y1 = lane.lo, lane.line, lane.hi, lane.line else x0, y0, x1, y1 = lane.line, lane.lo, lane.line, lane.hi end
    local cx0, cy0, cx1, cy1 = chunk_range(x0, y0, x1, y1)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do add_entry(idx.lanes, held.l, cx .. "," .. cy, lane) end
    end
  end
  idx.by_goal[key] = held
end

local function unindex_goal(idx, key)
  local held = idx.by_goal[key]
  if not held then return end
  for kind, index in pairs({b = idx.boxes, c = idx.claims, l = idx.lanes, o = idx.outlets}) do
    local done = {}
    for _, c in ipairs(held[kind]) do
      if not done[c] then
        done[c] = true
        local keep = {}
        for _, e in ipairs(index[c] or {}) do if e.g ~= key then keep[#keep + 1] = e end end
        index[c] = #keep > 0 and keep or nil
      end
    end
  end
  idx.by_goal[key] = nil
end

-- The owner whose ledger holds `goal` (by identity), or nil. Remembered per goal in the runtime (a lookup's answer, not a decision's
-- input: lost with a load, found again): one walk of the ledgers fills it for every goal, so touches after it cost nothing.
local OWNERS = setmetatable({}, {__mode = "k"})
local function owner_of(goal)
  local o = OWNERS[goal]
  if o ~= nil then return o end
  for owner, book in pairs(storage.goals or {}) do
    for _, g in ipairs(book.list) do OWNERS[g] = owner end
  end
  return OWNERS[goal]
end

-- The index is versioned: a save from before it, or one with another shape (0.2.24's), is dropped and made again.
local INDEX_VERSION = 3
local function current(idx)
  return idx and idx.version == INDEX_VERSION and idx.by_goal and idx.boxes and idx.claims and idx.lanes and idx.outlets and idx or nil
end

-- `owner`: the ledger's owner when the caller knows it (else looked up).
function M.touch(goal, owner)
  local surface = goal.surface
  if not surface then return end -- (a stand-in goal of a test, with no surface: nothing reserved on any)
  storage.layout_revs = storage.layout_revs or {}
  storage.layout_revs[surface] = (storage.layout_revs[surface] or 0) + 1
  local idx = storage.layout_index and storage.layout_index[surface]
  if not idx then return end -- (made, a few goals a call, by the first question)
  if not current(idx) then storage.layout_index[surface] = nil return end -- (an old shape: dropped, made again)
  if owner ~= nil then OWNERS[goal] = owner end
  local o = owner_of(goal)
  if o == nil then return end
  local key = o .. ":" .. goal.id
  unindex_goal(idx, key)
  if goal.status ~= "CANCELLED" then index_goal(idx, key, goal) end
end

-- The revision moves without a goal changing: something a layout must keep clear of appeared (an agricultural tower built).
function M.bump(surface)
  storage.layout_revs = storage.layout_revs or {}
  storage.layout_revs[surface] = (storage.layout_revs[surface] or 0) + 1
end

function M.layout_rev(surface)
  return (storage.layout_revs or {})[surface] or 0
end

-- Makes the index of `surface` over several calls with a cursor kept in storage (`idx.owners` the ledgers' owners, sorted, `idx.oi` the
-- ledger being read, `idx.gi` the next goal in it): at most BUILD_PER_CALL goals are visited a call, no list of them is made. A goal
-- touched meanwhile is indexed by the touch and indexed again, replacing its entries, if the cursor reaches it later; one added
-- meanwhile is reached by the cursor (the ledger is read live). True when the index is whole.
local BUILD_PER_CALL = 6
-- Goals read per game tick by every caller together (the planners, each build event): past it a call reads none and says not ready, so a
-- burst of events can't make the whole ledger in one tick. `clock` stands in for game.tick (tests); `force` (layout_index: a caller that
-- needs it whole now) isn't held to it or counted.
local BUILD_PER_TICK = 6
function M.layout_ready(surface, force, clock)
  storage.layout_index = storage.layout_index or {}
  local idx = storage.layout_index[surface]
  if idx and not current(idx) then idx = nil end
  if not idx then
    idx = {version = INDEX_VERSION, boxes = {}, claims = {}, lanes = {}, outlets = {}, by_goal = {}, owners = {}, oi = 1, gi = 1}
    for o in pairs(storage.goals or {}) do idx.owners[#idx.owners + 1] = o end
    table.sort(idx.owners)
    storage.layout_index[surface] = idx
  end
  if not idx.owners then return true end
  local now = clock or game.tick
  local work = storage.layout_work
  if not work or work.tick ~= now then work = {tick = now, n = 0}; storage.layout_work = work end
  local n = 0
  while n < BUILD_PER_CALL and (force or work.n < BUILD_PER_TICK) do
    local o = idx.owners[idx.oi]
    if o == nil then idx.owners, idx.oi, idx.gi = nil, nil, nil return true end
    local list = (storage.goals[o] or {list = {}}).list
    local goal = list[idx.gi]
    if not goal then
      idx.oi, idx.gi = idx.oi + 1, 1
    else
      idx.gi, n = idx.gi + 1, n + 1
      if not force then work.n = work.n + 1 end
      OWNERS[goal] = o
      if goal.surface == surface then
        local key = o .. ":" .. goal.id
        unindex_goal(idx, key)
        if goal.status ~= "CANCELLED" then index_goal(idx, key, goal) end
      end
    end
  end
  return false
end

-- The index, whole: one built in steps (layout_ready) by the planner before it asks; any other caller that finds it unfinished
-- finishes it at once.
function M.layout_index(surface)
  while not M.layout_ready(surface, true) do end
  return storage.layout_index[surface]
end

-- The reservations' boxes that overlap `area` (a box), from the index: what a layout there must keep clear of.
function M.areas_near(surface, area)
  local idx = M.layout_index(surface)
  local out, seen = {}, {}
  local cx0, cy0, cx1, cy1 = chunk_range(area.left_top.x, area.left_top.y, area.right_bottom.x, area.right_bottom.y)
  for cx = cx0, cx1 do
    for cy = cy0, cy1 do
      for _, e in ipairs(idx.boxes[cx .. "," .. cy] or {}) do
        local a = e.box
        if not seen[a] then
          seen[a] = true
          if a.left_top.x < area.right_bottom.x and area.left_top.x < a.right_bottom.x and a.left_top.y < area.right_bottom.y and area.left_top.y < a.right_bottom.y then
            out[#out + 1] = a
          end
        end
      end
    end
  end
  return out
end

-- The goal reservation a ghost's footprint `foot` runs into, as `rec` may hear of it, or nil. Read live from the index (only the
-- chunks under `foot`). Goal ids are per engineer: an id is only given for rec's own goal (the one it can cancel); a goal of the same
-- owner's other engineer is named by that engineer, item and area; another owner's by nothing. When several overlap, the one rec has
-- least say over comes first (cancelling its own wouldn't free the spot).
-- Returns {key, goal = id|nil, item, engineer = number|nil, area = {x0, y0, x1, y1}|nil, why}.
function M.reservation(rec, surface, foot)
  local idx = M.layout_index(surface)
  local best, best_rank, best_box
  local cx0, cy0, cx1, cy1 = chunk_range(foot.left_top.x, foot.left_top.y, foot.right_bottom.x, foot.right_bottom.y)
  for cx = cx0, cx1 do
    for cy = cy0, cy1 do
      for _, e in ipairs(idx.boxes[cx .. "," .. cy] or {}) do
        if site.overlaps(foot, e.box) then
          local id = tonumber(e.g:match("^(-?%d+):"))
          local other = storage.engineers and storage.engineers[id]
          local rank = id == rec.id and 3 or (other and other.owner == rec.owner) and 2 or 1
          if not best or rank < best_rank or (rank == best_rank and e.g < best) then best, best_rank, best_box = e.g, rank, e.box end
        end
      end
    end
  end
  if not best then return nil end
  local why = "in an area reserved for a goal"
  if best_rank == 1 then return {key = "other", why = why .. " of another player's engineer"} end
  local id, goal_id = best:match("^(-?%d+):(.+)$")
  id = tonumber(id)
  local goal = M.get(id, goal_id)
  local a = {x0 = math.floor(best_box.left_top.x), y0 = math.floor(best_box.left_top.y),
    x1 = math.ceil(best_box.right_bottom.x), y1 = math.ceil(best_box.right_bottom.y)}
  local out = {key = best, item = goal and goal.item, area = a}
  local who
  if best_rank == 3 then
    out.goal, who = goal_id, ": your goal " .. goal_id
  else
    out.engineer = storage.engineers[id].number
    who = " of engineer #" .. tostring(out.engineer) .. " (not one of your goals)"
  end
  -- (No coordinates in the words: build_ghosts groups what it skipped by them, and a goal can have many boxes.)
  out.why = why .. who .. (out.item and (" (" .. out.item .. ")") or "")
  return out
end

-- The claims of every owner's fluid lines inside `near` ({x0, y0, x1, y1}, tiles), as "x,y" keys, from the index.
function M.claims_near(surface, near)
  local idx = M.layout_index(surface)
  local out = {}
  local cx0, cy0, cx1, cy1 = chunk_range(near.x0, near.y0, near.x1, near.y1)
  for cx = cx0, cx1 do
    for cy = cy0, cy1 do
      for _, c in ipairs(idx.claims[cx .. "," .. cy] or {}) do
        if c.x >= near.x0 and c.x <= near.x1 and c.y >= near.y0 and c.y <= near.y1 then out[#out + 1] = c.x .. "," .. c.y end
      end
    end
  end
  return out
end

-- The lanes of every owner's pairs whose line and span reach `near`, from the index.
function M.lanes_near(surface, near)
  local idx = M.layout_index(surface)
  local out, seen = {}, {}
  local cx0, cy0, cx1, cy1 = chunk_range(near.x0, near.y0, near.x1, near.y1)
  for cx = cx0, cx1 do
    for cy = cy0, cy1 do
      for _, g in ipairs(idx.lanes[cx .. "," .. cy] or {}) do
        if not seen[g] then
          seen[g] = true
          local x = g.axis == "x"
          if (x and g.line >= near.y0 and g.line <= near.y1 and g.hi >= near.x0 and g.lo <= near.x1)
              or (not x and g.line >= near.x0 and g.line <= near.x1 and g.hi >= near.y0 and g.lo <= near.y1) then
            out[#out + 1] = g
          end
        end
      end
    end
  end
  return out
end

-- A part the engineer built (jobs' place, control.lua's on_placed): when it's a part of one of the owner's fluid
-- lines, bound to it by unit number (fluid_line.bound).
function M.part_placed(rec, entity)
  if not (entity and entity.valid) then return end
  for _, goal in ipairs(ledger(rec.id).list) do
    local b = goal.block
    if b and b.fluid and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
      for _, F in ipairs(fluid_line.fluids(b)) do fluid_line.bound(F, b.kit, entity) end
    end
  end
end

-- Right before the engineer creates a part of a fluid line (jobs' place, `guard` carried by the place step): the goal is
-- still its owner's and running, and the part is still safe to put there (fluid_line.safe_part: not removed by the owner,
-- nothing foreign at the spot, no foreign endpoint in a pair's lane, no other network's pipe beside a pipe). True, or false
-- and why.
function M.place_guard(rec, guard)
  -- (A guard saved by 0.2.40 names its engineer `owner`: its key is the migrated id.)
  local goal = M.get(guard.engineer or guard.owner, guard.goal)
  local b = goal and goal.block
  if not (b and b.fluid) or goal.status == "CANCELLED" then return false, "its goal is gone" end
  if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return false, "its goal is " .. goal.status:lower() end
  local e = rec.entity
  return fluid_line.safe_part(e.surface, e.force, b, guard.kind, guard.name, {x = guard.x, y = guard.y}, guard.gi, guard.slot)
end

-- A part a player built by hand (control.lua's on_built_entity): when it is the same part as one of that player's own fluid
-- lines has at that spot (a mined or lost one put back as planned, and safe: fluid_line.restored), it is bound to the line
-- and the owner's removal there is cleared. Only the owner's own goals: another player's building is nobody's part.
function M.part_rebuilt(entity, player_index)
  if not (entity and entity.valid and player_index) then return end
  for _, id in ipairs(util.engineer_ids(player_index)) do
    local book = storage.goals and storage.goals[id]
    for _, goal in ipairs(book and book.list or {}) do
      local b = goal.block
      if b and b.fluid and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name and fluid_line.restored(b, entity) then
        goal.evaluated = nil
      end
    end
  end
end

-- Something was built, removed or turned (control.lua's events): the baselines of the tanks whose body or connection tiles it covers are dropped
-- (fluid_line.outlet_boxes; the entity's own bounding box against those boxes, not a distance between centers). Only the outlets in the
-- chunks it covers are looked at, from the layout index (`idx.outlets`). While the index is being made (a save from before it, or one with
-- another version) each event moves it on a few goals and drops every baseline on the surface instead (the epoch), so nothing counts
-- on a stale one.
function M.outlet_event(entity)
  if not (entity and entity.valid) then return end
  local surface = entity.surface.name
  local idx = storage.layout_index and storage.layout_index[surface]
  if not (current(idx) and not idx.owners) then
    storage.outlet_epoch = storage.outlet_epoch or {}
    storage.outlet_epoch[surface] = (storage.outlet_epoch[surface] or 0) + 1
    M.layout_ready(surface)
    return
  end
  local bb = entity.bounding_box
  local cx0, cy0, cx1, cy1 = chunk_range(bb.left_top.x - 0.5, bb.left_top.y - 0.5, bb.right_bottom.x + 0.5, bb.right_bottom.y + 0.5)
  local seen = {}
  for cx = cx0, cx1 do
    for cy = cy0, cy1 do
      for _, e in ipairs(idx.outlets[cx .. "," .. cy] or {}) do
        if not seen[e] then
          seen[e] = true
          for _, box in ipairs(e.boxes) do
            if bb.left_top.x < box.right_bottom.x - 0.05 and box.left_top.x < bb.right_bottom.x - 0.05
                and bb.left_top.y < box.right_bottom.y - 0.05 and box.left_top.y < bb.right_bottom.y - 0.05 then
              local owner, id = e.g:match("^(%-?%d+):(.+)$")
              local goal = owner and M.get(tonumber(owner), id)
              local F = goal and goal.block and goal.block.fluid and fluid_line.fluids(goal.block)[e.slot]
              if F and F.outlet then F.outlet.last, F.outlet.dirty = nil, true end
              break
            end
          end
        end
      end
    end
  end
end

-- A save from before this version: the index is dropped (made again, stepped), and a baseline of the old shape (a number) is dropped
-- with the tanks marked as needing a new one.
function M.migrate()
  storage.layout_index = nil
  for _, book in pairs(storage.goals or {}) do
    for _, goal in ipairs(book.list) do
      local b = goal.block
      for _, F in ipairs(b and b.fluid and fluid_line.fluids(b) or {}) do
        if F.outlet and type(F.outlet.last) ~= "table" then F.outlet.last, F.outlet.dirty = nil, true end
      end
    end
  end
end

function M.part_removed(entity)
  if not (entity and entity.valid) then return end
  for _, book in pairs(storage.goals or {}) do
    for _, goal in ipairs(book.list) do
      local b = goal.block
      if b and b.fluid and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
        for _, F in ipairs(fluid_line.fluids(b)) do
          if fluid_line.part_removed(F, b.kit, entity) then goal.evaluated = nil end
        end
      end
    end
  end
end

function M.get(owner, id)
  for _, goal in ipairs(ledger(owner).list) do
    if goal.id == id then return goal end
  end
end

local function power_sources(surface, force, near)
  return surface.find_entities_filtered{position = near, radius = 256, force = force,
    type = {"generator", "solar-panel", "electric-energy-interface", "burner-generator"}}
end
M.power_sources = power_sources

-- How the engineer can build a recipe's machines: "cell" (an assembler or furnace it places and feeds by
-- hand), or nil and why not. A furnace picks its recipe from what's put in it, so it can only make
-- recipes of one ingredient (steel from iron plates, bricks from stone).
-- A recipe with fluids is built only in the one shape fluid_line.lua builds: the plan's only recipe, one fluid
-- in (no item ingredients), pumped from tiles of it, items out, in one assembling machine. "fluid_line" and
-- {fluid, pump_item, pump_entity, recipe, machine, machine_item}, or nil and why not.
local MAX_ROW = 8 -- machines in one row
local MAX_UNITS = 12 -- machines in a graph
-- Items a second an inserter moves between two chests: its full swings (inserter_rotation_speed is revolutions a tick; a swing
-- there and back is one) of one item each, plus the stack bonus; the extension isn't counted (it's a small part of a swing).
-- Items a second an inserter moves between two chests (`name`, for `force`): the game moves an arm in whole ticks, so a half turn
-- (rotation_speed is revolutions a tick, a swing is half a revolution) takes ceil(0.5 / rotation_speed) ticks and a round trip twice
-- that (0.014: 36 and 72 ticks, 0.833 swings a second; test:fluid-lines inserter-rate measures the game moving 2% (basic) to 8% (fast) more, so this never counts on more than an inserter moves); each swing carries the
-- stack size: 1, the prototype's own bonus and the force's (bulk inserters: the force's bulk capacity bonus, the others': the
-- inserter stack size bonus). The extension is a small part of a swing and isn't counted: the figure is a little high for a long reach.
local function inserter_rate(name, force)
  local proto = prototypes.entity[name]
  -- (Quality-aware methods in 2.x: the normal quality's, the engineer builds normal parts.)
  local ok, speed = pcall(function() return proto.get_inserter_rotation_speed("normal") end)
  if not (ok and speed and speed > 0) then return nil end
  local okb, own = pcall(function() return proto.inserter_stack_size_bonus end)
  local bulk = false
  pcall(function() bulk = proto.bulk == true end)
  local okf, extra = pcall(function() return bulk and force.bulk_inserter_capacity_bonus or force.inserter_stack_size_bonus end)
  local stack = math.max(1, math.floor(1 + (okb and own or 0) + (okf and extra or 0)))
  return stack * 60 / (2 * math.ceil(0.5 / speed - 1e-9))
end
M.inserter_rate = inserter_rate

-- How many machines a row takes, and what limits it, from numbers (crafts a second): `count` the machines the rate takes at full
-- speed, `crafts_s` the crafts it needs, `full` the crafts a second one machine makes at full speed, `out_items` all the items a
-- craft yields (byproducts too: what one inserter must unload), `ins_rate` items a second one inserter moves, `pump_crafts` the
-- crafts a second the pump feeds, `max_row` machines at most. Returns the machines (more than `count` when an inserter can't
-- unload a machine's output) and, when the rate can't be met, {pump = crafts the pump feeds (if it limits), row = true (a row of
-- max_row can't), inserter = crafts one inserter unloads, most = the crafts a second that can be asked: the smaller of the two}.
function M.size_row(n)
  local by_inserter = n.ins_rate and n.out_items and n.ins_rate / n.out_items or nil
  local cap = n.full and by_inserter and math.min(n.full, by_inserter) or n.full or by_inserter
  local slots = n.count
  if cap and cap > 0 then slots = math.max(slots, math.ceil(n.crafts_s / cap - 0.001)) end
  local limit
  if n.pump_crafts and n.crafts_s > n.pump_crafts then limit = {pump = n.pump_crafts, most = n.pump_crafts} end
  if slots > n.max_row then
    limit = limit or {}
    limit.row = true
    limit.inserter = by_inserter and cap == by_inserter and by_inserter or nil
    local row_crafts = cap and n.max_row * cap or nil
    if row_crafts then limit.most = limit.most and math.min(limit.most, row_crafts) or row_crafts end
    limit.most = limit.most or n.crafts_s
  end
  return slots, limit
end

-- The recipe stages of a plan as a bounded graph with typed edges (docs/plans/fluids-complex.md commit 5): `stages` (the plan's recipes in
-- order, at most MAX_STAGES), `edges` ({from, to (stage indexes), kind ("item" or "fluid"), name, amount}: what one stage makes
-- and another takes), `inputs` ({stage, kind, name, amount}: what a stage takes that no stage makes: a pump's fluid, a supplied or
-- mined item) and `terminals` ({stage, kind, name, amount}: what a stage makes that no stage takes: items go to a chest, a fluid to
-- a tank). Nil and why when the plan has more stages than that, or a stage whose lists the plan doesn't carry.
M.MAX_STAGES = 4
function M.fluid_graph(p)
  if #p.recipes > M.MAX_STAGES then return nil, #p.recipes .. " recipe stages (at most " .. M.MAX_STAGES .. " are linked)" end
  local g = {stages = {}, edges = {}, inputs = {}, terminals = {}}
  local makers = {}
  for i, e in ipairs(p.recipes) do
    if not (e.ins and e.outs) then return nil, "the plan has no typed lists for " .. e.recipe end
    g.stages[i] = {index = i, recipe = e.recipe, machine = e.machine, item = e.item}
    for _, o in ipairs(e.outs) do makers[o.kind .. ":" .. o.name] = makers[o.kind .. ":" .. o.name] or i end
  end
  local taken = {}
  for i, e in ipairs(p.recipes) do
    for _, x in ipairs(e.ins) do
      local from = makers[x.kind .. ":" .. x.name]
      if from and from ~= i then
        g.edges[#g.edges + 1] = {from = from, to = i, kind = x.kind, name = x.name, amount = x.amount}
        taken[x.kind .. ":" .. x.name] = true
      else
        g.inputs[#g.inputs + 1] = {stage = i, kind = x.kind, name = x.name, amount = x.amount}
      end
    end
  end
  for i, e in ipairs(p.recipes) do
    for _, o in ipairs(e.outs) do
      if not taken[o.kind .. ":" .. o.name] then g.terminals[#g.terminals + 1] = {stage = i, kind = o.kind, name = o.name, amount = o.amount} end
    end
  end
  return g
end

-- The graph in words: "stage 1 forge (lava, calcite) -fluid molten-> stage 2 casting -> iron-plate (item)".
function M.graph_text(g)
  local parts = {}
  for _, s in ipairs(g.stages) do parts[#parts + 1] = "stage " .. s.index .. " " .. s.recipe end
  local links = {}
  for _, e in ipairs(g.edges) do links[#links + 1] = "stage " .. e.from .. " -" .. e.kind .. " " .. e.name .. "-> stage " .. e.to end
  local ends = {}
  for _, t in ipairs(g.terminals) do ends[#ends + 1] = t.name .. " (" .. t.kind .. ", " .. (t.kind == "fluid" and "a tank" or "a chest") .. ")" end
  return table.concat(parts, ", ") .. (#links > 0 and ("; links: " .. table.concat(links, ", ")) or "") ..
    (#ends > 0 and ("; ends in " .. table.concat(ends, ", ")) or "")
end

-- The tank item an outlet is made of: the vanilla one, else the first by name that places a storage tank.
local function tank_item()
  local names = {}
  for name in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = "storage-tank"}}}}) do names[#names + 1] = name end
  table.sort(names)
  for _, n in ipairs(names) do if n == "storage-tank" then return n end end
  return names[1]
end

-- A plan's recipes as a chain of machines, each one's fluid output piped into the next one's input (docs/plans/fluids-complex.md commit 6): the
-- entries in order, first the one nothing feeds; nil and why when the graph isn't one chain of fluid edges.
local function chain_of(p)
  local g, why = M.fluid_graph(p)
  if not g then return nil, why end
  local into, from = {}, {}
  for _, e in ipairs(g.edges) do
    if e.kind ~= "fluid" then return nil, "stage " .. e.from .. " gives stage " .. e.to .. " the item " .. e.name .. " (only fluid links are piped)" end
    if into[e.to] or from[e.from] then return nil, "a stage feeds or is fed by more than one other (only a single chain is built)" end
    into[e.to], from[e.from] = e, e
  end
  local first
  for i = 1, #p.recipes do if not into[i] then if first then return nil, "more than one stage nothing feeds" end first = i end end
  if not first then return nil, "the stages feed each other in a circle" end
  local order, at = {}, first
  while at do
    order[#order + 1] = {entry = p.recipes[at], link = from[at]}
    at = from[at] and from[at].to or nil
  end
  if #order ~= #p.recipes then return nil, "the stages aren't one chain" end
  return order
end

local fluid_stage -- (below: one machine's shape)

-- A plan's recipes as a graph of machines joined by typed fluid nets (docs/plans/fluids-complex.md commit 7): a machine may take several
-- fluids (a pump of its own each, or the output of a machine before it) and give several (each piped to the one machine that takes it);
-- a fluid two machines make goes onto one net (the later maker's line ends on the first's: a merge). Stages in dependency order (the one
-- nothing feeds first), each machine's primary input the one placed from (the crude oil of a refinery by its well, else the output of the
-- earliest machine feeding it), every other input a net of its own after the machines. Returns "fluid_line" and the first machine's shape
-- with `stages` (the others), `nets` (second inputs and merges) and `graph`, "fluid_stage" for the other entries of the plan, or nil, why
-- (and a code).
-- (One answer per plan and goal: every entry of the plan asks, only the first reports a failure, and the first machine's entry carries the shape.)
local GRAPH_CACHE = setmetatable({}, {__mode = "k"})

local function graph_build(p, goal)
  local function no(why, code)
    return nil, "can't build the pumps and pipes " .. p.recipes[1].recipe .. " needs yet: " .. why .. "; building that isn't supported yet", code
  end
  local n = #p.recipes
  if n > M.MAX_STAGES then return no(n .. " recipe stages (at most " .. M.MAX_STAGES .. " are linked)") end
  -- (What the whole plan can be asked for if one stage can't make its share: the stage's crafts a second that can be had over the ones asked,
  -- the same share of the goal's rate, said rounded down.)
  local function ask(ratio)
    return "; ask for at most " .. util.rate_text_down(p.rate * math.max(0, math.min(1, ratio)))
  end
  local makers, consumer = {}, {}
  for i, e in ipairs(p.recipes) do
    if not (e.ins and e.outs) then return no("the plan has no typed lists for " .. e.recipe) end
    if e.machine_type ~= "assembling-machine" then return no("only an assembling machine is (the " .. tostring(e.machine) .. " for " .. e.recipe .. ")") end
    for _, o in ipairs(e.outs) do
      if o.kind == "fluid" then makers[o.name] = makers[o.name] or {}; table.insert(makers[o.name], i) end
    end
  end
  -- (The makers of a fluid for stage `i`: not itself. A stage that takes its own output with no other maker is a loop of one.)
  local function others_of(f, i)
    local list = {}
    for _, j in ipairs(makers[f] or {}) do if j ~= i then list[#list + 1] = j end end
    return list
  end
  local deps = {}
  for i, e in ipairs(p.recipes) do
    deps[i] = {}
    for _, x in ipairs(e.ins) do
      if x.kind == "item" then
        for j, e2 in ipairs(p.recipes) do
          for _, o in ipairs(e2.outs) do
            if j ~= i and o.kind == "item" and o.name == x.name then return no("stage " .. j .. " gives stage " .. i .. " the item " .. x.name .. " (only fluid links are piped)") end
          end
        end
      elseif makers[x.name] then
        local others = others_of(x.name, i)
        if #others == 0 then
          return nil, "can't build the pumps and pipes " .. e.recipe .. " needs yet: the " .. e.recipe .. " takes its own output " .. x.name ..
            " and nothing else makes it (a loop of one recipe); building that isn't supported yet", "UNSUPPORTED_LOOP"
        end
        for _, j in ipairs(others) do deps[i][j] = true end
        if consumer[x.name] and consumer[x.name] ~= i then return no("the " .. x.name .. " is taken by two stages (each net feeds one machine)") end
        consumer[x.name] = i
      end
    end
  end
  -- Dependency order: the lowest index with everything it takes already placed.
  local pos, order = {}, {}
  while #order < n do
    local pick
    for i = 1, n do
      if not pos[i] and not pick then
        local ready = true
        for j in pairs(deps[i]) do if not pos[j] then ready = false end end
        if ready then pick = i end
      end
    end
    if not pick then return no("the stages feed each other in a circle") end
    order[#order + 1] = pick
    pos[pick] = #order
  end
  for k = 2, n do
    if next(deps[order[k]]) == nil then return no("more than one stage nothing feeds") end
  end
  local raw_of = {}
  for _, r in ipairs(p.raw) do if r.fluid then raw_of[r.item] = r end end
  local ins = goal and goal.kit and goal.kit.inserter and prototypes.item[goal.kit.inserter] and prototypes.item[goal.kit.inserter].place_result
  local ins_rate = ins and inserter_rate(ins.name, goal.force and game.forces[goal.force] or game.forces.player) or nil
  -- First pass, stage by stage: its fluids, its primary input, its sizing. A stage that needs N machines is N units (a row on one header: the
  -- first as any stage, the others branching from the net the first is fed by); the units are the machines, in order, and a unit's number is its slot.
  local info, tank_done = {}, false
  local total = 0
  for i = 1, n do
    local e = p.recipes[order[i]]
    local I = {e = e, fin = {}, fout = {}, link_outs = {}}
    for _, x in ipairs(e.ins) do if x.kind == "fluid" then I.fin[#I.fin + 1] = x.name end end
    for _, o in ipairs(e.outs) do if o.kind == "fluid" then I.fout[#I.fout + 1] = o.name end end
    for _, f in ipairs(I.fout) do
      if consumer[f] and consumer[f] ~= order[i] then I.link_outs[#I.link_outs + 1] = f
      elseif f == p.item and not tank_done then
        -- (The fluid the goal asks for, left over at the end: kept in a tank at the machine's port, like a single machine's.)
        I.tank_fluid, tank_done = f, true
      else return no("the " .. e.recipe .. " makes " .. f .. " and nothing in the plan takes it (a fluid left over isn't built in a graph)") end
    end
    if I.tank_fluid then
      I.tank = tank_item()
      if not I.tank then return no("there is no storage tank to keep the " .. I.tank_fluid .. " in") end
    end
    -- The primary input: a root's the fluid pumped from a well (else the first raw); a later stage's the produced input whose first maker is earliest.
    if i == 1 then
      for _, f in ipairs(I.fin) do
        local r = raw_of[f]
        if not I.primary and r and r.source and r.source.kind == "mine" and r.source.miner then I.primary = f end
      end
      for _, f in ipairs(I.fin) do if not I.primary and raw_of[f] then I.primary = f end end
    else
      local best
      for _, f in ipairs(I.fin) do
        local others = others_of(f, order[i])
        if #others > 0 then
          local first
          for _, j in ipairs(others) do if not first or pos[j] < pos[first] then first = j end end
          if not best or pos[first] < best then I.primary, best = f, pos[first] end
        end
      end
    end
    if not I.primary then return no("the " .. e.recipe .. " has no fluid input to place it by") end
    -- Sizing: crafts a second against one machine at full speed and one inserter.
    I.per_craft = e.crafts and e.crafts > 0 and e.rate / e.crafts or 1
    I.crafts_s = e.rate / 60 / I.per_craft
    local out_items = e.out_items and e.out_items > 0 and e.out_items or ((#I.fout == 0) and I.per_craft or nil)
    local full = e.exact and e.exact > 0 and I.crafts_s / e.exact or nil
    local slots, limit = M.size_row{count = e.count or 1, crafts_s = I.crafts_s, out_items = out_items, max_row = MAX_ROW, full = full, ins_rate = ins_rate}
    if limit then
      local by_inserter = ins_rate and out_items and ins_rate / out_items or nil
      local cap = full and by_inserter and math.min(full, by_inserter) or full or by_inserter
      local most = limit.most
      return nil, "can't build a graph for " .. util.rate_text(p.rate) .. " of " .. p.item .. ": the " .. tostring(e.machine) .. " stage of " .. e.recipe .. " needs " .. slots ..
        " machines, over what one row can be" .. (most and I.crafts_s > 0 and ask(most / I.crafts_s) or (cap and I.crafts_s > 0 and ask(cap / I.crafts_s) or "")), "RATE_LIMIT"
    end
    if slots > 1 and I.tank_fluid then return no("the " .. e.recipe .. " needs " .. slots .. " machines and keeps its " .. I.tank_fluid .. " in a tank: a tank per machine isn't built") end
    I.slots, I.first = slots, total + 1
    total = total + slots
    e.count = slots
    info[i] = I
  end
  if total > MAX_UNITS then
    -- (The most the machines allow: the stages' machine counts scaled down together.)
    return nil, "can't build a graph for " .. util.rate_text(p.rate) .. " of " .. p.item .. ": it needs " .. total .. " machines (at most " .. MAX_UNITS .. " are built in a graph)" ..
      ask(MAX_UNITS / total), "RATE_LIMIT"
  end
  -- The machines making a fluid (units), in order, not those of stage position `i`.
  local function makers_of(f, i)
    local list = {}
    for _, j in ipairs(others_of(f, order[i])) do
      local jp = pos[j]
      for u = info[jp].first, info[jp].first + info[jp].slots - 1 do list[#list + 1] = u end
    end
    table.sort(list)
    return list
  end
  local nets, stages = {}, {}
  for i = 1, n do
    local I = info[i]
    local e = I.e
    local items = {}
    for _, it in ipairs(e.items_list or {}) do
      local proven
      for _, r in ipairs(p.raw) do if not r.fluid and r.item == it.name and r.supplied then proven = true end end
      if not proven then return no("no proven supply of " .. it.name .. " (an output chest of another goal, or what the base supplies) to feed it") end
      items[#items + 1] = {item = it.name, amount = it.amount}
    end
    local proto = e.machine and prototypes and prototypes.entity[e.machine]
    local mitem = proto and proto.items_to_place_this and proto.items_to_place_this[1]
    local unit_crafts = I.crafts_s / I.slots
    for r = 1, I.slots do
      local u = I.first + r - 1
      local shape = {fluid = I.primary, recipe = e.recipe, machine = e.machine, machine_item = mitem and mitem.name or e.machine, items = #items > 0 and items or nil,
        link_outs = #I.link_outs > 0 and I.link_outs or nil, tank_item = I.tank, out_fluid = I.tank_fluid, sid = order[i]}
      for _, f in ipairs(I.fin) do
        local amount = e.fluid_amount and e.fluid_amount[f] or 0
        local list = makers_of(f, i)
        if #list > 0 then
          if r == 1 then
            if f == I.primary then shape.link_src = {stage = list[1], fluid = f}
            else nets[#nets + 1] = {kind = "link", stage = u, sid = order[i], fluid = f, from = {stage = list[1], fluid = f}} end
            for k = 2, #list do nets[#nets + 1] = {kind = "join", stage = u, sid = order[i], fluid = f, from = {stage = list[k], fluid = f}} end
          elseif f == I.primary then
            shape.branch_of = I.first -- (fed from the net the stage's first machine is on)
          else
            return no("the " .. e.recipe .. " needs " .. I.slots .. " machines and takes the " .. f .. " from a machine too: a second produced input of a row isn't built")
          end
        else
          local raw = raw_of[f]
          local src = raw and raw.source
          if not raw then return no("no source for the " .. f .. " the " .. e.recipe .. " takes") end
          if src and src.kind == "mine" and src.miner then
            if f ~= I.primary or i ~= 1 then return no(f .. " from a well is only the first machine's primary input") end
            if r == 1 then
              local mp = prototypes.entity[src.miner]
              shape.pump_entity = src.miner
              shape.pump_item = (mp.items_to_place_this or {})[1] and mp.items_to_place_this[1].name or src.miner
              -- (The well feeds the whole row: what every machine of the stage takes.)
              shape.field = {resource = src.entity, need = amount * I.crafts_s}
            else
              shape.branch_of = I.first
            end
          elseif src and src.kind == "pump" then
            local pump = src.pump_entity and prototypes.entity[src.pump_entity]
            local okp, speed = false, nil
            if pump then okp, speed = pcall(function() return pump.get_pumping_speed("normal") end) end
            local need = amount * ((f == I.primary and i == 1) and I.crafts_s or unit_crafts)
            if okp and speed and need > speed * 60 + 1e-9 then
              return nil, "can't build a graph for " .. util.rate_text(p.rate) .. " of " .. p.item .. ": the " .. src.pump_entity .. " for the " .. f .. " of " .. e.recipe ..
                " pumps " .. speed * 60 .. " a second and it takes " .. math.floor(need * 100) / 100 .. ask(speed * 60 / need), "RATE_LIMIT"
            end
            if f == I.primary and i == 1 then
              if r == 1 then shape.pump_entity, shape.pump_item = src.pump_entity, src.pump_item else shape.branch_of = I.first end
            else
              nets[#nets + 1] = {kind = "pump", stage = u, sid = order[i], fluid = f, pump_item = src.pump_item, pump_entity = src.pump_entity}
            end
          else
            return no(f .. " from anything but a pump on its tiles or a pumpjack on a well isn't")
          end
        end
      end
      if u == 1 then shape.graph = true end
      stages[u] = shape
    end
  end
  -- The short nets between machines first (a merge ends on the net it joins, which a machine's own input route has made), then the links, the long
  -- lines from the shore last, so they go round and under what is there; each group in unit order.
  local ordered = {}
  for _, kind in ipairs({"join", "link", "pump"}) do
    for _, net in ipairs(nets) do if net.kind == kind then ordered[#ordered + 1] = net end end
  end
  local head = stages[1]
  head.stages = total > 1 and {table.unpack(stages, 2)} or nil -- (one machine with nets has no stages)
  head.nets = #ordered > 0 and ordered or nil
  head.units, head.ask_rate = total, p.rate
  if not head.pump_entity then return no("the first machine has no source for its " .. head.fluid) end
  return "fluid_line", head, nil, order[1]
end

local function graph_shape(entry, p, goal)
  local c = GRAPH_CACHE[p]
  if not c or c.goal ~= goal then
    local how, shape, code, first = graph_build(p, goal)
    c = {goal = goal, how = how, shape = shape, code = code, first = first}
    GRAPH_CACHE[p] = c
  end
  local mine
  for i, e in ipairs(p.recipes) do if e == entry then mine = i end end
  if not c.how then
    -- (Said once: by the plan's first recipe; the others are stages of the same refused line.)
    if mine == 1 then return nil, c.shape, c.code end
    return "fluid_stage"
  end
  if mine ~= c.first then return "fluid_stage" end
  return c.how, c.shape
end

local function fluid_shape(entry, p, goal)
  local function no(why)
    return nil, "can't build the pumps and pipes " .. entry.recipe .. " needs yet: " .. why .. "; building that isn't supported yet"
  end
  if #p.recipes ~= 1 then
    local order, why = chain_of(p)
    local g, gwhy = M.fluid_graph(p)
    -- A graph: a machine with several fluids in or out, or stages feeding more than one other (advanced oil and cracking, sulfur).
    local multi = false
    for _, e in ipairs(p.recipes) do
      local nin, nout = 0, 0
      for _, x in ipairs(e.ins or {}) do if x.kind == "fluid" then nin = nin + 1 end end
      for _, x in ipairs(e.outs or {}) do if x.kind == "fluid" then nout = nout + 1 end end
      if nin > 1 or nout > 1 then multi = true end
    end
    if multi or (not order and why and why:find("more than one other", 1, true)) then
      return graph_shape(entry, p, goal)
    end
    if not order then
      return no("its fluids come from other recipes or it's one of several (" .. #p.recipes .. " recipes: " .. (g and M.graph_text(g) or gwhy) .. "; " .. why .. ")")
    end
    -- (The chain is built from its first machine: the others are stages of the same line, kept on the first's shape.)
    if order[1].entry ~= entry then return "fluid_stage" end
    local shapes = {}
    for i, st in ipairs(order) do
      local how, shape, code = fluid_stage(st.entry, p, goal, {first = i == 1, last = i == #order, link_to = st.link and st.link.name or nil,
        link_from = i > 1 and order[i - 1].link.name or nil})
      if not how then return nil, shape, code end
      shapes[i] = shape
    end
    local head = shapes[1]
    head.stages = {table.unpack(shapes, 2)}
    return "fluid_line", head
  end
  -- One recipe taking several fluids: the first by its source, each other a net of its own.
  local nfin = 0
  for _, x in ipairs(entry.ins or {}) do if x.kind == "fluid" then nfin = nfin + 1 end end
  if nfin > 1 then return graph_shape(entry, p, goal) end
  return fluid_stage(entry, p, goal, {first = true, last = true})
end

-- One machine's shape: `link_from` the fluid a machine before it pipes in (no pump), `link_to` the fluid it pipes to the next one (no tank).
fluid_stage = function(entry, p, goal, chain)
  local function no(why)
    return nil, "can't build the pumps and pipes " .. entry.recipe .. " needs yet: " .. why .. "; building that isn't supported yet"
  end
  local fin = entry.fluid_in or {}
  if #fin ~= 1 then return no("only one fluid going in is (a second fluid needs a net of its own to its port)") end
  -- Items going in, with the fluid (concrete: water, iron ore, stone bricks): each only with a proven supply, a raw the plan
  -- has as supplied (the base's, or another goal's output chest: M.suppliers, found before the plan is made). What the
  -- engineer happens to hold proves a craft, not a supply, and an item another recipe would make is not a supply either.
  local items = {}
  for _, it in ipairs(entry.items_list or {}) do
    local proven
    for _, r in ipairs(p.raw) do
      if not r.fluid and r.item == it.name and r.supplied then proven = true end
    end
    if not proven then return no("no proven supply of " .. it.name .. " (an output chest of another goal, or what the base supplies) to feed it") end
    items[#items + 1] = {item = it.name, amount = it.amount}
  end
  -- A fluid coming out: one, kept in a tank of its own at the machine's port (a fluid product has no chest); items it also makes
  -- (byproducts) go through the inserter into the chest as before.
  local out_fluids = {}
  for _, o in ipairs(entry.outs or {}) do
    if o.kind == "fluid" then out_fluids[#out_fluids + 1] = o end
  end
  if #out_fluids > 1 then return no("more than one fluid coming out is (each needs a tank of its own at its port)") end
  if chain.link_to and not (#out_fluids == 1 and out_fluids[1].name == chain.link_to) then return no("it makes more than the " .. chain.link_to .. " piped on") end
  if chain.link_from and fin[1] ~= chain.link_from then return no("it takes more than the " .. chain.link_from .. " piped in") end
  local tank
  if #out_fluids == 1 and not chain.link_to then
    tank = tank_item()
    if not tank then return no("there is no storage tank to keep the " .. out_fluids[1].name .. " in") end
  end
  if entry.machine_type ~= "assembling-machine" then return no("only an assembling machine is") end
  local src
  for _, r in ipairs(chain.link_from and {} or p.raw) do
    if r.fluid and r.item == fin[1] then src = r.source end
  end
  local field
  if chain.link_from then
    src = {kind = "link"}
  elseif src and src.kind == "mine" and src.miner then
    -- A fluid resource (crude oil): its pumpjack on a well; the wells are looked for when the layout is, and the one chosen must give what the
    -- crafts take (units a second of the fluid).
    field = {resource = src.entity}
    src = {pump_item = (prototypes.entity[src.miner].items_to_place_this or {})[1] and prototypes.entity[src.miner].items_to_place_this[1].name or src.miner, pump_entity = src.miner, kind = "pump"}
  end
  if not (src and (src.kind == "pump" or src.kind == "link")) then return no(fin[1] .. " from anything but a pump on its tiles or a pumpjack on a well isn't") end
  -- A row of machines: as many as the rate takes, and more when one output inserter can't unload a machine's whole output (every
  -- item a craft makes, byproducts too); sized to the pump, the machine and the inserter before anything is built. The pump is
  -- asked of every line, one machine or many. RATE_LIMIT says the most that can be asked: the smaller of the pump's and the row's.
  -- (From the plan's own entry: the recipe's numbers as the graph has them. The item a craft yields of the goal's item: the rate over
  -- the crafts.)
  local per_craft = entry.crafts and entry.crafts > 0 and entry.rate / entry.crafts or 1
  local out_items = entry.out_items and entry.out_items > 0 and entry.out_items or (#out_fluids == 0 and per_craft or nil)
  local ins = goal and goal.kit and goal.kit.inserter and prototypes.item[goal.kit.inserter] and prototypes.item[goal.kit.inserter].place_result
  local crafts_s = entry.rate / 60 / per_craft -- crafts a second the rate takes
  -- The pump: the most fluid a second it moves (every line is asked, one machine or many) against what the crafts take.
  local pump = src.pump_entity and prototypes.entity[src.pump_entity]
  local okp, speed = false, nil
  if not field and src.pump_entity then okp, speed = pcall(function() return pump.get_pumping_speed("normal") end) end
  local amount = entry.fluid_amount and entry.fluid_amount[fin[1]]
  local slots, limit = M.size_row{count = entry.count or 1, crafts_s = crafts_s, out_items = out_items, max_row = MAX_ROW,
    full = entry.exact and entry.exact > 0 and crafts_s / entry.exact or nil, ins_rate = ins and inserter_rate(ins.name, goal.force and game.forces[goal.force] or game.forces.player) or nil,
    pump_crafts = okp and speed and amount and amount > 0 and speed * 60 / amount or nil}
  -- A line fed from a well is one machine on one pumpjack: a row's branches would each look for a well of their own (a row shares a
  -- header of one pump), so more machines than one are refused before anything is built.
  if field and slots > 1 then
    return nil, "can't build a row of " .. slots .. " " .. entry.machine .. "s fed from " .. field.resource .. " wells for " .. util.rate_text(entry.rate) .. " of " .. entry.item ..
      ": a pumpjack feeds one machine, and a row on a header of several pumpjacks isn't built yet; ask for the rate one " .. entry.machine .. " makes", "RATE_LIMIT"
  end
  if limit then
    local why = {}
    if limit.pump and src.pump_entity then
      why[#why + 1] = "its " .. src.pump_entity .. " pumps " .. speed * 60 .. " " .. fin[1] .. " a second, enough for " ..
        util.rate_text_down(limit.pump * per_craft * 60)
    end
    if limit.row then
      why[#why + 1] = "a row is at most " .. MAX_ROW .. " machines (" .. slots .. " are needed" ..
        (limit.inserter and (", one inserter unloading " .. math.floor(limit.inserter * out_items * 100) / 100 .. " items a second of the " ..
          math.floor(out_items * 100) / 100 .. " each craft makes") or "") .. ")"
    end
    return nil, "can't build " .. (slots > 1 and "a row" or "a line") .. " for " .. util.rate_text(entry.rate) .. " of " .. entry.item .. ": " .. table.concat(why, ", and ") ..
      "; ask for at most " .. util.rate_text_down(limit.most * per_craft * 60), "RATE_LIMIT"
  end
  if (chain.link_to or chain.link_from) and slots > 1 then
    return nil, "can't build a chain for " .. util.rate_text(entry.rate) .. " of " .. entry.item .. ": the " .. entry.machine .. " stage needs " .. slots ..
      " machines and a stage of several machines isn't built in a chain yet", "RATE_LIMIT"
  end
  entry.count = slots
  local proto = entry.machine and prototypes and prototypes.entity[entry.machine]
  local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
  return "fluid_line", {fluid = fin[1], pump_item = src.pump_item, pump_entity = src.pump_entity, recipe = entry.recipe,
    machine = entry.machine, machine_item = item and item.name or entry.machine, items = #items > 0 and items or nil,
    count = slots > 1 and slots or nil, tank_item = tank, out_fluid = tank and out_fluids[1].name or nil, link_out = chain.link_to, link_in = chain.link_from,
    field = field and {resource = field.resource, need = (entry.fluid_amount and entry.fluid_amount[fin[1]] or 0) * crafts_s * slots} or nil}
end

-- A graph's extra nets in words, for how the goal is fed: ", plus a pump for the water of stage 2, a merge of the light-oil into stage 3".
function M.nets_text(F)
  local parts = {}
  for _, net in ipairs(F.nets or {}) do
    if net.kind == "pump" then parts[#parts + 1] = "a " .. (net.pump_entity or "pump") .. " for the " .. net.fluid .. " net of stage " .. net.stage
    elseif net.kind == "join" then parts[#parts + 1] = "a merge of the " .. net.fluid .. " into stage " .. net.stage
    else parts[#parts + 1] = "a " .. net.fluid .. " net to stage " .. net.stage end
  end
  return #parts > 0 and (", plus " .. table.concat(parts, ", ")) or ""
end

local function executor(entry, p, goal)
  if entry.fluid then return fluid_shape(entry, p, goal) end
  if entry.machine_type == "furnace" and entry.ingredients ~= 1 then
    return nil, "can't feed a " .. entry.machine .. " the " .. entry.ingredients .. " ingredients of " .. entry.recipe
  end
  if entry.machine_type ~= "assembling-machine" and entry.machine_type ~= "furnace" then
    return nil, "can't build " .. (entry.machine or entry.category) .. "s for " .. entry.item .. " yet"
  end
  return "cell"
end

-- What the executor refuses in a plan (M.resolve's), as goals' UNKNOWN_CAPABILITY blockers: {recipe, text}.
-- (For test_plan: the fixtures' fluid recipes are planned, then refused here.)
function M.refusals(p)
  local out = {}
  for _, e in ipairs(p.recipes) do
    local how, why, code = executor(e, p)
    if not how then out[#out + 1] = {recipe = e.recipe, code = code or "UNKNOWN_CAPABILITY", text = "the engineer " .. why} end
  end
  return out
end

-- A graph plan's shape in plain data, for tests: {stages (recipes in order), nets ("kind:fluid:stage"), link_outs (the first machine's), tank}; nil when
-- the executor builds no graph for it.
function M.graph_summary(p)
  for _, e in ipairs(p.recipes) do
    local how, shape = executor(e, p)
    if how == "fluid_line" and shape.graph then
      local st = {shape.recipe}
      for _, s2 in ipairs(shape.stages or {}) do st[#st + 1] = s2.recipe end
      local nets = {}
      for _, n in ipairs(shape.nets or {}) do nets[#nets + 1] = n.kind .. ":" .. n.fluid .. ":" .. n.stage end
      return {stages = st, nets = nets, link_outs = shape.link_outs}
    end
  end
  return nil
end

-- Whether a machine runs on electricity (a made-up machine in a test graph counts as electric).
local function electric(machine)
  local proto = machine and prototypes.entity[machine]
  if not proto then return true end
  return proto.electric_energy_source_prototype ~= nil
end

-- Whether an item's recipe is enabled now, or one that the force has yet to research makes it.
local function obtainable(force, item)
  local r = force.recipes[item]
  if r and r.enabled then return true end
  return false
end

-- The parts each cell of a goal is built from. Goals with an electric machine use the vanilla ones (an
-- electric inserter, a small pole, a wooden chest, long-handed inserters over a parts belt). Goals whose
-- machines all burn fuel use what this world has: its burner inserter, any chest, no pole, so they work
-- where electricity is out of reach (Lignumis: bricks from stone furnaces, burner inserters, wooden chests).
local VANILLA_KIT = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}
M.VANILLA_KIT = VANILLA_KIT
-- `step` (a table the caller keeps in storage): the kit is made over several calls, nil until done (the prototypes' part first,
-- then one chest's makeable check a call: cold, each reads recipes), the same answer as without it.
function M.cell_kit(force, electric_machines, rctx, step)
  if electric_machines then return VANILLA_KIT end
  local inserter, long, chest
  local chests = {}
  if step and step.chests then inserter, long, chests = step.inserter, step.long, step.chests end
  if not (step and step.chests) then
  -- (The items placing an inserter or a container, by the game's own filter: a walk over every item read each one's
  -- place_result, 2-5 ms cold.)
  local found = {}
  for _, t in ipairs({"inserter", "container"}) do
    for name, item in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = t}}}}) do found[name] = item end
  end
  for name, item in pairs(found) do
    local e = item.place_result
    if e and not item.hidden and obtainable(force, name) then
      if e.type == "inserter" and e.burner_prototype then
        local reach = e.inserter_pickup_position
        local far = reach and math.max(math.abs(reach.x or reach[1] or 0), math.abs(reach.y or reach[2] or 0)) > 1.5
        -- (The vanilla names first, then by name: the same choice every time.)
        if far then
          if not long or name < long then long = name end
        elseif not inserter or name == "burner-inserter" or (inserter ~= "burner-inserter" and name < inserter) then
          inserter = name
        end
      elseif e.type == "container" then
        chests[#chests + 1] = name
      end
    end
  end
  table.sort(chests)
  if step then
    step.inserter, step.long, step.chests, step.ranks = inserter, long, chests, {}
    return nil
  end
  end
  -- A chest the engineer can make here first (`rctx`: Fulgora has no wood, but iron from its ruins), then
  -- the vanilla name, then by name.
  do
  local ranks = step and step.ranks or {}
  local function rank(name)
    if not ranks[name] then ranks[name] = (rctx and not reach.makeable(rctx, name) and 2 or 0) + (name == "wooden-chest" and 0 or 1) end
    return ranks[name]
  end
  if step then
    -- (One wide map search a call, 1.6 ms cold: a call that runs into a second ends, the answers so far kept in storage.)
    sources.cold_budget = {left = 1}
    local ok, err = pcall(function() for _, name in ipairs(chests) do rank(name) end end)
    sources.cold_budget = nil
    if not ok then
      if err ~= sources.YIELD then error(err, 0) end
      return nil
    end
  end
  for _, name in ipairs(chests) do
    if not chest or rank(name) < rank(chest) then chest = name end
  end
  if not (inserter and chest) then return VANILLA_KIT end
  return {inserter = inserter, chest = chest, long = long}
  end
end

-- The parts a kit puts in every cell, to plan their research and crafting.
local function kit_items(kit)
  local out = {kit.inserter, kit.chest}
  if kit.pole then out[#out + 1] = kit.pole end
  return out
end

-- The fuel the engineer carries to burner machines on `surface`: coal where the map makes it, else the
-- richest fuel found around the start (Lignumis: peat), else the best a stone furnace (or the first burner
-- furnace by name) can get there now (Fulgora Extended: solid fuel from ruins). Worked out once per surface;
-- while nothing is found it's "coal" and asked again next time (fuel_for keeps its answer 30 s).
local function furnace_fuel(surface, force)
  local proto = prototypes.entity["stone-furnace"]
  if not (proto and reach.burner(proto)) then
    proto = nil
    for name, p in pairs(prototypes.get_entity_filtered({{filter = "type", type = "furnace"}})) do
      if reach.burner(p) and (not proto or name < proto.name) then proto = p end
    end
  end
  return proto and reach.fuel_for(proto, surface, force)
end

-- (A fuel found is kept for good, as a string; the "coal" stand-in while none is, as {fuel, till} for
-- FALLBACK_TICKS, so the wide searches don't run on every refuel.)
local FALLBACK_TICKS = 1800
function M.fuel_item(surface, force)
  storage.fuel_items = storage.fuel_items or {}
  local cached = storage.fuel_items[surface.name]
  if type(cached) == "string" then return cached end
  if cached and game.tick < cached.till then return cached.fuel end
  local controls = surface.map_gen_settings.autoplace_controls or {}
  local fuel
  if prototypes.item.coal and (controls.coal or surface.name == "nauvis") then
    fuel = "coal"
  else
    fuel = sources.start_fuel(surface, force.get_spawn_position(surface)) or furnace_fuel(surface, force)
  end
  if not fuel then
    storage.fuel_items[surface.name] = {fuel = "coal", till = game.tick + FALLBACK_TICKS}
    return "coal"
  end
  storage.fuel_items[surface.name] = fuel
  return fuel
end

-- The fuel the engineer gives burner `proto` (an entity prototype) on `surface` around `center`: the world's
-- own fuel where it burns in it and can be had (Nauvis: coal), else the best that can (reach.fuel_for:
-- Lignumis's peat, a wood lab's wood). Nil when it isn't a burner or nothing obtainable here burns in it
-- (Fulgora's stone furnace at the start): never a fuel from elsewhere.
function M.burner_fuel(proto, surface, force, center)
  local burner = reach.burner(proto)
  if not (burner and burner.fuel_categories) then return nil end
  center = center or force.get_spawn_position(surface)
  local best = reach.fuel_for(proto, surface, force, center)
  if not best then return nil end
  local world = M.fuel_item(surface, force)
  if world ~= best and reach.burns(burner, world) and reach.makeable(reach.context(force, surface, center), world) then return world end
  return best
end

-- For burner `proto` nothing here fuels: the fuel to ask the owner for, as goals do (NEEDS_IMPORT of a fuel:
-- "needs coal, which can't be made on fulgora: ask your owner to bring 14 (found on nauvis)", with the
-- research hint), or nil when no other planet gives one either.
function M.fuel_ask(proto, surface, force, center)
  local burner = reach.burner(proto)
  if not (burner and burner.fuel_categories) then return nil end
  local g = M.game_graph(force, surface, center)
  local cats = {}
  for c in pairs(burner.fuel_categories) do cats[#cats + 1] = c end
  table.sort(cats)
  local fuel = g.fuel_import({name = proto.name, categories = cats, energy = proto.energy_usage or 0})
  if not fuel then return nil end
  return imports.ask_text(fuel.item, g.planet or "this planet", fuel.per_machine, fuel.planets) ..
    (fuel.hint and ("; or " .. fuel.hint) or "")
end

-- Whether any of the goal's machines needs an electric network (burner furnaces and assemblers don't), or,
-- for goals planned with a kit, whether its cells have poles.
function M.needs_power(goal)
  if goal.kit then return goal.kit.pole ~= nil end
  for _, t in ipairs(goal.tasks or {}) do
    if t.kind == "BUILD" and electric(t.machine) then return true end
  end
  return false
end

-- The tasks for a plan. Ids are the goal's plus what the task is for, so the same plan gives the same ids.
local function tasks_for(goal, p)
  local tasks = {}
  -- (A fluid supply's id says so, "supply:fluid:<name>": an item and a fluid may share a name.)
  local function add(t)
    t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. (t.fluid and "fluid:" or "") .. (t.target or "")
    t.parent = goal.id
    t.status = "AVAILABLE"
    tasks[#tasks + 1] = t
    return t
  end
  local research = {}
  for _, tech in ipairs(p.research) do research[#research + 1] = add({kind = "RESEARCH", target = tech}).id end
  local powered = false
  for _, e in ipairs(p.recipes) do if electric(e.machine) then powered = true end end
  if goal.kit then powered = goal.kit.pole ~= nil end
  if powered then add({kind = "POWER", target = "electric network"}) end
  for _, r in ipairs(p.raw) do
    add({kind = "SUPPLY", target = r.item, fluid = r.fluid, rate = round(r.rate), supplied = r.supplied, text = r.supplied and "from the base" or (r.source and r.source.text)})
  end
  local blockers = {}
  for _, e in ipairs(p.recipes) do
    local how, why, code = executor(e, p, goal)
    if not how then blockers[#blockers + 1] = {code = code or "UNKNOWN_CAPABILITY", what = e.recipe, text = "the engineer " .. why} end
    -- (A fluid line: what fluid_line.lua builds, kept on the goal.)
    if how == "fluid_line" then goal.fluid = why end
    add({kind = "BUILD", target = e.recipe, item = e.item, rate = round(e.rate), count = e.count, machine = e.machine, executor = how,
      depends = research})
  end
  add({kind = "VERIFY", target = goal.item, rate = goal.rate, recipe = p.recipe})
  return tasks, blockers
end

---------------------------------------------------------------------------
-- Farms: an agricultural tower planting seeds and harvesting what grows, an inserter taking the harvest into
-- a chest (farm.lua builds and keeps them). Planned from prototypes and what's at hand, any planet: the plant
-- grows near home, its seed is held, in a starter chest, harvested or makeable, a tower that takes the seed
-- is held, in a starter chest or makeable, with a fuel it burns or a power network near home, and the
-- inserter and chest can be had.

-- Starter chests: the map's own containers (neutral force) within this many tiles of home.
M.STARTER_RADIUS = 64

-- What's at hand for farming: {held = {item = count}, chest = {item = count}}: the engineer's own inventory
-- (owner isolation) and starter chests near `home`.
function M.farm_supplies(e, home)
  local supplies = {held = {}, chest = {}}
  for _, c in ipairs(e.surface.find_entities_filtered{position = home, radius = M.STARTER_RADIUS,
      type = containers.CHEST_TYPES, force = "neutral"}) do
    local inv = c.get_inventory(defines.inventory.chest)
    for _, s in ipairs(inv and inv.get_contents() or {}) do supplies.chest[s.name] = (supplies.chest[s.name] or 0) + s.count end
  end
  local inv = e.get_main_inventory()
  for _, s in ipairs(inv and inv.get_contents() or {}) do supplies.held[s.name] = (supplies.held[s.name] or 0) + s.count end
  return supplies
end

-- Fuels at hand (a set of item names): the non-building fuels (reach.fuels) the engineer holds or a starter chest
-- near `home` has. Goals count a burner machine they fuel as usable (game_graph's `at_hand`), and fluid lines take
-- them from there (cells.lua).
function M.fuel_at_hand(e, home)
  local supplies = M.farm_supplies(e, home)
  local out
  for _, f in ipairs(reach.fuels()) do
    if (supplies.held[f.name] or 0) > 0 or (supplies.chest[f.name] or 0) > 0 then
      out = out or {}
      out[f.name] = true
    end
  end
  return out
end

-- The plant's products, in its own order (the first is what a farm of its seed is for).
local function plant_products(plant)
  local out = {}
  local props = prototypes.entity[plant].mineable_properties
  for _, p in ipairs(props and props.minable and props.products or {}) do
    if p.type == "item" then out[#out + 1] = p.name end
  end
  return out
end

-- A farm for `item` (a plant's product, or a seed: farming what it grows), or nil and why the best plant can't
-- be farmed yet (nil, nil: no plant gives it). `g` is the goal's game graph (its reach context around home).
function M.farm_plan(rec, g, item)
  local e = rec.entity
  local it = prototypes.item[item]
  local plants = {}
  if it and it.plant_result then
    plants[1] = it.plant_result.name
  else
    for _, src in ipairs(sources.of(item)) do
      local proto = prototypes.entity[src.name]
      if proto and proto.type == "plant" then plants[#plants + 1] = src.name end
    end
    table.sort(plants)
  end
  if #plants == 0 then return nil end
  local rctx = g.rctx
  local home = rctx.center
  local supplies = M.farm_supplies(e, home)
  local have = {held = {}, chest = {}}
  for k in pairs(supplies.held) do have.held[k] = true end
  for k in pairs(supplies.chest) do have.chest[k] = true end
  local powered = #power_sources(e.surface, e.force, home) > 0
  local function obtainable_part(name)
    return have.held[name] or have.chest[name] or (obtainable(e.force, name) and reach.makeable(rctx, name))
  end
  local function how(name)
    local text = M.how_to_get and M.how_to_get(rec, name)
    return text and (" (" .. text .. ")") or ""
  end
  local why
  for _, plant in ipairs(plants) do
    local p = reach.planting(rctx, plant, have, powered)
    if p then
      local missing = {}
      if not p.grows then
        missing[#missing + 1] = plant .. " doesn't grow near home" .. (p.tiles and (" (it needs " .. table.concat(p.tiles, ", ") .. ")") or "")
      end
      if not p.seed_from then missing[#missing + 1] = "no " .. p.seed .. " here" .. how(p.seed) end
      local t = p.tower
      local proto = t and prototypes.entity[prototypes.item[t.item].place_result.name]
      local electric = proto and proto.electric_energy_source_prototype ~= nil
      if not t then
        missing[#missing + 1] = "no agricultural tower takes " .. p.seed
      else
        if not (t.supplied or t.makeable) then missing[#missing + 1] = "no " .. t.item .. how(t.item) end
        if not t.energy then
          missing[#missing + 1] = t.burner and ("nothing here fuels the " .. t.item) or "no power network near home for the " .. t.item
        end
      end
      local kit = M.cell_kit(e.force, false, rctx)
      local parts = {kit.inserter, kit.chest}
      if electric then parts[#parts + 1] = VANILLA_KIT.pole end
      for _, part in ipairs(parts) do
        if not obtainable_part(part) then missing[#missing + 1] = "no " .. part .. how(part) end
      end
      if #missing == 0 then
        local products = plant_products(plant)
        local self_seeding = false
        for _, x in ipairs(products) do if x == p.seed then self_seeding = true end end
        local product = item
        if it and it.plant_result then
          product = products[1] or item
          for _, x in ipairs(products) do if x ~= p.seed then product = x; break end end
        end
        -- (A burner inserter's fuel: what it burns here.)
        local inserter_fuel = M.burner_fuel(prototypes.entity[kit.inserter], e.surface, e.force, home)
        return {plant = plant, seed = p.seed, product = product, products = products, self_seeding = self_seeding,
          seed_from = p.seed_from, tower = t.item, entity = proto.name, electric = electric,
          fuel = (not electric) and t.energy or nil, inserter = kit.inserter, chest = kit.chest,
          pole = electric and VANILLA_KIT.pole or nil, inserter_fuel = inserter_fuel, harvested = 0, seen = 0,
          -- (bind: its tower is bound to this farm when the engineer builds it, farm.placed.)
          home = {x = home.x, y = home.y}, bind = true}
      end
      why = why or table.concat(missing, "; ")
    end
  end
  return nil, why
end

-- A farm goal: one BUILD task (the tower, its inserter and chest) and a VERIFY task (the harvest reaches the chest).
local function add_farm(rec, book, key, rate, origin, farm)
  local e = rec.entity
  local goal = {id = "g" .. book.next, key = key, kind = "farm", item = farm.product, rate = rate, origin = origin,
    root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, made = 0, units = {}, samples = {},
    farm = farm, trace = {"farm: " .. farm.seed .. " -> " .. farm.plant .. " -> " .. table.concat(farm.products, " + ") ..
      ", planted and harvested by a " .. farm.tower .. " (" .. (farm.electric and "power" or ("burns " .. tostring(farm.fuel))) ..
      "), its harvest taken by a " .. farm.inserter .. " into a " .. farm.chest,
      "seed: " .. farm.seed_from .. (farm.self_seeding and " (the plant gives its seed back: self-seeding)" or " (finite: the plant doesn't give it back)")}}
  book.next = book.next + 1
  goal.tasks = {
    {kind = "BUILD", target = farm.tower, item = farm.product, rate = rate, count = 1, machine = farm.entity, executor = "farm"},
    {kind = "VERIFY", target = farm.product, rate = rate, farm = true},
  }
  for _, t in ipairs(goal.tasks) do
    t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
    t.parent, t.status = goal.id, "AVAILABLE"
  end
  book.list[#book.list + 1] = goal
  M.touch(goal, rec.id)
  return goal, false
end

-- A farm goal on the agricultural tower standing at `at` (the owner's or an allowed player's, on the engineer's
-- force): `item` a seed it takes or a product of a plant grown from one. Its soil is checked for that seed and
-- its fuel; farm.lua then adds the harvest inserter and chest (or uses ones already taking from it) and keeps it
-- fuelled and seeded, as for a tower it built. Fails saying why it can't.
function M.add_farm_at(rec, item, at, rate, origin)
  local e = rec.entity
  local surface = e.surface
  local tower = surface.find_entities_filtered{type = "agricultural-tower", position = at, radius = 2}[1]
  local where = serpent.line(util.pos(at))
  if not tower then util.fail("No agricultural tower at " .. where .. " (observe or marks give positions)") end
  local user = tower.last_user
  if tower.force ~= e.force or (user and not util.may_use(rec, user)) then
    util.fail("The " .. tower.name .. " at " .. where .. " isn't one you may use (another force's, or placed by a player who can't use you)")
  end
  local proto = tower.prototype
  -- The seed and plant: the item itself as a seed, else the first seed (by name) the tower takes whose plant gives it.
  local it = prototypes.item[item]
  local seed, plant
  if it and it.plant_result then
    seed, plant = item, site.seed_plant(tower.name, item)
    if not plant then util.fail("The " .. tower.name .. " doesn't take " .. item) end
  else
    local names = {}
    for name, si in pairs(prototypes.item) do
      if si.plant_result then
        for _, p in ipairs(plant_products(si.plant_result.name)) do if p == item then names[#names + 1] = name; break end end
      end
    end
    table.sort(names)
    for _, name in ipairs(names) do
      if not seed then
        plant = site.seed_plant(tower.name, name)
        if plant then seed = name end
      end
    end
    if not seed then util.fail("No seed the " .. tower.name .. " takes grows into " .. item) end
  end
  -- (Cells growing the crop already count: the tower harvests them and plants again. None free and none
  -- growing it: the ground or what stands on it.)
  local n, total = site.plantable(surface, tower.name, tower.position, {plant = plant, free = true})
  local growing = 0
  if n == 0 then
    growing = site.plantable(surface, tower.name, tower.position, {plant = plant})
    if growing == 0 then
      local needs = site.needs(plant)
      util.fail("None of the " .. total .. " cells around the " .. tower.name .. " at " .. where .. " can grow " .. seed ..
        (needs and (": " .. needs .. ", or water or buildings in them") or " (water or buildings in them)"))
    end
  end
  -- Claimed already: any owner's goal (not cancelled) farming this tower, by its unit number or its position
  -- (farm.at, or a farm's own site). The same owner's for the same seed is that goal; anything else is refused.
  local book = ledger(rec.id)
  local tp = util.pos(tower.position)
  local function same(p) return p and math.abs(p.x - tp.x) < 0.6 and math.abs(p.y - tp.y) < 0.6 end
  local owners = {}
  for o in pairs(storage.goals or {}) do owners[#owners + 1] = o end
  table.sort(owners)
  for _, o in ipairs(owners) do
    for _, goal in ipairs(storage.goals[o].list) do
      local F = goal.farm
      -- (A goal blocked because the tower it farmed was replaced doesn't hold this one: the caller's own is
      -- cancelled, as a blocked goal asked for again is.)
      local stale = F and F.unit and F.unit ~= tower.unit_number and goal.status == "BLOCKED"
      if stale and o == rec.id then
        goal.status = "CANCELLED" M.touch(goal, o)
        if M.farm_release then M.farm_release(goal) end
      end
      if F and not stale and goal.surface == surface.name and goal.status ~= "CANCELLED"
          and (F.unit == tower.unit_number or same(F.at) or same(F.site and F.site.tower)) then
        if o ~= rec.id then
          util.fail("The " .. tower.name .. " at " .. where .. " is already farmed by another player's engineer")
        end
        if F.seed ~= seed then
          util.fail("The " .. tower.name .. " at " .. where .. " already farms " .. F.seed .. " (goal " .. goal.id .. "); cancel that goal first")
        end
        if goal.status == "PAUSED" and origin == "PLAYER" then goal.status, goal.reason = goal.paused_from or "ACTIVE", nil end
        return goal, true
      end
    end
  end
  local home = (rec.auto and rec.auto.home) or e.position
  local electric = proto.electric_energy_source_prototype ~= nil
  local fuel
  if not electric then
    fuel = M.burner_fuel(proto, surface, e.force, home)
    local inv = not fuel and tower.get_fuel_inventory()
    local held = inv and inv.get_contents()[1]
    fuel = fuel or (held and held.name)
    if not fuel then util.fail("Nothing here fuels the " .. tower.name .. " at " .. where) end
  end
  local products = plant_products(plant)
  local self_seeding = false
  for _, x in ipairs(products) do if x == seed then self_seeding = true end end
  local product = item
  if it and it.plant_result then
    product = products[1] or item
    for _, x in ipairs(products) do if x ~= seed then product = x; break end end
  end
  local kit = M.cell_kit(e.force, false, reach.context(e.force, surface, home))
  local supplies = M.farm_supplies(e, home)
  local farm = {plant = plant, seed = seed, product = product, products = products, self_seeding = self_seeding,
    seed_from = (supplies.held[seed] and "held") or (supplies.chest[seed] and "a starter chest") or "none at hand yet",
    tower = proto.items_to_place_this[1].name, entity = tower.name, electric = electric, fuel = fuel,
    inserter = kit.inserter, chest = kit.chest, pole = electric and VANILLA_KIT.pole or nil,
    inserter_fuel = M.burner_fuel(prototypes.entity[kit.inserter], surface, e.force, home), harvested = 0, seen = 0,
    home = {x = home.x, y = home.y}, at = tp, unit = tower.unit_number, force = tower.force.name}
  return add_farm(rec, book, "farm:" .. product .. ":" .. surface.name .. ":" .. tp.x .. "," .. tp.y, rate or DEFAULT_RATE, origin, farm)
end

-- A recycle goal (Fulgora: what only a recycler gives, reach.recycle_for): the engineer feeds a recycler of its own by
-- hand (salvage.lua) and carries the products into a chest. It ends at a count, never at a measured rate, and says
-- "hand-fed recycling", never "automated". The count: the goal's rate times RECYCLE_MINUTES (a goal has only a rate;
-- one item a minute asks for 5), at least 1 and at most RECYCLE_MAX.
local RECYCLE_MINUTES = 5
local RECYCLE_MAX = 100

local function add_recycle(rec, book, key, rate, origin, route, kit, sort, sci)
  local e = rec.entity
  local count = math.min(RECYCLE_MAX, math.max(1, math.ceil(rate * RECYCLE_MINUTES - 1e-9)))
  -- (A red science goal's item is the pack, made by an assembler of the sorting cell from the copper plates it sorts.)
  local item = sci and sci.recipe or route.item
  local goal = {id = "g" .. book.next, key = key, kind = "recycle", item = item, rate = rate, origin = origin,
    root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, force = e.force.name, made = 0, units = {},
    samples = {}, recycle = {from = route.from, machine = route.machine, count = count, collected = 0, chest = kit.chest},
    trace = {"recycle: " .. route.item .. " only comes out of a " .. route.machine .. " here; the engineer feeds it " .. route.from ..
      " by hand in batches (" .. tostring(route.power or "no power source") .. " powers it) and carries the " .. route.item ..
      " to a " .. kit.chest,
      "ends when " .. count .. " " .. route.item .. " are in the chest (" .. RECYCLE_MINUTES .. " minutes of the asked rate, " .. RECYCLE_MAX ..
      " at most): collected by hand-fed recycling, not an automated line"}}
  if sort then
    -- A sorting cell: two recyclers and filtered inserters sort scrap into gears and copper plates, the scrap still brought by hand.
    goal.recycle.sort = {inserter = VANILLA_KIT.inserter}
    goal.recycle.sci = sci
    goal.trace = {"sorting cell: " .. route.item .. " only comes out of recycling " .. route.from .. ", which scrap gives; the engineer brings scrap " ..
      "by hand into a chest (not an automated feed), a " .. route.machine .. " recycles it and filtered inserters sort the products: gears " ..
      (sci and ("straight into an " .. sci.machine .. " making " .. item .. ", ") or "into one chest, ") .. route.from .. " into a second " ..
      route.machine .. " whose " .. route.item .. " goes " .. (sci and "to the assembler" or "into another chest") .. ", the rest into overflow chests",
      "ends when " .. count .. " " .. item .. " are in its chest (" .. RECYCLE_MINUTES .. " minutes of the asked rate, " .. RECYCLE_MAX ..
      " at most), with the rate measured over the game time it took"}
  end
  book.next = book.next + 1
  goal.tasks = {
    {kind = "BUILD", target = route.machine, item = item, rate = rate, count = 1, machine = route.machine, executor = sort and "sort" or "recycle", sci = sci ~= nil},
    {kind = "VERIFY", target = item, rate = rate, recycle = true},
  }
  for _, t in ipairs(goal.tasks) do
    t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
    t.parent, t.status = goal.id, "AVAILABLE"
  end
  book.list[#book.list + 1] = goal
  M.touch(goal, rec.id)
  return goal, false
end

-- A sorting-cell goal (salvage.lua) for `item` (copper plates, or red science packs with `sci`): blocked RATE_LIMIT before anything is
-- built when the lightning power the cell can have gives less than asked.
function M.add_sorting(rec, book, key, rate, origin, route, kit, item, sci, assume)
  local e = rec.entity
  -- The scrap drill (when the force has one and a scrap patch is near): it runs on the same lightning as the recycler, so the
  -- energy per scrap is both machines'; without it the engineer carries the scrap and the recycler alone uses the lightning.
  local home = (rec.auto and rec.auto.home) or e.position
  local drilled = salvage.drill_now(e) ~= nil and e.surface.count_entities_filtered{name = "scrap", position = home, radius = 150, limit = 1} > 0
  local most, acc, by_hand = salvage.sort_limit(e, route, assume or salvage.accumulators(e), drilled)
  local how = function(n) return n .. " accumulator" .. (n == 1 and "" or "s") end
  -- Nothing the lightning could power: said before anything is built.
  if most and most <= 0.01 then
    local goal, again = add_recycle(rec, book, key, rate, origin, route, kit, true, sci)
    M.block(rec, goal, "RATE_LIMIT", item .. " off a sorting cell needs lightning power and with " .. how(acc) .. " it gives next to nothing")
    return goal, again
  end
  -- Asked for more than the lightning gives: built for what it gives (the goal's target, which its end measures against), and said.
  local capped = most and rate > most
  local goal, again = add_recycle(rec, book, key, capped and most or rate, origin, route, kit, true, sci)
  goal.recycle.expect_drill = drilled or nil
  if capped then
    local planet = e.surface.name:sub(1, 1):upper() .. e.surface.name:sub(2)
    goal.capped = "asked " .. util.rate_text(rate) .. "; lightning power on " .. planet .. " caps this at about " .. util.rate_text_down(most) ..
      (drilled and (" with a scrap drill on the same lightning (" .. util.rate_text_down(by_hand) .. " if I carried the scrap by hand)") or "") ..
      ", so I'm building for that (one lightning-rod keeps a recycler running " .. math.floor(salvage.UPTIME[0] * 100 + 0.5) .. "% of the day, " ..
      math.floor(salvage.UPTIME[1] * 100 + 0.5) .. "% with an accumulator, " .. math.floor(salvage.UPTIME[2] * 100 + 0.5) ..
      "% with two, measured; with " .. how(acc) .. (acc < salvage.MAX_ACC and ", more only with more accumulators" or "") .. ")"
    goal.trace[#goal.trace + 1] = goal.capped
  end
  return goal, again
end

-- A new goal to automate `item` at `rate` per minute, or the same one if it's already there.
-- origin: "PLAYER" (the owner asked) or "AUTONOMOUS" (keep-busy chose it).
-- What a blocked plan waits for that only a recycler gives (reach.recycle_for: Fulgora's green circuits and
-- plates), the most downstream first: the goal's item, its recipes' products, then raws. Only said: no goal
-- runs a recycler (salvage.lua does, for keep-busy's research steps), and one is fed by hand.
local function recycler_blocker(rec, p, item, home)
  local e = rec.entity
  local rctx = reach.context(e.force, e.surface, home, {fluids = true})
  local wanted = {item}
  for i = #p.recipes, 1, -1 do wanted[#wanted + 1] = p.recipes[i].item end
  for _, r in ipairs(p.raw) do
    if not (r.supplied or r.fluid) then wanted[#wanted + 1] = r.item end
  end
  for _, name in ipairs(wanted) do
    local s = prototypes.item[name] and reach.recycle_for(rctx, name)
    if s then
      local standing = salvage.standing(rec, s.machine)
      local todo = standing and ("recycle " .. s.from .. " for " .. s.item .. " in my " .. s.machine) or milestones.recycle_step(s)
      return {code = "NEEDS_RECYCLER", what = s.item, text = s.item .. " only comes out of a recycler here, fed by hand (not an automated line), " ..
        "and goals don't run one yet: " .. todo ..
        ((standing or not s.blocker) and ". Do it with place, insert and take; keep-busy does it by itself only for research that needs it" or "") ..
        (salvage.sort_route(s) and ". Once electronics is researched a goal for copper-plate builds a sorting cell (two recyclers, filtered inserters, scrap brought by hand) " ..
          "and, once automation is, one for automation-science-pack adds an assembler to it, so ask for those instead (limited by the lightning power)" or "")}
    end
  end
end

-- Whether `p` is in the planting area of a tower of the engineer's farm goals (the crops there are the farm's, never cleared for a building).
function M.in_farm_area(rec, p)
  for _, goal in ipairs(ledger(rec.id).list) do
    local a = goal.farm and goal.status ~= "CANCELLED" and goal.farm.area
    if a and p.x >= a.left_top.x and p.x <= a.right_bottom.x and p.y >= a.left_top.y and p.y <= a.right_bottom.y then return true end
  end
  return false
end

-- Whether `from` is `item` or spoils into it, through up to three steps (Lignumis: gold-bacteria spoil into gold-ore in a minute).
local function ends_as(from, item, depth)
  if from == item then return true end
  if (depth or 0) >= 3 then return false end
  for _, pre in ipairs(sources.spoils_into(item)) do
    if ends_as(from, pre, (depth or 0) + 1) then return true end
  end
  return false
end

-- What `item` turns into by spoiling, each step (up to three): a farm's product gold-bacteria is gold-ore in its chest a minute later.
local function spoils_to(item)
  local out, cur = {}, item
  for _ = 1, 3 do
    local it = prototypes.item[cur or ""]
    local r = it and it.spoil_result
    if not r then break end
    out[#out + 1] = r.name
    cur = r.name
  end
  return out
end

-- What `item` turns into by spoiling, step by step (farm.lua keeps these in the harvest chest).
function M.spoils_chain(item) return spoils_to(item) end

-- The engineer's farm goals (not cancelled, on its surface) whose plant gives `item`, or something that spoils into it (in the harvest chest).
function M.farms_of(rec, item)
  local out = {}
  for _, goal in ipairs(ledger(rec.id).list) do
    local F = goal.farm
    if F and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" and goal.surface == rec.entity.surface.name then
      local gives = F.product == item
      for _, x in ipairs(F.products or {}) do gives = gives or x == item end
      -- (Only the product a goal asked for: the seed and by-products it also gives aren't what the goal farms.)
      gives = gives or (F.product ~= nil and F.product ~= F.seed and ends_as(F.product, item))
      if gives then out[#out + 1] = goal end
    end
  end
  return out
end

-- The items some farm goal of the engineer's gives: set. (What the wild plants' horizon check isn't the only source of.)
function M.farmed_items(rec)
  local out = {}
  for _, goal in ipairs(ledger(rec.id).list) do
    local F = goal.farm
    if F and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" and goal.surface == rec.entity.surface.name then
      for _, x in ipairs(F.products or {}) do out[x] = true end
      if F.product then
        out[F.product] = true
        for _, x in ipairs(spoils_to(F.product)) do out[x] = true end
      end
    end
  end
  return out
end

-- What the harvest chests of the engineer's farm goals hold of `item`, and those chests (entities).
function M.farm_stock(rec, item)
  local n, chests = 0, {}
  for _, goal in ipairs(M.farms_of(rec, item)) do
    local F = goal.farm
    local at = F.site and F.site.chest
    local chest = at and rec.entity.surface.find_entities_filtered{type = "container", force = rec.entity.force, position = at, radius = 0.5}[1]
    if chest then
      n = n + chest.get_item_count(item)
      chests[#chests + 1] = chest
    end
  end
  return n, chests
end

-- The engineer's goal making `seed` (a fluid line: Obsidiax's seeds from lava in the ice foundry), not cancelled, on its surface.
function M.seed_goal(rec, seed)
  for _, goal in ipairs(ledger(rec.id).list) do
    if goal.kind == "automate" and goal.item == seed and goal.status ~= "CANCELLED" and goal.surface == rec.entity.surface.name then return goal end
  end
end

-- What the output chests of the goals making `seed` hold, and those chests.
function M.seed_stock(rec, seed)
  local n, chests = 0, {}
  for _, goal in ipairs(ledger(rec.id).list) do
    local at = goal.kind == "automate" and goal.item == seed and goal.status ~= "CANCELLED" and goal.block and goal.block.fluid and goal.block.fluid.chest
    local chest = at and rec.entity.surface.find_entities_filtered{type = "container", force = rec.entity.force, position = at, radius = 0.5}[1]
    if chest then
      n = n + chest.get_item_count(seed)
      chests[#chests + 1] = chest
    end
  end
  return n, chests
end

-- A farm's finite seeds run out: a goal making the seed where a recipe gives it from what is here (Obsidiax: 1000 lava in the ice foundry,
-- a fluid line), added once an hour at most; the engineer carries its chest's seeds to the tower. The goal (or nil, why) and whether new.
function M.ensure_seed_goal(rec, F, origin)
  local have = M.seed_goal(rec, F.seed)
  if have then return have end
  rec.seed_tried = rec.seed_tried or {}
  local tried = rec.seed_tried[F.seed]
  if tried and game.tick - tried < FARM_RETRY then return nil end
  rec.seed_tried[F.seed] = game.tick
  local makes
  local names = {}
  for name in pairs(prototypes.recipe) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local r = prototypes.recipe[name]
    for _, pr in ipairs(r.products) do
      if pr.name == F.seed and not r.hidden and not name:find("recycling", 1, true) then makes = makes or name end
    end
  end
  if not makes then return nil end
  -- (The recipe pinned: asked for a seed no recipe enabled makes yet, the goal would be a farm of what it grows.)
  local ok, goal = pcall(M.add, rec, F.seed, 6, origin, makes)
  if not ok then F.seed_err = tostring(goal) end
  if ok and goal and goal.kind == "automate" then goal.for_farm = true return goal, true end
  return nil
end

-- A goal smelting a plant's product by hand from wild plants (goal.watch, set when planned): once few of those plants are left near home, a
-- farm for it is added at once, while the engineer still holds plates for the tower's inserter (waiting until none are left leaves it nothing to
-- build one from). Looked at every 10 s of game time; the farm once per hour at most (ensure_farm).
M.WILD_LOW = 10
function M.watch_wild(rec, goal)
  if not goal.watch or game.tick - (goal.watch_at or 0) < 600 then return end
  goal.watch_at = game.tick
  local e = rec.entity
  local home = (rec.auto and rec.auto.home) or e.position
  for _, w in ipairs(goal.watch) do
    if not M.farmed_items(rec)[w.item] then
      local have = sources.count_near(e.surface, "plants:" .. w.entity, {w.entity}, home, M.WILD_LOW + 1)
      if have <= M.WILD_LOW then
        local fg = M.ensure_farm(rec, w.item, w.rate, goal.origin)
        if fg then
          goal.farm_fed = goal.farm_fed or {}
          goal.farm_fed[w.item] = fg.id
        end
      end
    end
  end
end

-- A new farm whose seeds are finite and that a recipe here can make more of: the goal making them is added with it (not once the tower runs
-- short), so the farm's harvest is kept for building that line from the start (autopilot.seed_pending).
function M.seed_with_farm(rec, farm_goal, origin)
  local F = farm_goal.farm
  if F and not F.self_seeding and not F.loop then
    local sg = M.ensure_seed_goal(rec, F, origin)
    if sg then F.seed_goal = sg.id end
  end
end

-- A farm goal for `item` (a plant's product) when the wild plants won't last: the engineer's own one if there is (never a second), else added
-- where a tower can be used now (farm_plan). Nil, why when none can be. Tried once an hour per item.
-- What a farm grows for `item`: itself when a plant gives it (or it is a seed), else the first item spoiling into it that a plant gives
-- (Lignumis's gold-ore: the gold-stromatolite-plant gives gold-bacteria, which spoil into it).
local function farm_item(item, depth)
  local it = prototypes.item[item]
  if it and it.plant_result then return item end
  for _, s in ipairs(sources.of(item)) do
    local proto = prototypes.entity[s.name]
    if proto and proto.type == "plant" then return item end
  end
  if (depth or 0) >= 3 then return nil end
  for _, pre in ipairs(sources.spoils_into(item)) do
    local got = farm_item(pre, (depth or 0) + 1)
    if got then return got end
  end
  return nil
end
M.farm_item = function(item) return farm_item(item) end

function M.ensure_farm(rec, item, rate, origin)
  local have = M.farms_of(rec, item)
  if have[1] then return have[1] end
  local wanted = item
  item = farm_item(item) or item
  if item ~= wanted then
    have = M.farms_of(rec, item)
    if have[1] then return have[1] end
  end
  rec.farm_tried = rec.farm_tried or {}
  rec.farm_why = rec.farm_why or {}
  local tried = rec.farm_tried[item]
  -- (A try that found no way is made again in five minutes: what was missing (a tower, a part, research) may be there by then.)
  if tried and game.tick - tried < FARM_RETRY_FAILED then return nil, rec.farm_why[item] end
  rec.farm_tried[item] = game.tick
  local e = rec.entity
  local home = (rec.auto and rec.auto.home) or e.position
  -- A tower of the engineer's standing already, farmed by no goal (placed by hand: a model puts one down and plants by hand): that one first.
  local towers = e.surface.find_entities_filtered{type = "agricultural-tower", force = e.force}
  table.sort(towers, function(a, b)
    local da, db = util.distance(a.position, home), util.distance(b.position, home)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  for _, tower in ipairs(towers) do
    local ok, goal = pcall(M.add_farm_at, rec, item, tower.position, math.max(1, math.floor(rate or DEFAULT_RATE)), origin)
    if ok and goal and goal.farm and goal.status ~= "BLOCKED" then
      rec.farm_why[item] = nil
      M.seed_with_farm(rec, goal, origin)
      return goal
    end
  end
  local g = M.game_graph(e.force, e.surface, home, M.fuel_at_hand(e, home))
  local farm, why = M.farm_plan(rec, g, item)
  if not farm then
    rec.farm_why[item] = why or "no agricultural tower can be used here"
    return nil, rec.farm_why[item]
  end
  local ok, goal = pcall(M.add, rec, item, math.max(1, math.floor(rate or DEFAULT_RATE)), origin)
  if ok and goal and goal.farm and goal.status ~= "BLOCKED" then
    rec.farm_why[item] = nil
    M.seed_with_farm(rec, goal, origin)
    return goal
  end
  rec.farm_why[item] = ok and goal and goal.reason or tostring(goal)
  return nil, rec.farm_why[item]
end

-- What the base supplies by smelting a plant's product by hand (Obsidiax's plates from rock bacteria) whose wild plants near home wouldn't
-- cover PLANT_HORIZON of the plan's rate, as resolve checks the raws it plans itself: {{item = the product, rate = a minute}}.
local function wild_short(g, p)
  local out = {}
  if not g.rctx then return out end
  for _, r in ipairs(p.raw) do
    if r.supplied and not r.fluid then
      local best, best_y
      for _, name in ipairs(sources.smelted_by(r.item)) do
        local rc = prototypes.recipe[name]
        if rc and #rc.ingredients == 1 and g.enabled(name) and g.surface_ok(name) and g.source(rc.ingredients[1].name) then
          local made = 0
          for _, x in ipairs(rc.products) do if x.name == r.item then made = made + sources.amount(x) end end
          local y = made / rc.ingredients[1].amount
          if not best or y > best_y then best, best_y = rc, y end
        end
      end
      local src = best and g.source(best.ingredients[1].name)
      if src and src.plant then
        local ing = best.ingredients[1].name
        local per_plant = math.max(sources.yield(src.entity, ing), 0.01)
        local rate = r.rate / best_y
        local needed = math.max(1, math.ceil(rate / 60 * FARM_HORIZON / per_plant))
        local have = sources.count_near(g.rctx.surface, "plants:" .. src.entity, {src.entity}, g.rctx.center, needed)
        out[#out + 1] = {item = ing, rate = rate, entity = src.entity, short = have < needed}
      end
    end
  end
  -- A raw item that is hand-fed from living things, not mined: its resource can't be mined by hand (Lignumis's deep gold patch), the
  -- engineer takes it off wild plants or trees (the stromatolites give gold-ore and bacteria that spoil into it) and a farm of the plant
  -- that gives it (or what spoils into it) is the other way. The wild ones near home count against the rate over FARM_HORIZON.
  for _, r in ipairs(p.raw) do
    local src = r.source
    if not r.supplied and not r.fluid and src and src.kind == "mine" and prototypes.item[r.item] and M.farm_item(r.item) then
      local by_hand = false
      for _, s in ipairs(sources.of(r.item)) do
        if s.name == src.entity and s.hand then by_hand = true end
      end
      -- (The living wild sources of it: the entity the engineer mines for it or for what spoils into it, one kind, by name.)
      local living, per_plant = nil, 0
      if not by_hand then
        local pres = {r.item}
        for _, pre in ipairs(sources.spoils_into(r.item)) do pres[#pres + 1] = pre end
        for _, s in ipairs(sources.of(r.item)) do
          local ty = s.hand and not s.resource and prototypes.entity[s.name].type
          if ty == "tree" or ty == "plant" then living = living or s.name end
        end
        for _, pre in ipairs(sources.spoils_into(r.item)) do
          for _, s in ipairs(sources.of(pre)) do
            local ty = s.hand and not s.resource and prototypes.entity[s.name].type
            if (ty == "tree" or ty == "plant") and not living then living = s.name end
          end
        end
        for _, x in ipairs(pres) do per_plant = per_plant + (living and sources.yield(living, x) or 0) end
      end
      if living and per_plant > 0 then
        local needed = math.max(1, math.ceil(r.rate / 60 * FARM_HORIZON / per_plant))
        local have = sources.count_near(g.rctx.surface, "plants:" .. living, {living}, g.rctx.center, needed)
        out[#out + 1] = {item = r.item, rate = r.rate, entity = living, short = have < needed}
      end
    end
  end
  return out
end

function M.add(rec, item, rate, origin, recipe, tag)
  local e = rec.entity
  rate = rate or DEFAULT_RATE
  -- (`tag`: a stable identity of keep-busy's own extra goals for the same item and rate, so they never collapse into another goal with that rate.)
  local key = "automate:" .. item .. ":" .. rate .. ":" .. e.surface.name .. (recipe and (":" .. recipe) or "") .. (tag and ("#" .. tag) or "")
  local book = ledger(rec.id)
  -- (Sources count around home, where the build order's mine jobs search from.)
  local home = (rec.auto and rec.auto.home) or e.position
  -- A seed an enabled recipe makes here (or a recipe asked for): a goal for the seed itself, never the farm
  -- of what it grows, which is left alone. (The graph is made here only for a seed.)
  local seed_of = prototypes.item[item] and prototypes.item[item].plant_result
  local at_hand = M.fuel_at_hand(e, home)
  local g = seed_of and M.game_graph(e.force, e.surface, home, at_hand)
  local seed_made = false
  for _, name in ipairs(seed_of and g.producers(item) or {}) do
    if g.enabled(name) and g.surface_ok(name) then seed_made = true end
  end
  -- (A farm of it, or of what its seed grows, already there.)
  for _, goal in ipairs(book.list) do
    if goal.farm and goal.surface == e.surface.name and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED"
        and (goal.item == item or (seed_of and not (recipe or seed_made) and goal.farm.plant == seed_of.name)) then
      if goal.status == "PAUSED" and origin == "PLAYER" then goal.status, goal.reason = goal.paused_from or "ACTIVE", nil end
      if origin == "PLAYER" then goal.origin = "PLAYER" end
      return goal, true
    end
  end
  for _, goal in ipairs(book.list) do
    -- A blocked goal is planned again: the world may have changed since.
    if goal.key == key and goal.status == "BLOCKED" then goal.status = "CANCELLED" M.touch(goal, rec.id) end
    if goal.key == key and goal.status ~= "CANCELLED" then
      if goal.status == "PAUSED" and origin == "PLAYER" then goal.status, goal.reason = "ACTIVE", nil end
      if origin == "PLAYER" then goal.origin = "PLAYER" end
      return goal, true
    end
  end
  -- Asked for again at another rate (or naming the recipe it already uses) while it's still being worked on: that goal,
  -- never a second one. A blocked one is planned again; keep-busy's own adds are left alone.
  for _, goal in ipairs(origin == "PLAYER" and book.list or {}) do
    if (goal.kind == "automate" or goal.kind == "recycle") and goal.item == item and goal.surface == e.surface.name and (not recipe or goal.recipe == recipe)
        and goal.status ~= "CANCELLED" and goal.status ~= "COMPLETE" then
      if goal.status == "BLOCKED" then goal.status = "CANCELLED" M.touch(goal, rec.id)
      else
        if goal.status == "PAUSED" then goal.status, goal.reason = "ACTIVE", nil end
        goal.origin = "PLAYER"
        return goal, true
      end
    end
  end
  g = g or M.game_graph(e.force, e.surface, home, at_hand)
  if recipe then
    local ok = false
    for _, name in ipairs(g.producers(item)) do if name == recipe then ok = true end end
    if not ok then util.fail("No recipe " .. recipe .. " makes " .. item .. "; the recipes for it are: " .. table.concat(g.producers(item), ", ")) end
  end
  -- What the base supplies, except the goal's own item: a goal for plates (or bricks) plans them, and
  -- smelting from a mined resource becomes a line that runs by itself. Only what's makeable here.
  local supplied = M.supplied_here(g, item)
  -- The machines first, then the cells' parts to match them (burner machines get this world's burner parts).
  local farmed = M.farmed_items(rec)
  local p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed})
  -- Wild plants that won't cover the goal's raw input (the horizon check): a farm goal for it, planned first so its tower goes up first, then
  -- the plan again with that farm counted. Only where a tower can be used now (farm_plan); else the blocker stays.
  local made_farm, fed_by = false, {}
  local watch = wild_short(g, p)
  for _, short in ipairs(watch) do
    if short.short and not farmed[short.item] then
      local fg = M.ensure_farm(rec, short.item, short.rate, origin)
      if fg then farmed[short.item], fed_by[short.item] = true, fg.id end
    end
    if short.short and farmed[short.item] and not fed_by[short.item] then fed_by[short.item] = M.farms_of(rec, short.item)[1].id end
  end
  -- (Wild plants that won't last, a farm not possible yet: tried now, kept in the goal's watch and tried again when few are left.)
  for _, note in ipairs(p.plant_notes or {}) do
    if not farmed[note.item] then
      local fg = M.ensure_farm(rec, note.item, note.rate, origin)
      if fg then farmed[note.item], made_farm, fed_by[note.item] = true, true, fg.id end
      note.short = true
      watch[#watch + 1] = note
    end
  end
  for _, b in ipairs(p.blockers) do
    if b.plant_short and not farmed[b.what] then
      local fg = M.ensure_farm(rec, b.what, b.plant_short, origin)
      if fg then farmed[b.what], made_farm, fed_by[b.what] = true, true, fg.id end
    end
  end
  if made_farm then p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed}) end
  -- A recipe taking a fluid and items (concrete): the items another goal's output chest gives count as supplied (a proven
  -- supply: its chest is fed by that goal's machines), so the plan has no recipe for them here. Planned again with them.
  local wanted = {}
  for _, entry in ipairs(p.recipes) do
    if entry.fluid and (entry.items_in or 0) > 0 then
      for _, it in ipairs(entry.items_list or {}) do wanted[#wanted + 1] = it.name end
    end
  end
  if #wanted > 0 then
    local by_goal = M.suppliers(e.surface.name, rec.id)
    local more = {}
    for k in pairs(supplied) do more[k] = true end
    local any = false
    for _, name in ipairs(wanted) do
      if by_goal[name] and name ~= item then more[name], any = true, true end
    end
    if any then p = M.resolve(g, item, rate, {recipe = recipe, supplied = more, farmed = farmed}); supplied = more end
  end
  local electric_machines = false
  for _, entry in ipairs(p.recipes) do if electric(entry.machine) then electric_machines = true end end
  local kit = M.cell_kit(e.force, electric_machines, g.rctx)
  local parts = kit_items(kit)
  for _, entry in ipairs(p.recipes) do
    if entry.machine then
      local machine_item = g.machine(entry.category, entry.recipe).item
      if machine_item then parts[#parts + 1] = machine_item end
    end
    -- (A fluid it makes is kept in a tank: planned, and researched, with the rest.)
    for _, o in ipairs(entry.outs or {}) do
      if o.kind == "fluid" and #p.recipes == 1 then
        local tank = tank_item()
        if tank then parts[#parts + 1] = tank end
      end
    end
  end
  -- One smelting recipe from a mined resource, with burner machines: a line that runs by itself (lines.lua),
  -- its drills feeding the furnaces, instead of a cell the engineer fills by hand. Chosen before the parts are
  -- resolved, so a belt line's belt is planned (and researched) with them.
  local line, no_line
  if not kit.pole and #p.recipes == 1 then
    local entry = p.recipes[1]
    local furnace = entry.machine and prototypes.entity[entry.machine]
    local fuel = furnace and M.burner_fuel(furnace, e.surface, e.force, home)
    line, no_line = lines.plan(e.force, e.surface, home, entry, rate, fuel, kit.inserter)
    if line and line.belt_item then parts[#parts + 1] = line.belt_item end
    if line and line.fuel_drill and line.fuel_drill ~= line.drill then parts[#parts + 1] = line.fuel_drill end
  end
  p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, parts = parts, farmed = farmed})
  -- Something only plants give (or a seed: what it grows): a farm, when a tower can plant it here now. Else the
  -- plan as it is, its NOT_MADE saying what farming it lacks.
  -- (A seed only when no enabled recipe makes it here (seed_made, above): else it's a goal for the seed itself.)
  if not recipe and ((seed_of and not seed_made) or not p.recipe) then
    local farm, no_farm = M.farm_plan(rec, g, item)
    if farm then
      -- A blocked farm of the same product here is planned again: this one replaces it.
      for _, goal in ipairs(book.list) do
        if goal.farm and goal.status == "BLOCKED" and goal.surface == e.surface.name and goal.item == farm.product then
          goal.status = "CANCELLED" M.touch(goal, rec.id)
          if M.farm_release then M.farm_release(goal) end
        end
      end
      return add_farm(rec, book, "farm:" .. farm.product .. ":" .. e.surface.name, rate, origin, farm)
    end
    if no_farm then
      for i, b in ipairs(p.blockers) do
        if b.code == "NOT_MADE" and b.what == item then
          p.blockers[i] = {code = b.code, what = b.what, text = b.text .. ". To farm it with an agricultural tower: " .. no_farm}
        end
      end
      p.trace[#p.trace + 1] = "can't farm it yet: " .. no_farm
    end
  end
  -- Red science where its copper plates only come out of a recycler (Fulgora): the sorting cell with an assembler making the packs.
  if not recipe and item == "automation-science-pack" then
    local rctx = reach.context(e.force, e.surface, home, {fluids = true})
    local route = reach.recycle_for(rctx, "copper-plate") or reach.recycle_for(rctx, "copper-plate", true)
    local machine = "assembling-machine-1"
    local r = e.force.recipes
    local function on(name) return r[name] and r[name].enabled end
    -- (Not unlocked yet: the goal first runs keep-busy's recycle steps for the research that unlocks them, salvage.prerequisite.)
    local ready = on(item) and on(machine) and on(VANILLA_KIT.inserter) and on("recycler")
    -- (Only where the cell can work: scrap to mine and lightning to power it.)
    local lightning = prototypes.entity[route and route.power or "lightning-rod"]
    if salvage.sort_route(route, true) and reach.makeable(rctx, "scrap") and lightning and reach.surface_ok(lightning, e.surface) then
      for _, goal in ipairs(book.list) do
        if goal.recycle and goal.status == "BLOCKED" and goal.surface == e.surface.name and goal.item == item then
          goal.status = "CANCELLED" M.touch(goal, rec.id)
        end
      end
      return M.add_sorting(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx), item, {machine = machine, recipe = item}, not ready and salvage.MAX_ACC or nil)
    end
  end
  -- What only a recycler gives (and one can be run here now): a recycle goal; else the plan as it is (its blocker names the step).
  if not recipe and prototypes.item[item] then
    local route = reach.recycle_for(reach.context(e.force, e.surface, home, {fluids = true}), item)
    if route and route.item == item and not route.blocker then
      for _, goal in ipairs(book.list) do
        if goal.recycle and goal.status == "BLOCKED" and goal.surface == e.surface.name and goal.item == item then
          goal.status = "CANCELLED" M.touch(goal, rec.id)
        end
      end
      local sort = salvage.sort_route(route) and e.force.recipes[VANILLA_KIT.inserter] and e.force.recipes[VANILLA_KIT.inserter].enabled
      if sort then return M.add_sorting(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx), item) end
      return add_recycle(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx))
    end
  end
  -- (The line was planned on the first resolve's recipe: kept only while the parts didn't change it.)
  if line and not (#p.recipes == 1 and p.recipes[1].recipe == line.recipe) then
    line, no_line = nil, "planning the line's parts changed its recipe, so it's built as cells fed by hand"
  end
  if line then p.recipes[1].count = line.units end
  local goal = {id = "g" .. book.next, key = key, kind = "automate", item = item, rate = rate, recipe = p.recipe, origin = origin,
    root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, force = e.force.name, trace = p.trace,
    alternatives = p.alternatives, made = 0, units = {}, samples = {}, kit = kit, line = line, no_line = no_line,
    add_recipe = recipe, add_tag = tag, farm_fed = next(fed_by) and fed_by or nil,
    watch = #watch > 0 and watch or nil}
  -- The plants its raw inputs come from (or the goal's item itself, NOT_MADE): harvested, never planted.
  -- (Supplied raws too: on Obsidiax the stone the base supplies comes off rock plants.)
  local harvests, seen = {}, {}
  local raws = p.recipe and {} or {item}
  for _, r in ipairs(p.raw) do
    if not r.fluid then raws[#raws + 1] = r.item end
  end
  for _, name in ipairs(raws) do
    local s = g.source(name)
    if s and s.plant and not seen[s.entity] then seen[s.entity] = true; harvests[#harvests + 1] = s.entity end
  end
  table.sort(harvests)
  goal.harvests = #harvests > 0 and harvests or nil
  book.next = book.next + 1
  local tasks, more = tasks_for(goal, p)
  goal.tasks = tasks
  for _, t in ipairs(line and tasks or {}) do
    if t.kind == "BUILD" then t.drills = line.drills or line.units end
  end
  local blockers = p.blockers
  for _, b in ipairs(more) do blockers[#blockers + 1] = b end
  -- Research that unlocks another planet means building a rocket and travelling there first (Lignumis puts
  -- iron behind reaching Nauvis): far beyond a goal, so say so now instead of sitting idle. Said apart when
  -- only the cell's parts need it (the inserter and pole every column uses are vanilla's).
  local function space_tech(list)
    for _, tech in ipairs(list) do
      local proto = prototypes.technology[tech]
      for _, effect in ipairs(proto and proto.effects or {}) do
        if effect.type == "unlock-space-location" then return tech, effect.space_location end
      end
    end
  end
  local tech, place = space_tech(p.research)
  local ask_owner = p.ask_owner
  if tech then
    local alone = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed})
    local why = space_tech(alone.research) and ("its research path (" .. #p.research .. " technologies) goes through " .. tech)
      or ("the parts every production cell uses (" .. table.concat(kit_items(kit), ", ") .. ") need research through " .. tech ..
        ", though " .. item .. " itself doesn't (cells built from this world's own parts aren't done yet)")
    -- When only an ingredient's recipe needs that research (not a machine), the owner could bring it instead:
    -- the most downstream one (the highest in the chain, like NEEDS_IMPORT), IMPORT_MINUTES at its rate.
    local bring
    if space_tech(alone.research) then
      for i = #alone.recipes, 1, -1 do
        local entry = alone.recipes[i]
        local it = prototypes.item[entry.item]
        if not bring and entry.item ~= item and not (it and it.place_result) and not g.enabled(entry.recipe) then
          local u = unlock_research(g, entry.recipe)
          if u and space_tech(u.research) == tech then
            local planets = g.elsewhere(entry.item)
            bring = {item = entry.item, count = math.max(1, math.ceil(entry.rate * IMPORT_MINUTES - 0.001)), planets = #planets > 0 and planets or nil}
          end
        end
      end
    end
    blockers[#blockers + 1] = {code = "NEEDS_SPACE_TRAVEL", what = tech, text = why .. ", which means travelling to " ..
      tostring(place) .. " first; that's beyond what the engineer can do by itself" ..
      (bring and (", or: " .. imports.ask_text(bring.item, g.planet, bring.count, bring.planets or {})) or "")}
    ask_owner = ask_owner or bring
  end
  goal.ask_owner = ask_owner
  if #blockers > 0 then
    -- Said first (observe cuts a long reason): what here only a recycler gives.
    local step = recycler_blocker(rec, p, item, home)
    if step then table.insert(blockers, 1, step) end
    goal.status = "BLOCKED"
    local texts = {}
    for _, b in ipairs(blockers) do texts[#texts + 1] = b.code .. ": " .. b.text end
    goal.reason = table.concat(texts, "; ")
    goal.trace[#goal.trace + 1] = "blocked: " .. goal.reason
  end
  book.list[#book.list + 1] = goal
  M.touch(goal, rec.id)
  return goal, false
end

-- The mall as one goal (item "mall"): every MALL item whose recipe is unlocked, planned together in one
-- column (shared parts made once), each finished item filling its own chest. Done once each has been made.
function M.add_mall(rec, origin)
  local e = rec.entity
  local key = "mall:" .. e.surface.name
  local book = ledger(rec.id)
  for _, goal in ipairs(book.list) do
    if goal.key == key and goal.status == "BLOCKED" then goal.status = "CANCELLED" M.touch(goal, rec.id) end
    if goal.key == key and goal.status ~= "CANCELLED" then
      if goal.status == "PAUSED" and origin == "PLAYER" then goal.status, goal.reason = "ACTIVE", nil end
      if origin == "PLAYER" then goal.origin = "PLAYER" end
      return goal, true
    end
  end
  local g = M.game_graph(e.force, e.surface, (rec.auto and rec.auto.home) or e.position)
  local supplied = M.supplied_here(g)
  local merged = {recipes = {}, raw = {}, research = {}, trace = {}}
  local by_recipe, research_seen, raw_at, products = {}, {}, {}, {}
  for _, item in ipairs(M.MALL) do
    local r = e.force.recipes[item]
    if prototypes.item[item] and r and r.enabled then
      local p = M.resolve(g, item, MALL_RATE, {supplied = supplied})
      if #p.blockers == 0 and p.recipe then
        products[#products + 1] = p.recipe
        for _, entry in ipairs(p.recipes) do
          local had = by_recipe[entry.recipe]
          if had then had.count = math.max(had.count or 1, entry.count or 1)
          else by_recipe[entry.recipe] = entry; merged.recipes[#merged.recipes + 1] = entry end
        end
        append_unique(merged.research, research_seen, p.research)
        for _, x in ipairs(p.raw) do
          if raw_at[x.item] then raw_at[x.item].rate = raw_at[x.item].rate + x.rate
          else raw_at[x.item] = {item = x.item, rate = x.rate, source = x.source, supplied = x.supplied}; merged.raw[#merged.raw + 1] = raw_at[x.item] end
        end
        merged.trace[#merged.trace + 1] = item .. ": recipe " .. p.recipe
      end
    end
  end
  if #products == 0 then util.fail("Nothing for a mall can be made yet") end
  local goal = {id = "g" .. book.next, key = key, kind = "mall", item = "mall", rate = MALL_RATE, products = products, origin = origin,
    root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, trace = merged.trace, made = 0, units = {}, samples = {}}
  book.next = book.next + 1
  local tasks, blockers = tasks_for(goal, merged)
  goal.tasks = tasks
  if #blockers > 0 then
    local texts = {}
    for _, b in ipairs(blockers) do texts[#texts + 1] = b.code .. ": " .. b.text end
    goal.status, goal.reason = "BLOCKED", table.concat(texts, "; ")
  end
  book.list[#book.list + 1] = goal
  M.touch(goal, rec.id)
  return goal, false
end

---------------------------------------------------------------------------
-- Status from the world

-- Where cell i of a column has its machine: an assembler fills the 3x3 cell; a 2x2 furnace sits in its
-- lower right (in the column's terms, frame.lua's b.m), where the output inserter and the inserter to the
-- next cell pick up from.
function M.machine_pos(b, i)
  local c = b.cells[i]
  local proto = b.machines and prototypes.entity[b.machines[i]]
  if not proto then return c end
  return frame.at(b.m, c, proto.tile_width % 2 == 0 and 0.5 or 0, proto.tile_height % 2 == 0 and 0.5 or 0)
end

-- The recipe a cell's machine is for. A furnace only has one while it smelts, so it's the recipe of the
-- column cell it stands in; any other furnace (the base's plate furnaces) has none.
function M.cell_recipe(rec, entity)
  if entity.type == "assembling-machine" then
    local r = entity.get_recipe()
    return r and r.name
  end
  if entity.type ~= "furnace" then return nil end
  local p = entity.position
  for _, goal in ipairs(ledger(rec.id).list) do
    local b = goal.block
    for i in ipairs(b and b.machines or {}) do
      local at = M.machine_pos(b, i)
      if math.abs(at.x - p.x) < 0.1 and math.abs(at.y - p.y) < 0.1 then return b.recipes[i] end
    end
  end
end

-- Whether a machine can run where it stands: on power, or burning fuel (that's maintenance's job).
function M.hooked_up(m)
  return not m.prototype.electric_energy_source_prototype or m.is_connected_to_electric_network()
end

local function cells_of(rec, recipe)
  local out = {}
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and (entity.type == "assembling-machine" or entity.type == "furnace") and M.cell_recipe(rec, entity) == recipe then
      out[#out + 1] = entity
    end
  end
  return out
end
M.cells_of = cells_of

local function drills_on(surface, force, resource)
  for _, d in ipairs(surface.find_entities_filtered{type = "mining-drill", force = force}) do
    local t = d.mining_target
    if t and t.valid and t.name == resource then return true end
  end
  return false
end

-- Output of the goal's machines, in crafts (summed over each machine's own count, so a rebuilt one
-- doesn't make it go backwards).
-- The goal's machines making `recipe`: a fluid line's own machine only (this block's), else every cell of it.
local function goal_machines(rec, goal, recipe)
  if goal.fluid then return fluid_line.machines(rec, goal) end
  return cells_of(rec, recipe)
end

local function sample(rec, goal)
  -- A line counts once it's built: a furnace the engineer smelted in by hand on its spot isn't the line.
  if goal.line and not (goal.block and goal.block.placed) then return end
  if goal.block and fluid_line.outlet_for(goal.block, goal.item) then
    -- The product asked for is the fluid in the tanks: counted where it ends up, what each tank gained while it was alone on its machine's
    -- port (crafts' worth), not the machine's own count of crafts. (A goal for an item whose recipe also makes a fluid counts the item.)
    local r = prototypes.recipe[goal.recipe]
    local per = r and plan.makes(r, goal.item) or 1
    local gain, pending = fluid_line.outlet_gain(rec, goal)
    -- (A sample the tick's budget couldn't finish isn't published: the rest comes in a later call.)
    if pending then return end
    if gain and per > 0 then goal.made = goal.made + gain / per end
  else
    for _, m in ipairs(goal_machines(rec, goal, goal.recipe)) do
      local unit = tostring(m.unit_number)
      local now = m.products_finished
      local last = goal.units[unit]
      if last and now >= last then goal.made = goal.made + (now - last) end
      goal.units[unit] = now
    end
  end
  local s = goal.samples
  s[#s + 1] = {tick = game.tick, made = goal.made}
  while #s > 2 and s[2].tick <= game.tick - VERIFY_TICKS do table.remove(s, 1) end
end

-- Per minute over the last minute (nil until there's a minute of samples).
local function measured(goal, per_craft)
  local s = goal.samples
  local first, last = s[1], s[#s]
  if not (first and last) or last.tick - first.tick < VERIFY_TICKS - EVAL_TICKS then return nil end
  return (last.made - first.made) * per_craft * 3600 / (last.tick - first.tick)
end

local function done(task) return task.status == "COMPLETE" end

-- A rate a minute as items a second (what the owner is shown), three significant digits: 8.2/min is 0.137/s.
local per_s = util.per_s
M.per_second = per_s

-- "output verified: 0.137/s measured over a minute; target 0.167/s; fed by hand (the engineer carries the inputs)": what a
-- finished goal says of its output. Pure: `fed` is M.describe's own `fed` string, computed by the caller (the formatter
-- never calls describe, which calls it for a finished goal).
local function verified_text(goal, measured_per_minute, fed)
  return "output verified: " .. per_s(measured_per_minute) .. "/s measured over a minute; target " ..
    (goal.asked_per_second or per_s(goal.rate)) .. "/s" .. (fed and ("; fed " .. fed) or "")
end
M.verified_text = verified_text

local function finish(rec, goal, status, text)
  goal.status, goal.reason = status, text
  goal.finished = game.tick
  if goal.farm and status ~= "COMPLETE" and M.farm_release then M.farm_release(goal) end
  if M.on_change then M.on_change(rec, goal, text) end
end
M.finish = finish

-- Reads each task's status from the world. (A farm's: farm.lua's, set as M.evaluate_farm.)
function M.evaluate(rec, goal)
  if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return end
  if goal.farm then
    if M.evaluate_farm then M.evaluate_farm(rec, goal) end
    return
  end
  if goal.outpost then
    if M.evaluate_outpost then M.evaluate_outpost(rec, goal) end
    return
  end
  if goal.recycle then
    -- What its chest holds (never less than it held before: someone taking from it doesn't undo the collecting).
    local R = goal.recycle
    local surface = game.surfaces[goal.surface]
    local chest = R.at and surface and surface.valid and surface.find_entities_filtered{name = prototypes.item[R.chest].place_result.name, position = R.at, radius = 0.3}[1]
    if chest then R.collected = math.max(R.collected, chest.get_item_count(goal.item)) end
    local build, verify = goal.tasks[1], goal.tasks[2]
    build.status = R.at and "COMPLETE" or "AVAILABLE"
    verify.measured = R.collected
    verify.status = R.collected >= R.count and "COMPLETE" or (R.at and "VERIFYING" or "BLOCKED")
    if goal.status == "ACTIVE" and verify.status == "COMPLETE" and R.sort then
      local minutes = math.max((game.tick - (R.t0 or goal.created)) / 3600, 1 / 60)
      finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. (R.sci and " made from scrap-sorted copper plates and gears into a " or " sorted out of scrap into a ") ..
        R.chest .. " in " .. string.format("%.1f", minutes) .. " game minutes (" .. string.format("%.2f", R.collected / minutes) .. "/min while it ran, " ..
        (R.gears or 0) .. " gears " .. (R.sci and "in the buffer" or "sorted into their chest too") .. "); " .. (R.drilled and ("a scrap drill on the cell's own lightning filled its input chest (" .. (R.hand_fed or 0) .. " scrap carried by hand), and the cell's ")
        or "the engineer brought the scrap by hand, the cell's ") ..
        (R.sci and "recyclers, assembler " or "recyclers ") .. "and filtered inserters did the rest, powered by lightning, which runs the machines only part of the day")
    elseif goal.status == "ACTIVE" and verify.status == "COMPLETE" then
      finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. " collected by hand-fed recycling into a " .. R.chest ..
        " (the engineer fed " .. R.from .. " into its " .. R.machine .. " and carried the products; not an automated line, no rate measured)")
    end
    return
  end
  if goal.evaluated and game.tick - goal.evaluated < EVAL_TICKS then return end
  goal.evaluated = game.tick
  local e = rec.entity
  local force, surface = e.force, e.surface
  local by_id = {}
  for _, t in ipairs(goal.tasks) do by_id[t.id] = t end
  for _, t in ipairs(goal.tasks) do
    local before = t.status
    if t.kind == "RESEARCH" then
      local tech = force.technologies[t.target]
      t.status = tech and tech.researched and "COMPLETE" or "AVAILABLE"
    elseif t.kind == "POWER" then
      t.status = #power_sources(surface, force, e.position) > 0 and "COMPLETE" or "AVAILABLE"
    elseif t.kind == "SUPPLY" then
      -- Informational: the base (or hand-gathering) covers supplies, so they don't hold the goal up.
      local ok = t.supplied or t.target == "wood"
      if not ok then
        local res = plan.resource_for(t.target)
        ok = res ~= nil and drills_on(surface, force, res.name)
      end
      t.status = ok and "COMPLETE" or "AVAILABLE"
    elseif t.kind == "BUILD" and goal.fluid then
      -- A fluid line: built once the pump feeds this machine and its output inserter and chest are there.
      local waiting = false
      for _, d in ipairs(t.depends or {}) do if by_id[d] and not done(by_id[d]) then waiting = true end end
      -- What's wrong with the line (fluid_line.diagnose), once per evaluation: kept on the goal (`fluid_diag`,
      -- which cells.keep_fluid acts on), its structural half deciding BUILD, the rest said while it's placed.
      local code, why, structural, pending, slot = fluid_line.diagnose(rec, goal)
      -- (Pending: no sweep has been made yet and the tick's budget had none to give: nothing is said, nothing changes.)
      if not pending then
        local ok = not (code and structural)
        -- (Nothing before the layout is chosen: a stale "not laid out yet" must not be said once it is.)
        goal.fluid_diag = code ~= "NOT_PLACED" and {code = code, text = why, structural = structural, slot = slot, tick = game.tick} or nil
        local placed = goal.block and goal.block.placed
        goal.fluid_problem = placed and code and (code .. ": " .. why) or nil
        t.built = ok and (goal.fluid.count or 1) or 0
        t.status = ok and "COMPLETE" or (waiting and "BLOCKED" or "AVAILABLE")
        -- (A code, and what's wrong in words beside it.)
        local broken = not waiting and not ok and goal.block and goal.block.placed
        t.reason = waiting and "MISSING_RESEARCH" or (broken and "NOT_BUILT") or nil
        t.detail = broken and why or nil
      else
        goal.evaluated = nil -- (asked again next time)
      end
    elseif t.kind == "BUILD" then
      local waiting = false
      for _, d in ipairs(t.depends or {}) do if by_id[d] and not done(by_id[d]) then waiting = true end end
      local powered = 0
      for _, m in ipairs(cells_of(rec, t.target)) do
        if M.hooked_up(m) then powered = powered + 1 end
      end
      t.built = powered
      -- Monotonic, except that a machine that's gone (or lost power) is built again.
      t.status = powered >= (t.count or 1) and "COMPLETE" or (waiting and "BLOCKED" or "AVAILABLE")
      t.reason = waiting and "MISSING_RESEARCH" or nil
    elseif t.kind == "VERIFY" and goal.products then
      -- The mall: done once every item has come out of its machine.
      local made = 0
      for _, r in ipairs(goal.products) do
        for _, m in ipairs(cells_of(rec, r)) do
          if m.products_finished > 0 then made = made + 1; break end
        end
      end
      t.measured = made
      if t.status ~= "COMPLETE" then
        local built = true
        for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
        t.status = not built and "BLOCKED" or (made >= #goal.products and "COMPLETE" or "VERIFYING")
      end
    elseif t.kind == "VERIFY" then
      sample(rec, goal)
      local r = prototypes.recipe[goal.recipe]
      local rate = measured(goal, r and plan.makes(r, goal.item) or 1)
      t.measured = rate and round(rate) or nil
      if t.status ~= "COMPLETE" then
        local built = true
        for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
        if not built then t.status = "BLOCKED"
        elseif rate and rate >= VERIFY_SHARE * goal.rate then t.status = "COMPLETE"
        else t.status = "VERIFYING" end
        -- Why it's slow: the machines are out of power or fuel.
        t.reason, t.detail = nil, nil
        if built and rate and rate < VERIFY_SHARE * goal.rate and goal.fluid_problem then
          -- (A fluid line says what stops it: its diagnosis's code, the words beside it.)
          t.reason, t.detail = goal.fluid_problem:match("^([%u_]+): (.*)$")
        elseif built and rate and rate < VERIFY_SHARE * goal.rate then
          for _, m in ipairs(goal_machines(rec, goal, goal.recipe)) do
            local st = m.status
            if st == defines.entity_status.low_power or st == defines.entity_status.no_power then t.reason = "INSUFFICIENT_POWER"
            elseif st == defines.entity_status.no_fuel then t.reason = "NO_FUEL" end
          end
        end
      end
    end
    if t.status ~= before then t.changed = game.tick end
  end
  local verify = goal.tasks[#goal.tasks]
  if goal.status == "ACTIVE" and verify.status == "COMPLETE" and goal.products then
    finish(rec, goal, "COMPLETE", "the mall is running: " .. #goal.products .. " kinds of buildings fill its chests, taken from there instead of hand-crafted")
  elseif goal.status == "ACTIVE" and verify.status == "COMPLETE" then
    finish(rec, goal, "COMPLETE", goal.item .. " is automated: " .. verified_text(goal, verify.measured, M.describe(goal).fed))
  end
end

-- A goal stopped by the executor (e.g. nowhere to build), with a reason code.
-- What an ACTIVE goal's decision waits for when it has no job (`why`, as the cells' decision words it): kept on the goal, with the tick it
-- began, so its status says "waiting: <what>" and not nothing at all. Cleared when it has a job (or is no longer active), and for the
-- one-minute measure of its output. A wait that can't end by itself (a material nothing here can make or reach any more) for
-- WAIT_BLOCK_TICKS turns the goal BLOCKED (NO_MATERIAL) with that text.
M.WAIT_BLOCK_TICKS = 36000
local PERMANENT = {"there's none within", "can't be mined, smelted or hand%-crafted", "%(cycle%)"}
function M.note_waiting(rec, goal, action, why)
  if action or goal.status ~= "ACTIVE" or type(why) ~= "string" or why:find("^checking the ") then
    goal.waiting = nil
    return
  end
  local text = why:gsub("^waiting for ", "")
  -- (The same wait whatever the counts in it: "12 more iron-plate", then "11 more".)
  local kind = text:gsub("%d+", "#")
  if goal.waiting and goal.waiting.kind == kind then goal.waiting.text = text
  else goal.waiting = {text = text, kind = kind, since = game.tick} end
  if game.tick - goal.waiting.since >= M.WAIT_BLOCK_TICKS then
    for _, pattern in ipairs(PERMANENT) do
      if why:find(pattern) then
        goal.waiting = nil
        M.block(rec, goal, "NO_MATERIAL", "it has waited ten minutes and nothing here gives it: " .. why)
        return
      end
    end
  end
end

function M.block(rec, goal, code, text)
  -- (Short of materials while the fuel that would give more of them depends on itself (autopilot.machine_fuel): that is the reason too.)
  local c = rec.fuel_cycle
  if c and game.tick - c.tick < 3600 and (code == "NO_INGREDIENT" or code == "NO_MATERIAL" or code == "NO_SOURCE" or code == "NO_RECIPE") and not text:find("(cycle)", 1, true) then
    text = text .. "; " .. c.text
  end
  goal.trace[#goal.trace + 1] = "blocked: " .. code .. ": " .. text
  finish(rec, goal, "BLOCKED", code .. ": " .. text)
end

---------------------------------------------------------------------------
-- Which goals run

-- Goals the engineer works on now: the owner's first, then keep-busy's own while it's on. Complete goals
-- are kept running (their machines fed).
function M.runnable(rec, keep_busy)
  local out = {}
  for _, origin in ipairs({"PLAYER", "AUTONOMOUS"}) do
    -- (The goals making what a farm's finite seeds need go first: the plates the rest use up are what they are built from.)
    for _, first in ipairs({true, false}) do
      for _, goal in ipairs(ledger(rec.id).list) do
        if goal.origin == origin and (goal.status == "ACTIVE" or goal.status == "COMPLETE") and (goal.for_farm == true) == first
          and (origin == "PLAYER" or keep_busy) and goal.surface == rec.entity.surface.name then
          out[#out + 1] = goal
        end
      end
    end
  end
  return out
end

-- Whether a goal still has work beyond keeping its machines fed.
function M.has_work(rec, keep_busy)
  for _, goal in ipairs(M.runnable(rec, keep_busy)) do
    if goal.status == "ACTIVE" then return true end
  end
  return false
end

function M.any_player_goal(rec)
  for _, goal in ipairs(ledger(rec.id).list) do
    if goal.origin == "PLAYER" and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then return true end
  end
  return false
end

-- Keep-busy changed: its own goals pause when it's off and carry on when it's on again.
function M.keep_busy_changed(rec, on)
  for _, goal in ipairs(ledger(rec.id).list) do
    if goal.origin == "AUTONOMOUS" then
      if not on and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
        goal.paused_from, goal.status = goal.status, "PAUSED"
        if goal.farm and M.farm_release then M.farm_release(goal) end
      elseif on and goal.status == "PAUSED" then
        goal.status, goal.paused_from = goal.paused_from or "ACTIVE", nil
      end
    end
  end
end

-- The owner said stop: their goals pause too (the goal tool resumes them).
function M.pause_all(rec)
  for _, goal in ipairs(ledger(rec.id).list) do
    if goal.status == "ACTIVE" or goal.status == "COMPLETE" then
      goal.paused_from, goal.status = goal.status, "PAUSED"
      if goal.farm and M.farm_release then M.farm_release(goal) end
    end
  end
end

-- A goal stopped by jobs that kept failing (a tree in the way, say) is picked up again where it was after
-- this long, a few times: it keeps its place (and its slot on the bus) instead of being planned anew.
local RETRY_TICKS, RETRIES = 5 * 3600, 3

-- Keep-busy's next goal: the first science pack in LADDER it has no machine making yet. Nil when there's
-- nothing left it can plan (a blocked goal isn't tried again until keep-busy is turned on again, except
-- one blocked by failing jobs, which carries on after a while).
-- With `on_bus` (the main bus is up), a pack counts as made only by a goal's machines (packs made by the
-- build order's red science don't reach the bus's labs), and the mall comes after green science.
-- With `wait_for_bus` (no bus yet, but one is on its way), only one goal gets machines the engineer feeds
-- by hand: the rest wait for the bus (true as the second result when that's why there's none). The third
-- result is a blocked goal just taken up again.
function M.next_autonomous(rec, on_bus, wait_for_bus)
  local book = ledger(rec.id)
  -- (Even while another is under way: a blocked bus goal may be what the rest wait on.)
  for _, goal in ipairs(book.list) do
    if goal.origin == "AUTONOMOUS" and goal.status == "BLOCKED" and tostring(goal.reason):find("^EXECUTOR_ERROR")
      and (goal.retries or 0) < RETRIES and game.tick - (goal.finished or 0) >= RETRY_TICKS then
      goal.retries = (goal.retries or 0) + 1
      goal.trace[#goal.trace + 1] = "trying again (" .. goal.retries .. " of " .. RETRIES .. ")"
      goal.status, goal.reason, goal.evaluated = "ACTIVE", nil, nil
      return nil, nil, goal
    end
  end
  for _, goal in ipairs(book.list) do
    if goal.origin == "AUTONOMOUS" and (goal.status == "ACTIVE" or goal.status == "PAUSED") then return nil end
  end
  if wait_for_bus then
    for _, goal in ipairs(book.list) do
      if goal.block and not goal.block.bus and goal.status ~= "CANCELLED" then return nil, true end
    end
  end
  for _, pack in ipairs(LADDER) do
    local made
    if pack == "mall" then made = not on_bus -- (only once plates come by belt)
    elseif on_bus then
      made = false
      for _, goal in ipairs(book.list) do
        if goal.item == pack and goal.block and goal.status ~= "CANCELLED" then made = true end
      end
    else made = #cells_of(rec, pack) > 0 end
    if (pack == "mall" or prototypes.item[pack]) and not made then
      local tried = false
      for _, goal in ipairs(book.list) do
        if goal.item == pack and goal.status ~= "CANCELLED" then tried = true end
      end
      if not tried then return pack end
    end
  end
end

-- A blocked goal whose reason research or the world can change (NO_FUEL, NO_SOURCE, NEEDS_IMPORT, NOT_MADE, and NO_MATERIAL /
-- NO_INGREDIENT, which a farm goal for the plant product it ran out of can answer: planning adds one, see wild_short) is planned again: when
-- the force finishes research (M.research_changed) and every REPLAN_TICKS. Paused and cancelled goals are left alone. A goal that
-- plans now keeps its id and goes ACTIVE (`M.on_unblocked`); one still blocked just takes the new reason.
local REPLAN_TICKS = 5 * 60 * 60
local REPLAN_PER_CALL = 2
local REPLAN_CODES = {"NO_FUEL", "NO_SOURCE", "NEEDS_IMPORT", "NOT_MADE", "NO_MATERIAL", "NO_INGREDIENT"}

local function replannable(goal)
  if goal.status ~= "BLOCKED" or (goal.kind ~= "automate" and goal.kind ~= "recycle") or goal.outpost then return false end
  local reason = tostring(goal.reason or "")
  if reason:find("NEEDS_SPACE_TRAVEL", 1, true) then return false end
  for _, code in ipairs(REPLAN_CODES) do
    if reason:find(code, 1, true) then return true end
  end
  return false
end

local function replan(rec, book, old)
  old.status = "CANCELLED"
  M.touch(old, rec.id)
  local ok, new, dup = pcall(M.add, rec, old.item, old.rate, old.origin, old.add_recipe, old.add_tag)
  local function drop(goal)
    for i = #book.list, 1, -1 do
      if book.list[i] == goal then table.remove(book.list, i) end
    end
  end
  if ok and new and not dup and new ~= old and new.status ~= "CANCELLED" then
    drop(new)
    if new.status == "BLOCKED" then
      new.status = "CANCELLED"
      M.touch(new, rec.id)
      old.status, old.reason, old.ask_owner = "BLOCKED", new.reason, new.ask_owner
      M.touch(old, rec.id)
      return
    end
    new.status = "CANCELLED"
    M.touch(new, rec.id) -- (unindexed under its own id)
    new.status = "ACTIVE"
    local id, created = old.id, old.created
    for k in pairs(old) do old[k] = nil end
    for k, v in pairs(new) do old[k] = v end
    old.id, old.created = id, created
    old.trace[#old.trace + 1] = "planned again: nothing blocks it now"
    M.touch(old, rec.id)
    if M.on_unblocked then M.on_unblocked(rec, old) end
    return
  end
  if ok and new and new ~= old and dup == false then drop(new) end
  old.status = "BLOCKED"
  M.touch(old, rec.id)
end

-- control.lua's on_research_finished: every blocked goal of this force is looked at again, a few a call (M.replan_tick).
function M.research_changed(force)
  for _, book in pairs(storage.goals or {}) do book.replan_at = 0 end
end

-- Called every 30 ticks for each engineer: a pass over the ledger is due (`replan_at` reached), a few goals a call.
function M.replan_tick(rec)
  local book = (storage.goals or {})[rec.id]
  if not book or not (rec.entity and rec.entity.valid) then return end
  -- (The farms' harvest chests, whatever the engineer is busy with: farm.lua's upkeep, every ten seconds.)
  if M.farm_upkeep and game.tick >= (book.upkeep_at or 0) then
    book.upkeep_at = game.tick + 600
    M.farm_upkeep(rec, book)
  end
  if not book.replan_cursor then
    if game.tick < (book.replan_at or REPLAN_TICKS) then return end
    book.replan_cursor = 1
  end
  local done = 0
  while book.replan_cursor <= #book.list and done < REPLAN_PER_CALL do
    local goal = book.list[book.replan_cursor]
    book.replan_cursor = book.replan_cursor + 1
    if replannable(goal) and (not goal.force or goal.force == rec.entity.force.name) then
      replan(rec, book, goal)
      done = done + 1
      -- (The list may have shrunk by one: the new goal added at its end is dropped, the old one kept in place.)
    end
  end
  if book.replan_cursor > #book.list then
    book.replan_cursor = nil
    book.replan_at = game.tick + REPLAN_TICKS
  end
end

-- Forget keep-busy's blocked goals, so turning it on again tries them again.
function M.retry_blocked(rec)
  for _, goal in ipairs(ledger(rec.id).list) do
    if goal.origin == "AUTONOMOUS" and goal.status == "BLOCKED" then goal.status = "CANCELLED" M.touch(goal, rec.id) end
  end
end

---------------------------------------------------------------------------
-- For the AI

local function task_line(t)
  local what
  if t.kind == "RESEARCH" then what = "research " .. t.target
  elseif t.kind == "POWER" then what = "power: an electric network"
  elseif t.kind == "SUPPLY" then what = "supply " .. util.rate_text(t.rate) .. " " .. t.target .. " (" .. tostring(t.text) .. ")"
  elseif t.kind == "BUILD" and t.executor == "outpost" then
    what = "build the " .. t.target .. " outpost: drills, a belt and a chest" .. (t.built and t.built > 0 and (", " .. t.built .. " drills built") or "")
  elseif t.kind == "VERIFY" and t.outpost then
    what = "measure " .. t.target .. " delivered into the outpost's chest over a game minute" .. (t.measured and (", now " .. t.measured .. "/s") or "")
  elseif t.kind == "BUILD" and t.executor == "recycle" then
    what = "set up a " .. tostring(t.machine) .. " with its power and a chest, fed by hand" .. (t.status == "COMPLETE" and ", done" or "")
  elseif t.kind == "BUILD" and t.executor == "sort" then
    what = "set up a sorting cell (two " .. tostring(t.machine) .. "s, filtered inserters, chests, lightning power" ..
      (t.sci and ", an assembler" or "") .. ")" .. (t.status == "COMPLETE" and ", done" or "")
  elseif t.kind == "VERIFY" and t.recycle then
    what = "collect " .. t.target .. " into the chest by hand-fed recycling" .. (t.measured and (", " .. t.measured .. " so far") or "")
  elseif t.kind == "BUILD" and t.executor == "farm" then
    what = "place a " .. tostring(t.machine) .. " planting " .. t.item .. ", an inserter and a chest for the harvest" ..
      (t.built and t.built > 0 and ", placed" or "")
  elseif t.kind == "VERIFY" and t.farm then
    what = "check " .. t.target .. " reaches the farm's chest" .. (t.loop and " and a seed made from it returns to the tower" or "") ..
      (t.measured and (", " .. t.measured .. " so far") or "")
  elseif t.kind == "BUILD" then
    what = "build " .. (t.count or "?") .. " " .. tostring(t.machine) .. " making " .. t.item .. " (" .. util.rate_text(t.rate) ..
      (t.drills and (", fed by " .. t.drills .. " drills on the ore") or (t.executor == "fluid_line" or t.executor == "fluid_stage") and ", fed by its own pump"
        or t.executor and ", fed by the engineer" or ", can't build these yet") .. ")" .. (t.built and t.built > 0 and (", " .. t.built .. " built") or "")
  elseif t.target == "mall" then what = "check every mall item comes out" .. (t.measured and (", " .. t.measured .. " so far") or "")
  else what = "check " .. util.rate_text(t.rate) .. " of " .. t.target .. " for a minute" .. (t.measured and (", now " .. util.rate_text(t.measured)) or "") end
  return "[" .. t.status:lower() .. "] " .. what .. (t.reason and (" (" .. t.reason .. (t.detail and (": " .. t.detail) or "") .. ")") or "")
end

function M.describe(goal, full)
  local d = {id = goal.id, item = goal.item, status = goal.status, origin = goal.origin:lower(), reason = goal.reason,
    ask_owner = goal.status == "BLOCKED" and goal.ask_owner or nil}
  local nxt
  for _, t in ipairs(goal.tasks) do
    if t.status ~= "COMPLETE" and t.kind ~= "SUPPLY" then nxt = nxt or task_line(t) end
  end
  d.next = goal.status == "ACTIVE" and nxt or nil
  -- (No job right now: what it waits for, and for how long.)
  d.waiting = goal.status == "ACTIVE" and goal.waiting and ("waiting: " .. goal.waiting.text ..
    (game.tick - goal.waiting.since >= 600 and (" (for " .. math.floor((game.tick - goal.waiting.since) / 3600 * 10 + 0.5) / 10 .. " min)") or "")) or nil
  -- How its machines get their inputs: a line's drills, the main bus's belts, or the engineer carrying them.
  local b = goal.block
  local L = goal.line
  local fitted = b and b.belt and b.belt.fitted
  d.fed = L and L.mode == "belt" and ("by its own drills on a belt (" .. L.drills .. " " .. L.drill .. "s, " .. L.furnaces .. " " .. L.furnace ..
      "s, " .. L.belt .. (L.fuel_by and ("; fuel from " .. L.fuel_by) or "") .. ")" ..
      -- (A row fitted to an irregular patch: its partly covered drills, at its edge, run dry first.)
      (fitted and "; fitted to the patch's shape, so its output drops as its edge drills run dry (each was placed with ore for at least 2 game hours)" or "")) or
    L and "by its own drills" or
    (goal.fluid and ("by its own pump (" .. (goal.fluid.pump_entity:find("^[aeiou]") and "an " or "a ") .. goal.fluid.pump_entity .. " on " .. goal.fluid.fluid .. ", piped to the " .. goal.fluid.machine .. ((goal.fluid.count or 1) > 1 and (", " .. goal.fluid.count .. " of them in a row on one header") or "") .. M.nets_text(goal.fluid) .. ")")) or
    (b and b.bus and "by the main bus") or ((b or goal.no_line) and "by hand (the engineer carries the inputs)") or nil
  d.why_by_hand = not goal.line and goal.no_line or nil
  -- Its raw input from a farm goal's chest: the farm is automated, the carrying to the machines is the engineer's (by hand).
  for item, id in pairs(goal.farm_fed or {}) do
    local product = M.farm_item(item)
    local via = product and product ~= item and (" (it grows " .. product .. ", which spoils into " .. item .. " in the harvest chest)") or ""
    local note = item .. " is farmed by goal " .. id .. via .. " (the farm is automated; the engineer carries its harvest to the machines, one batch at a time, by hand)"
    d.fed = (d.fed or "by hand") .. "; " .. note
  end
  -- (A fluid line's diagnosis: a part missing, disconnected, starved, out of fuel, frozen, output full.)
  d.problem = goal.fluid and goal.fluid_problem or goal.belt_problem or nil
  -- A fluid line: the fluid's rate in units a second, as the goal asks for it and as its machine at full speed could
  -- take it (what the line could carry is the pump's; the measured output stays in the VERIFY task, items a minute).
  if goal.fluid then
    local r = prototypes.recipe[goal.fluid.recipe]
    local proto = prototypes.entity[goal.fluid.machine]
    local per_craft = r and plan.makes(r, goal.item) or 1
    local amount
    for _, i in ipairs(r and r.ingredients or {}) do
      if i.type == "fluid" and i.name == goal.fluid.fluid then amount = i.amount end
    end
    if amount and per_craft > 0 and r then
      local function units(items_per_s) return math.floor(items_per_s / per_craft * amount * 100 + 0.5) / 100 end
      local okc, speed = pcall(function() return proto.get_crafting_speed() end)
      local max_crafts = (okc and speed or 1) / r.energy
      d.fluid = {name = goal.fluid.fluid, requested_per_second = units(goal.rate / 60),
        machine_max_per_second = math.floor(max_crafts * amount * 100 + 0.5) / 100, unit = "units/s",
        machines = goal.fluid.count and goal.fluid.count > 1 and goal.fluid.count or nil}
    end
  end
  -- (Built for less than asked: lightning on Fulgora, room for the machines elsewhere.)
  d.rate_capped = goal.capped
  -- A goal asked for per second says the value it was asked, exactly (the minute rate is that times 60).
  if goal.asked_per_second then d.per_second = goal.asked_per_second end
  -- An outpost: its rate is items a second (the panel shows it so), how it's fed said by outpost.lua.
  if goal.outpost then
    d.per_second = math.floor(goal.rate / 60 * 100 + 0.5) / 100
    d.fed = M.describe_outpost and M.describe_outpost(goal) or nil
    d.measured_per_second = goal.outpost.measured and math.floor(goal.outpost.measured * 100 + 0.5) / 100 or nil
    d.operating = goal.outpost.operating
  end
  -- The target in items a second, and for a plain goal what was measured over a minute against it (a finished goal says both,
  -- with how it is fed: `verified`). Outposts have their own measure (above); farms and the mall measure something else.
  d.target_per_second = d.per_second or per_s(goal.rate)
  local last = goal.tasks[#goal.tasks]
  if goal.recycle then
    -- Collected by hand, counted: never a measured rate.
    local R = goal.recycle
    local sorted = (R.sci and ("copper plates that an assembler makes " .. goal.item .. " from") or (goal.item .. " chests"))
    d.fed = R.sort and (R.drilled
        and ("by a sorting cell: a scrap drill drops into the input chest, recyclers and filtered inserters sort it into gears and " .. sorted ..
          "; nothing is carried by hand (the engineer only empties the overflow chests), all of it on lightning power")
        or ("by a sorting cell: the engineer brings scrap by hand into its chest, recyclers and filtered inserters sort it into gears and " .. sorted ..
          "; the scrap is not an automated feed" .. (R.drill_wait and (" (" .. R.drill_wait .. ")") or
            (R.expect_drill and "" or " (no scrap drill: electric-mining-drill isn't available here yet, or no scrap patch is near; a cell built after it is, on a patch's edge, gets one)"))))
      or ("by hand-fed recycling (the engineer feeds " .. R.from .. " into its " .. R.machine .. " and carries the " .. goal.item ..
      " to a " .. R.chest .. "); not an automated line")
    d.gears = R.sort and (R.gears or 0) or nil
    d.collected, d.target_count = R.collected, R.count
    d.why_by_hand = nil
  end
  if last and last.kind == "VERIFY" and last.measured and not (goal.outpost or goal.farm or goal.products or goal.recycle) then
    d.measured_per_second = per_s(last.measured)
    if goal.status == "COMPLETE" then d.verified = verified_text(goal, last.measured, d.fed) end
  end
  -- A farm: planted by its tower; its seeds either come back from the plant or run out.
  local F = goal.farm
  if F then
    local at = F.site and F.site.tower
    d.fed = "planted by a tower (" .. F.tower .. (at and (" at " .. serpent.line(util.pos(at))) or ", not placed yet") .. "); seeds: " ..
      (F.self_seeding and "self-seeding" or (F.seed_goal and ("made by goal " .. F.seed_goal .. ", carried to the tower by hand") or ("finite (" .. (F.seeds_left or 0) .. " " .. F.seed .. " left, about as many harvests)")))
    d.harvested = F.harvested > 0 and F.harvested or nil
    -- (Byproducts thrown out of the full harvest chest, farm.lua drain_byproducts: said with what each is good for, never silently.)
    if F.discarded and next(F.discarded) then
      local parts = {}
      local names = {}
      for name in pairs(F.discarded) do names[#names + 1] = name end
      table.sort(names)
      for _, name in ipairs(names) do
        local uses = {}
        local it = prototypes.item[name]
        if it and it.fuel_value and it.fuel_value > 0 then uses[#uses + 1] = "burns as fuel" end
        if it and it.spoil_result then uses[#uses + 1] = "spoils into " .. it.spoil_result.name end
        local rs = {}
        for rname in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = name}}}}) do rs[#rs + 1] = rname end
        table.sort(rs)
        if #rs > 0 then uses[#uses + 1] = "an ingredient of " .. table.concat(rs, ", ", 1, math.min(#rs, 3)) end
        parts[#parts + 1] = F.discarded[name] .. " " .. name .. (#uses > 0 and (" (" .. table.concat(uses, "; ") .. ")") or " (no use found)")
      end
      d.byproducts_discarded = "thrown away so the full harvest chest keeps room for " .. goal.item .. " and " .. F.seed .. " (one stack of each byproduct is kept; it is only cut once the chest is nearly full, so take what you want from it before): " ..
        table.concat(parts, "; ") .. "."
    end
    -- (What the engineer carried from its chest to machines of other goals, by hand.)
    d.carried = F.carried and F.carried > 0 and F.carried or nil
    d.growing = F.growing and F.growing > 0 and F.growing or nil
    d.seeds = F.out_of_seeds
    -- A seed loop, stage by stage: only a returned seed closes it.
    local L = F.loop
    if L then
      d.fed = d.fed:gsub("; seeds: .*$", "; seeds: made from its own " .. L.input .. (L.returned > 0 and "" or " (not proven yet)"))
      d.seed_loop = {planned = true, built = L.built == true, harvested = F.harvested, seed_crafted = L.crafted,
        seed_returned = L.returned, wood_exported = math.max(F.chest_max or 0, 0),
        fuel = L.source and ("drill:" .. L.source.x .. "," .. L.source.y) or "hand"}
    elseif F.no_loop then
      d.seed_loop = {planned = false, why = F.no_loop}
    end
  end
  -- (Plants: harvested, never planted; step E.)
  if goal.harvests then
    local text = "it harvests existing " .. table.concat(goal.harvests, ", ") .. " near home and waits for growing ones; nothing plants or replants them"
    if not d.fed then d.fed = "by hand (" .. text .. ")"
    elseif d.fed:find("%)$") then d.fed = d.fed:sub(1, -2) .. ", " .. text .. ")"
    else d.fed = d.fed .. " (" .. text .. ")" end
    d.why_by_hand = d.why_by_hand and (d.why_by_hand .. "; " .. text) or text
  end
  if full then
    d.tasks = {}
    for _, t in ipairs(goal.tasks) do d.tasks[#d.tasks + 1] = task_line(t) end
    d.plan = goal.trace
    d.other_recipes = goal.alternatives
  end
  return d
end

-- Compact lines for observe.
function M.summary(owner)
  local out = {}
  for _, goal in ipairs(ledger(owner).list) do
    if goal.status ~= "CANCELLED" then
      local d = M.describe(goal)
      -- Observe is resent with every request: a long reason is cut short (goal status has all of it).
      local reason = goal.reason and goal.status ~= "COMPLETE" and goal.reason or nil
      if reason and #reason > 150 then reason = reason:sub(1, 150) .. "..." end
      local problem = d.problem and #d.problem > 150 and (d.problem:sub(1, 150) .. "...") or d.problem
      out[#out + 1] = goal.id .. " " .. goal.item .. " " .. (d.per_second or per_s(goal.rate)) .. "/s: " .. goal.status:lower() ..
        (d.next and (", next " .. d.next) or "") .. (d.waiting and (", " .. d.waiting) or "") .. (reason and (" (" .. reason .. ")") or "") ..
        (d.verified and (" (" .. d.verified .. ")") or "") ..
        (problem and (" [" .. problem .. "]") or "")
    end
  end
  return #out > 0 and out or nil
end

return M
