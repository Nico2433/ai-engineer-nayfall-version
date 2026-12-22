-- Fluid graphs, power sources, the cell kit, fuel and what a goal's tasks need.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")

local piped = require("scripts.production.piped_column")
local pipe_net = require("scripts.production.pipe_net")

local P = {}

function P.init(M, shared)
  local round = shared.round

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

  -- The recipe stages of a plan as a bounded graph with typed edges: `stages` (the plan's recipes in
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
    local names = sorted.keys(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = "storage-tank"}}}})
    for _, n in ipairs(names) do if n == "storage-tank" then return n end end
    return names[1]
  end

  -- A plan's recipes as a chain of machines, each one's fluid output piped into the next one's input: the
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

  -- A plan's recipes as a graph of machines joined by typed fluid nets: a machine may take several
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

  local function cant_pipe(entry, why)
    return nil, "can't build the pumps and pipes " .. entry.recipe .. " needs yet: " .. why .. "; building that isn't supported yet"
  end

  local function fluid_shape(entry, p, goal)
    local function no(why) return cant_pipe(entry, why) end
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
    local function no(why) return cant_pipe(entry, why) end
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

  -- Adds to plan `p` the supply cell for each fluid its piped machines take and no line can be joined for (g.supply): its
  -- recipe entry (first: the rest stand on it) and what it takes among the raws. 
  function M.add_supply(g, p)
    if not g.supply then return end
    local wanted = {}
    for _, e in ipairs(p.recipes) do
      local fluid = e.machine and piped.fluid(e.machine)
      if fluid and not g.joinable(e.machine) then
        local s = g.supply(fluid)
        local d = s and pipe_net.demand(prototypes.entity[e.machine], fluid, s.temperature)
        wanted[fluid] = (wanted[fluid] or 0) + (d or 0) * (e.count or 1)
      end
    end
    for _, fluid in ipairs(sorted.keys(wanted)) do
      local s = g.supply(fluid)
      -- (One supply machine a column: more than it gives is left to a line of the owner's.)
      if s and wanted[fluid] <= s.yield * s.speed / s.energy then
        local crafts = wanted[fluid] / s.yield * 60 -- (a minute)
        table.insert(p.recipes, 1, {recipe = s.recipe, item = fluid, supply = true, category = s.category, machine = s.machine,
          machine_type = "furnace", count = 1, rate = wanted[fluid] * 60, crafts = crafts, energy = s.energy, ingredients = 1,
          items_in = 1, items_list = {{name = s.ingredient, amount = s.amount}}, outs = {}, ins = {}})
        p.raw[#p.raw + 1] = {item = s.ingredient, rate = crafts * s.amount, source = g.source(s.ingredient)}
      end
    end
  end

  local function executor(entry, p, goal)
    if entry.supply then return "cell" end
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
          local pickup = e.inserter_pickup_position
          local far = pickup and math.max(math.abs(pickup.x or pickup[1] or 0), math.abs(pickup.y or pickup[2] or 0)) > 1.5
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
    local cats = sorted.keys(burner.fuel_categories)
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
      -- (No machine: the plan's own blocker says why.)
      if not how and (e.machine or not p.blockers[1]) then blockers[#blockers + 1] = {code = code or "UNKNOWN_CAPABILITY", what = e.recipe, text = "the engineer " .. why} end
      -- (A fluid line: what fluid_line.lua builds, kept on the goal.)
      if how == "fluid_line" then goal.fluid = why end
      add({kind = "BUILD", target = e.recipe, item = e.item, rate = round(e.rate), count = e.count, machine = e.machine, executor = how,
        depends = research})
    end
    add({kind = "VERIFY", target = goal.item, rate = goal.rate, recipe = p.recipe})
    return tasks, blockers
  end

  shared.VANILLA_KIT = VANILLA_KIT
  shared.electric = electric
  shared.kit_items = kit_items
  shared.obtainable = obtainable
  shared.power_sources = power_sources
  shared.tank_item = tank_item
  shared.tasks_for = tasks_for
end

return P
