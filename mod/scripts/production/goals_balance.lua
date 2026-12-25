-- Co-products of fluid recipes in a plan: what a recipe makes beside the fluid asked for gets a consumer, the
-- recipes' crafts solved so every fluid balances, or the goal is refused. Part of goals_graph (M.resolve calls it):
-- init(shared) returns balance_coproducts.
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")

local P = {}

function P.init(shared)
  local append_unique, unlock_research = shared.append_unique, shared.unlock_research
  local made_entry, expand = shared.made_entry, shared.expand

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

  local RING_ROWS = 64 -- past it a set of steps is left as it is: the rows can multiply at every thing cancelled

  local function drop_raw(ctx, key)
    ctx.raw[key] = nil
    for i, k in ipairs(ctx.raw_order) do if k == key then table.remove(ctx.raw_order, i) return end end
  end

  -- The sets of two or more steps that each reach all the others through what they give (Tarjan): a ring is only inside one.
  local function strong_sets(ctx)
    local takers = {}
    for _, name in ipairs(ctx.made_order) do
      for _, i in ipairs(ctx.made[name].ins) do sorted.push(takers, i.kind .. " " .. i.name, name) end
    end
    local seen, low, open, stack, count, sets = {}, {}, {}, {}, 0, {}
    local function visit(v)
      count = count + 1
      seen[v], low[v], open[v] = count, count, true
      stack[#stack + 1] = v
      for _, o in ipairs(ctx.made[v].outs) do
        for _, w in ipairs(takers[o.kind .. " " .. o.name] or {}) do
          if not seen[w] then
            visit(w)
            low[v] = math.min(low[v], low[w])
          elseif open[w] then
            low[v] = math.min(low[v], seen[w])
          end
        end
      end
      if low[v] ~= seen[v] then return end
      local set = {}
      repeat
        local w = table.remove(stack)
        open[w] = nil
        set[#set + 1] = w
      until w == v
      if set[2] then sets[#sets + 1] = set end
    end
    for _, name in ipairs(ctx.made_order) do if not seen[name] then visit(name) end end
    return sets
  end

  -- Running steps of `set` that together take again all they make, as {[recipe] = crafts of it once round}; nil for none. (Farkas:
  -- one thing at a time is cancelled out between each step that makes it and each that takes it. A summed row is scaled back to one
  -- craft of its most run step, or small amounts multiply under the 1e-9 that counts as nothing and a ring that gives passes for one.)
  local function ring_in(ctx, set)
    local rows, things = {}, {}
    for _, name in ipairs(set) do
      local e = ctx.made[name]
      if e.crafts > 1e-6 then
        local row = {net = {}, times = {[name] = 1}}
        for sign, list in pairs({[1] = e.outs, [-1] = e.ins}) do
          for _, x in ipairs(list) do
            local k = x.kind .. " " .. x.name
            row.net[k], things[k] = (row.net[k] or 0) + sign * x.amount, true
          end
        end
        rows[#rows + 1] = row
      end
    end
    for _, k in ipairs(sorted.keys(things)) do
      local left, up, down = {}, {}, {}
      for _, row in ipairs(rows) do
        local v = row.net[k] or 0
        local into = v > 1e-9 and up or v < -1e-9 and down or left
        into[#into + 1] = row
      end
      for _, a in ipairs(up) do
        for _, b in ipairs(down) do
          if #left >= RING_ROWS then return nil end
          local sum = {net = {}, times = {}}
          for _, part in ipairs({{a, -b.net[k]}, {b, a.net[k]}}) do
            for key, v in pairs(part[1].net) do sum.net[key] = (sum.net[key] or 0) + v * part[2] end
            for name, v in pairs(part[1].times) do sum.times[name] = (sum.times[name] or 0) + v * part[2] end
          end
          local most = 0
          for _, v in pairs(sum.times) do most = math.max(most, v) end
          for key, v in pairs(sum.net) do sum.net[key] = v / most end
          for name, v in pairs(sum.times) do sum.times[name] = v / most end
          left[#left + 1] = sum
        end
      end
      rows = left
    end
    return rows[1] and rows[1].times
  end

  -- Steps that only hand the same things round come out of the finished plan (a container filled to be emptied again gives
  -- nothing), with their machines and what only they asked the base for. A ring that gives something keeps the crafts that give it.
  local function drop_rings(ctx, goal_item, goal_rate)
    local gone, took, moved = {}, {}, {}
    for _, set in ipairs(strong_sets(ctx)) do
      local times = ring_in(ctx, set)
      while times do
        local rounds = math.huge
        for name, n in pairs(times) do rounds = math.min(rounds, ctx.made[name].crafts / n) end
        for name, n in pairs(times) do
          local e = ctx.made[name]
          local left = e.crafts - rounds * n
          if left <= 1e-6 then left = 0 end
          for _, i in ipairs(e.ins) do
            local into = i.kind == "fluid" and moved or took
            into[i.name] = (into[i.name] or 0) + i.amount * (e.crafts - left)
          end
          e.crafts = left
          e.rate = left * math.max(rates.yield(ctx.g.recipe(name), e.item, ctx.g.bonus and ctx.g.bonus(name) or 0), 0)
        end
        times = ring_in(ctx, set)
      end
      for _, name in ipairs(set) do
        local e = ctx.made[name]
        if e.crafts <= 1e-6 then gone[name] = true end
      end
    end
    if not next(gone) then return end
    local kept = {}
    for _, name in ipairs(ctx.made_order) do
      if gone[name] then ctx.made[name] = nil else kept[#kept + 1] = name end
    end
    ctx.made_order = kept
    -- An ask goes down by what those steps took of it, never under what the rest still lacks: they gave as much as they took, so
    -- what one asked for may now go to what took from the other.
    for _, item in ipairs(sorted.keys(took)) do
      local raw = ctx.raw[item]
      if raw then
        local lacking = item == goal_item and goal_rate or 0
        for _, name in ipairs(kept) do
          local e = ctx.made[name]
          for _, i in ipairs(e.ins) do if i.kind ~= "fluid" and i.name == item then lacking = lacking + i.amount * e.crafts end end
          for _, o in ipairs(e.outs) do if o.kind ~= "fluid" and o.name == item then lacking = lacking - o.amount * e.crafts end end
        end
        raw.rate = math.min(raw.rate, math.max(lacking, raw.rate - took[item]))
        if raw.rate <= 1e-6 then drop_raw(ctx, item) end
      end
    end
    for k = #(ctx.flows or {}), 1, -1 do
      local flow = ctx.flows[k]
      flow.made, flow.used = flow.made - (moved[flow.fluid] or 0), flow.used - (moved[flow.fluid] or 0)
      if flow.made <= 1e-6 and flow.used <= 1e-6 then table.remove(ctx.flows, k) end
    end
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
    -- The share of the goal's rate that comes out when the plan takes more of a solid one of `cols` gives than its steps make (nil: it
    -- doesn't), and the solids its steps make more of than they take: the plan runs only while those pile up.
    local function cut_short(cols)
      local gives, takes = {}, {[goal_item] = goal_rate}
      for _, e in ipairs(entries()) do
        for _, o in ipairs(e.outs or {}) do if o.kind ~= "fluid" then gives[o.name] = (gives[o.name] or 0) + o.amount * e.crafts end end
        for _, i in ipairs(e.ins or {}) do if i.kind ~= "fluid" then takes[i.name] = (takes[i.name] or 0) + i.amount * e.crafts end end
      end
      local share
      for _, e in ipairs(cols) do
        for _, o in ipairs(e.outs or {}) do
          if o.kind ~= "fluid" and (o.name == goal_item or not ctx.raw[o.name]) and gives[o.name] - (takes[o.name] or 0) < -1e-6 * goal_rate then
            -- (The goal asked of the base as well: a ring of containers. Only what the steps leave of it comes out; by the
            -- share of all that is taken, a can emptied and filled again came out half made.)
            local out = gives[o.name] / takes[o.name]
            if o.name == goal_item and ctx.raw[goal_item] then out = math.max(0, gives[o.name] - takes[o.name] + goal_rate) / goal_rate end
            share = math.min(share or 1, out)
          end
        end
      end
      local piles = {}
      for _, name in ipairs(share and sorted.keys(gives) or {}) do
        if takes[name] and gives[name] > takes[name] * (1 + 1e-6) then piles[#piles + 1] = name end
      end
      return share, piles
    end
    local made, used = totals()
    -- A raw fluid the plan's steps also give of beside their own: only the rest is asked for, nothing when they cover it.
    local function less_made()
      for i = #ctx.raw_order, 1, -1 do
        local key = ctx.raw_order[i]
        local r = ctx.raw[key]
        if r.fluid and made[r.item] then
          local wanted = (used[r.item] or 0) + (r.item == goal_item and goal_rate or 0)
          r.rate = wanted - made[r.item]
          if r.rate <= 1e-6 * wanted then drop_raw(ctx, key) end
        end
      end
    end
    local surplus, names = {}, {}
    for f, m in pairs(made) do
      if f ~= goal_item and m - (used[f] or 0) > 1e-6 then surplus[f] = m - (used[f] or 0); names[#names + 1] = f end
    end
    if #names == 0 then less_made() return end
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
      local m2 = totals()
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
      made_entry(ctx, pick, first.name, "fluid")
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
    local change = {}
    for c, e in ipairs(cols) do
      local crafts = math.max(0, x[c])
      change[c] = crafts - e.crafts
      e.crafts = crafts
      local makes = rates.yield(g.recipe(e.recipe), e.item, g.bonus and g.bonus(e.recipe) or 0)
      e.rate = e.crafts * math.max(makes, 0)
    end
    -- The solids they take change with them, down to the ore. Not where a recipe that gives a solid the plan takes was cut down to
    -- fit the fluid it makes beside it (Krastorio's lithium and its chlorine): that plan comes out short of the solid, and says so (`ctx.short`).
    local grown = false
    local share, piles = cut_short(cols)
    if share and share < 1e-6 then ctx.none = true; no_outlet(names[1]) return end
    if share then
      local beside, piled = "nothing takes all the " .. table.concat(names, " and ") .. " made beside it", table.concat(piles, " and ")
      ctx.short = {rate = goal_rate * share, stopped = beside .. (piles[1] and (", and there is no room for more " .. piled) or ""), text = "gives " .. util.rate_text_down(goal_rate * share) .. " of the " .. util.rate_text(goal_rate) ..
        " asked: " .. beside .. (piles[1] and (", and it stops once there is no room for more " .. piled) or "")}
    else
      for c, e in ipairs(cols) do
        for _, i in ipairs(math.abs(change[c]) > 1e-9 * math.max(1, e.crafts) and e.ins or {}) do
          if i.kind ~= "fluid" then
            grown = true
            local more, raw = change[c] * i.amount, ctx.raw[i.name]
            -- (Less of it taken: what the base was asked for, where a ring of containers was cut, goes first. Planned down the
            -- recipes instead it came off steps that never had it, and they and the asks went under zero.)
            if more < 0 and raw then
              local less = math.min(raw.rate, -more)
              raw.rate, more = raw.rate - less, more + less
              if raw.rate <= 1e-6 then drop_raw(ctx, i.name) end
            end
            if math.abs(more) > 1e-6 then
              expand(ctx, i.name, more, {[(e.kind == "fluid" and "fluid:" or "") .. e.item] = true, [goal_item] = true}, "item")
            end
          end
        end
      end
    end
    -- What the recipes now take of fluids nothing in the plan makes: water for the refinery and the crackers, the crude oil: raws, resized.
    -- (Fulgora's water is itself made, from ice: what its recipes make follows what is taken now, and they come into the plan for it.)
    made, used = totals()
    local rawsets = {}
    -- (What there is of a fluid the plan makes: a part of it may be raw, where its own recipe goes round to it again.)
    local function had(f) return made[f] + ((ctx.raw["fluid:" .. f] or {}).rate or 0) end
    for f, u in pairs(used) do
      -- (The goal's own, where a step takes it too, is wanted on top: left out, its steps came off again.)
      local gap = u + (f == goal_item and goal_rate or 0) - (made[f] and had(f) or 0)
      if not made[f] or not eset[f] and math.abs(gap) > 1e-6 * u then
        local key = "fluid:" .. f
        -- (What the added recipes need to have: the source of each raw fluid, its research and blockers.)
        local o = ctx.root(ctx, f, "fluid")
        if o.recipe then
          grown = true
          expand(ctx, f, gap, {}, "fluid")
        else
          if not ctx.raw[key] then expand(ctx, f, 0, {}, "fluid") end
          rawsets[key] = u
        end
        append_unique(research, seen, o.research)
        local listed = {}
        for _, bl in ipairs(blockers) do listed[bl.code .. ":" .. bl.what] = true end
        for _, bl in ipairs(o.blockers) do
          if not listed[bl.code .. ":" .. bl.what] then blockers[#blockers + 1] = bl end
        end
      end
    end
    made, used = totals()
    for key in pairs(rawsets) do ctx.raw[key].rate = used[ctx.raw[key].item] end -- (their recipes may take some of it too)
    less_made()
    -- (What was planned since makes fluids of its own, or takes some that was balanced already: refused, not solved a second time.)
    for _, f in ipairs(grown and sorted.keys(made) or {}) do
      if math.abs(had(f) - (used[f] or 0) - (f == goal_item and goal_rate or 0)) > 1e-6 * math.max(1, made[f]) then
        blockers[#blockers + 1] = {code = "UNSUPPORTED_LOOP", what = f, text = "taking up the by-products needs a fluid that is itself made here, which upsets the balance of " ..
          f .. ": that isn't built"}
        return
      end
    end
    ctx.flows = {}
    local all = sorted.keys(fluids_in_plan())
    for _, f in ipairs(all) do ctx.flows[#ctx.flows + 1] = {fluid = f, made = made[f] or 0, used = used[f] or 0} end
  end

  -- The balance, then the rings out of a plan it didn't refuse (a refused one isn't sized).
  return function(ctx, goal_item, goal_rate, research, seen, blockers)
    local before = #blockers
    balance_coproducts(ctx, goal_item, goal_rate, research, seen, blockers)
    for k = before + 1, #blockers do
      if blockers[k].code == "NO_OUTLET" or blockers[k].code == "UNSUPPORTED_LOOP" then return end
    end
    drop_rings(ctx, goal_item, goal_rate)
  end
end

return P
