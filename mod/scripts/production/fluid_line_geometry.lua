-- Fluid-line geometry: port boxes, connections, underground pairs, the BFS route and the shore's pump spots.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local layout = require("scripts.core.layout")
local plan = require("scripts.knowledge.plan")
local site = require("scripts.production.site")
local compat = require("scripts.compat.loader")

local P = {}

function P.init(M, shared)
  local MAX_PUMPS = 12

  local MAX_NET_PUMPS = 5 -- pump spots tried for a net of a machine already placed

  local MAX_SHORE_TILES = 2000

  local SHORE_RADII = {16, 32, 64, 128, 256}

  local MACHINE_REACH = 8 -- tiles from the pump (each way) a machine's center may be

  local MAX_MACHINES = 400 -- machine spots checked per pump

  -- (Which turns of its machines a graph's search may use, by variant: the first uses all four.)
  local VARIANT_DIRS = {{0, 2}, {1, 3}, {0, 1}, {2, 3}, {0, 3}, {1, 2}}

  local GRAPH_REACH = 18 -- a graph's machines are put this far (each way) from the machine they are fed by: the others stand round it

  local GRAPH_MACHINES = 1800 -- machine spots checked per feeding machine in a graph

  local MAX_ROUTES = 40

  local MAX_NODES = 1200

  local WINDOW = 16 -- tiles from the pump (each way) a route may run

  local GRAPH_WORK = 0.6 -- share of a step's work a graph goal's step takes

  local FIXED_MARGIN = 8 -- tiles round a placed machine a net's window takes in

  local GRAPH_STUB = 3 -- tiles kept clear straight out from each port of a graph's machines

  local GRAPH_GAP = 3 -- tiles of room kept round every machine of a graph

  local MAX_BANS = 12 -- jumps struck out of a search whose pairs met their own tiles

  local BFS_SPINS = 30 -- buckets and stale entries a graph's search passes in a call

  local BFS_JUMPS = 10 -- the jump probes of a graph's search a call (each asks the layout's reservations, in Lua)

  local BFS_ENGINE_ALL = 10 -- the same for any other line (with none, a route call of a line of one machine took 3.2 ms in row-many)

  local BFS_ENGINE = 3 -- map questions a graph route's call asks before it ends (each can take a tenth of a millisecond)

  local GRAPH_PREPS = 7 -- units of machine-spot work a graph's call does (a spot is 1, a no-spot 3, each map question 4)

  local GRAPH_WINDOW = 24 -- tiles from a graph machine's feeder a route may run

  local JOIN_ENDS = 3 -- tiles beside a net a merge may end on (nearest the producer's port)

  -- Directions 0-3 (north, east, south, west) as unit vectors; y grows southward.
  local VEC = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

  local function rot(x, y, dir)
    for _ = 1, dir % 4 do x, y = -y, x end
    return x, y
  end

  local function key(x, y) return math.floor(x) .. "," .. math.floor(y) end

  M.dir = util.direction_arg -- (0-3 to a defines.direction, for tests building a layout by script)

  local function center(x, y) return {x = math.floor(x) + 0.5, y = math.floor(y) + 0.5} end

  local box = geometry.box

  local function inside_any(p, list)
    for _, a in ipairs(list) do
      if p.x > a.left_top.x and p.x < a.right_bottom.x and p.y > a.left_top.y and p.y < a.right_bottom.y then return true end
    end
    return false
  end

  local function overlaps_any(b, list)
    for _, a in ipairs(list) do if site.overlaps(b, a) then return true end end
    return false
  end

  -- Whether `name` at p facing dir stays warm here: nothing freezes, a heat source reaches it, or a compat pack heats it.
  local function warm(surface, name, p, dir)
    local proto = prototypes.entity[name]
    if not site.needs_heat(surface, proto) then return true end
    return site.warm(surface, name, p, dir or 0) or compat.heats(surface, name, p)
  end

  M.warm = warm

  -- The tiles a building covers at p facing dir: {x, y} tile coordinates (top-left corners).
  local DIMS = {}

  local function footprint_tiles(name, p, dir)
    local d = DIMS[name]
    if not d then
      local proto = prototypes.entity[name]
      d = {proto.tile_width or 1, proto.tile_height or 1}
      DIMS[name] = d
    end
    local w, h = d[1], d[2]
    if dir == 1 or dir == 3 then w, h = h, w end
    local out = {}
    local x0, y0 = math.floor(p.x - w / 2 + 0.01), math.floor(p.y - h / 2 + 0.01)
    for x = x0, x0 + w - 1 do
      for y = y0, y0 + h - 1 do out[#out + 1] = {x, y} end
    end
    return out, w, h
  end

  -- The normal pipe connections of fluid box `index` of `name` at p facing dir: {{port = tile center inside the
  -- building, target = the tile a connecting entity stands on, toward = 0-3}}. The prototype is read once per box and
  -- direction (the offsets, kept in CONN: prototypes only, the same everywhere).
  local CONN = {}

  -- (A machine's fluid boxes as plain data, read from the prototype: `{index, conns = {{direction, positions}}}`, a box at a time as it is asked for,
  -- all four directions from one read. Reading a box's connections through the API is slow the first time.)
  local FBD = {}

  local function fb_box(name, index)
    local d = FBD[name]
    if not d then d = {list = prototypes.entity[name].fluidbox_prototypes or {}, boxes = {}}; FBD[name] = d end
    local box = d.boxes[index]
    if box == nil then
      box = false
      for i, b in ipairs(d.list) do
        if (b.index or i) == index then
          local conns = {}
          for _, c in ipairs(b.pipe_connections or {}) do
            if (c.connection_type or "normal") == "normal" and c.direction then
              local list
              if c.positions then
                list = {}
                for k, pos in ipairs(c.positions) do list[k] = {pos.x or pos[1], pos.y or pos[2]} end
              end
              conns[#conns + 1] = {direction = c.direction, positions = list}
            end
          end
          box = {index = index, conns = conns}
          break
        end
      end
      d.boxes[index] = box
    end
    return box or nil
  end

  local function connections(name, index, p, dir)
    local k = name .. "|" .. index .. "|" .. dir
    local rel = CONN[k]
    if not rel then
      rel = {}
      local fb = fb_box(name, index)
      for _, c in ipairs(fb and fb.conns or {}) do
        local list = c.positions
        local pos = list and (list[dir + 1] or list[1])
        local px, py
        px, py = pos and pos[1] or 0, pos and pos[2] or 0
        if not (list and list[dir + 1]) then px, py = rot(px, py, dir) end
        rel[#rel + 1] = {px = px, py = py, toward = (math.floor(c.direction / 4) + dir) % 4}
      end
      CONN[k] = rel
    end
    local out = {}
    for i, r in ipairs(rel) do
      local port = {x = p.x + r.px, y = p.y + r.py}
      out[i] = {port = port, target = center(port.x + VEC[r.toward][1], port.y + VEC[r.toward][2]), toward = r.toward}
    end
    return out
  end

  M.connections = connections

  -- The input box (an index) of machine `name` that takes `fluid`: a box filtered to it first, else the first
  -- unfiltered input box (a recipe's fluid goes into the first box that fits it).
  -- With `recipe` (a recipe prototype's name) the box is the one the recipe's order and explicit fluidbox_index
  -- give the fluid (plan.bind_boxes); without, the rule above.
  local function input_box(name, fluid, recipe)
    local proto = prototypes.entity[name]
    local rp = recipe and prototypes.recipe[recipe]
    local fl = rp and plan.recipe_fluids(rp)
    if fl then
      local bound = plan.bind_boxes(plan.proto_boxes(proto), fl)
      if not bound then return nil end
      -- (Second result: the live box index, the place among the boxes the recipe uses: see plan.live_order.)
      local live
      for k, e in ipairs(plan.live_order(bound)) do
        if e.kind == "input" and e.name == fluid then live = k end
      end
      return bound.inputs[fluid], live
    end
    local open
    for i, b in ipairs(proto.fluidbox_prototypes or {}) do
      if b.production_type == "input" or b.production_type == "input-output" then
        local f = b.filter
        local fname = f and (type(f) == "string" and f or f.name) or nil
        if fname == fluid then return b.index or i, b.index or i end
        if not fname and not open then open = b.index or i end
      end
    end
    return open, open
  end

  M.input_box = input_box

  -- Every fluid box index of `name`.
  local BOXIDS = {}

  local function box_ids(name)
    if not BOXIDS[name] then
      local out = {}
      for i, b in ipairs(prototypes.entity[name].fluidbox_prototypes or {}) do out[#out + 1] = b.index or i end
      BOXIDS[name] = out
    end
    return BOXIDS[name]
  end

  M.box_ids = box_ids

  -- Underground pipes (docs/plans/fluids-complex.md commit 2). A pipe-to-ground has a normal connection on one side and
  -- an underground one straight opposite, pairing with the nearest compatible endpoint facing back along that line
  -- within `max_underground_distance` tiles (the distance between the two entities: 10 for the vanilla one, and 11
  -- doesn't pair). Read from the prototype once: {index (its box), base (the normal connection's direction, 0-3, at
  -- direction 0), reach, cat (its connection categories: only endpoints of the same ones pair)}.
  local UG = {}

  local function ug_proto(name)
    if not name then return nil end
    local u = UG[name]
    if u == nil then
      u = false
      local proto = prototypes.entity[name]
      for i, b in ipairs(proto and proto.fluidbox_prototypes or {}) do
        local normal, under
        for _, c in ipairs(b.pipe_connections or {}) do
          if c.connection_type == "normal" and c.direction and not normal then normal = c end
          if c.connection_type == "underground" and c.direction and not under then under = c end
        end
        if normal and under and not u then
          local cats = {}
          for _, x in ipairs(under.connection_category or {}) do cats[#cats + 1] = x end
          table.sort(cats)
          u = {index = b.index or i, base = math.floor(normal.direction / 4) % 4, reach = under.max_underground_distance or 0, cat = table.concat(cats, ","), cats = cats}
        end
      end
      UG[name] = u
    end
    return u or nil
  end

  -- Whether two lists of connection categories share one (that is when two endpoints can pair).
  local function cats_share(a, b)
    for _, x in ipairs(a or {}) do
      for _, y in ipairs(b or {}) do if x == y then return true end end
    end
    return false
  end

  M.cats_share = cats_share

  -- The direction (0-3) a pipe-to-ground faces so that its normal connection looks `toward` (0-3).
  local function ground_dir(u, toward) return (toward - u.base) % 4 end

  -- Entities with fluid boxes in `area`: the tiles they stand on and the tiles beside them (4 ways), as a set, and
  -- the tiles they stand on alone (`occupied`).
  -- (Only entity types that can carry a fluid box are looked at: walls, belts and trees are not read one by one. The API has
  -- no filter for "has a fluid box", so the types are listed; entities of them are checked once per name against the
  -- prototype: 2.1 has no LuaEntity.fluidbox.)
  local FLUID_TYPES = {"assembling-machine", "boiler", "fluid-turret", "fluid-wagon", "furnace", "fusion-generator", "fusion-reactor",
    "generator", "infinity-pipe", "mining-drill", "offshore-pump", "pipe", "pipe-to-ground", "pump", "reactor", "rocket-silo",
    "storage-tank", "thruster", "valve"}

  local FB = {} -- entity name -> whether it has fluid boxes (prototypes only)

  local function fluid_neighbourhood(surface, area)
    local near, occupied = {}, {}
    for _, ent in ipairs(surface.find_entities_filtered{area = area, type = FLUID_TYPES}) do
      -- (2.1 has no LuaEntity.fluidbox: the prototype's boxes say it.)
      local name = ent.name
      local has = FB[name]
      if has == nil then
        local ok, fb = pcall(function() return ent.prototype.fluidbox_prototypes end)
        has = ok and fb and #fb > 0 or false
        FB[name] = has
      end
      if has then
        local b = ent.bounding_box
        local x0, y0 = math.floor(b.left_top.x + 0.01), math.floor(b.left_top.y + 0.01)
        local x1, y1 = math.ceil(b.right_bottom.x - 0.01) - 1, math.ceil(b.right_bottom.y - 0.01) - 1
        for x = x0 - 1, x1 + 1 do
          for y = y0 - 1, y1 + 1 do
            local corner = (x < x0 or x > x1) and (y < y0 or y > y1)
            if not corner then near[x .. "," .. y] = true end
            if x >= x0 and x <= x1 and y >= y0 and y <= y1 then occupied[x .. "," .. y] = true end
          end
        end
      end
    end
    return near, occupied
  end

  -- A route of pipe tiles (centers) from tile S to tile T, both included, by a 4-neighbour BFS (north, east, south,
  -- west in that order: the same route every time) over tiles `ok(x, y)` accepts, within `window` ({x0, y0, x1,
  -- y1} tile coordinates), visiting at most `budget` tiles. Nil when there's none within that. The BFS is a plain
  -- table (`bfs_new`) that `bfs_step` advances a few tiles at a time; `M.route` runs it to its end.
  local function parse(k)
    local x, y = k:match("^(-?%d+),(-?%d+)$")
    return tonumber(x), tonumber(y)
  end

  -- Costs (a shortest path by them: Dijkstra over buckets of small integers): a surface tile 4, an underground pair
  -- 4 for each tile it covers (its ends and the pipes either side) + 20 + its length (d), so a pair never beats the
  -- surface over free land, and where one is needed the shortest wins.
  local SURFACE_COST = 4

  local function jump_cost(d) return SURFACE_COST * (d + 2) + 20 + d end

  local function bfs_new(S, T, window, budget, reach, astar)
    local sx, sy, tx, ty = math.floor(S.x), math.floor(S.y), math.floor(T.x), math.floor(T.y)
    return {sx = sx, sy = sy, tx = tx, ty = ty, window = window, budget = budget, prev = {[sx .. "," .. sy] = false},
      dist = {[sx .. "," .. sy] = 0}, bx = {[0] = {sx}}, by = {[0] = {sy}}, bh = {[0] = 1}, cc = 0, maxc = 0, done = {}, seen = 1, reach = reach, astar = astar}
  end

  local function push(R, x, y, c)
    local bx = R.bx[c]
    if not bx then
      bx = {}
      R.bx[c], R.by[c], R.bh[c] = bx, {}, 1
    end
    bx[#bx + 1] = x
    R.by[c][#bx] = y
    if c > R.maxc then R.maxc = c end
  end

  -- The underground jumps from tile (x, y) (node `xk`, cost so far `here`), tried in order (direction, then length); with `stop` the probes may end
  -- the call after any one, the place kept in R.jv, R.jd, and the next call goes on from there (R.jn names the node). "done", "stop" or "budget".
  local function jumps_from(R, ok, jump, stop, x, y, xk, here, tx, ty)
    local window = R.window
    for v = R.jv or 0, 3 do
      for d = (v == (R.jv or 0) and R.jd) or 2, R.reach do
        local nx, ny = x + VEC[v][1] * (d + 2), y + VEC[v][2] * (d + 2)
        local k = nx .. "," .. ny
        local c = here + jump_cost(d)
        if R.prev[k] ~= true and (R.dist[k] == nil or c < R.dist[k]) and nx >= window[1] and nx <= window[3] and ny >= window[2] and ny <= window[4] then
          local fresh = R.dist[k] == nil
          if fresh and R.seen >= R.budget then return "budget" end
          R.jcnt = (R.jcnt or 0) + (R.jw or 1) -- (the probes of Lua work a call may do: the caller's `stop` counts them)
          local okn = ok(nx, ny)
          if okn == nil then R.jv, R.jd = v, d; return "stop" end
          if okn then R.nj = (R.nj or 0) + 1 end
          local jr = okn and jump(x, y, v, d)
          if okn and jr == nil then R.jv, R.jd = v, d; return "stop" end -- (the probe waits for the next call)
          if jr then
            if fresh then R.seen = R.seen + 1 end
            R.prev[k] = xk .. "|" .. v .. "|" .. d
            R.dist[k] = c
            push(R, nx, ny, R.astar and (c + SURFACE_COST * (math.abs(nx - tx) + math.abs(ny - ty))) or c)
          end
          if stop and stop() then
            if d < R.reach then R.jv, R.jd = v, d + 1 elseif v < 3 then R.jv, R.jd = v + 1, 2 else R.jv, R.jd = nil, nil; return "done" end
            return "stop"
          end
        end
      end
    end
    R.jv, R.jd = nil, nil
    return "done"
  end

  -- Up to `n` tiles expanded: the path, or false when there is none, or nil when there's more to do; and the tiles used.
  -- With R.reach and `jump(x, y, v, d)` a tile also reaches the tile 2 + d further on in direction v (0-3) by an
  -- underground pair standing on the tiles v and d + 1 further on (entrance, then exit, d apart; at least 2), when
  -- jump says the pair can stand there and its lane is clear; the path then has `R.grounds`: {a, b, v} tile centers.
  local function bfs_step(R, ok, n, jump, stop)
    if not R.started then
      local a = ok(R.sx, R.sy)
      local b = a and ok(R.tx, R.ty)
      if a == nil or b == nil then return nil, 0 end -- (the map's questions of this call are spent: the ends are looked at in the next)
      R.started = true
      if not (a and b) then return false, 1 end
    end
    local window, used = R.window, 0
    R.jcnt, R.nj = 0, 0
    if R.jn then
      -- (A node whose jumps were cut short by the last call: the rest of them first.)
      local rx, ry = parse(R.jn)
      local pj = M.debug and helpers.create_profiler()
      local st = jumps_from(R, ok, jump, stop, rx, ry, R.jn, R.astar and R.dist[R.jn] or R.cc, R.tx, R.ty)
      if pj then pj.stop(); rcon.print({"", "  [jumps resumed " .. tostring(st) .. " nj " .. tostring(R.nj) .. "] ", pj}) end
      if st == "budget" then return false, 0 end
      if st == "stop" then return nil, 0 end
      R.jn = nil
    end
    local spins = 0
    local pq = M.debug and helpers.create_profiler()
    while true do
      -- (A graph's call also stops after a number of buckets and stale entries looked at: a search over a long reach has many of them between two expansions.)
      spins = spins + 1
      if R.astar and spins > BFS_SPINS then return nil, used end
      -- (The cheapest tile not yet expanded.)
      local bx = R.bx[R.cc]
      local x, y
      if bx and R.bh[R.cc] <= #bx then
        x, y = bx[R.bh[R.cc]], R.by[R.cc][R.bh[R.cc]]
        R.bh[R.cc] = R.bh[R.cc] + 1
      elseif R.cc >= R.maxc then
        return false, used
      else
        R.bx[R.cc], R.by[R.cc], R.bh[R.cc] = nil, nil, nil
        R.cc = R.cc + 1
      end
      if x then
        local xk = x .. "," .. y
        if not R.done[xk] then
          if used >= n or (stop and used > 0 and stop()) then
            R.bh[R.cc] = R.bh[R.cc] - 1 -- (not taken: the next call starts with it)
            return nil, used
          end
          used = used + 1
          R.done[xk] = true
          if x == R.tx and y == R.ty then
            local path, grounds, k = {}, {}, xk
            while k do
              local cx, cy = parse(k)
              table.insert(path, 1, {x = cx + 0.5, y = cy + 0.5})
              local pk = R.prev[k]
              k = nil
              if pk then
                local base, v, d = pk:match("^([^|]+)|(%d)|(%d+)$")
                if base then
                  v, d = tonumber(v), tonumber(d)
                  local px, py = parse(base)
                  local ax, ay = px + VEC[v][1], py + VEC[v][2]
                  table.insert(grounds, 1, {a = {x = ax + 0.5, y = ay + 0.5}, b = {x = ax + VEC[v][1] * d + 0.5, y = ay + VEC[v][2] * d + 0.5}, v = v, jk = pk})
                  k = base
                else
                  k = pk
                end
              end
            end
            R.grounds = grounds
            return path, used
          end
          -- (With `astar` the buckets are by cost so far plus the straight distance still to go, which never overestimates: the same cheapest route, far fewer
          -- tiles looked at. `dist` holds the cost so far.)
          local here = R.astar and R.dist[xk] or R.cc
          local tx, ty = R.tx, R.ty
          if pq then pq.stop(); rcon.print({"", "  [pop spins " .. spins .. "] ", pq}); pq = nil end
          local pn = M.debug and helpers.create_profiler()
          for d = 0, 3 do
            local nx, ny = x + VEC[d][1], y + VEC[d][2]
            local k = nx .. "," .. ny
            local c = here + SURFACE_COST
            if R.prev[k] ~= true and (R.dist[k] == nil or c < R.dist[k]) and nx >= window[1] and nx <= window[3] and ny >= window[2] and ny <= window[4] then
              local fresh = R.dist[k] == nil
              if fresh and R.seen >= R.budget then return false, used end
              local okk = ok(nx, ny)
              if okk == nil then
                -- (The quota of the map's questions is spent: this tile is expanded again, from its first neighbour not yet looked at, in the next call.)
                R.done[xk] = nil
                R.bh[R.cc] = R.bh[R.cc] - 1
                return nil, used - 1
              end
              if okk then
                R.prev[k] = xk
                R.dist[k] = c
                if fresh then R.seen = R.seen + 1 end
                push(R, nx, ny, R.astar and (c + SURFACE_COST * (math.abs(nx - tx) + math.abs(ny - ty))) or c)
              else
                R.prev[k] = true -- (tried: not again)
              end
            end
          end
          if pn then pn.stop(); rcon.print({"", "  [neighbours] ", pn}) end
          if R.reach and jump then
            local pj = M.debug and helpers.create_profiler()
            local st = jumps_from(R, ok, jump, stop, x, y, xk, here, tx, ty)
            if pj then pj.stop(); rcon.print({"", "  [jumps " .. tostring(st) .. " nj " .. tostring(R.nj) .. "] ", pj}) end
            if st == "budget" then return false, used end
            if st == "stop" then R.jn = xk; return nil, used end
          end
        end
      end
    end
  end

  -- With `reach` and `jump(x, y, v, d)` (bfs_step's) underground jumps too: the second result lists them ({a, b, v}).
  function M.route(S, T, ok, window, budget, reach, jump)
    local R = bfs_new(S, T, window, budget, reach)
    local path = bfs_step(R, ok, math.huge, jump)
    return path or nil, path and R.grounds or nil
  end

  -- The reach (tiles between an underground pair's two ends) of pipe-to-ground entity `name`, nil if it isn't one.
  function M.ground_reach(name)
    local u = ug_proto(name)
    return u and u.reach or nil
  end

  -- The direction (0-3) inserter `name` faces to drop toward (vx, vy).
  local inserter_toward = layout.inserter_toward

  local entity_of = layout.entity_of

  -- Offshore pump spots for `fluid` near `home`: a land tile beside a tile of the fluid, the pump facing it (its
  -- rotated fluid_source_offset on that tile), placeable, out of `avoid`, warm. Nearest home first (x, y, direction
  -- on ties), at most MAX_PUMPS. {position, direction, output = the tile its pipe goes on}.
  local function pump_spots(surface, force, o)
    local tiles = {}
    for name, t in pairs(prototypes.tile) do
      if t.fluid and t.fluid.name == o.fluid then tiles[#tiles + 1] = name end
    end
    table.sort(tiles)
    if #tiles == 0 then return {} end
    local is_fluid = {}
    for _, n in ipairs(tiles) do is_fluid[n] = true end
    local proto = prototypes.entity[o.pump]
    local ok, off = pcall(function() return proto.fluid_source_offset end)
    local ox, oy = ok and off and (off.x or off[1]) or 0, ok and off and (off.y or off[2]) or -1
    local out_conn = connections(o.pump, 1, {x = 0, y = 0}, 0)[1]
    local spots, seen, checked = {}, {}, 0
    local home = o.home
    local listed = {} -- (tiles of earlier rings: each ring sorts only its new ones)
    for _, r in ipairs(SHORE_RADII) do
      local found = surface.find_tiles_filtered{name = tiles, position = home, radius = r}
      local list = {}
      for _, t in ipairs(found) do
        local tk = t.position.x .. "," .. t.position.y
        if not listed[tk] then
          listed[tk] = true
          local p = {x = t.position.x + 0.5, y = t.position.y + 0.5}
          p.d = util.distance(p, home)
          list[#list + 1] = p
        end
      end
      table.sort(list, function(a, b)
        if a.d ~= b.d then return a.d < b.d end
        if a.x ~= b.x then return a.x < b.x end
        return a.y < b.y
      end)
      for _, t in ipairs(list) do
        if checked >= MAX_SHORE_TILES or #spots >= MAX_PUMPS then break end
        checked = checked + 1
        for d = 0, 3 do
          local q = {x = t.x - VEC[d][1], y = t.y - VEC[d][2]}
          local k = key(q.x, q.y)
          local tile = surface.get_tile(q.x, q.y)
          if not seen[k .. "/" .. d] and tile.valid and not is_fluid[tile.name] and not tile.collides_with("water_tile") then
            seen[k .. "/" .. d] = true
            -- The direction whose rotated source offset points at the fluid tile.
            for dir = 0, 3 do
              local sx, sy = rot(ox, oy, dir)
              if math.abs(q.x + sx - t.x) < 0.01 and math.abs(q.y + sy - t.y) < 0.01 and not inside_any(q, o.avoid)
                  and surface.can_place_entity{name = o.pump, position = q, direction = util.direction_arg(dir), force = force,
                    build_check_type = defines.build_check_type.manual}
                  and warm(surface, o.pump, q, dir) then
                local c = connections(o.pump, 1, q, dir)[1]
                if c or not out_conn then
                  spots[#spots + 1] = {position = q, direction = dir, output = c and c.target, d = util.distance(q, home)}
                end
              end
            end
          end
        end
      end
      if #spots > 0 or checked >= MAX_SHORE_TILES then break end
    end
    table.sort(spots, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.position.x ~= b.position.x then return a.position.x < b.position.x end
      if a.position.y ~= b.position.y then return a.position.y < b.position.y end
      return a.direction < b.direction
    end)
    while #spots > MAX_PUMPS do table.remove(spots) end
    return spots
  end

  M.pump_spots = pump_spots

  shared.BFS_ENGINE = BFS_ENGINE
  shared.BFS_ENGINE_ALL = BFS_ENGINE_ALL
  shared.BFS_JUMPS = BFS_JUMPS
  shared.FIXED_MARGIN = FIXED_MARGIN
  shared.FLUID_TYPES = FLUID_TYPES
  shared.GRAPH_GAP = GRAPH_GAP
  shared.GRAPH_MACHINES = GRAPH_MACHINES
  shared.GRAPH_PREPS = GRAPH_PREPS
  shared.GRAPH_REACH = GRAPH_REACH
  shared.GRAPH_STUB = GRAPH_STUB
  shared.GRAPH_WINDOW = GRAPH_WINDOW
  shared.GRAPH_WORK = GRAPH_WORK
  shared.JOIN_ENDS = JOIN_ENDS
  shared.MACHINE_REACH = MACHINE_REACH
  shared.MAX_BANS = MAX_BANS
  shared.MAX_MACHINES = MAX_MACHINES
  shared.MAX_NET_PUMPS = MAX_NET_PUMPS
  shared.MAX_NODES = MAX_NODES
  shared.MAX_PUMPS = MAX_PUMPS
  shared.MAX_ROUTES = MAX_ROUTES
  shared.SHORE_RADII = SHORE_RADII
  shared.VARIANT_DIRS = VARIANT_DIRS
  shared.VEC = VEC
  shared.WINDOW = WINDOW
  shared.bfs_new = bfs_new
  shared.bfs_step = bfs_step
  shared.box = box
  shared.box_ids = box_ids
  shared.cats_share = cats_share
  shared.center = center
  shared.connections = connections
  shared.entity_of = entity_of
  shared.fluid_neighbourhood = fluid_neighbourhood
  shared.footprint_tiles = footprint_tiles
  shared.ground_dir = ground_dir
  shared.input_box = input_box
  shared.inserter_toward = inserter_toward
  shared.inside_any = inside_any
  shared.key = key
  shared.overlaps_any = overlaps_any
  shared.rot = rot
  shared.ug_proto = ug_proto
  shared.warm = warm
end

return P
