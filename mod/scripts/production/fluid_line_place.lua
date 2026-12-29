-- M.step (a goal's stepped planning), placing a layout, and finding its machines and parts.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local kits = require("scripts.production.goal_kit")

local FEWER_HELPS = {NO_FLUID_SITE = true, NO_PIPE_ROUTE = true, NO_POWER_LINE = true, LOW_YIELD = true}

local P = {}

function P.init(M, shared)
  local BRANCH_STARTS_GRAPH = shared.BRANCH_STARTS_GRAPH
  local GRAPH_WORK = shared.GRAPH_WORK
  local VARIANT_DIRS = shared.VARIANT_DIRS
  local add_ground = shared.add_ground
  local block_of = shared.block_of
  local entity_of = shared.entity_of
  local finish_options = shared.finish_options
  local graph_sets_finish = shared.graph_sets_finish
  local graph_sets_slot = shared.graph_sets_slot
  local key = shared.key
  local net_slot_block = shared.net_slot_block
  local o_graph_done = shared.o_graph_done
  local options = shared.options
  local power_from = shared.power_from
  local slot_block = shared.slot_block
  local start_avoid = shared.start_avoid
  local start_branch = shared.start_branch
  local start_net = shared.start_net
  local start_net_now = shared.start_net_now
  local start_stage = shared.start_stage
  local start_stage_now = shared.start_stage_now
  local validate_step = shared.validate_step

  function M.step(rec, goal, home, avoid, C)
    local pt = M.debug and helpers.create_profiler()
    local e = rec.entity
    -- (The tick's budget is shared with sweeps and verdicts: with too little left this goal keeps its place and waits.)
    if goal.id and not util.turn(rec.id .. ":" .. goal.id, M.clock, util.budget_left(M.clock) >= 4) then return nil end
    local work = util.take(M.WORK, M.clock)
    if work < 1 then return nil end
    -- (A graph's layout has more parts to ask the map about in a step: a smaller share of the work, so no tick runs long.)
    if goal.fluid and goal.fluid.graph then work = work * GRAPH_WORK end
    -- (The reservation index is made a few goals a call before anything reads it; a layout already searched waits too.)
    if pt then pt.stop(); rcon.print({"", "  [turn+take] ", pt}); pt.reset(); pt.restart() end
    if C.layout_ready and not C.layout_ready(e.surface.name, M.clock) then return nil end
    -- (What the map answered for a graph's plan is kept while nothing moves in the layout: once any goal's reservations change, it is read again.)
    local G = goal.fluid_cache
    if G then
      local rev = C.layout_rev and C.layout_rev(e.surface.name) or 0
      if G.rev ~= rev then G.can, G.warm, G.rev = {}, {}, rev end
    end
    if pt then pt.stop(); rcon.print({"", "  [layout_ready] ", pt}); pt.reset(); pt.restart() end
    local S = goal.fluid_search
    if not S then
      -- (A step each for what a search starts from, so none is long: its state, then other goals' fluid tiles, then the
      -- network's poles near home for an electric machine, found once, plain positions kept in the state.)
      -- (What others reserve near home, the options, the underground pipe and the search's state are calls of their own: each reads the reservations or the
      -- prototypes the first time.)
      goal.fluid_search = {stage = "begin3", step = 0, steps = 0, work = 0}
      -- (The layout revision this plan starts from: a net that fails with it unchanged would fail the same way again.)
      goal.fluid_rev = C.layout_rev and C.layout_rev(e.surface.name) or 0
      goal.graph_log = nil -- (a new plan's log starts empty)
      goal.fluid_cache = nil
      return nil
    end
    if S.stage == "begin3" then
      -- (The underground pipe's prototype read first, the search's state in the next call.)
      -- (A graph's start is a call a step; a line of one machine, as it was, in one: its options are small.)
      local one_call = not (goal.fluid and goal.fluid.graph)
      while true do
        if S.step == 0 then S.avoid, S.step = start_avoid(avoid, home), 1
        elseif S.step == 1 then S.o, S.step = options(rec, goal, home, S.avoid, true), 2; S.avoid = nil
        elseif S.step == 2 then add_ground(rec, S.o); S.step = 3
        else break end
        if not one_call then return nil end
      end
      goal.fluid_search = nil
      local S2 = M.begin(S.o)
      S2.prep = 1
      goal.fluid_search = S2
      return nil
    end
    if S.stage == "begin" then
      goal.fluid_search = nil
      if S.what == "stage" then return start_stage_now(rec, goal, home, avoid, S.block, S.k) end
      return start_net_now(rec, goal, home, avoid, S.block, S.k, S.ni)
    end
    if S.stage == "begin2" then
      local o, why = S.o, nil
      local pbg = M.debug and helpers.create_profiler()
      if o.exempt_keys and not S.fin then
        -- (The sets of tiles a slot a call; once every slot is in, the rest of the options, a part a call.)
        local slots = M.slot_blocks(S.row.block)
        S.gs = S.gs or {pipes = {}, ports = {}, keep = {}, gap = {}, core = {}, i = 1}
        local acc = S.gs
        if acc.i <= #slots then
          -- (A slot in two calls: its pipes' rings, then its machine's ports, stubs and room.)
          acc.sub = acc.sub or 1
          graph_sets_slot(acc, acc.i, slots[acc.i], o.exempt_keys, o.join_slots, acc.sub)
          if pbg then pbg.stop(); rcon.print({"", "  [begin2 slot " .. acc.i .. " sub " .. acc.sub .. " of " .. #slots .. "] ", pbg}) end
          if not acc.pc then
            if acc.sub < 3 and not slots[acc.i].fluid.net_only then acc.sub = acc.sub + 1 else acc.sub = 1; acc.i = acc.i + 1 end
          end
          return nil
        end
        if not S.fin1 then
          o.blocked, o.near_pipes, o.keep, o.gap, o.core = graph_sets_finish(acc)
          if pbg then pbg.stop(); rcon.print({"", "  [begin2 sets_finish] ", pbg}) end
          S.fin1 = true
          return nil
        end
        if o.branch then
          o.branch.blocked = o.blocked -- (a branch is kept off what a route is kept off)
          if o.branch.cand then
            -- The starts: header tiles with a free tile beside them, far from the machines first, spread along the net.
            local free, far = {}, {}
            for _, t in ipairs(o.branch.cand) do
              for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do
                local nk2 = key(t.x + v[1], t.y + v[2])
                if not o.blocked[nk2] and not o.branch.header[nk2] then free[#free + 1] = {x = t.x, y = t.y}; if t.far then far[#far + 1] = free[#free] end break end
              end
            end
            local pool = #far > 0 and far or free
            local m = math.min(BRANCH_STARTS_GRAPH, #pool)
            for i = 1, m do o.branch.starts[i] = pool[m == 1 and 1 or math.floor((#pool - 1) * (i - 1) / (m - 1) + 1.5)] end
            o.branch.cand = nil
          end
        end
        S.gs = nil
        S.fin = true
        if pbg then pbg.stop(); rcon.print({"", "  [begin2 branch starts] ", pbg}) end
        return nil
      end
      if o.exempt_keys and S.fin == true and o.join_pipes then S.fin = "cand" end
      if S.fin == "cand" then
        -- (A merge's candidate tiles beside the joined net, calls of their own.)
        if finish_options(S.row.block, o, "cand") then S.fin = 1.5 end
        if pbg then pbg.stop(); rcon.print({"", "  [begin2 join candidates] ", pbg}) end
        return nil
      end
      if S.fin == 1.5 or (o.exempt_keys and S.fin == true) then
        o, why = finish_options(S.row.block, o, S.fin == 1.5 and "ends" or nil)
        if pbg then pbg.stop(); rcon.print({"", "  [begin2 finish_options] ", pbg}) end
        if o then S.o, S.fin = o, 2; return nil end
      end
      if not o then
        goal.fluid_search = {stage = "fail", code = "NO_PIPE_ROUTE", why = why, o = {}, row = S.row, steps = 0, work = 0}
        return nil
      end
      o = S.o
      goal.fluid_search = nil
      local S2 = M.begin(o)
      S2.prep = 1
      S2.row = S.row
      if pbg then pbg.stop(); rcon.print({"", "  [begin2 M.begin] ", pbg}) end
      goal.fluid_search = S2
      return nil
    end
    -- (A field line's network poles are the nearest to its well, found once the well is chosen: the line to the pumpjack and to the machine
    -- starts there, not at home.)
    if S.prep == nil and S.o.field and S.field and S.o.pole and not S.poles and S.stage ~= "fail" then S.prep = 2 end
    if S.prep == 1 then
      S.claims = {} -- (read near each pump spot, pump_rt)
      S.prep = S.o.pole and S.stage ~= "fail" and not S.o.field and 2 or nil
      return nil
    elseif S.prep == 2 then
      -- (The network's poles nearest home, a few, in slices: the power line starts from the nearest of them to each pole tile.)
      local from = C.anchors_step(rec, S, "net", S.field and {x = S.field.x, y = S.field.y} or (S.o.link_in and S.o.link_in.from) or home, 12)
      if not from then return nil end
      S.poles = from
      -- (A graph's later machines start their power line from the poles the layout already has, usually much nearer than the network's: the machines are
      -- put beside each other, and the earlier ones' lines reach the network.)
      if S.row and S.o.graph and S.row.block then
        local n = 0
        for _, sb in ipairs(M.slot_blocks(S.row.block)) do
          local F = sb.fluid
          for _, list in ipairs({{F.pole}, F.line or {}, {F.pump_pole}, F.pump_line or {}}) do
            for _, p in ipairs(list) do
              if n < 40 then S.poles[#S.poles + 1] = {x = p.x, y = p.y}; n = n + 1 end
            end
          end
        end
      end
      S.prep = nil
      return nil
    end
    local ctx = {surface = e.surface, force = e.force, power = S.poles and power_from(rec, C, S.poles, S) or nil,
      -- What others reserve, whole or (with `area`, a box) only what reaches it, read now: nothing of it is kept between calls.
      fresh = function(area)
        local list = type(avoid) == "function" and avoid(area) or avoid
        -- (A branch is checked against what others reserved and its own layout so far: it never overlaps it.)
        if S.row then
          list = {table.unpack(list or {})}
          for _, bx in ipairs(S.row.block.boxes) do list[#list + 1] = bx end
        end
        return list
      end,
      lanes = C.fluid_lanes and function(near) return C.fluid_lanes(e.surface.name, near) end or nil,
      claims = C.fluid_claims and function(near) return C.fluid_claims(e.surface.name, near) end or nil}
    -- The finished row's check goes a slot a call, on the shared budget.
    if S.stage == "validate" then return validate_step(rec, goal, avoid, C, S, ctx, work) end
    if pt then pt.stop(); rcon.print({"", "  [prelude] ", pt}); pt.reset(); pt.restart() end
    M.advance(S, ctx, work)
    if pt then pt.stop(); rcon.print({"", "  [advance] ", pt}); pt.reset(); pt.restart() end
    if S.stage == "fail" then
      goal.fluid_search = nil
      if M.debug then
        goal.graph_log = goal.graph_log or {}
        goal.graph_log[#goal.graph_log + 1] = {failed = S.row and S.row.k, why = S.why, dbg = (S.dbg or "") .. " jumps " .. serpent.line(S.jrej or {}, {comment = false}), rej = S.rej}
        while #goal.graph_log > 8 do table.remove(goal.graph_log, 1) end
      end
      -- (A branch that finds no room: what the first machines were planned beside may be taken since, by another goal committed in
      -- the meantime. The whole row is planned again, with what is reserved now, a few times before it is given up.)
      -- A graph that can't be laid out tries again with its machines turned only some ways (the greedy placement of one variant leaves nets walled in; another
      -- orientation of the machines often doesn't), a few variants, before it is given up.
      if goal.fluid.graph and S.row and (goal.fluid_variant or 0) < #VARIANT_DIRS then
        goal.fluid_variant = (goal.fluid_variant or 0) + 1
        goal.row_retries = nil
        return nil
      end
      local same_world = S.row and S.row.net and (C.layout_rev and C.layout_rev(e.surface.name) or 0) == goal.fluid_rev
      if S.row and not same_world and (goal.row_retries or 0) < 4 then
        goal.row_retries = (goal.row_retries or 0) + 1
        return nil
      end
      goal.row_retries = nil
      local variants = goal.fluid_variant
      goal.fluid_variant = nil
      goal.fluid_cache = nil
      local hint = ""
      -- (Only want of room or of yield gets better with fewer machines: not a well or a shore that isn't there.)
      if goal.fluid.graph and (goal.fluid.units or 1) > 1 and goal.fluid.ask_rate and FEWER_HELPS[S.code]
          and not S.no_shore then
        -- (A layout of fewer machines: about the rate with one machine less.)
        hint = "; ask for at most " .. util.rate_text_down(goal.fluid.ask_rate * (goal.fluid.units - 1) / goal.fluid.units) .. " (a layout of fewer machines)"
      end
      if variants and variants > 0 then hint = " (" .. (variants + 1) .. " layouts tried)" .. hint end
      local why = words.say(S.why)
      return nil, S.code, (S.row and (S.row.net and ("net " .. S.row.ni .. " of " .. #goal.fluid.nets .. " (the " .. goal.fluid.nets[S.row.ni].fluid .. " of stage " .. goal.fluid.nets[S.row.ni].stage .. "): " .. why)
        or S.row.chain and ("stage " .. S.row.k .. " of " .. (1 + #(goal.fluid.stages or {})) .. " of the chain: " .. why)
        or ("machine " .. S.row.k .. " of " .. (goal.fluid.count or 1) .. " in the row: " .. why)) or why) .. hint
    end
    if S.stage ~= "done" then return nil end
    -- (The layout found is made into slots in the next call.)
    if o_graph_done(S) then return nil end
    -- (What each search of a graph turned down on the way, kept on the goal for the diagnosis of a slow or crowded layout.)
    if S.o and S.o.graph and S.row then
      goal.graph_log = goal.graph_log or {}
      goal.graph_log[#goal.graph_log + 1] = {slot = S.row.k, steps = S.steps, work = math.floor(S.work or 0), rej = S.rej, dbg = S.dbg, routes = S.routes, phase = S.phase}
      while #goal.graph_log > 8 do table.remove(goal.graph_log, 1) end
    end
    goal.fluid_search = nil
    local _, pipe = options(rec, goal, home, {})
    local count = goal.fluid.count or 1
    M.widen(rec, S.result, S.o)
    if S.row then
      -- One more machine of the row found: its block joins the first one's; the next branch is searched, or the row is whole.
      local block = S.row.block
      block.row = block.row or {}
      local sb = S.row.net and net_slot_block(goal, S.result, block, S.o, S.row.k, goal.fluid.nets[S.row.ni]) or slot_block(goal, S.result, block, S.o, S.row.k)
      block.row[#block.row + 1] = sb
      local chain = S.row.chain or S.row.net
      count = chain and (1 + #(goal.fluid.stages or {})) or count
      local total = count + #(goal.fluid.nets or {})
      -- (The boxes of the slot join the layout's at once: the next branch keeps clear of them, and what is reserved is the whole row.)
      for _, bx in ipairs(sb.boxes) do block.boxes[#block.boxes + 1] = bx end
      if S.row.k < total then
        if S.row.k + 1 > count then return start_net(rec, goal, home, avoid, block, S.row.k + 1, S.row.k + 1 - count) end
        return (chain and start_stage or start_branch)(rec, goal, home, avoid, block, S.row.k + 1)
      end
      count = total
      -- The whole row is checked against what others hold now (their areas, fluid tiles, pairs' lanes, the map) before it is
      -- committed: all or nothing, a slot a call (validate_step), the layout's revision kept so that a change meanwhile starts the
      -- check again; a clash plans the row again from the start, a few times at most.
      goal.fluid_search = {stage = "validate", row = {block = block, k = count}, o = S.o, i = 1}
      return nil
    end
    local block = block_of(rec, goal, S.result, home, pipe, S.o)
    if goal.fluid.stages then return start_stage(rec, goal, home, avoid, block, 2) end
    if goal.fluid.nets and #goal.fluid.nets > 0 then return start_net(rec, goal, home, avoid, block, 2, 1) end
    if count > 1 then return start_branch(rec, goal, home, avoid, block, 2) end
    goal.row_retries = nil
    return block
  end

  -- The long way of a found layout `L` (to the machine's pole, to a well's pump) again, now the pipes are planned, with a
  -- better pole where one is to hand for the whole of it and fits clear of every planned part; else the kit's line stays.
  -- (The poles by the machines stay the kit's: each is the only one at its spot, so none could take fewer.) A better
  -- pole's spot says its item and half its width.
  function M.widen(rec, L, o)
    if not o.pole then return end
    local e = rec.entity
    local usable = poles.usable(e, rec)
    for _, part in ipairs({{"line", "pole"}, {"pump_line", "pump_pole"}}) do
      local line, to = L[part[1]], L[part[2]]
      if line and line.from and to and #line > 0 then
        L[part[1]] = nil
        local avoid = M.layout_boxes(L, o)
        for _, a in ipairs(o.avoid or {}) do avoid[#avoid + 1] = a end
        L[part[1]] = line
        local better, item = poles.way(e, usable, o.pole, line.from, to, avoid)
        if better and item ~= o.pole then
          local name = prototypes.item[item].place_result.name
          local half = prototypes.entity[name].tile_width / 2
          for _, p in ipairs(better) do
            if not M.warm(e.surface, name, p, 0) then better = nil break end
            p.item, p.half = item, half
          end
          if better then
            L[part[1]] = better
            for _, p in ipairs(better) do
              local a = L.area
              a.left_top.x, a.left_top.y = math.min(a.left_top.x, p.x - half), math.min(a.left_top.y, p.y - half)
              a.right_bottom.x, a.right_bottom.y = math.max(a.right_bottom.x, p.x + half), math.max(a.right_bottom.y, p.y + half)
            end
          end
        end
      end
    end
  end

  -- The block for a goal with `goal.fluid` (goals.lua), found at once: its layout near `home` out of `avoid`, or nil,
  -- the code and why. `C` is cells.lua (power lines for an electric machine). (A goal is planned by M.step.)
  function M.place(rec, goal, home, avoid, C)
    local o, pipe = options(rec, goal, home, avoid)
    local poles = {}
    if o.pole then
      for _, pole in ipairs(C.network_poles(rec.entity, home)) do poles[#poles + 1] = {x = pole.position.x, y = pole.position.y} end
    end
    local S = M.begin(o)
    local ctx = {surface = rec.entity.surface, force = rec.entity.force, power = o.pole and power_from(rec, C, poles, S) or nil,
      lanes = C.fluid_lanes and function() return C.fluid_lanes(rec.entity.surface.name) end or nil,
      claims = C.fluid_claims and function() return C.fluid_claims(rec.entity.surface.name) end or nil}
    while S.stage ~= "done" and S.stage ~= "fail" do M.advance(S, ctx, math.huge) end
    if S.stage == "fail" then return nil, S.code, words.say(S.why) end
    M.widen(rec, S.result, o)
    return block_of(rec, goal, S.result, home, pipe, o)
  end

  -- What the line is made of, in the order it goes up ({item, {position, direction, recipe}}): the pump, the
  -- machine with its recipe (its fluid boxes only connect once the recipe is set), the pipes, the chest, the
  -- inserter (after what it takes from and drops into), the pole line and pole.
  function M.places(b, surface, force, goal, rec)
    local out = {}
    -- With a surface, each part that is missing is looked at on its own as the places are made (M.safe_part), and each place
    -- carries a guard naming the goal, the slot and the part: jobs' place checks it again right before the entity is created,
    -- after the walk. Without, every place as planned (tests).
    local function slot_places(sb, slot)
      local F = sb.fluid
      local function spec(name, p, kind, gi, extra)
        local sp = extra or {}
        sp.position = p
        if surface and goal and rec then sp.guard = {engineer = rec.id, goal = goal.id, kind = kind, name = name, x = p.x, y = p.y, gi = gi, slot = slot} end
        return sp
      end
      local function ok(name, p, kind, gi)
        -- (The whole line's block and this slot: what is the line's own is any slot's part.)
        return not surface or M.safe_part(surface, force, b, kind, name, p, gi, slot)
      end
      local pipe = surface and prototypes.item[F.pipe].place_result.name
      -- (The pump once: the first slot's, or a graph net's own.)
      if slot == 1 or F.own_pump then out[#out + 1] = {F.pump.item, spec(F.pump.entity, F.pump.position, "part", nil, {direction = F.pump.direction})} end
      if not F.net_only then
      out[#out + 1] = {F.machine.item, spec(F.machine.entity, F.machine.position, "part", nil, {direction = F.machine.direction, recipe = F.recipe})}
      end
      if F.outlet then out[#out + 1] = {F.outlet.item, spec(F.outlet.entity, F.outlet.position, "part", nil, {direction = F.outlet.direction})} end
      for _, p in ipairs(F.pipes) do
        if ok(pipe, p, "pipe") then out[#out + 1] = {F.pipe, spec(pipe, p, "pipe")} end
      end
      -- (Each underground pair, entrance then exit, once the pipes they join are there.)
      for gi, g in ipairs(F.grounds or {}) do
        if ok(F.ground.entity, g.a, "ground", gi) and ok(F.ground.entity, g.b, "ground", gi) then
          out[#out + 1] = {F.ground.item, spec(F.ground.entity, g.a, "ground", gi, {direction = g.dir_a})}
          out[#out + 1] = {F.ground.item, spec(F.ground.entity, g.b, "ground", gi, {direction = g.dir_b})}
        end
      end
      if F.net_only then return end
      out[#out + 1] = {kits.of(sb).chest, spec(entity_of(kits.of(sb).chest), F.chest, "part")}
      out[#out + 1] = {F.inserter.item, spec(entity_of(F.inserter.item), F.inserter.position, "part", nil, {direction = F.inserter.direction})}
      -- (The input chests and their inserters, after the machine they feed.)
      for _, inp in ipairs(F.inputs or {}) do
        out[#out + 1] = {kits.of(sb).chest, spec(entity_of(kits.of(sb).chest), inp.chest, "part")}
        out[#out + 1] = {inp.inserter.item, spec(entity_of(inp.inserter.item), inp.inserter.position, "part", nil, {direction = inp.inserter.direction})}
      end
      for _, p in ipairs(F.pump_line or {}) do out[#out + 1] = {p.item or kits.of(sb).pole, spec(entity_of(p.item or kits.of(sb).pole), p, "part")} end
      if F.pump_pole then out[#out + 1] = {kits.of(sb).pole, spec(entity_of(kits.of(sb).pole), F.pump_pole, "part")} end
      for _, p in ipairs(F.line or {}) do out[#out + 1] = {p.item or kits.of(sb).pole, spec(entity_of(p.item or kits.of(sb).pole), p, "part")} end
      if F.pole then out[#out + 1] = {kits.of(sb).pole, spec(entity_of(kits.of(sb).pole), F.pole, "part")} end
    end
    for slot, sb in ipairs(M.slot_blocks(b)) do slot_places(sb, slot) end
    return out
  end

  -- The blocks of a line, the first and then each further machine of its row (a line of one machine: just its block).
  function M.slot_blocks(b)
    local list = {b}
    for _, rb in ipairs(b.row or {}) do list[#list + 1] = rb end
    return list
  end

  -- Every slot's fluid record.
  function M.fluids(b)
    local list = {}
    for _, sb in ipairs(M.slot_blocks(b)) do list[#list + 1] = sb.fluid end
    return list
  end

  -- The goal as each slot sees it: itself, and for each further machine a view with that slot's block (everything else the
  -- goal's own: `goal.block = row block` is read, never written, by what runs on a slot).
  -- With `all` also the graph's nets (slots after every machine, so the machines keep their numbers): the sweeps look at every slot; what
  -- works on machines (upkeep, output) sees only the machines'.
  function M.slots(goal, all)
    local list = {goal}
    for _, rb in ipairs(goal.block and goal.block.row or {}) do
      if all or not rb.fluid.net_only then list[#list + 1] = setmetatable({block = rb, slot_of = goal}, {__index = goal}) end
    end
    return list
  end

  local function find(surface, name, p, force, F)
    local foreign = false
    for _, ent in ipairs(surface.find_entities_filtered{name = name, position = p, radius = 0.6, force = force}) do
      local bound = F and F.units and F.units[M.part_key(name, p)]
      if not (F and F.units) or (bound ~= nil and (bound == 0 or ent.unit_number == bound)) then return ent, false end
      foreign = true
    end
    -- (Or another tier a player put in its place, goals.part_built: bound, whatever its name.)
    local bound = F and F.units and F.units[M.part_key(name, p)]
    if bound and bound ~= 0 then
      for _, ent in ipairs(surface.find_entities_filtered{position = p, radius = 0.6, force = force}) do
        if ent.unit_number == bound then return ent, false end
      end
    end
    return nil, foreign
  end

  -- The line's part of `name` standing at `p`: by its name, else the one bound there (another tier). Or nil.
  function M.part_at(e, name, p, F)
    return util.standing(e.surface, e.force, name, p) or (find(e.surface, name, p, e.force, F))
  end

  -- The goal's machine (the one this block placed), or nil.
  function M.machine(rec, goal)
    local F = goal.block and goal.block.fluid
    if not F then return nil end
    local e = rec.entity
    return (find(e.surface, F.machine.entity, F.machine.position, e.force, F))
  end

  -- The goal's machines, one per slot of its row, those that stand now.
  function M.machines(rec, goal)
    local out = {}
    local e = rec.entity
    local all = goal.block and goal.block.fluid and M.fluids(goal.block) or {}
    -- (A chain's output is its last stage's: what the others make is no product of the goal's.)
    local chain = false
    for _, F in ipairs(all) do if F.stage ~= nil then chain = true end end
    for _, F in ipairs(all) do
      if not chain or F.final == true then
        local m = find(e.surface, F.machine.entity, F.machine.position, e.force, F)
        if m then out[#out + 1] = m end
      end
    end
    return out
  end

  -- A part's key in `F.removed` and `F.units`: entity name and tile.
  function M.part_key(name, p) return name .. "@" .. math.floor(p.x) .. "," .. math.floor(p.y) end

  -- The saved spot of the line's part that `entity` is (by name and position), or nil.
  local function part_spot(F, kit, entity)
    local name, p = entity.name, entity.position
    local function same(q) return q and math.abs(q.x - p.x) < 0.6 and math.abs(q.y - p.y) < 0.6 end
    if name == F.pump.entity and same(F.pump.position) then return F.pump.position end
    if name == F.machine.entity and same(F.machine.position) then return F.machine.position end
    if F.outlet and name == F.outlet.entity and same(F.outlet.position) then return F.outlet.position end
    if name == entity_of(F.inserter.item) and same(F.inserter.position) then return F.inserter.position end
    if name == entity_of(kit.chest) and same(F.chest) then return F.chest end
    for _, inp in ipairs(F.inputs or {}) do
      if name == entity_of(kit.chest) and same(inp.chest) then return inp.chest end
      if name == entity_of(inp.inserter.item) and same(inp.inserter.position) then return inp.inserter.position end
    end
    if kit.pole then
      -- (A spot of the line knows its own pole when that isn't the kit's.)
      local function pole(q) return same(q) and name == entity_of(q.item or kit.pole) end
      if pole(F.pole) then return F.pole end
      if pole(F.pump_pole) then return F.pump_pole end
      for _, q in ipairs(F.line or {}) do if pole(q) then return q end end
      for _, q in ipairs(F.pump_line or {}) do if pole(q) then return q end end
    end
    if name == prototypes.item[F.pipe].place_result.name then
      for _, q in ipairs(F.pipes) do if same(q) then return q end end
    end
    if F.ground and name == F.ground.entity then
      for _, g in ipairs(F.grounds or {}) do
        if same(g.a) then return g.a end
        if same(g.b) then return g.b end
      end
    end
    return nil
  end

  M.find = find

  M.part_spot = part_spot

  -- Whether `ent` is the engineer's own part of the line: at a part's spot by name and, when the block binds its parts
  -- (`F.units`), the very entity it built there (an old block has no units and trusts the spot). Another entity of the
  -- part's name standing at a planned spot is not ours, whatever stands beside it.
  local function is_ours(F, kit, ent)
    local q = part_spot(F, kit, ent)
    if not q then
      -- (Another tier bound in a part's place.)
      for _, u in pairs(F.units or {}) do
        if u == ent.unit_number then return true end
      end
      return false
    end
    if not F.units then return true end
    local bound = F.units[M.part_key(ent.name, q)]
    return bound ~= nil and (bound == 0 or bound == ent.unit_number)
  end

  M.is_ours = is_ours

  -- A part the engineer built at its spot (jobs' place, through control.lua's on_placed): bound to it by unit number,
  -- so another entity of the same name there later isn't taken for it. Old blocks (no units) stay as they were.
  function M.bound(F, kit, entity)
    if not (F.units and entity and entity.valid) then return end
    local q = part_spot(F, kit, entity)
    if q then F.units[M.part_key(entity.name, q)] = entity.unit_number or 0 end
    return q ~= nil
  end

  shared.find = find
  shared.is_ours = is_ours
  shared.part_spot = part_spot
end

return P
