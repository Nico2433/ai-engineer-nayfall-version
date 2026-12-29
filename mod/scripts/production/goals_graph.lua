-- Recipe graph of a goal: how an item is made or supplied (resolve, suppliers, co-product balancing).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local search = require("scripts.production.goals_search")
local sorted = require("scripts.core.sorted")
local copies = require("scripts.core.copy")
local labs = require("scripts.core.labs")
local plan = require("scripts.knowledge.plan")
local ways = require("scripts.knowledge.ways")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local rank = require("scripts.production.goals_rank")
local balance = require("scripts.production.goals_balance")
local ledger = require("scripts.knowledge.goals_ledger")

local P = {}

function P.init(M, shared)
  local DEFAULT_RATE = 15 -- per minute
  local append_unique, unlock_research, unlock_item = search.append_unique, search.unlock_research, search.unlock_item

  local EVAL_TICKS = 120

  -- What a minute gives has to reach this share of the goal's rate (a goal is done by a rate it keeps longer: goals_measure's KEEP_TICKS).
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

  local FARM_RETRY_FAILED = util.RETRY_TICKS -- a farm that couldn't be added is tried again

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
  -- (The mall comes after green science, else after the second pack; space science isn't made on the ground.)
  local rungs
  local function ladder()
    if rungs then return rungs end
    rungs = {}
    local packs, green = labs.ladder(), false
    for _, pack in ipairs(packs) do green = green or pack == "logistic-science-pack" end
    for i, pack in ipairs(packs) do
      if pack ~= "space-science-pack" then rungs[#rungs + 1] = pack end
      if pack == "logistic-science-pack" or not green and i == 2 then rungs[#rungs + 1] = "mall" end
    end
    return rungs
  end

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

  local function bonus_of(ctx, name) return ctx.g.bonus and ctx.g.bonus(name) or 0 end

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
      local amount = core_proto.average(p, bonus_of(ctx, name))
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

  local function add_raw(ctx, key, item, kind, rate, o)
    local raw = ctx.raw[key]
    if not raw then
      raw = {item = item, rate = 0, source = o.source, supplied = o.supplied, outside = o.outside, fluid = kind == "fluid" or nil}
      ctx.raw[key] = raw
      ctx.raw_order[#ctx.raw_order + 1] = key
    end
    raw.rate = raw.rate + rate
  end

  local function crafts_for(ctx, r, item, rate, name) return rate / math.max(rates.yield(r, item, bonus_of(ctx, name)), 0.001) end

  local function add_made(ctx, o, item, kind, rate, crafts)
    local entry = made_entry(ctx, o.recipe, item, kind)
    entry.alternatives = entry.alternatives or o.alternatives
    entry.rate, entry.crafts = entry.rate + rate, entry.crafts + crafts
  end

  local function key_of(item, kind) return kind == "fluid" and ("fluid:" .. item) or item end

  -- `expand` for choices that loop: along every way down, an item met below itself taken as raw there.
  local function expand_ways(ctx, item, rate, stack, kind)
    local o, key = ctx.root(ctx, item, kind), key_of(item, kind)
    if not o.recipe or stack[key] then return add_raw(ctx, key, item, kind, rate, o) end
    local r = ctx.g.recipe(o.recipe)
    local crafts = crafts_for(ctx, r, item, rate, o.recipe)
    stack[key] = true
    for _, i in ipairs(r.ingredients) do expand_ways(ctx, i.name, crafts * i.amount, stack, i.type) end
    stack[key] = nil
    add_made(ctx, o, item, kind, rate, crafts)
  end

  -- Adds what it takes to make `rate` per minute of `item` (`kind` "fluid" for a fluid) along the chosen
  -- recipes: ctx.made (recipes, upstream first) and ctx.raw (supplies, keyed like choose's memo). `stack`: what counts as raw.
  -- (Each item once, then the rates from the products down: a pack's item is reached in hundreds of ways.)
  local function expand(ctx, item, rate, stack, kind)
    local nodes, made, raws, loops = {}, {}, {}, false
    local function visit(name, type)
      local key = key_of(name, type)
      local n = nodes[key]
      if n then
        loops = loops or n.open
        return
      end
      local o = ctx.root(ctx, name, type)
      n = {key = key, item = name, kind = type, o = o, rate = 0}
      nodes[key] = n
      if not o.recipe or stack[key] then raws[#raws + 1] = n return end
      n.r, n.open = ctx.g.recipe(o.recipe), true
      for _, i in ipairs(n.r.ingredients) do
        visit(i.name, i.type)
        if loops then return end
      end
      n.open = false
      made[#made + 1] = n
    end
    visit(item, kind)
    if loops then return expand_ways(ctx, item, rate, stack, kind) end
    nodes[key_of(item, kind)].rate = rate
    for k = #made, 1, -1 do
      local n = made[k]
      n.crafts = crafts_for(ctx, n.r, n.item, n.rate, n.o.recipe)
      for _, i in ipairs(n.r.ingredients) do
        local from = nodes[key_of(i.name, i.type)]
        from.rate = from.rate + n.crafts * i.amount
      end
    end
    for _, n in ipairs(raws) do add_raw(ctx, n.key, n.item, n.kind, n.rate, n.o) end
    for _, n in ipairs(made) do add_made(ctx, n.o, n.item, n.kind, n.rate, n.crafts) end
  end

  -- The goals whose output chests give an item, on `surface` (a name), of `owner` (nil: every owner's), by item: {owner, goal (id), chests = {positions}}, in
  -- owner and goal order. The chests (M.output_spots) of goals that exist and aren't cancelled or blocked (a paused one's chest still holds its stock).
  function M.suppliers(surface, owner)
    local out = {}
    for goal, o in ledger.each(surface) do
      if (owner == nil or o == owner) and goal.status ~= "BLOCKED" then
        local chests = goal.farm and {} or M.output_spots(goal) -- (a farm's harvest isn't supplied from its chest)
        local item = goal.outpost and goal.outpost.chest and goal.outpost.product or goal.item
        if #chests > 0 and item and goal.item ~= "mall" then
          local list = out[item] or {}
          list[#list + 1] = {engineer = o, goal = goal.id, chests = chests}
          out[item] = list
        end
      end
    end
    return out
  end

  local function round(x) return math.floor(x * 10 + 0.5) / 10 end

  local balance_coproducts = balance.init({append_unique = append_unique, unlock_research = unlock_research,
    made_entry = made_entry, expand = expand})


  -- How an import's ask ends: with the owner of what comes from elsewhere at hand (`g.outside`) the goal goes on by itself.
  local function far(g, item, per_minute) return g.far_note and g.far_note(item, per_minute) or "" end

  local function after(g, item)
    local there = g.outside and prototypes.item[item] and g.outside(item)
    if not there then return ", then ask me again" end
    return there.locked and (": " .. there.locked.text) or ", and this goes on once it's here"
  end

  -- The owner is asked to bring something only when everything still in the way of `goal` can be brought, and then for all of
  -- it in one sentence; else the reasons are said with no asking and no promise. (NEEDS_IMPORT, and a trip whose `bring` spares it.)
  -- What lies in a chest far off (`far`) is named whatever else is in the way.
  function M.one_ask(goal, blockers)
    -- (A NEEDS_IMPORT of no amount is a pile's refusal, said as it is. A recycler's way to what is asked for isn't in the way.)
    local asks, travel, others, asked, recycled = {}, nil, false, {}, {}
    for _, b in ipairs(blockers) do
      if b.code == "NEEDS_IMPORT" then
        if b.count then asks[#asks + 1], asked[b.what] = b, true end
      elseif b.bring then travel = b
      elseif b.code == "NEEDS_RECYCLER" then recycled[#recycled + 1] = b.what or false
      else others = true end
    end
    for _, what in ipairs(recycled) do others = others or not asked[what] end
    if #asks == 0 then return end
    local surface = game.surfaces[goal.surface]
    local planet = surface and imports.planet_name(surface) or goal.surface
    local function found(planets) return #(planets or {}) > 0 and (" (found on " .. table.concat(planets, ", ") .. ")") or "" end
    local function why(text) return text:match("^(.-), or: needs ") or text end
    if others then
      goal.ask_owner = nil
      for _, b in ipairs(asks) do b.text = "needs " .. b.what .. ", which can't be made on " .. planet .. found(b.planets) .. (b.far or "") end
      if travel then travel.text = why(travel.text) .. (travel.far or "") end
      return
    end
    local all = {}
    for _, b in ipairs(asks) do all[#all + 1] = b end
    if travel then
      travel.text = why(travel.text)
      all[#all + 1] = {what = travel.bring.item, count = travel.bring.count, planets = travel.bring.planets, far = travel.far}
    end
    if #all < 2 then return end
    local names, amounts = {}, {}
    for i, b in ipairs(all) do
      names[i], amounts[i] = b.what, (b.count or "some") .. " " .. b.what .. found(b.planets)
    end
    local function list(t) return table.concat(t, ", ", 1, #t - 1) .. " and " .. t[#t] end
    asks[1].text = "needs " .. list(names) .. ", which can't be made on " .. planet .. ": ask your owner to bring " .. list(amounts) ..
      (asks[1].tail or ", then ask me again")
    -- (The first one's note ends its `tail`.)
    for i = 2, #all do asks[1].text = asks[1].text .. (all[i].far or "") end
    for i = 2, #asks do asks[i].silent = true end
  end

  -- Plans `rate` per minute of `item`: {recipes (upstream first, with machine counts), raw, research
  -- (prerequisites first), blockers, trace}. `opts.recipe` picks the target's recipe, or a part's (one that doesn't make
  -- `item`: taken for what it makes); `opts.supplied` are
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
      supplied = supplied, root = search.root,
      allowance = shared_choices}
    local forced = opts.recipe and g.recipe(opts.recipe)
    if forced then
      ctx.only = {}
      for _, x in ipairs(forced.products) do ctx.only[x.name] = opts.recipe end
      if ctx.only[item] then ctx.only = {[item] = opts.recipe} end
    end
    -- (A name that's only a fluid is planned as one.)
    local kind = g.kind and g.kind(item) or "item"
    -- (The goal's own item, if it is another planet's ground or nature that gives it: said as find says it, not walked into
    -- recipes that end up asking for something else. One that is put together from parts asks for the parts: brought, it
    -- is built here.)
    local away = not opts.recipe and kind == "item" and not supplied[item] and g.import and not (g.manufactured or ways.manufactured)(item) and g.import(item)
    local top = away and {research = {}, size = 0, blockers = {{code = "NO_SOURCE", what = item, text = item .. " can't be made on " ..
      g.planet .. "; ask your owner to bring it (found on " .. table.concat(away, ", ") .. ")"}}} or ctx.root(ctx, item, kind)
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
    end
    -- (Preferred to picking it up only when it can be run here to its end: more stages than are linked can't, either.)
    local many = top.instead and M.too_many_stages(ctx.made_order, ctx.made)
    local stuck = top.instead and (blockers[1] and blockers[1].text or (many and words.say(many)))
    if stuck then
      local tried = {recipe = top.recipe, text = stuck}
      top = copies.shallow(top.instead)
      top.tried = tried
      research, seen, blockers, trace = {}, {}, {}, {}
      ctx.made, ctx.made_order, ctx.raw, ctx.raw_order, ctx.flows, ctx.short = {}, {}, {}, {}, nil, nil
    end
    if top.recipe then
      -- (Planned above.)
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
      -- (Something here makes it: that is said, not "by hand".)
      local out = g.recycled and g.recycled(item)
      local tried = top.tried
      local text = out and (item .. " comes out of recycling " .. out.from .. " here (recipe " .. out.name ..
          ", in a recycler), which a goal doesn't set up for it yet" .. (hint and ("; to automate it: " .. hint) or ""))
        or (item .. " is " .. how .. ", so it can't be a goal yet; to automate it: " .. (hint or "nothing here makes it by machine yet") ..
          (tried and (" (recipe " .. tried.recipe .. ": " .. tried.text .. ")") or ""))
      blockers[#blockers + 1] = {code = "NOT_MADE", what = item, text = text .. ". For some now, call give (or insert) with it and its count"}
    elseif not top.blockers[1] and g.rctx and reach.plant_hint(g.rctx, item) then
      -- (Plant-sourced here, with no drillable deposit near home: farmed or harvested.)
      blockers[#blockers + 1] = {code = "NOT_MADE", what = item, text = sources.plant_text(item, reach.plant_hint(g.rctx, item))}
    elseif not top.blockers[1] then
      -- (Ore with a patch here that an outpost takes: mine_patch makes that very goal.)
      local ore, why_not
      if not top.supplied and kind ~= "fluid" and top.source and top.source.kind == "mine" and g.patch_way then ore, why_not = g.patch_way(item) end
      blockers[#blockers + 1] = ore and {code = "NOT_MADE", what = item, way = "mine_patch", text = item ..
          " is mined, not made: `goal` doesn't do that, mine_patch does. Call mine_patch with resource " .. ore ..
          " (and per_second, per_minute or drills) for a mine that runs by itself. For some now, call give (or insert) with it and its count"}
        or {code = "NOT_MADE", what = item, text = item .. (top.supplied
        and " comes from drills and furnaces (autopilot's build order grows those), not assemblers" or
        (top.source and top.source.kind == "pump" and " is pumped, not made" or " is mined, not made")) ..
        -- (A fluid can't be given or carried: no give/insert hint.)
        (kind == "fluid" and ", so it can't be a goal" or
          ", so it can't be a goal" .. (why_not and (" (and no mine_patch: " .. words.say(why_not) .. ")") or "") ..
          ". For some now, call give (or insert) with it and its count: that builds drills for it if it needs them")}
    end
    local recipes = {}
    for _, name in ipairs(ctx.made_order) do
      local e = ctx.made[name]
      local machine = g.machine(e.category, name)
      if machine then
        e.machine = machine.name
        e.machine_type = machine.type
        e.exact = e.crafts * e.energy / (60 * machine.speed)
        e.count = rates.count(e.exact)
        if not machine.unlocked and machine.item then append_unique(research, seen, unlock_item(ctx, machine.item).research) end
      end
      recipes[#recipes + 1] = e
      local others = rank.offer(e.alternatives, name, g.enabled)
      trace[#trace + 1] = e.item .. ": recipe " .. name .. (others and (" (or " .. table.concat(others, ", ") .. ")") or "") ..
        ", " .. util.rate_text(e.rate) .. (e.count and (" in " .. e.count .. " " .. e.machine) or "")
    end
    -- (The fluids that are made and used inside the plan: what a craft of each recipe makes beside the item asked for goes to the recipes that take it.)
    for _, fl in ipairs(ctx.flows or {}) do
      if fl.made > 0 and fl.used > 0 then
        trace[#trace + 1] = fl.fluid .. ": " .. util.per_s(fl.made) .. " units/s made, " .. util.per_s(fl.used) .. " used"
      end
    end
    if ctx.short then trace[#trace + 1] = ctx.short.text end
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
    local ask_owner = away and {item = item, count = opts.amount or rates.count(rate * IMPORT_MINUTES), planets = away} or nil
    for i, b in ipairs(blockers) do
      if b.code == "NEEDS_IMPORT" and b.fuel then
        -- Fuel for IMPORT_MINUTES of the burners it fuels.
        local machines = 0
        for _, e in ipairs(recipes) do
          if e.machine == b.fuel then machines = machines + (e.count or 1) end
        end
        local count = b.per_machine * math.max(1, machines)
        local hint = g.import_hint and g.import_hint(b.fuel)
        b = {code = b.code, what = b.what, item = b.item, planets = b.planets, count = count, fuel = b.fuel,
          far = far(g, b.what, count / IMPORT_MINUTES),
          tail = after(g, b.item) .. far(g, b.what, count / IMPORT_MINUTES) .. (b.hint and ("; or " .. b.hint) or ""),
          text = b.why .. ": " .. imports.ask_text(b.what, g.planet or "this planet", count, b.planets) .. after(g, b.item) .. far(g, b.what, count / IMPORT_MINUTES) ..
            (hint and ("; or " .. hint) or "")}
        blockers[i] = b
        ask_owner = ask_owner or {item = b.what, count = count, planets = b.planets}
      elseif b.code == "NEEDS_IMPORT" then
        local need = ctx.raw[b.what] and ctx.raw[b.what].rate or rate
        local count = opts.amount or rates.count(need * IMPORT_MINUTES)
        b = {code = b.code, what = b.what, item = b.item, planets = b.planets, count = count, far = far(g, b.what, need),
          tail = after(g, b.item) .. far(g, b.what, need),
          text = imports.ask_text(b.what, g.planet or "this planet", count, b.planets) .. after(g, b.item) .. far(g, b.what, need)}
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
      research = research, blockers = blockers, trace = trace, ask_owner = ask_owner, flows = ctx.flows, short = ctx.short}, top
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
    sources.forget_all()
    storage.fuel_for = {}
    return out
  end

  shared.DEFAULT_RATE = DEFAULT_RATE
  shared.EVAL_TICKS = EVAL_TICKS
  shared.FARM_HORIZON = FARM_HORIZON
  shared.FARM_RETRY = FARM_RETRY
  shared.FARM_RETRY_FAILED = FARM_RETRY_FAILED
  shared.IMPORT_MINUTES = IMPORT_MINUTES
  shared.ladder = ladder
  shared.MALL_RATE = MALL_RATE
  shared.VERIFY_SHARE = VERIFY_SHARE
  shared.VERIFY_TICKS = VERIFY_TICKS
  shared.append_unique = append_unique
  shared.harvest_text = harvest_text
  shared.round = round
  shared.unlock_research = unlock_research
end

return P
