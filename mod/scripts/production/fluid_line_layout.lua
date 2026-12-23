-- A goal's fluid-line layout: options, slot blocks, branches, graph sets and finishing a row.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")

local P = {}

function P.init(M, shared)
  local GRAPH_GAP = shared.GRAPH_GAP
  local GRAPH_STUB = shared.GRAPH_STUB
  local JOIN_ENDS = shared.JOIN_ENDS
  local VARIANT_DIRS = shared.VARIANT_DIRS
  local VEC = shared.VEC
  local bound_box = shared.bound_box
  local box = shared.box
  local box_ids = shared.box_ids
  local connections = shared.connections
  local entity_of = shared.entity_of
  local footprint_tiles = shared.footprint_tiles
  local grown_box = shared.grown_box
  local inside_any = shared.inside_any
  local key = shared.key
  local near_box = shared.near_box
  local publish_clash = shared.publish_clash
  local ug_proto = shared.ug_proto

  -- The pipe entity to build with: vanilla's "pipe", else the first by item name the force has a recipe for.
  -- The items placing an entity of `type` (the game's own filter, not a walk over every item), by name.
  local function items_placing(type)
    local out = {}
    for name in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = type}}}}) do
      out[#out + 1] = name
    end
    table.sort(out)
    return out
  end

  local function pipe_item(force)
    if prototypes.item.pipe and prototypes.item.pipe.place_result then return "pipe" end
    for _, name in ipairs(items_placing("pipe")) do
      local r = force.recipes[name]
      if not prototypes.item[name].hidden and r and r.enabled then return name end
    end
    return "pipe"
  end

  -- The tiles a block's fluid line takes up for anything that would join it (each pipe, each end of a pair, the tile outside
  -- each of the machine's fluid connections), as "x,y" keys: what another goal's line keeps off and out from beside.
  -- The tiles a line claims (its pipes, pair ends, the tiles its machine's connections open onto), as "x,y" keys; with `near`
  -- ({x0, y0, x1, y1} in tiles) only those inside it, tested before a key is made (a check of one layout asks only what is near it).
  function M.claims(F, near)
    local out = {}
    local function inside(p)
      return not near or (p.x >= near.x0 and p.x <= near.x1 and p.y >= near.y0 and p.y <= near.y1)
    end
    for _, p in ipairs(F.pipes) do if inside(p) then out[#out + 1] = key(p.x, p.y) end end
    for _, g in ipairs(F.grounds or {}) do
      if inside(g.a) then out[#out + 1] = key(g.a.x, g.a.y) end
      if inside(g.b) then out[#out + 1] = key(g.b.x, g.b.y) end
    end
    for _, i in ipairs(box_ids(F.machine.entity)) do
      for _, c in ipairs(connections(F.machine.entity, i, F.machine.position, F.machine.direction)) do
        if inside(c.target) then out[#out + 1] = key(c.target.x, c.target.y) end
      end
    end
    for _, t in ipairs(F.outlet and F.outlet.targets or {}) do
      if inside(t) then out[#out + 1] = key(t.x, t.y) end
    end
    if F.link_out and inside(F.link_out) then out[#out + 1] = key(F.link_out.x, F.link_out.y) end
    for _, l in pairs(F.link_outs or {}) do
      if inside(l) then out[#out + 1] = key(l.x, l.y) end
    end
    return out
  end

  -- The pipe-to-ground item to build with: vanilla's, else the first by item name the force has a recipe for; nil
  -- when it can make none (then a route stays on the surface).
  local function ground_item(force)
    local v, r = prototypes.item["pipe-to-ground"], force.recipes["pipe-to-ground"]
    if v and v.place_result and v.place_result.type == "pipe-to-ground" and r and r.enabled then return "pipe-to-ground" end
    for _, name in ipairs(items_placing("pipe-to-ground")) do
      local rec = force.recipes[name]
      if not prototypes.item[name].hidden and rec and rec.enabled then return name end
    end
    return nil
  end

  -- The search options for a goal with `goal.fluid` (goals.lua) near `home` out of `avoid`: its entities and, for an
  -- electric machine, the pole.
  -- The force's underground pipe in the options (a prototype read: a call of its own for the first search).
  local add_ground

  local function options(rec, goal, home, avoid, noground)
    local F, kit = goal.fluid, goal.kit
    local pipe = pipe_item(rec.entity.force)
    local o = {home = {x = home.x, y = home.y}, fluid = F.fluid, pump = F.pump_entity, machine = F.machine, recipe = F.recipe,
      inserter = entity_of(kit.inserter), chest = entity_of(kit.chest), pipe = entity_of(pipe), avoid = avoid}
    if kit.pole and prototypes.entity[F.machine].electric_energy_source_prototype then
      o.pole = entity_of(kit.pole)
      -- (Tiles from the pole an inserter is still in its supply area.)
      local okp, sup = pcall(function() return prototypes.entity[o.pole].get_supply_area_distance() end)
      o.supply = math.floor(okp and sup or 2.5)
    end
    o.inputs = F.items and #F.items or 0
    if F.field then
      o.field = {resource = F.field.resource, need = F.field.need, margin = F.field.margin}
      o.pump_pole = kit.pole and prototypes.entity[F.pump_entity].electric_energy_source_prototype ~= nil and entity_of(kit.pole) or nil
    end
    if F.tank_item then o.tank, o.out_fluid = entity_of(F.tank_item), F.out_fluid end
    o.link_out = F.link_out -- (a chain: the fluid this machine pipes on to the next one)
    o.link_outs = F.link_outs -- (a graph: the fluids this machine pipes on, each to its consumer)
    o.graph = F.graph
    -- (A graph's nets ask the map about the same tiles: what it answered stays with the goal for the plan, in the state like the memo, and is dropped with the plan.)
    if o.graph then
      goal.fluid_cache = goal.fluid_cache or {can = {}, warm = {}, rev = -1}
      o.gcache = goal.fluid_cache
    end
    if o.graph and (goal.fluid_variant or 0) > 0 then o.dirs = VARIANT_DIRS[goal.fluid_variant] end
    if not noground then add_ground(rec, o) end
    return o, pipe
  end

  -- Underground pipes only when the force can make some (an enabled recipe): its entity and reach.
  add_ground = function(rec, o)
    local ground = ground_item(rec.entity.force)
    local u = ground and ug_proto(entity_of(ground))
    if u and u.reach >= 2 then o.ground, o.ground_item, o.reach = entity_of(ground), ground, u.reach end
  end

  -- The power line from the network to a pole tile: the network's poles near home (`poles`, positions), the nearest
  -- to each pole tile (ties by x, y), joined by cells.pole_line out of `avoid`.
  -- A line remembers the powered pole it starts from, for M.widen.
  local function power_from(rec, C, poles, S)
    local wire = C.wire_reach()
    return function(p)
      local best, bd
      for _, pole in ipairs(poles) do
        local d = util.distance(pole, p)
        if not bd or d < bd or (d == bd and (pole.x < best.x or (pole.x == best.x and pole.y < best.y))) then best, bd = pole, d end
      end
      local line = best and C.pole_line(rec.entity, best, p, wire, S.o.avoid) or nil
      if line then line.from = {x = best.x, y = best.y} end
      return line
    end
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
        local better, item = poles.way(e, usable, o.pole, line.from, nil, to, avoid)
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

  -- The input chests and inserters of a layout as the block keeps them: {item, amount, chest, inserter}.
  local function inputs_of(L, goal, kit, items)
    local F = {items = items or goal.fluid.items}
    local list = {}
    for i, inp in ipairs(L.inputs or {}) do
      local want = F.items and F.items[i]
      list[#list + 1] = {item = want and want.item, amount = want and want.amount, chest = inp.chest,
        inserter = {item = kit.inserter, position = inp.inserter, direction = inp.dir}}
    end
    return #list > 0 and list or nil
  end

  -- The tank of a layout as the block keeps it: {item, entity, position, direction, targets, fluid, box, live}.
  local function outlet_of(L, goal, o, st)
    if not L.outlet then return nil end
    return {item = (st or goal.fluid).tank_item, entity = o.tank, position = L.outlet.position, direction = L.outlet.direction,
      targets = L.outlet.targets, fluid = o.out_fluid, box = L.outlet.box, live = L.outlet.live}
  end

  -- The block for a layout `L` of goal `goal`: what is saved on the goal. `F.units` binds each part to the entity the
  -- engineer builds there (M.bound); an old block has none and trusts what stands at the spot.
  local function block_of(rec, goal, L, home, pipe, o)
    local F, kit = goal.fluid, goal.kit
    local b = {fluid = {fluid = F.fluid, pump = {item = F.pump_item, entity = F.pump_entity, position = L.pump.position, direction = L.pump.direction},
        pipe = pipe, pipes = L.pipes, machine = {item = F.machine_item, entity = F.machine, position = L.machine.position,
        direction = L.machine.direction}, recipe = F.recipe, box = L.box, live = L.live, port = L.port,
        inserter = {item = kit.inserter, position = L.inserter.position, direction = L.inserter.direction}, chest = L.chest,
        pole = L.pole, line = L.line, home = {x = home.x, y = home.y}, units = {}, pump_pole = L.pump_pole, pump_line = L.pump_line,
        field = F.field and {resource = F.field.resource, need = F.field.need, margin = F.field.margin, x = L.field and L.field.x, y = L.field and L.field.y} or nil,
        inputs = inputs_of(L, goal, kit), outlet = outlet_of(L, goal, o), link_out = L.link_out, link_outs = L.link_outs, stage = (goal.fluid.stages or goal.fluid.nets) and 1 or nil,
        netid = goal.fluid.sid and (goal.fluid.sid .. ":" .. F.fluid) or nil,
        ground = #(L.grounds or {}) > 0 and {item = o.ground_item, entity = o.ground} or nil, grounds = #(L.grounds or {}) > 0 and L.grounds or nil},
      cells = {L.machine.position}, machines = {F.machine}, recipes = {F.recipe},
      outputs = not goal.fluid.stages and {{inserter = L.inserter.position, chest = L.chest}} or {}, area = L.area, boxes = M.layout_boxes(L, o), kit = kit}
    -- (`final` false, not nil, for a stage that isn't the last: `x and false or nil` is nil, and only a stage that says so is counted as the product's.)
    if goal.fluid.stages then b.fluid.final = false
    elseif goal.fluid.nets then b.fluid.final = true end -- (one machine with nets: it is the product's)
    return b
  end

  -- The block of one further machine of a row (slot `k`) from its branch layout `L`: a block of its own, sharing slot 1's pump
  -- record, unit bindings and owner removals, so everything that works on one block works on it.
  local function slot_block_of(goal, L, block, o, k)
    local F1, kit = block.fluid, goal.kit
    F1.removed = F1.removed or {}
    -- (A stage of a chain: its own machine, recipe and fluid, the pipe it is fed by from the stage before, and the one it feeds.)
    local st = (o.link_in or (o.graph and o.branch)) and goal.fluid.stages[k - 1] or nil
    -- (A graph's stage is fed by the stage and output its `link_src` names; a chain's by the stage before. A further machine of a stage's row, `branch_of`,
    -- is fed from the net the first one is on: the same source, so the same feed record, and the first one's well, if it has one.)
    local hdr = st and st.branch_of and M.slot_blocks(block)[st.branch_of].fluid or nil
    local from = st and (st.link_src and st.link_src.stage or (not hdr and k - 1)) or nil
    local upstream = from and M.slot_blocks(block)[from].fluid or nil
    local up_link = upstream and (st.link_src and upstream.link_outs[st.link_src.fluid] or upstream.link_out)
    local feed
    if hdr then
      feed = hdr.feed and {from = hdr.feed.from, x = hdr.feed.x, y = hdr.feed.y, live = hdr.feed.live, fluid = st.fluid} or nil
    elseif st then
      feed = {from = from, x = L.link_in.x, y = L.link_in.y, live = up_link.live, fluid = st.fluid}
    end
    return {fluid = {fluid = st and st.fluid or F1.fluid, netid = st and st.sid and (st.sid .. ":" .. st.fluid) or nil, field = hdr and hdr.field or nil, pump = F1.pump, pipe = F1.pipe, pipes = L.pipes, machine = {item = st and st.machine_item or F1.machine.item,
        entity = st and st.machine or F1.machine.entity,
        position = L.machine.position, direction = L.machine.direction}, recipe = st and st.recipe or F1.recipe, box = L.box, live = L.live, port = L.port,
        feed = feed,
        link_out = L.link_out, link_outs = L.link_outs, stage = st and k or nil,
        inserter = {item = kit.inserter, position = L.inserter.position, direction = L.inserter.direction}, chest = L.chest,
        pole = L.pole, line = L.line, home = F1.home, units = F1.units, removed = F1.removed, slot = k,
        inputs = inputs_of(L, goal, kit, st and st.items or nil), outlet = outlet_of(L, goal, o, st),
        -- (Its own ground item and entity when it has pairs: the first slot may have none, and then F1.ground is nil.)
        ground = #(L.grounds or {}) > 0 and {item = o.ground_item, entity = o.ground} or F1.ground, grounds = #(L.grounds or {}) > 0 and L.grounds or nil},
      cells = {L.machine.position}, machines = {st and st.machine or F1.machine.entity}, recipes = {st and st.recipe or F1.recipe},
      outputs = (not st or (st.link_out == nil and st.link_outs == nil)) and {{inserter = L.inserter.position, chest = L.chest}} or {}, area = L.area, boxes = M.layout_boxes(L, o), kit = kit}
  end

  local function slot_block(goal, L, block, o, k)
    local sb = slot_block_of(goal, L, block, o, k)
    local st = (o.link_in or (o.graph and o.branch)) and goal.fluid.stages[k - 1] or nil
    -- (`final` is false or true, never nil, for a stage of a chain: a stage that isn't the last must not be counted as the product's.)
    if st then sb.fluid.final = st.link_out == nil and st.link_outs == nil end
    return sb
  end

  -- The block of a net of a machine already placed (a graph's second input, a merge): only its pipes, pairs and, for a pumped one, its
  -- pump; the machine it feeds is the one of slot `net.stage`, whose inserter, chest and other records it carries so the functions that read
  -- any slot's find the same parts (a part standing at one spot has one unit binding, shared).
  local function net_slot_block(goal, L, block, o, k, net)
    local slots = M.slot_blocks(block)
    local F1 = block.fluid
    local cons = slots[net.stage].fluid
    local up = net.from and slots[net.from.stage].fluid or nil
    local fo = up and up.link_outs and up.link_outs[net.fluid]
    return {fluid = {fluid = net.fluid, pump = net.kind == "pump" and {item = net.pump_item, entity = net.pump_entity, position = L.pump.position, direction = L.pump.direction} or F1.pump,
        pipe = F1.pipe, pipes = L.pipes, machine = cons.machine, recipe = cons.recipe, box = L.box, live = L.live, port = L.port,
        inserter = cons.inserter, chest = cons.chest,
        feed = fo and {from = net.from.stage, x = fo.x, y = fo.y, live = fo.live, fluid = net.fluid} or nil,
        own_pump = net.kind == "pump" or nil, net_only = true, join = net.kind == "join" or nil, final = false, stage = net.stage,
        netid = net.kind ~= "pump" and net.sid and (net.sid .. ":" .. net.fluid) or nil,
        home = F1.home, units = F1.units, removed = F1.removed, slot = k,
        ground = #(L.grounds or {}) > 0 and {item = o.ground_item, entity = o.ground} or F1.ground, grounds = #(L.grounds or {}) > 0 and L.grounds or nil},
      cells = {}, machines = {}, recipes = {}, outputs = {}, area = L.area, boxes = M.layout_boxes(L, o), kit = goal.kit}
  end

  M.slot_block = slot_block -- (tests build a slot from a layout by script)

  -- The tiles a branch may start its route from: the header (the pump's pipes and the branches so far), nearest the first
  -- machine's port first, at most BRANCH_STARTS of them; and the tiles it may never take: every machine's connection targets
  -- (a pipe there would join a port that isn't the one fed), which the layout's boxes don't cover.
  local BRANCH_STARTS = 8

  local BRANCH_STARTS_GRAPH = 12 -- header tiles a graph's row machine may branch from

  local function branch_options(block, o)
    local F1 = block.fluid
    local tiles, seen = {}, {}
    local function add(list)
      for _, p in ipairs(list) do
        local k = key(p.x, p.y)
        if not seen[k] then seen[k] = true; tiles[#tiles + 1] = {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5} end
      end
    end
    add(F1.pipes)
    for _, rb in ipairs(block.row or {}) do add(rb.fluid.pipes) end
    local port = F1.port
    table.sort(tiles, function(a, c)
      local da, dc = (a.x - port.x) ^ 2 + (a.y - port.y) ^ 2, (c.x - port.x) ^ 2 + (c.y - port.y) ^ 2
      if da ~= dc then return da < dc end
      if a.x ~= c.x then return a.x < c.x end
      return a.y < c.y
    end)
    local starts = {}
    for i = 1, math.min(BRANCH_STARTS, #tiles) do starts[i] = tiles[i] end
    local header = {}
    for k in pairs(seen) do header[k] = true end
    -- (The pairs' lanes the layout has so far: a compatible end of a new pair on one of their lines would steal a mate.)
    local lanes = {}
    for _, F in ipairs(M.fluids(block)) do
      for _, g in ipairs(F.grounds or {}) do lanes[#lanes + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}} end
    end
    local blocked = {}
    local function targets(F)
      for _, i in ipairs(box_ids(F.machine.entity)) do
        for _, c in ipairs(connections(F.machine.entity, i, F.machine.position, F.machine.direction)) do blocked[key(c.target.x, c.target.y)] = true end
      end
    end
    targets(F1)
    for _, rb in ipairs(block.row or {}) do targets(rb.fluid) end
    -- (Each machine's own input port tile is where its header connects: only the other slots' routes avoid them, and a route
    -- to a port ends on it by being the target: the tile is let through for the machine it is the port of, by B.)
    return starts, blocked, header, lanes
  end

  -- A layout as publish_clash reads it, from a slot's block (what the block keeps is the same parts under other names).
  local function layout_of(sb, first)
    local F = sb.fluid
    local inputs = {}
    for i, inp in ipairs(F.inputs or {}) do inputs[i] = {inserter = inp.inserter.position, chest = inp.chest} end
    return {pump = (first or F.own_pump) and F.pump or nil, pipes = F.pipes, grounds = F.grounds, machine = F.machine, inserter = F.inserter, chest = F.chest, pole = F.pole,
      line = F.line, inputs = inputs, area = sb.area, outlet = F.outlet, pump_pole = F.pump_pole, pump_line = F.pump_line, net_only = F.net_only}
  end

  -- The tiles a later machine's route may not take: the machines' connection targets so far (a pipe there would
  -- join a port that isn't the one fed; the tile outside the output port the next pipe starts on is the exception) and every tile on or beside a
  -- pipe or an underground end of the line so far (a pipe beside another net's would join it). Keys.
  local function chain_blocked(block, link)
    local set = {}
    local function around(p)
      for _, v in ipairs({{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do set[key(p.x + v[1], p.y + v[2])] = true end
    end
    for _, sb in ipairs(M.slot_blocks(block)) do
      local F = sb.fluid
      for _, p in ipairs(F.pipes) do around(p) end
      for _, g in ipairs(F.grounds or {}) do around(g.a) around(g.b) end
    end
    for _, sb in ipairs(M.slot_blocks(block)) do
      local F = sb.fluid
      for _, i in ipairs(box_ids(F.machine.entity)) do
        for _, c in ipairs(connections(F.machine.entity, i, F.machine.position, F.machine.direction)) do
          local k = key(c.target.x, c.target.y)
          if k ~= key(link.x, link.y) then set[k] = true end
        end
      end
      for _, t in ipairs(F.outlet and F.outlet.targets or {}) do set[key(t.x, t.y)] = true end
    end
    return set
  end

  -- The tiles a graph's next search keeps off (a graph is several nets that never touch but where a merge says so), as three sets of keys
  -- (`o.blocked`, `o.near_pipes`, `o.keep`):
  --   near_pipes: every tile on or beside a pipe or an underground end of the layout so far (but the nets of the slots in `join`, the net a merge
  --     ends on, which it may touch anywhere). Never exempt: a route's own start and end tiles can't be beside another net's pipe either, and a
  --     machine's port tile or a link-out tile beside one is no spot for it.
  --   ports: every tile of every placed machine's connections and the four tiles round it, but those of the ports `exempt` names (the route's own
  --     start and end: the tile only, not what is round it).
  --   keep: the ports' tiles and their ring (the exempt ports' own tile still): what no part (machine, inserter, chest, pole, pump) may take, so
  --     the nets still to come have their ends.
  -- blocked = near_pipes + ports: what a route may not take.
  local V4 = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}}

  local function around_xy(into, x, y, ring)
    local fx, fy = math.floor(x), math.floor(y)
    into[fx .. "," .. fy] = true
    if ring then
      into[(fx + 1) .. "," .. fy] = true
      into[(fx - 1) .. "," .. fy] = true
      into[fx .. "," .. (fy + 1)] = true
      into[fx .. "," .. (fy - 1)] = true
    end
  end

  local function around(into, p, ring) around_xy(into, p.x, p.y, ring) end

  -- One slot's share of the sets, added to `acc` ({pipes, ports, keep, gap}): a call of the search does one slot, so none is long.
  local function graph_sets_slot(acc, i, sb, exempt, join, sub)
    local pipes, ports, keep, gap, core = acc.pipes, acc.ports, acc.keep, acc.gap, acc.core
      local F = sb.fluid
      if (not sub or sub == 1) and not (join and join[i]) then
        -- (Twenty pipes a call at most: with `sub`, the place is kept in acc.pc and the call says it isn't done.)
        local from = sub and acc.pc or 1
        local to = sub and math.min(#F.pipes, from + 19) or #F.pipes
        for pi = from, to do around(pipes, F.pipes[pi], true) end
        if sub and to < #F.pipes then acc.pc = to + 1 return false end
        acc.pc = nil
        for _, g in ipairs(F.grounds or {}) do
          -- (An end of a pair connects only on its normal side, the tile its own route runs on: its tile, and that tile's ring, are the net's; the tiles beside the end
          -- itself are no part of the net, so a line may stand there.)
          around(pipes, g.a, false) around(pipes, g.b, false)
          local dx, dy = g.b.x - g.a.x, g.b.y - g.a.y
          local sx, sy = (dx > 0 and 1) or (dx < 0 and -1) or 0, (dy > 0 and 1) or (dy < 0 and -1) or 0
          around(pipes, {x = g.a.x - sx, y = g.a.y - sy}, true)
          around(pipes, {x = g.b.x + sx, y = g.b.y + sy}, true)
        end
      end
      if (not sub or sub == 2) and not F.net_only then
        -- (Two of the machine's fluid boxes a call: with `sub`, the place is kept in acc.pc and the call says it isn't done.)
        local ids = box_ids(F.machine.entity)
        local from = sub and acc.pc or 1
        local to = sub and math.min(#ids, from + 1) or #ids
        for ii = from, to do
          local bi = ids[ii]
          for _, c in ipairs(connections(F.machine.entity, bi, F.machine.position, F.machine.direction)) do
            local own = exempt[key(c.target.x, c.target.y)]
            around(keep, c.target, not own)
            if not own then
              -- (The port's tile and its stub, without their rings: what a pair's end may not stand on.)
              local v0 = VEC[c.toward]
              for n = 0, GRAPH_STUB do core[key(c.target.x + v0[1] * n, c.target.y + v0[2] * n)] = true end
            end
            if not own then
              around(ports, c.target, true)
              -- (A stub straight out from the port, and the ring round it: the net that comes to the port has to be able to arrive, whatever is built or piped
              -- beside it meanwhile.)
              local v = VEC[c.toward]
              for n = 1, GRAPH_STUB do
                local sx, sy = c.target.x + v[1] * n, c.target.y + v[2] * n
                around_xy(ports, sx, sy, true)
                around_xy(keep, sx, sy, true)
              end
            end
          end
        end
        if sub and to < #ids then acc.pc = to + 1 return false end
        acc.pc = nil
      end
      -- (The machine's room and the exits of its links: a call of their own.)
      if (not sub or sub == 3) and not F.net_only then
        for _, t in ipairs(F.outlet and F.outlet.targets or {}) do around(ports, t, true) around(keep, t, true) end
        -- (Room round every machine, `gap`: a machine put later stands two tiles off it, so the lines between them have a corridor to run in; parts and poles may stand in it.)
        local ft = footprint_tiles(F.machine.entity, F.machine.position, F.machine.direction)
        local fx0, fy0, fx1, fy1 = math.huge, math.huge, -math.huge, -math.huge
        for _, t in ipairs(ft) do fx0, fy0, fx1, fy1 = math.min(fx0, t[1]), math.min(fy0, t[2]), math.max(fx1, t[1]), math.max(fy1, t[2]) end
        for x = fx0 - GRAPH_GAP, fx1 + GRAPH_GAP do
          for y = fy0 - GRAPH_GAP, fy1 + GRAPH_GAP do gap[x .. "," .. y] = true end
        end
        -- (The tile a link leaves its port by, and the ring round it: no other net runs beside it, and nothing is built there.)
        for _, l in pairs(F.link_outs or {}) do
          if l.ex and not exempt[key(l.x, l.y)] then
            around(ports, {x = l.ex, y = l.ey}, true)
            around(keep, {x = l.ex, y = l.ey}, true)
          end
        end
      end
  end

  local function graph_sets_finish(acc)
    local blocked = {}
    for k in pairs(acc.pipes) do blocked[k] = true end
    for k in pairs(acc.ports) do blocked[k] = true end
    return blocked, acc.pipes, acc.keep, acc.gap, acc.core
  end

  local function graph_sets(block, exempt, join)
    local acc = {pipes = {}, ports = {}, keep = {}, gap = {}, core = {}}
    for i, sb in ipairs(M.slot_blocks(block)) do graph_sets_slot(acc, i, sb, exempt, join) end
    return graph_sets_finish(acc)
  end

  -- The lanes of the underground pairs the layout has so far (a compatible end of a new pair on one of their lines would steal a mate).
  local function own_lanes(block)
    local lanes = {}
    for _, F in ipairs(M.fluids(block)) do
      for _, g in ipairs(F.grounds or {}) do lanes[#lanes + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}, own = true} end
    end
    return lanes
  end

  -- The options of stage `k` (2 and up) of a chain: its own machine, recipe and fluid; no pump or field; the pipe starts on the tile outside the
  -- output port of the stage before it.
  local function stage_options(rec, goal, home, avoid, k, block)
    local F, kit = goal.fluid, goal.kit
    local st = F.stages[k - 1]
    local o = options(rec, goal, home, avoid)
    o.fluid, o.machine, o.recipe = st.fluid, st.machine, st.recipe
    o.link_outs = st.link_outs
    o.pump, o.field, o.pump_pole, o.tank, o.out_fluid, o.pole, o.supply = nil, nil, nil, nil, nil, nil, nil
    if kit.pole and prototypes.entity[st.machine].electric_energy_source_prototype then
      o.pole = entity_of(kit.pole)
      local okp, sup = pcall(function() return prototypes.entity[o.pole].get_supply_area_distance() end)
      o.supply = math.floor(okp and sup or 2.5)
    end
    o.inputs = st.items and #st.items or 0
    o.link_out = st.link_out
    if st.tank_item then o.tank, o.out_fluid = entity_of(st.tank_item), st.out_fluid end
    if st.link_src then
      local up = M.slot_blocks(block)[st.link_src.stage].fluid
      local l = up.link_outs[st.link_src.fluid]
      o.link_in = {tile = {x = l.x, y = l.y}, from = {x = up.machine.position.x, y = up.machine.position.y}}
      o.exempt_keys = {[key(l.x, l.y)] = true} -- (the sets of tiles are made in the next call: finish_options)
      o.lanes_own = own_lanes(block)
      return o
    end
    if st.branch_of then
      -- A further machine of a stage's row: its pipe starts from the tiles of the net the first one is on (the pipes of every slot of that net, merges and earlier
      -- branches too), the same net, so none of its tiles is kept off it.
      local slots = M.slot_blocks(block)
      local hs = slots[st.branch_of].fluid
      local join, tiles, header, ex = {}, {}, {}, {}
      for i, sb in ipairs(slots) do
        local F = sb.fluid
        if F.netid and F.netid == hs.netid and F.pipes then
          join[i] = true
          for _, p in ipairs(F.pipes) do
            local pk = key(p.x, p.y)
            if not header[pk] then header[pk] = true; tiles[#tiles + 1] = {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5} end
          end
          if F.feed then ex[key(F.feed.x, F.feed.y)] = true end
          if F.port then ex[key(F.port.x, F.port.y)] = true end
        end
      end
      -- (Starts spread along the net, in the order its pipes run, and only tiles a few tiles from every machine: beside the machines it is all ports, stubs and
      -- parts, and a machine put there could not be reached. The first tiles, nearest the machine, only when none is further.)
      local boxes = {}
      for _, sb in ipairs(slots) do
        local F = sb.fluid
        if not F.net_only then
          local ft = footprint_tiles(F.machine.entity, F.machine.position, F.machine.direction)
          local x0, y0, x1, y1 = math.huge, math.huge, -math.huge, -math.huge
          for _, t in ipairs(ft) do x0, y0, x1, y1 = math.min(x0, t[1]), math.min(y0, t[2]), math.max(x1, t[1]), math.max(y1, t[2]) end
          boxes[#boxes + 1] = {x0, y0, x1, y1}
        end
      end
      local function clear_of_machines(t, margin)
        local tx, ty = math.floor(t.x), math.floor(t.y)
        for _, b in ipairs(boxes) do
          local dx = math.max(b[1] - tx, 0, tx - b[3])
          local dy = math.max(b[2] - ty, 0, ty - b[4])
          if math.max(dx, dy) < margin then return false end
        end
        return true
      end
      for _, t in ipairs(tiles) do t.far = clear_of_machines(t, 4) end
      -- (The starts themselves are chosen once the sets of tiles are made: a header tile with no free tile beside it can't be left from.)
      local starts = {}
      o.exempt_keys, o.join_slots = ex, join
      o.branch = {starts = starts, cand = tiles, header = header, lanes = own_lanes(block)}
      o.lanes_own = o.branch.lanes
      return o
    end
    local up = M.slot_blocks(block)[k - 1].fluid
    o.link_in = {tile = {x = up.link_out.x, y = up.link_out.y}, from = {x = up.machine.position.x, y = up.machine.position.y}}
    o.blocked = chain_blocked(block, up.link_out)
    return o
  end

  -- The options of net `ni` of a graph (a second input of a machine, a merge), placed after every machine: the consumer is `fixed` where it
  -- is planned. A pumped net looks for a shore near the consumer; a link starts on the tile outside its producer's output port; a merge
  -- starts there too and ends on a free tile beside the net it joins (`o.join.ends`, nearest first), which it may touch anywhere.
  -- Nil and why when a merge has no tile to end on.
  local function net_options(rec, goal, home, avoid, block, ni)
    local net = goal.fluid.nets[ni]
    local slots = M.slot_blocks(block)
    local cons = slots[net.stage].fluid
    local o = options(rec, goal, home, avoid)
    o.fluid, o.machine, o.recipe = net.fluid, cons.machine.entity, cons.recipe
    o.field, o.pump_pole, o.tank, o.out_fluid, o.link_out, o.link_outs, o.pole, o.supply, o.inputs, o.pump = nil, nil, nil, nil, nil, nil, nil, nil, 0, nil
    o.graph = true
    -- (A net may cross the others under them: the pairs' ends are kept off every port's tiles by `keep`, and the lanes of the layout's own pairs so far
    -- are kept clear like another goal's, `lanes_own`.)
    o.lanes_own = own_lanes(block)
    o.fixed = {position = {x = cons.machine.position.x, y = cons.machine.position.y}, direction = cons.machine.direction}
    o.home = {x = cons.machine.position.x, y = cons.machine.position.y}
    -- (The consumer's own port for this fluid: where this net ends, exempt from the tiles kept clear round every port.)
    local exempt = {}
    local sbox = bound_box(cons.machine.entity, net.fluid, cons.recipe)
    for _, c in ipairs(sbox and connections(cons.machine.entity, sbox, cons.machine.position, cons.machine.direction) or {}) do
      exempt[key(c.target.x, c.target.y)] = true
    end
    if net.kind == "pump" then
      o.pump = net.pump_entity
      o.exempt_keys = exempt
      return o
    end
    local up = slots[net.from.stage].fluid
    local l = up.link_outs[net.fluid]
    o.link_in = {tile = {x = l.x, y = l.y}, from = {x = up.machine.position.x, y = up.machine.position.y}}
    if net.kind == "link" then
      exempt[key(l.x, l.y)] = true
      o.exempt_keys = exempt
      return o
    end
    local netid = net.sid .. ":" .. net.fluid
    -- A merge: the nets of the consumer's input of this fluid (its own slot's pipes, or an earlier link net's) are joined, wherever the route touches them.
    local join = {}
    local pipes = {}
    for i, sb in ipairs(slots) do
      local F = sb.fluid
      if F.netid == netid and F.pipes then
        join[i] = true
        for _, p in ipairs(F.pipes) do pipes[#pipes + 1] = p end
        o.join_port = o.join_port or F.port
      end
    end
    -- (The merge's end tiles are found with the sets of tiles, in the next call: finish_options.)
    local pl = {}
    for _, p in ipairs(pipes) do pl[#pl + 1] = {x = p.x, y = p.y} end
    -- (The ends of the net that is joined are the same net's: its source tile and the consumer's port tile are exempt from the rings round ports, so a merge may
    -- end beside them.)
    local ex = {[key(l.x, l.y)] = true}
    for i in pairs(join) do
      local F = slots[i].fluid
      if F.feed then ex[key(F.feed.x, F.feed.y)] = true end
      if F.port then ex[key(F.port.x, F.port.y)] = true end
    end
    o.exempt_keys, o.join_slots, o.join_pipes = ex, join, pl
    o.join_text = net.fluid .. " net of the " .. cons.machine.entity .. " at " .. serpent.line(util.pos(cons.machine.position))
    return o
  end

  -- The second half of a graph search's options (a call of its own: the sets read every slot of the layout): the tiles kept off, and for a merge the
  -- tiles beside the net it joins, nearest the producer's port first, each asked of the reservations only when it is looked at. Nil and why when a
  -- merge has no tile to end on.
  -- (`stage` "cand": only the tiles beside the net a merge joins, sorted, kept in `o.join_cand`; "ends": the rest, from them; nil: both.)
  local function finish_options(block, o, stage)
    if not o.blocked then o.blocked, o.near_pipes, o.keep, o.gap, o.core = graph_sets(block, o.exempt_keys, o.join_slots) end
    o.exempt_keys = nil
    if o.join_pipes then
      local l = o.link_in.tile
      if stage == "cand" then
        -- (In calls of forty pipes: the net's own tiles, then the tiles beside them, then the sort; true when the list is made.)
        local J = o.jc
        if not J then J = {phase = 1, i = 1, own = {}, seen = {}, cand = {}}; o.jc = J end
        local pipes = o.join_pipes
        local last = math.min(#pipes, J.i + 39)
        if J.phase == 1 then
          for pi = J.i, last do local p = pipes[pi] J.own[key(p.x, p.y)] = true end
        elseif J.phase == 2 then
          for pi = J.i, last do
            local p = pipes[pi]
            for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do
              local x, y = p.x + v[1], p.y + v[2]
              local k = key(x, y)
              if not J.own[k] and not J.seen[k] and not o.blocked[k] then
                J.seen[k] = true
                J.cand[#J.cand + 1] = {x = math.floor(x) + 0.5, y = math.floor(y) + 0.5, d = (x - l.x) ^ 2 + (y - l.y) ^ 2}
              end
            end
          end
        else
          table.sort(J.cand, function(a, b)
            if a.d ~= b.d then return a.d < b.d end
            if a.x ~= b.x then return a.x < b.x end
            return a.y < b.y
          end)
          o.join_cand, o.jc = J.cand, nil
          return true
        end
        if last >= #pipes then J.phase, J.i = J.phase + 1, 1 else J.i = last + 1 end
        return false
      end
      if stage == nil then
        -- (All at once, as before: the same steps, run to their end.)
        while not finish_options(block, o, "cand") do end
      end
      local cand = o.join_cand
      o.join_cand = nil
      local ends = {}
      for _, c in ipairs(cand) do
        if #ends < JOIN_ENDS and not inside_any(c, o.avoid) then ends[#ends + 1] = {x = c.x, y = c.y} end
      end
      if #ends == 0 then return nil, "no free tile beside the " .. o.join_text .. " to join" end
      o.join = {ends = ends, port = o.join_port}
      o.join_pipes, o.join_slots, o.join_text = nil, nil, nil
    end
    o.join_slots = nil
    return o
  end

  -- Starts the search for stage `k` of the chain of goal `goal` (the stages before it in `block`): its pipe starts where the one before gives its
  -- fluid out, the layout so far kept clear of. The same stepped search, `S.row = {chain = true}` saying whose stage it is.
  local function start_stage_now(rec, goal, home, avoid, block, k)
    local av = type(avoid) == "function" and avoid(grown_box(block.area, 40)) or avoid
    local o = stage_options(rec, goal, home, av, k, block)
    local list = {table.unpack(o.avoid or {})}
    for _, bx in ipairs(block.boxes) do list[#list + 1] = bx end
    o.avoid = list
    goal.fluid_search = {stage = "begin2", o = o, row = {block = block, k = k, chain = true}, steps = 0, work = 0}
    return nil
  end

  -- Starts the search for net `ni` of the graph of goal `goal` (slot `k` of its block, after every machine): the same stepped search with the
  -- consumer `fixed`, `S.row.net` saying whose it is. A merge with no tile to end on fails at once, named.
  local function start_net_now(rec, goal, home, avoid, block, k, ni)
    local av = type(avoid) == "function" and avoid(grown_box(block.area, 40)) or avoid
    local list = {table.unpack(av or {})}
    for _, bx in ipairs(block.boxes) do list[#list + 1] = bx end
    local o, why = net_options(rec, goal, home, list, block, ni)
    if not o then
      goal.fluid_search = {stage = "fail", code = "NO_PIPE_ROUTE", why = why, o = {}, row = {block = block, k = k, net = true, ni = ni}, steps = 0, work = 0}
      return nil
    end
    goal.fluid_search = {stage = "begin2", o = o, row = {block = block, k = k, net = true, ni = ni}, steps = 0, work = 0}
    return nil
  end

  -- (The options of a stage or a net read the whole layout so far: that is a call of its own, so the call that finished the machine before
  -- only records what comes next, `stage = "begin"`, and M.step makes the search in the following one.)
  local function start_stage(rec, goal, home, avoid, block, k)
    goal.fluid_search = {stage = "begin", what = "stage", block = block, k = k, o = {}, steps = 0, work = 0}
    return nil
  end

  local function start_net(rec, goal, home, avoid, block, k, ni)
    goal.fluid_search = {stage = "begin", what = "net", block = block, k = k, ni = ni, o = {}, steps = 0, work = 0}
    return nil
  end

  -- Starts the search for machine `k` of the row of goal `goal` (whose slot 1 and the slots so far are in `block`): the first
  -- block's header as the places to route from, the layout so far kept clear of. Its state is the goal's `fluid_search`, the
  -- same stepped search as the first machine's, with `S.row` saying whose branch it is. Returns nil (the search goes on).
  local function start_branch(rec, goal, home, avoid, block, k)
    local av = type(avoid) == "function" and avoid(grown_box(block.area, 40)) or avoid
    local o = options(rec, goal, home, av)
    local list = {table.unpack(o.avoid or {})}
    for _, bx in ipairs(block.boxes) do list[#list + 1] = bx end
    o.avoid = list
    local starts, blocked, header, lanes = branch_options(block, o)
    o.branch = {starts = starts, blocked = blocked, header = header, lanes = lanes}
    local S = M.begin(o)
    S.prep = 1
    S.row = {block = block, k = k}
    goal.fluid_search = S
    return nil
  end

  -- The row is whole: the first block's lists hold every machine, in slot order (what the rest of the mod reads of a block:
  -- the machines, outputs, boxes the goal keeps clear and its area).
  local function finish_row(block)
    local x0, y0, x1, y1 = block.area.left_top.x, block.area.left_top.y, block.area.right_bottom.x, block.area.right_bottom.y
    for _, rb in ipairs(block.row) do
      block.cells[#block.cells + 1] = rb.cells[1]
      block.machines[#block.machines + 1] = rb.machines[1]
      block.recipes[#block.recipes + 1] = rb.recipes[1]
      if rb.outputs[1] then block.outputs[#block.outputs + 1] = rb.outputs[1] end
      x0, y0 = math.min(x0, rb.area.left_top.x), math.min(y0, rb.area.left_top.y)
      x1, y1 = math.max(x1, rb.area.right_bottom.x), math.max(y1, rb.area.right_bottom.y)
    end
    block.area = box(x0, y0, x1, y1)
    return block
  end

  -- Work units one slot's check takes of the call's share (the claims and lanes near it, its boxes against the others', the map).
  local VALIDATE_COST = 4

  -- One call of the row's final check (goal.fluid_search with stage "validate"): slot `S.i` against what is reserved now, then the
  -- next, the layout revision of the surface (`C.layout_rev`) kept: if it moved since the last call (another goal committed or
  -- changed) the check starts again from the first slot; once every slot has passed under one revision the row is committed in that
  -- same call. A clash plans the row again (the first slot too: what it was planned beside may be taken), a few times at most.
  local function validate_step(rec, goal, avoid, C, S, ctx, work)
    local e = rec.entity
    if work < VALIDATE_COST then return nil end
    local block = S.row.block
    local slots = M.slot_blocks(block)
    local rev = C.layout_rev and C.layout_rev(e.surface.name) or 0
    if S.rev ~= rev then S.rev, S.i, S.vp, S.vs = rev, 1, nil, nil end
    if S.i > #slots then
      goal.fluid_search, goal.row_retries = nil, nil
      goal.fluid_cache = nil
      return finish_row(block)
    end
    -- (What others reserve near the slot, read now: the runtime keeps nothing a decision depends on, so a loaded game decides as one that
    -- was not saved. Towers and the build order's plans change without the revision moving: they are read each call.)
    -- (A slot is checked in parts, a call each, as a found route's layout is: the reservations, the claims read, the claims compared, the map.)
    -- (A row of one machine's lines, not a graph's: the whole check in one call, as it was.)
    local graph = S.o.graph
    local vp = graph and (S.vp or 1) or nil
    local fresh = (vp == nil or vp == 1) and (type(avoid) == "function" and avoid(near_box(slots[S.i].area)) or avoid) or nil
    -- (Each slot as its own machine's options: a chain's stages differ in machine and tank, and the last search's options are the last stage's.)
    local F = slots[S.i].fluid
    local ov = setmetatable({machine = F.machine.entity, pump = F.own_pump and F.pump.entity or block.fluid.pump.entity, tank = F.outlet and F.outlet.entity or false}, {__index = S.o})
    -- (The options have a metatable, which the save doesn't keep: they are made again each call, what a part hands the next is kept in the state.)
    S.vs = S.vs or {}
    local ps = {o = ov, cl_list = S.vs.cl_list}
    local clash = publish_clash(ps, ctx, layout_of(slots[S.i], S.i == 1), fresh, vp)
    S.vs.cl_list = ps.cl_list
    if clash then
      goal.fluid_search = nil
      goal.row_retries = (goal.row_retries or 0) + 1
      if goal.row_retries > 4 then
        goal.row_retries = nil
        return nil, "NO_FLUID_SITE", "the room for the row of " .. (goal.fluid.count or 1) .. " " .. goal.fluid.machine .. " was taken by other goals each time it was planned"
      end
      return nil
    end
    if vp and vp < 4 then S.vp = vp + 1 return nil end
    S.vp, S.vs = nil, nil
    S.i = S.i + 1
    return nil
  end

  -- One share of the search for a goal's layout (a call a tick in play, `goal.fluid_search` its plain-data state, one
  -- goal and owner a tick: util.turn): the block (kept by the caller in goal.block) once it's chosen, nil while it goes
  -- on, or nil, a code and why when it can't be built. `avoid`: the areas other goals keep clear (or a function giving
  -- them, called when needed, and again as the layout is published). `C` is cells.lua (power lines). `M.clock` (tests)
  -- stands in for game.tick in the turn.
  local function o_graph_done(S)
    if S.o and S.o.graph and not S.done_noted then S.done_noted = true return true end
    return false
  end

  shared.BRANCH_STARTS_GRAPH = BRANCH_STARTS_GRAPH
  shared.add_ground = add_ground
  shared.block_of = block_of
  shared.finish_options = finish_options
  shared.graph_sets_finish = graph_sets_finish
  shared.graph_sets_slot = graph_sets_slot
  shared.net_slot_block = net_slot_block
  shared.o_graph_done = o_graph_done
  shared.options = options
  shared.power_from = power_from
  shared.slot_block = slot_block
  shared.start_branch = start_branch
  shared.start_net = start_net
  shared.start_net_now = start_net_now
  shared.start_stage = start_stage
  shared.start_stage_now = start_stage_now
  shared.validate_step = validate_step
end

return P
