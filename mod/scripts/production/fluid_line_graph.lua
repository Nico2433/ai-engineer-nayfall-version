-- What a layout's next search keeps off: the tiles of a chain so far, a graph's sets of keys, the lanes of its underground pairs.
-- Part of fluid_line (facade): shared with fluid_line_layout and fluid_line_place by init(M, shared).
local P = {}

function P.init(M, shared)
  local GRAPH_GAP = shared.GRAPH_GAP
  local GRAPH_STUB = shared.GRAPH_STUB
  local VEC = shared.VEC
  local box_ids = shared.box_ids
  local connections = shared.connections
  local footprint_tiles = shared.footprint_tiles
  local key = shared.key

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

  shared.chain_blocked = chain_blocked
  shared.graph_sets = graph_sets
  shared.graph_sets_finish = graph_sets_finish
  shared.graph_sets_slot = graph_sets_slot
  shared.own_lanes = own_lanes
end

return P
