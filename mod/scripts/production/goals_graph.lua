-- Recipe graph of a goal: how an item is made or supplied (resolve, suppliers, co-product balancing).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local search = require("scripts.production.goals_search")
local sorted = require("scripts.core.sorted")
local copies = require("scripts.core.copy")
local plan = require("scripts.knowledge.plan")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")

local P = {}

function P.init(M, shared)
  local DEFAULT_RATE = 15 -- per minute
  local append_unique, unlock_research, unlock_item = search.append_unique, search.unlock_research, search.unlock_item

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
    local names = sorted.keys(M.SUPPLIED)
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
      local amount = core_proto.average(p)
      outs[#outs + 1] = {name = p.name, kind = p.type == "fluid" and "fluid" or "item", amount = amount}
      if p.type == "fluid" then fluid_out = true
      else out_items = out_items + amount end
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
    local o = ctx.root(ctx, item, kind)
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

  -- Co-products of fluid recipes: a recipe that makes fluids beside the one asked for (advanced oil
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
      local list = sorted.keys(m2)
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
        local o = ctx.root(ctx, f, "fluid")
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
    local all = sorted.keys(fluids_in_plan())
    for _, f in ipairs(all) do ctx.flows[#ctx.flows + 1] = {fluid = f, made = made[f] or 0, used = used[f] or 0} end
  end

  -- Plans `rate` per minute of `item`: {recipes (upstream first, with machine counts), raw, research
  -- (prerequisites first), blockers, trace}. `opts.recipe` picks the target's recipe; `opts.supplied` are
  -- items taken as given; `opts.parts` are items to build with (their research is planned too).
  function M.resolve(g, item, rate, opts)
    opts = opts or {}
    -- The choices (memo, cyclic) depend only on the graph, what is supplied and the forced recipe: the resolves of one `add` (farms, items
    -- supplied by other goals, the parts) share them while those match, kept on the graph (which lives for one add).
    local supplied = opts.supplied or {}
    local sig = item .. "|" .. (opts.recipe or "") .. "|" .. table.concat(sorted.keys(supplied), ",")
    g.choices = g.choices or {}
    local shared_choices = g.choices[sig]
    if not shared_choices then shared_choices = {memo = {}, cyclic = {}}; g.choices[sig] = shared_choices end
    local ctx = {g = g, memo = shared_choices.memo, cyclic = shared_choices.cyclic, made = {}, made_order = {}, raw = {}, raw_order = {},
      supplied = supplied, only = opts.recipe and {[item] = opts.recipe} or nil,
      root = search.root}
    -- (A name that's only a fluid is planned as one.)
    local kind = g.kind and g.kind(item) or "item"
    local top = ctx.root(ctx, item, kind)
    shared_choices.calls = ctx.calls
    local research, seen = {}, {}
    local blockers = {}
    for _, b in ipairs(top.blockers) do blockers[#blockers + 1] = b end
    append_unique(research, seen, top.research)
    local trace = {}
    if top.recipe then
      -- (The choice is made: expanding it asks again from an empty stack, which is stored at once, so it gets a cap of its own.)
      ctx.calls = 0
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
      local o = ctx.memo[e.kind == "fluid" and ("fluid:" .. e.item) or e.item] or ctx.root(ctx, e.item, e.kind)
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
      local fuel_plan = b.code == "NO_FUEL" and b.plan
      if fuel_plan and (fuel_plan.by_action or has_lab) then
        table.remove(blockers, i)
        append_unique(lead, lead_seen, fuel_plan.by_action and fuel_plan.plan or fuel_plan.research)
        fuel_made = fuel_made or {}
        fuel_made[#fuel_made + 1] = {machine = b.what, fuel = fuel_plan.fuel, recipe = fuel_plan.recipe}
        trace[#trace + 1] = b.what .. " burns " .. fuel_plan.fuel .. ": made by " .. fuel_plan.recipe .. " (research " .. table.concat(fuel_plan.research, ", ") .. ")"
        for _, t in ipairs(fuel_plan.plan or fuel_plan.research) do trace[#trace + 1] = "research " .. t end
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

  -- Test only: `count` of the items some recipe makes on `surface` (from the `from`-th by `stride`), each planned as `add` asks for a
  -- goal without pins, with fresh pins, and again on a new graph from those pins (what a peer that loads mid-plan does): the plans and
  -- what each search remembered must be the same. {total, compared, differs}.
  function M.pins_compare(surface, from, stride, count)
    local force = game.forces.player
    local home = force.get_spawn_position(surface)
    local made, all = plan.context(force).index, {}
    for _, name in ipairs(sorted.keys(prototypes.item)) do
      if made[name] then all[#all + 1] = name end
    end
    local function planned(item, pins)
      sources.pinned = pins
      local g = M.game_graph(force, surface, home, nil, pins)
      local ok, out = pcall(function()
        return {plan = M.resolve(g, item, 60, {supplied = M.supplied_here(g, item), parts = M.CELL_PARTS}), choices = g.choices}
      end)
      sources.pinned = nil
      if not ok then error(out, 0) end
      return out
    end
    local function differ(a, b, path, seen)
      if a == b then return nil end
      if type(a) ~= "table" or type(b) ~= "table" then return path .. ": " .. tostring(a) .. " / " .. tostring(b) end
      if seen[a] == b then return nil end
      seen[a] = b
      for k, v in pairs(a) do
        local d = differ(v, b[k], path .. "." .. tostring(k), seen)
        if d then return d end
      end
      for k in pairs(b) do if a[k] == nil then return path .. "." .. tostring(k) .. ": only in the second" end end
    end
    local out = {total = #all, compared = 0, differs = {}}
    for k = 0, count - 1 do
      local item = all[from + k * stride]
      if item then
        out.compared = out.compared + 1
        local plain, pins = planned(item), M.new_pins()
        local first = planned(item, pins)
        out.differs[#out.differs + 1] = differ(plain, first, item .. " (fresh pins)", {})
          or differ(first, planned(item, pins), item .. " (from the pins)", {})
      end
    end
    -- (What this asked of the map is forgotten: hundreds of answers that would come due together and be served stale, one refreshed a tick.)
    storage.sources_seen, storage.sources_counts, storage.fuel_for = nil, nil, {}
    return out
  end

  shared.DEFAULT_RATE = DEFAULT_RATE
  shared.EVAL_TICKS = EVAL_TICKS
  shared.FARM_HORIZON = FARM_HORIZON
  shared.FARM_RETRY = FARM_RETRY
  shared.FARM_RETRY_FAILED = FARM_RETRY_FAILED
  shared.IMPORT_MINUTES = IMPORT_MINUTES
  shared.LADDER = LADDER
  shared.MALL_RATE = MALL_RATE
  shared.VERIFY_SHARE = VERIFY_SHARE
  shared.VERIFY_TICKS = VERIFY_TICKS
  shared.append_unique = append_unique
  shared.harvest_text = harvest_text
  shared.round = round
  shared.unlock_research = unlock_research
end

return P
