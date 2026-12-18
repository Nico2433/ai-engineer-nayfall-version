-- Fluid lines (docs/plans/fluids.md, commits 2-3): a goal whose one recipe takes one fluid, pumped from tiles of
-- it, and makes items in one machine: an offshore pump on a real shore near home, surface pipes to the machine's
-- input port, the machine with its recipe, and an inserter taking its output into a chest (a pole and a line from
-- the network for an electric machine). Every part that freezes here is kept warm (a heat source, or a compat
-- pack: Obsidiax heats our builds within 4 tiles of lava).
--
-- The search (M.search) is bounded and deterministic: shore tiles nearest home first (ties by x, y), at most
-- MAX_PUMPS pump spots, for each the machine spots nearest the pump (ties by x, y, direction), at most MAX_ROUTES
-- pipe routes in all, each a 4-neighbour BFS over at most MAX_NODES tiles in a window round the pump. Pipes never
-- go next to an unrelated fluid entity (it would join that system), the machine's other ports, reserved areas
-- (other goals, towers' planting areas, the power plant's room) or the line's own parts. No time cut-offs.
--
-- Stepped (docs/plans/fluids-complex.md commit 1): `M.step` does at most WORK units of the search a tick, one goal
-- and owner at a time (util.turn, shared with outposts), its cursors plain data on the goal (`goal.fluid_search`:
-- shore boxes, pump spots, machine spots, the BFS queue), so a save mid-planning goes on where it was. Derived
-- tables (memos, a pump's machine spots) live in RT, weak and rebuilt when missing: they are pure functions of the
-- prototypes and the map, and no cursor counts what they hold. `M.search` is the same search run to its end.
--
-- A row of machines (docs/plans/fluids-complex.md commit 4): when the rate takes more than one machine, the first is planned as
-- above and each further one by a branch search (`o.branch`): the same sites search with the line's own header tiles (the
-- pump's pipes and the branches so far) as the pseudo-pumps it routes from, out of the whole layout so far. Each branch
-- is a block of its own in `block.row` (slot 2, 3...), sharing the pump record, the unit bindings and the owner's removals
-- with slot 1, so every function that works on one block (places, diagnose, bound, safe_part) works on each slot; the
-- block's lists (cells, machines, outputs, boxes, area) hold every slot. The header is the goal's own: it starts from its
-- pump and never touches another goal's pipes (claims keep them apart, as for any line).
--
-- Prototypes and the map only; it requires nothing that requires it (goals.lua and cells.lua use it).
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local site = require("scripts.production.site")
local compat = require("scripts.compat.loader")
local M = {}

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

local function box(l, t, r, b) return {left_top = {x = l, y = t}, right_bottom = {x = r, y = b}} end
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
local function inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

local function entity_of(item)
  local it = prototypes.item[item]
  return it and it.place_result and it.place_result.name or item
end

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

---------------------------------------------------------------------------
-- The stepped search.
--
-- A layout for `o` = {home, fluid, pump (entity), machine (entity), recipe (the recipe's name: the box it binds
-- the fluid to), inserter, chest, pipe (entity names), pole (entity, for an electric machine), avoid (boxes),
-- power(pole position) -> line of pole positions or nil (an electric machine; asked at most once per tile; for a
-- step, `ctx.power`), dirs (machine directions to try, default all)}.
-- The state S (M.begin) is plain data; M.advance spends a budget of work on it and moves it: stage "shore" (the
-- shore tiles in 16x16 boxes, ring by ring), "pumps" (can a pump stand there?), "sites" (for each pump, machine
-- spots, their parts and a stepped pipe route), then "done" (S.result: {pump = {position, direction}, pipes,
-- machine = {position, direction}, box, port, inserter = {position, direction}, chest, pole, line, area}) or
-- "fail" (S.code NO_FLUID_SITE / NO_POWER_LINE / NO_PIPE_ROUTE and S.why).

-- A unit is about 50 microseconds on the test host (measured by test:fluid-lines: the worst step is asserted under
-- 3 ms); the costs are counted per operation, never by what the derived tables happened to hold, so every peer's
-- cursors move the same.
local WORK = 12 -- work units one step may spend (what M.step uses)
-- Asked of the map in one call before a candidate's parts are left for the next one (each answer is remembered: the next call goes
-- through them at once and asks the rest): about a third of a millisecond of the map's own answers.
local ENGINE_LIMIT = 8
-- (Units of a step's share, about 0.1 ms each on the test host: measured with test:fluid-lines `combined`, whose worst ticks are made of these.)
local COST = {field = 6, well = 3, box = 4, skip = 0.08, tile = 0.16, spot = 2.5, cand = 2.4, parts = 10, pump = 30, node = 2.4, jump = 9, power = 18}
local BOX = 8 -- side of a shore scan box (tiles)
local CHEAP_MAX = 400 -- shore spots kept per ring to check for a pump
M.WORK = WORK

-- Derived from prototypes alone and not persisted: the shore's tile names and offsets, the current machine spot (`R.cur`,
-- prepared again from the memo after a load). Everything that reads the map is in S itself (`S.memo`, `S.pc`), so a peer
-- joining from a save makes the same decisions, and charges the same work, as one that watched the search from its start.
local RT = setmetatable({}, {__mode = "k"})
local function rt(S)
  local r = RT[S]
  if not r then r = {}; RT[S] = r end
  return r
end
-- The memo tables of the map's answers (placeable, warm, pipe tile, power line, endpoints on a line, pair ends): plain
-- data kept in the search state.
local function memo(S)
  local m = S.memo
  if not m then m = {can = {}, warm = {}, pipe = {}, power = {}, lanes = {}, jump = {}}; S.memo = m end
  return m
end

-- The tile names holding `fluid` (sorted; from the prototypes only: the API has no tile filter by fluid, so the tile
-- prototypes are read once per fluid).
local TILES = {}
local function tile_names(fluid)
  if not TILES[fluid] then
    local out = {}
    for name, t in pairs(prototypes.tile) do
      if t.fluid and t.fluid.name == fluid then out[#out + 1] = name end
    end
    table.sort(out)
    TILES[fluid] = out
  end
  return TILES[fluid]
end

local function bound_box(machine, fluid, recipe)
  return input_box(machine, fluid, recipe)
end

function M.begin(o)
  o.avoid = o.avoid or {}
  local S = {o = o, stage = "shore", ri = 1, bi = 1, cheap = {}, spots = {}, pi = 1, ci = 0, ai = 1, routes = 0, tried = 0,
    work = 0, max_work = 0, steps = 0, phase = 1}
  S.box, S.live = bound_box(o.machine, o.fluid, o.recipe)
  local made = o.tank and o.out_fluid or o.link_out
  if made then
    -- (A fluid the recipe makes: the machine's box for it, and its place among the live boxes; a tank, or the next machine's pipe, is put at
    -- that port.)
    local rp, proto = prototypes.recipe[o.recipe], prototypes.entity[o.machine]
    local fl = rp and plan.recipe_fluids(rp)
    local bound = fl and plan.bind_boxes(plan.proto_boxes(proto), fl)
    S.out_box = bound and bound.outputs[made]
    for k, e in ipairs(bound and plan.live_order(bound) or {}) do
      if e.kind == "output" and e.name == made then S.out_live = k end
    end
  end
  -- (A graph's machine pipes on several fluids, each from its own output box: `S.link_boxes[fluid] = {box, live}`.)
  local missing
  if o.link_outs then
    local rp, proto = prototypes.recipe[o.recipe], prototypes.entity[o.machine]
    local fl = rp and plan.recipe_fluids(rp)
    local bound = fl and plan.bind_boxes(plan.proto_boxes(proto), fl)
    local order = bound and plan.live_order(bound) or {}
    S.link_boxes = {}
    for _, f in ipairs(o.link_outs) do
      local live
      for k, e in ipairs(order) do if e.kind == "output" and e.name == f then live = k end end
      if bound and bound.outputs[f] then S.link_boxes[f] = {box = bound.outputs[f], live = live} else missing = f end
    end
  end
  if missing then
    S.stage, S.code, S.why = "fail", "NO_FLUID_SITE", "the " .. o.machine .. " has no output for " .. missing
  elseif made and not S.out_box then
    S.stage, S.code, S.why = "fail", "NO_FLUID_SITE", "the " .. o.machine .. " has no output for " .. made
  elseif o.join then
    -- (A merge: the line from a machine's output ends beside a pipe of the net that feeds the same input of the consumer, the
    -- end tiles chosen beforehand; the consumer is already placed.)
    S.stage, S.spots, S.pi, S.ci, S.ai, S.tried = "sites", {{position = {x = o.link_in.from.x, y = o.link_in.from.y}, output = {x = o.link_in.tile.x, y = o.link_in.tile.y},
      direction = 0, link = true}}, 1, 0, 1, 0
  elseif o.field and S.box then
    -- (A fluid resource: the wells are looked for, one radius a call, and one chosen; its pumpjack spots are the pump spots.)
    S.stage, S.fi = "field", 1
  elseif not S.box then
    S.stage, S.code, S.why = "fail", "NO_FLUID_SITE", "the " .. o.machine .. " has no input for " .. o.fluid
  elseif o.link_in then
    -- (A machine fed by the one before it: its pipe starts on the tile outside that machine's output port, the one place a route may start.)
    S.stage, S.spots, S.pi, S.ci, S.ai, S.tried = "sites", {{position = {x = o.link_in.from.x, y = o.link_in.from.y}, output = {x = o.link_in.tile.x, y = o.link_in.tile.y},
      direction = 0, link = true}}, 1, 0, 1, 0
  elseif o.branch then
    -- (A branch: no shore and no pump to find; the header's tiles are the places a route may start from, nearest first.)
    S.stage, S.spots, S.pi, S.ci, S.ai, S.tried = "sites", {}, 1, 0, 1, 0
    for _, t in ipairs(o.branch.starts) do
      S.spots[#S.spots + 1] = {position = {x = t.x, y = t.y}, output = {x = t.x, y = t.y}, direction = 0, pseudo = true}
    end
  end
  return S
end

-- (Why machine spots and routes were turned down, counted for the failure's words: plain data in the search state.)
local function rej(S, why) S.rej = S.rej or {}; S.rej[why] = (S.rej[why] or 0) + 1 end
local function rej_text(S)
  local names = {}
  for k in pairs(S.rej or {}) do names[#names + 1] = k end
  -- (The three commonest, by count then name: a short word for the diagnosis, not the whole tally.)
  table.sort(names, function(a, b)
    if S.rej[a] ~= S.rej[b] then return S.rej[a] > S.rej[b] end
    return a < b
  end)
  local out = {}
  for k = 1, math.min(3, #names) do out[#out + 1] = S.rej[names[k]] .. " " .. names[k] end
  return #out > 0 and (" [turned down: " .. table.concat(out, ", ") .. "]") or ""
end

local function fail(S, code, why) S.stage, S.code, S.why = "fail", code, why .. rej_text(S) end

local function cold_text(surface, extra) return site.cold(surface) and extra or "" end

-- (The memoed checks; `can` and `warm` keys name the part, spot and direction.)
local function can_build(S, ctx, name, p, dir)
  local R = memo(S)
  local k = name .. "|" .. p.x .. "," .. p.y .. "|" .. (dir or 0)
  if R.can[k] == nil then
    local G = S.o.gcache
    local e = G and G.can[k]
    if e == nil then
      S.eng = (S.eng or 0) + 1
      e = util.can_build(ctx.surface, ctx.force, name, p, dir or 0) and true or false
      if G then G.can[k] = e end
    end
    R.can[k] = e and not inside_any(p, S.o.avoid) or false
  end
  return R.can[k]
end
local function warm_at(S, ctx, name, p, dir)
  local R = memo(S)
  local k = name .. "|" .. p.x .. "," .. p.y .. "|" .. (dir or 0)
  if R.warm[k] == nil then
    local G = S.o.gcache
    local e = G and G.warm[k]
    if e == nil then
      S.eng = (S.eng or 0) + 1
      e = warm(ctx.surface, name, p, dir) and true or false
      if G then G.warm[k] = e end
    end
    R.warm[k] = e
  end
  return R.warm[k]
end

-- Shore tiles: each 8x8 box of the ring's square is read once (the fluid tiles in it), the tiles whose distance from
-- home is in the ring and that have a land tile beside them become `cheap` pump spots, each one number (distance
-- in thousandths, then the land tile's offset from home, then the pump's direction: sorting the numbers sorts the
-- spots nearest first, ties by x, y, direction), kept nearest 400.
local function nk(x, y) return (x + 32768) * 65536 + (y + 32768) end
local function cheap_key(d, rx, ry, dir)
  return ((math.floor(d * 1000 + 0.5) * 2048 + (rx + 1024)) * 2048 + (ry + 1024)) * 4 + dir
end
local function cheap_decode(K, hx, hy)
  local dir = K % 4
  K = (K - dir) / 4
  local ry = K % 2048
  K = (K - ry) / 2048
  local rx = K % 2048
  return {x = hx + (rx - 1024) + 0.5, y = hy + (ry - 1024) + 0.5}, dir
end

local function shore_step(S, ctx, W)
  local o, surface, R = S.o, ctx.surface, rt(S)
  if not R.shore then
    local names = tile_names(o.fluid)
    local is_fluid = {}
    for _, n in ipairs(names) do is_fluid[n] = true end
    local proto = prototypes.entity[o.pump]
    local ok, off = pcall(function() return proto.fluid_source_offset end)
    R.shore = {names = names, is_fluid = is_fluid, ox = ok and off and (off.x or off[1]) or 0, oy = ok and off and (off.y or off[2]) or -1}
  end
  local H = R.shore
  if #H.names == 0 then
    fail(S, "NO_FLUID_SITE", "no shore of " .. o.fluid .. " near home where a " .. o.pump .. " can be placed" .. cold_text(surface, " and stays warm"))
    return W
  end
  local home = o.home
  local hx, hy = math.floor(home.x), math.floor(home.y)
  while W > 0 and S.stage == "shore" do
    local r = SHORE_RADII[S.ri]
    if not r then
      fail(S, "NO_FLUID_SITE", "no shore of " .. o.fluid .. " near home where a " .. o.pump .. " can be placed" .. cold_text(surface, " and stays warm"))
      break
    end
    local prev = SHORE_RADII[S.ri - 1] or 0
    local gx0, gy0 = math.floor((hx - r) / BOX), math.floor((hy - r) / BOX)
    local nx, ny = math.floor((hx + r) / BOX) - gx0 + 1, math.floor((hy + r) / BOX) - gy0 + 1
    if S.bi > nx * ny then
      -- (The ring is read: sorted, nearest kept.)
      table.sort(S.cheap)
      while #S.cheap > CHEAP_MAX do table.remove(S.cheap) end
      S.stage, S.pi = "pumps", 1
      break
    end
    local k = S.bi - 1
    S.bi = S.bi + 1
    local bx, by = (gx0 + k % nx) * BOX, (gy0 + math.floor(k / nx)) * BOX
    -- (A box wholly outside the ring, or inside the one before, is skipped unread.)
    local cx, cy = math.max(bx, math.min(home.x, bx + BOX)), math.max(by, math.min(home.y, by + BOX))
    local fx = math.max(math.abs(home.x - bx), math.abs(home.x - (bx + BOX)))
    local fy = math.max(math.abs(home.y - by), math.abs(home.y - (by + BOX)))
    W = W - COST.skip
    if math.sqrt((cx - home.x) ^ 2 + (cy - home.y) ^ 2) <= r + 1 and math.sqrt(fx * fx + fy * fy) + 1 > prev then
      local found = surface.find_tiles_filtered{area = {{bx, by}, {bx + BOX, by + BOX}}, name = H.names}
      local n = #found
      W = W - COST.box - n * COST.tile
      local xs, ys, set = {}, {}, {}
      for i = 1, n do
        local pos = found[i].position
        xs[i], ys[i] = pos.x, pos.y
        set[nk(pos.x, pos.y)] = true
      end
      for i = 1, n do
        local tx, ty = xs[i], ys[i]
        local ddx, ddy = tx + 0.5 - home.x, ty + 0.5 - home.y
        local d = math.sqrt(ddx * ddx + ddy * ddy)
        if d > prev and d <= r then
          for dd = 0, 3 do
            local qx, qy = tx - VEC[dd][1], ty - VEC[dd][2]
            if not set[nk(qx, qy)] then
              local tile = surface.get_tile(qx, qy)
              if tile.valid and not H.is_fluid[tile.name] and not tile.collides_with("water_tile") then
                -- The direction whose rotated source offset points at the fluid tile.
                for dir = 0, 3 do
                  local sx, sy = rot(H.ox, H.oy, dir)
                  if math.abs(qx + 0.5 + sx - (tx + 0.5)) < 0.01 and math.abs(qy + 0.5 + sy - (ty + 0.5)) < 0.01 then
                    local qd = math.sqrt((qx + 0.5 - home.x) ^ 2 + (qy + 0.5 - home.y) ^ 2)
                    S.cheap[#S.cheap + 1] = cheap_key(qd, qx - hx, qy - hy, dir)
                  end
                end
              end
            end
          end
        end
      end
      if #S.cheap > CHEAP_MAX * 4 then
        table.sort(S.cheap)
        while #S.cheap > CHEAP_MAX do table.remove(S.cheap) end
      end
    end
  end
  return W
end

-- Pump spots: each cheap spot in turn, placeable and warm (a spot may repeat across the boxes' edges: once).
local function pumps_step(S, ctx, W)
  local o, R = S.o, rt(S)
  local out_conn = connections(o.pump, 1, {x = 0, y = 0}, 0)[1]
  while W > 0 and S.stage == "pumps" do
    local K = S.cheap[S.pi]
    if not K or #S.spots >= (o.fixed and MAX_NET_PUMPS or MAX_PUMPS) then
      if #S.spots > 0 then
        table.sort(S.spots, function(a, b)
          if a.d ~= b.d then return a.d < b.d end
          if a.position.x ~= b.position.x then return a.position.x < b.position.x end
          if a.position.y ~= b.position.y then return a.position.y < b.position.y end
          return a.direction < b.direction
        end)
        S.stage, S.cheap, S.pi, S.ci, S.ai, S.tried = "sites", nil, 1, 0, 1, 0
      else
        S.stage, S.ri, S.bi, S.cheap = "shore", S.ri + 1, 1, {}
      end
      break
    end
    S.pi = S.pi + 1
    W = W - COST.spot
    local q, dir = cheap_decode(K, math.floor(o.home.x), math.floor(o.home.y))
    local dup = false
    for _, sp in ipairs(S.spots) do
      if sp.position.x == q.x and sp.position.y == q.y and sp.direction == dir then dup = true end
    end
    local kept = false
    if o.keep then
      for _, t in ipairs(footprint_tiles(o.pump, q, dir)) do
        if o.keep[t[1] .. "," .. t[2]] then kept = true end
      end
    end
    if not dup and not kept and ctx.surface.can_place_entity{name = o.pump, position = q, direction = util.direction_arg(dir), force = ctx.force,
        build_check_type = defines.build_check_type.manual} and not inside_any(q, o.avoid) and warm(ctx.surface, o.pump, q, dir) then
      local conn = connections(o.pump, 1, q, dir)[1]
      -- (A graph net's pump whose output tile is beside another net's pipe would join it: not a spot, so the nearest ones that can be used are kept.)
      local joined = conn and o.near_pipes and o.near_pipes[key(conn.target.x, conn.target.y)]
      if (conn or not out_conn) and not joined then
        S.spots[#S.spots + 1] = {position = q, direction = dir, output = conn and conn.target, d = util.distance(q, o.home)}
      end
    end
  end
  return W
end

-- The machine spots round a pump, as numbers sorted nearest first (the spot's squared distance from the pump,
-- then its offset in x and y, then the direction: ties by x, y, direction), one list per machine and directions
-- tried, from the prototypes alone (so shared by every search; a pump stands at a tile's center).
local OFFSETS, OFFSETS_TOTAL = {}, {}
local function offsets_ready(machine, dirs, reach)
  return OFFSETS[machine .. "|" .. table.concat(dirs, "") .. "|" .. (reach or MACHINE_REACH)] ~= nil
end

-- The list is made in steps (the work of one direction, then the sort by distance, then the sort inside each distance), so a call of the
-- search can do one of them; `offsets_for` does them all. Partial state is runtime only, rebuilt from the prototypes if missing.
local OFFSETS_P = {}
local function offsets_step(machine, dirs, reach)
  reach = reach or MACHINE_REACH
  local name = machine .. "|" .. table.concat(dirs, "") .. "|" .. reach
  if OFFSETS[name] then return true end
  local P = OFFSETS_P[name]
  if not P then P = {i = 1, buckets = {}, n = 0}; OFFSETS_P[name] = P end
  P.n = P.n + 1
  if P.i <= #dirs then
    local dir = dirs[P.i]
    local mproto = prototypes.entity[machine]
    local w, h = mproto.tile_width or 1, mproto.tile_height or 1
    if dir == 1 or dir == 3 then w, h = h, w end
    local fx, fy = (w % 2 == 1) and 1 or 0, (h % 2 == 1) and 1 or 0
    local buckets = P.buckets
    -- (Eight columns a step.)
    local from = P.dx or -reach
    local to = math.min(reach, from + 7)
    for dx = from, to do
      for dy = -reach, reach do
        local ax, ay = 2 * dx + fx - 1, 2 * dy + fy - 1 -- twice the offset from the pump's center
        local d2 = ax * ax + ay * ay
        local b = buckets[d2]
        if not b then b = {}; buckets[d2] = b end
        b[#b + 1] = ((d2 * 256 + dx + 128) * 256 + dy + 128) * 4 + dir
      end
    end
    if to >= reach then P.i, P.dx = P.i + 1, nil else P.dx = to + 1 end
    return false
  end
  if not P.d2s then
    local d2s = {}
    for d2 in pairs(P.buckets) do d2s[#d2s + 1] = d2 end
    table.sort(d2s)
    P.d2s, P.j, P.list = d2s, 1, {}
    return false
  end
  -- (By squared distance, then within it: the same order as sorting every number, with small sorts; a share of the distances a step.)
  local last = math.min(#P.d2s, P.j + 15)
  for k = P.j, last do
    local b = P.buckets[P.d2s[k]]
    table.sort(b)
    for _, v in ipairs(b) do P.list[#P.list + 1] = v end
  end
  P.j = last + 1
  if P.j > #P.d2s then OFFSETS[name] = P.list; OFFSETS_P[name] = nil return true end
  return false
end
-- How many calls of `offsets_step` the list takes from nothing (a function of the prototypes alone, the same on every peer: the control flow of a
-- search may not depend on whether this peer happens to have the list already).
local function offsets_total(machine, dirs, reach)
  reach = reach or MACHINE_REACH
  local name = machine .. "|" .. table.concat(dirs, "") .. "|" .. reach
  local n = OFFSETS_TOTAL[name]
  if n then return n end
  local mproto = prototypes.entity[machine]
  local seen, D = {}, 0
  for _, dir in ipairs(dirs) do
    local w, h = mproto.tile_width or 1, mproto.tile_height or 1
    if dir == 1 or dir == 3 then w, h = h, w end
    local fx, fy = (w % 2 == 1) and 1 or 0, (h % 2 == 1) and 1 or 0
    for dx = -reach, reach do
      for dy = -reach, reach do
        local ax, ay = 2 * dx + fx - 1, 2 * dy + fy - 1
        local d2 = ax * ax + ay * ay
        if not seen[d2] then seen[d2] = true; D = D + 1 end
      end
    end
  end
  n = #dirs * math.ceil((2 * reach + 1) / 8) + 1 + math.ceil(D / 16)
  OFFSETS_TOTAL[name] = n
  return n
end
-- (Tests: a peer that joins from a save has none of the runtime tables; and the calls a list takes from nothing, to compare with offsets_total.)
M.drop_runtime = function() OFFSETS, OFFSETS_P, OFFSETS_TOTAL = {}, {}, {} end
M.offsets_total = offsets_total
M.offsets_calls = function(machine, dirs, reach)
  local n = 0
  repeat n = n + 1 until offsets_step(machine, dirs, reach)
  return n
end
local function offsets_for(machine, dirs, reach)
  while not offsets_step(machine, dirs, reach) do end
  return OFFSETS[machine .. "|" .. table.concat(dirs, "") .. "|" .. (reach or MACHINE_REACH)]
end

-- The i-th machine spot round pump tile `q` ({position, direction}), or nil past the end.
local function cand_at(S, P, i)
  -- (A net of a machine already placed: its one spot.)
  if S.o.fixed then
    if i ~= 1 then return nil end
    return {position = {x = S.o.fixed.position.x, y = S.o.fixed.position.y}, direction = S.o.fixed.direction}
  end
  local K = offsets_for(S.o.machine, S.o.dirs or {0, 1, 2, 3}, S.o.graph and GRAPH_REACH or nil)[i]
  if not K then return nil end
  local dir = K % 4
  K = (K - dir) / 4
  local dy = K % 256 - 128
  K = (K - K % 256) / 256
  local dx = K % 256 - 128
  local w, h = P.mw, P.mh
  if dir == 1 or dir == 3 then w, h = h, w end
  return {position = {x = P.qx + dx + (w % 2 == 1 and 0.5 or 0), y = P.qy + dy + (h % 2 == 1 and 0.5 or 0)}, direction = dir}
end

-- A pump's surroundings, kept in S.pc (persisted, made once when the search reaches the pump): the window a route may
-- run in, the fluid entities in it (and other goals' fluid claims, which count as foreign entities: their pipes and
-- ends, and what is next to them) and the machine spots' frame. Second result: whether it was made just now (that is
-- the stage transition that is charged).
local function pump_rt(S, ctx)
  if S.pc and S.pc.pi == S.pi then return S.pc, false end
  local o = S.o
  local pump = S.spots[S.pi]
  local q = pump.position
  -- (A graph's machines stand further from the one that feeds them than a single line's, with room for the nets between: a wider window.)
  local wr = o.graph and GRAPH_WINDOW or WINDOW
  local window = {math.floor(q.x) - wr, math.floor(q.y) - wr, math.floor(q.x) + wr, math.floor(q.y) + wr}
  if o.fixed then
    -- (A net of a machine already placed: the window takes in the machine too, however far the shore is from it, with room to go round.)
    local f = o.fixed.position
    window = {math.min(window[1], math.floor(f.x) - FIXED_MARGIN), math.min(window[2], math.floor(f.y) - FIXED_MARGIN),
      math.max(window[3], math.floor(f.x) + FIXED_MARGIN), math.max(window[4], math.floor(f.y) + FIXED_MARGIN)}
  end
  -- (Other goals' fluid claims near the window only, asked now: not the whole surface's read and walked for every pump spot.)
  local near = {x0 = window[1] - 3, y0 = window[2] - 3, x1 = window[3] + 3, y1 = window[4] + 3}
  local claims
  if o.graph then
    -- (A graph's windows are wide: the claims are a call of their own, the entities of the window the next one.)
    if not (S.pcl and S.pcl.pi == S.pi) then
      local pc = M.debug and helpers.create_profiler()
      S.pcl = {pi = S.pi, list = ctx.claims and ctx.claims(near) or S.claims or {}}
      if pc then pc.stop(); rcon.print({"", "  [claims " .. #S.pcl.list .. "] ", pc}) end
      return nil, true
    end
    claims = S.pcl.list
  end
  local pn = M.debug and helpers.create_profiler()
  local fluidy, occupied = fluid_neighbourhood(ctx.surface, {{window[1] - 2, window[2] - 2}, {window[3] + 3, window[4] + 3}})
  if pn then pn.stop(); rcon.print({"", "  [neighbourhood] ", pn}) end
  for _, k in ipairs(claims or (ctx.claims and ctx.claims(near)) or S.claims or {}) do
    local x, y = k:match("^(-?%d+),(-?%d+)$")
    x, y = tonumber(x), tonumber(y)
    occupied[k] = true
    for _, v in ipairs({{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do fluidy[(x + v[1]) .. "," .. (y + v[2])] = true end
  end
  -- (A branch: the header's tiles are the line's own pipes, not yet built: a machine whose port would be on one is no spot.)
  for k in pairs(o.branch and o.branch.header or {}) do occupied[k] = true end
  local mproto = prototypes.entity[o.machine]
  local out = pump.output
  -- (Every tile of the pump's footprint, not just the one it stands on: a pumpjack is 3x3.)
  local pump_tiles = {}
  if o.field then
    for _, t in ipairs(footprint_tiles(o.pump, q, pump.direction)) do pump_tiles[t[1] .. "," .. t[2]] = true end
  end
  S.pc = {pi = S.pi, window = window, fluidy = fluidy, occupied = occupied, pump_tiles = pump_tiles,
    qx = math.floor(q.x), qy = math.floor(q.y), mw = mproto.tile_width or 1, mh = mproto.tile_height or 1,
    pk = key(q.x, q.y), sk = out and key(out.x, out.y) or nil, pseudo = pump.pseudo}
  rt(S).cur = nil
  return S.pc, true
end

-- A machine spot: its footprint tiles and what rules it out, or nil when it's no spot at all (the pump or its output
-- on the machine: not counted among the tries), {reject = true} when it can't be used.
local function prep(S, ctx, P, c)
  local o = S.o
  local m, dir = c.position, c.direction
  local tiles, w, h = footprint_tiles(o.machine, m, dir)
  local taken = {}
  for _, t in ipairs(tiles) do taken[t[1] .. "," .. t[2]] = true end
  if taken[P.pk] or (P.sk and taken[P.sk]) then return nil end
  for k in pairs(P.pump_tiles or {}) do if taken[k] then return nil end end
  local data = {m = m, dir = dir, w = w, h = h, taken = taken, graph = o.graph, keep = o.keep}
  local foot = box(m.x - w / 2, m.y - h / 2, m.x + w / 2, m.y + h / 2)
  data.foot = foot
  -- (A fixed machine is planned, not built: it stands in the layout's own boxes and isn't asked of the map again.)
  -- (A graph machine on a tile kept for a net still to come, the ends of earlier machines' nets and their ring, is no spot.)
  if o.keep and not o.fixed then
    for k in pairs(taken) do if o.keep[k] or (o.gap and o.gap[k]) then rej(S, "spots on tiles kept for other ports") data.reject, data.cheap = true, true; return data end end
  end
  if not o.fixed then
    if overlaps_any(foot, o.avoid) or not can_build(S, ctx, o.machine, m, dir) then rej(S, "spots on taken or unbuildable ground") data.reject = true; return data end
    if not warm_at(S, ctx, o.machine, m, dir) then S.cold = true; data.reject = true; return data end
  end
  -- Every connection's target tile (kept free of pipes: they'd connect there); one already holding a fluid entity
  -- rules the spot out (it would join that system).
  local targets, foreign, nbrs = {}, false, {}
  for _, i in ipairs(box_ids(o.machine)) do
    for _, oc in ipairs(connections(o.machine, i, m, dir)) do
      local k = key(oc.target.x, oc.target.y)
      targets[k] = true
      if P.occupied[k] then foreign = true end
      -- (A graph machine's port tile beside another net's pipe would join it: no spot for the machine there.)
      if o.graph and o.near_pipes and o.near_pipes[k] and not o.fixed then rej(S, "spots with a port beside another net") data.reject, data.cheap = true, true; return data end
      -- (A port tile on a tile kept for the nets of the machines before it would put its pipe beside theirs.)
      if o.graph and o.keep and o.keep[k] and not o.fixed then rej(S, "spots with a port on tiles kept for other nets") data.reject, data.cheap = true, true; return data end
      if o.graph then
        local tx, ty = math.floor(oc.target.x), math.floor(oc.target.y)
        local list = {key(tx + 1, ty), key(tx - 1, ty), key(tx, ty + 1), key(tx, ty - 1)}
        local v = VEC[oc.toward]
        for n = 1, GRAPH_STUB do
          local sx, sy = tx + v[1] * n, ty + v[2] * n
          -- (A port's stub across a tile kept for the nets of the machines before it, but for the tile its own line starts from, is no spot.)
          local sk2 = key(sx, sy)
          if o.keep and o.keep[sk2] and not o.fixed and not (o.link_in and sk2 == key(o.link_in.tile.x, o.link_in.tile.y)) then
            rej(S, "spots with a port stub on kept tiles") data.reject, data.cheap = true, true; return data
          end
          list[#list + 1] = key(sx, sy)
          list[#list + 1] = key(sx + 1, sy)
          list[#list + 1] = key(sx - 1, sy)
          list[#list + 1] = key(sx, sy + 1)
          list[#list + 1] = key(sx, sy - 1)
        end
        nbrs[k] = list
      end
    end
  end
  data.targets = targets
  data.nbrs = nbrs
  if o.join then
    -- (The end tiles beside the net that is joined: each a place the route may end.)
    local list = {}
    for _, t in ipairs(o.join.ends) do list[#list + 1] = {port = {x = t.x, y = t.y}, target = {x = t.x, y = t.y}, toward = 0} end
    data.actives = foreign and {} or list
  else
    data.actives = foreign and {} or connections(o.machine, S.box, m, dir)
  end
  return data
end

-- The tiles no other part may take for the machine spot `data` with its input at `active`: the machine, the pump,
-- its output and the machine's port targets (`free` says whether a tile is open to a part or a pipe).
local function base_ctx(P, data, active)
  local T = active.target
  local tk = key(T.x, T.y)
  local others = {}
  for k in pairs(data.targets) do if k ~= tk then others[k] = true end end
  if data.graph then
    -- (A graph's machine has several nets: a pipe beside another port's tile would join the net that comes there, so those tiles are
    -- kept clear too, but for the tiles of the route's own end.)
    for k, list in pairs(data.nbrs or {}) do
      if k ~= tk then
        for _, nk2 in ipairs(list) do
          if nk2 ~= tk then others[nk2] = true end
        end
      end
    end
  end
  local reserved = {[P.pk] = true}
  for k in pairs(P.pump_tiles or {}) do reserved[k] = true end
  for k in pairs(data.taken) do reserved[k] = true end
  return {T = T, tk = tk, others = others, reserved = reserved,
    free = function(k) return not (reserved[k] or others[k] or k == tk or k == P.sk or (data.keep and data.keep[k])) end}
end

-- The output inserter and chest on the first side that fits (south, east, west, north of the machine), with, for an
-- electric machine, a pole beside the inserter and a line from the network whose poles keep off every planned part
-- and stay warm. Nil, and whether a power line was what failed.
local function find_out_parts(S, ctx, data, B)
  local o = S.o
  local R = memo(S)
  local m, w, h = data.m, data.w, data.h
  local function power_to(pp)
    local k = key(pp.x, pp.y)
    if R.power[k] == nil then
      -- (A power line is a search of its own, the heaviest thing a candidate does: one a call. The next one waits for the next
      -- call, the candidate asked again and the lines made so far remembered, `S.yield`.)
      if ctx.power and (S.pw or 0) >= 1 then S.yield = true return nil end
      if ctx.power then S.pw = (S.pw or 0) + 1; S.eng = (S.eng or 0) + 8 end
      R.power[k] = ctx.power and ctx.power(pp) or false
      if ctx.power then S.extra = (S.extra or 0) + COST.power end -- (a power line is asked once a tile: charged as it is)
    end
    return R.power[k] or nil
  end
  local free = B.free
  local unpowered = false
  for _, v4 in ipairs({2, 1, 3, 0}) do
    local v = VEC[v4]
    local half = (v[1] ~= 0) and w / 2 or h / 2
    local span = (v[1] ~= 0) and h or w
    local ks = {0}
    for k = 1, math.floor((span - 1) / 2) do ks[#ks + 1] = -k; ks[#ks + 1] = k end
    for _, k in ipairs(ks) do
      -- (Enough asked of the map for one call: the rest next time, what is known remembered.)
      if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil, false end
      local ip = center(m.x + v[1] * (half + 0.5) + (-v[2]) * k, m.y + v[2] * (half + 0.5) + v[1] * k)
      local cp = {x = ip.x + v[1], y = ip.y + v[2]}
      local ik, ck = key(ip.x, ip.y), key(cp.x, cp.y)
      local idir = inserter_toward(o.inserter, v[1], v[2])
      if free(ik) and free(ck) and can_build(S, ctx, o.inserter, ip, idir) and can_build(S, ctx, o.chest, cp, 0)
          and warm_at(S, ctx, o.inserter, ip, idir) and warm_at(S, ctx, o.chest, cp, 0) then
        local pole, line = nil, nil
        local fine = not o.pole
        for _, side in ipairs(o.pole and {1, -1} or {}) do
          local pp = center(ip.x + (-v[2]) * side, ip.y + v[1] * side)
          local qk = key(pp.x, pp.y)
          if not fine and free(qk) and qk ~= ik and qk ~= ck and can_build(S, ctx, o.pole, pp, 0) and warm_at(S, ctx, o.pole, pp, 0) then
            local l = power_to(pp)
            if S.yield then return nil, false end
            local clear = l ~= nil
            for _, lp in ipairs(l or {}) do
              local lk = key(lp.x, lp.y)
              if not free(lk) or lk == ik or lk == ck or lk == qk or not warm_at(S, ctx, o.pole, lp, 0) then clear = false end
            end
            if clear then pole, line, fine = pp, l, true else unpowered = true end
          end
        end
        if fine then return {inserter = ip, dir = idir, chest = cp, pole = pole, line = line}, unpowered end
      end
    end
  end
  return nil, unpowered
end

-- The input chests and inserters for the machine's item ingredients (`o.inputs` of them), each on a free tile beside the
-- machine with its inserter dropping into it (the chest behind), clear of the output parts, the pole and its line and each
-- other, warm, and for an electric machine with an inserter within the pole's supply area. A list of {inserter, dir, chest}
-- or nil when they don't all fit.
local function find_inputs(S, ctx, data, B, parts)
  local o = S.o
  if (o.inputs or 0) == 0 then return {} end
  local m, w, h = data.m, data.w, data.h
  local used = {[key(parts.inserter.x, parts.inserter.y)] = true, [key(parts.chest.x, parts.chest.y)] = true}
  if parts.pole then used[key(parts.pole.x, parts.pole.y)] = true end
  for _, p in ipairs(parts.line or {}) do used[key(p.x, p.y)] = true end
  local out = {}
  for _ = 1, o.inputs do
    local got
    for _, v4 in ipairs({0, 3, 1, 2}) do
      local v = VEC[v4]
      local half = (v[1] ~= 0) and w / 2 or h / 2
      local span = (v[1] ~= 0) and h or w
      local ks = {0}
      for k = 1, math.floor((span - 1) / 2) do ks[#ks + 1] = -k; ks[#ks + 1] = k end
      for _, k in ipairs(ks) do
        if got then break end
        if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
        local ip = center(m.x + v[1] * (half + 0.5) + (-v[2]) * k, m.y + v[2] * (half + 0.5) + v[1] * k)
        local cp = {x = ip.x + v[1], y = ip.y + v[2]}
        local ik, ck = key(ip.x, ip.y), key(cp.x, cp.y)
        local powered = not o.pole or (parts.pole and math.abs(ip.x - parts.pole.x) <= (o.supply or 2) and math.abs(ip.y - parts.pole.y) <= (o.supply or 2))
        -- (Its own tiles: the drop is toward the machine, the opposite way to the output's.)
        local idir = inserter_toward(o.inserter, -v[1], -v[2])
        if powered and B.free(ik) and B.free(ck) and not used[ik] and not used[ck] and can_build(S, ctx, o.inserter, ip, idir)
            and can_build(S, ctx, o.chest, cp, 0) and warm_at(S, ctx, o.inserter, ip, idir) and warm_at(S, ctx, o.chest, cp, 0) then
          got = {inserter = ip, dir = idir, chest = cp}
          used[ik], used[ck] = true, true
        end
      end
      if got then break end
    end
    if not got then return nil end
    out[#out + 1] = got
  end
  return out
end

-- A power line to pole tile `pp`, asked once a tile and one a call (the heaviest thing a candidate does: S.yield says the rest waits).
local function power_line(S, ctx, pp)
  local R = memo(S)
  local k = key(pp.x, pp.y)
  if R.power[k] == nil then
    if ctx.power and (S.pw or 0) >= 1 then S.yield = true return nil end
    if ctx.power then S.pw = (S.pw or 0) + 1; S.eng = (S.eng or 0) + 8 end
    R.power[k] = ctx.power and ctx.power(pp) or false
    if ctx.power then S.extra = (S.extra or 0) + COST.power end
  end
  return R.power[k] or nil
end

-- The pole of an electric pump (a pumpjack) and its line to the network: a free tile in the ring round the pump's footprint, clear of the
-- parts and the pipes' own tiles, warm, with a line whose poles keep clear of every planned part. {pole, line}, nil when none (S.yield: ask
-- again next call).
local function find_pump_pole(S, ctx, P, B, parts)
  local o = S.o
  local spot = S.spots[S.pi]
  local q = spot.position
  local used = {}
  local function use(p) if p then used[key(p.x, p.y)] = true end end
  use(parts.inserter) use(parts.chest) use(parts.pole)
  for _, p in ipairs(parts.line or {}) do use(p) end
  for _, inp in ipairs(parts.inputs or {}) do use(inp.inserter) use(inp.chest) end
  if parts.outlet then
    for k in pairs(parts.outlet.tiles) do used[k] = true end
    for _, t in ipairs(parts.outlet.targets) do use(t) end
  end
  local foot = {}
  for _, t in ipairs(footprint_tiles(o.pump, q, spot.direction)) do foot[t[1] .. "," .. t[2]] = true end
  local fx, fy = math.floor(q.x), math.floor(q.y)
  for _, r in ipairs({2, 3}) do
    for dx = -r, r do
      for dy = -r, r do
        if math.max(math.abs(dx), math.abs(dy)) == r then
          local pp = {x = fx + dx + 0.5, y = fy + dy + 0.5}
          local k = key(pp.x, pp.y)
          if not used[k] and not foot[k] and B.free(k) then
            if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
            if can_build(S, ctx, o.pole, pp, 0) and warm_at(S, ctx, o.pole, pp, 0) then
              local line = power_line(S, ctx, pp)
              if S.yield then return nil end
              local clear = line ~= nil
              for _, lp in ipairs(line or {}) do
                local lk = key(lp.x, lp.y)
                if used[lk] or foot[lk] or lk == k or not B.free(lk) or not warm_at(S, ctx, o.pole, lp, 0) then clear = false end
              end
              if clear then return {pole = pp, line = line} end
            end
          end
        end
      end
    end
  end
  return nil
end

-- The tank for a fluid the machine makes (`o.tank`, `o.out_fluid`): put so that its own connection meets the machine's port for that
-- fluid exactly (its port tile is the machine's target tile, facing each other), on tiles no other part, pipe or fluid entity of anyone's
-- takes, with the tank's other connections opening onto tiles no fluid entity stands on. Those tiles are kept free (the outlet stays
-- isolated: what the tank gains is what the machine made). {position, direction, tiles (a set), targets (positions)}; nil when it
-- fits nowhere (or `S.yield` is set: asked again next call).
local function find_outlet(S, ctx, P, data, B)
  local o = S.o
  for _, oc in ipairs(connections(o.machine, S.out_box, data.m, data.dir)) do
    local ok_k = key(oc.target.x, oc.target.y)
    for d = 0, 3 do
      for _, tc in ipairs(connections(o.tank, 1, {x = 0, y = 0}, d)) do
        if tc.toward == (oc.toward + 2) % 4 then
          local cx, cy = oc.target.x - tc.port.x, oc.target.y - tc.port.y -- (its port tile is the machine's target tile)
          local tw = prototypes.entity[o.tank].tile_width or 3
          local th = prototypes.entity[o.tank].tile_height or 3
          if d == 1 or d == 3 then tw, th = th, tw end
          local function aligned(v, n) return math.abs((v - (n % 2 == 1 and 0.5 or 0)) % 1) < 0.01 or math.abs((v - (n % 2 == 1 and 0.5 or 0)) % 1 - 1) < 0.01 end
          if aligned(cx, tw) and aligned(cy, th) then
            local c = {x = cx, y = cy}
            local tiles, set, fits = footprint_tiles(o.tank, c, d), {}, true
            for _, t in ipairs(tiles) do
              local k = t[1] .. "," .. t[2]
              set[k] = true
              if B.reserved[k] or k == B.tk or k == P.sk or (B.others[k] and k ~= ok_k) or P.occupied[k] then fits = false end
            end
            local targets = {}
            if fits then
              for _, tc2 in ipairs(connections(o.tank, 1, c, d)) do
                if tc2.toward ~= tc.toward or tc2.port.x ~= oc.target.x or tc2.port.y ~= oc.target.y then -- (every connection but the one that meets the machine)
                  local k = key(tc2.target.x, tc2.target.y)
                  if data.taken[k] or k == B.tk or k == P.pk or k == P.sk or P.occupied[k] or P.fluidy[k] then fits = false end
                  targets[#targets + 1] = {x = tc2.target.x, y = tc2.target.y}
                end
              end
            end
            if fits then
              if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
              if can_build(S, ctx, o.tank, c, d) and warm_at(S, ctx, o.tank, c, d) then
                return {position = c, direction = d, tiles = set, targets = targets}
              end
            end
          end
        end
      end
    end
  end
  return nil
end

-- The tile the next machine's pipe starts on: outside the connection of the machine's output box for the fluid it pipes on, a tile no
-- other part, pipe or fluid entity takes (it is kept clear for that pipe). {x, y} (a tile's center), nil when no connection of that box has one.
local function find_link_out(S, ctx, P, data, B)
  local o = S.o
  for _, oc in ipairs(connections(o.machine, S.out_box, data.m, data.dir)) do
    local k = key(oc.target.x, oc.target.y)
    if not (B.reserved[k] or k == B.tk or k == P.pk or k == P.sk or P.occupied[k] or P.fluidy[k] or data.taken[k]) then
      if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
      if can_build(S, ctx, o.pipe, oc.target, 0) and warm_at(S, ctx, o.pipe, oc.target, 0) then
        return {x = oc.target.x, y = oc.target.y, tile = k}
      end
    end
  end
  return nil
end

-- The tiles a graph machine's several outputs pipe on from: for each fluid of `o.link_outs`, a connection of its own output box with a free
-- tile outside it (no other part, pipe or fluid entity's, placeable and warm), no two of them touching (their pipes would join).
-- {fluid = {x, y, tile}}; nil when one has none.
local function find_link_outs(S, ctx, P, data, B)
  local o = S.o
  local got, used, claimed = {}, {}, {}
  for _, f in ipairs(o.link_outs) do
    local lb = S.link_boxes[f]
    local pick
    for _, oc in ipairs(connections(o.machine, lb.box, data.m, data.dir)) do
      local k = key(oc.target.x, oc.target.y)
      local touching = false
      for _, u in ipairs(used) do
        if math.abs(u.x - oc.target.x) + math.abs(u.y - oc.target.y) < 1.5 then touching = true end
      end
      -- (The tile beyond it, straight out from the port: the line has to leave the tile that way, so it is free too and kept for it.)
      local ex, ey = oc.target.x + VEC[oc.toward][1], oc.target.y + VEC[oc.toward][2]
      local ek = key(ex, ey)
      local exit_free = not (B.reserved[ek] or data.taken[ek] or ek == B.tk or ek == P.pk or ek == P.sk or P.occupied[ek] or P.fluidy[ek] or claimed[ek] or claimed[k] or
        (o.near_pipes and o.near_pipes[ek]) or (o.blocked and o.blocked[ek]) or data.targets[ek])
      -- (And not beside another port's tile: a pipe there would join the net that comes to it. The exit's own port is the exception.)
      if exit_free then
        for tk2, list in pairs(data.nbrs or {}) do
          if tk2 ~= k then
            for _, nb in ipairs(list) do if nb == ek then exit_free = false end end
          end
        end
      end
      if not pick and not touching and exit_free and not (o.near_pipes and o.near_pipes[k]) and not (B.reserved[k] or k == B.tk or k == P.pk or k == P.sk or P.occupied[k] or P.fluidy[k] or data.taken[k]) then
        if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
        if can_build(S, ctx, o.pipe, oc.target, 0) and warm_at(S, ctx, o.pipe, oc.target, 0)
            and can_build(S, ctx, o.pipe, {x = ex, y = ey}, 0) and warm_at(S, ctx, o.pipe, {x = ex, y = ey}, 0) then
          pick = {x = oc.target.x, y = oc.target.y, tile = k, exit = ek, ex = ex, ey = ey}
        end
      end
    end
    if not pick then return nil end
    got[f] = pick
    used[#used + 1] = pick
    claimed[pick.tile], claimed[pick.exit] = true, true
  end
  return got
end

local function find_parts(S, ctx, data, B, P, inner)
  local outlet
  local link
  -- (A net of a machine already placed has no parts of its own: only pipes, and a pump.)
  if S.o.fixed then return {fixed = true}, false end
  if S.o.link_outs and not inner then
    local links = find_link_outs(S, ctx, P, data, B)
    if not links then return nil, false end
    local base1 = B
    B = setmetatable({free = function(k)
      for _, l in pairs(links) do if l.tile == k or l.exit == k then return false end end
      return base1.free(k)
    end}, {__index = base1})
    local parts, unpowered = find_parts(S, ctx, data, B, P, true)
    if parts then parts.link_outs = links end
    return parts, unpowered
  end
  if S.o.link_out then
    link = find_link_out(S, ctx, P, data, B)
    if not link then return nil, false end
    local base0 = B
    B = setmetatable({free = function(k) return k ~= link.tile and base0.free(k) end}, {__index = base0})
  end
  if S.o.tank then
    outlet = find_outlet(S, ctx, P, data, B)
    if not outlet then return nil, false end
    -- (Its tiles and the tiles its other connections open onto are no other part's.)
    local base = B
    B = setmetatable({free = function(k)
      if outlet.tiles[k] then return false end
      for _, t in ipairs(outlet.targets) do if key(t.x, t.y) == k then return false end end
      return base.free(k)
    end}, {__index = base})
  end
  local parts, unpowered = find_out_parts(S, ctx, data, B)
  if parts then parts.outlet = outlet; parts.link_out = link end
  if parts and S.o.pump_pole then
    -- (An electric pump, a pumpjack: its own pole and line.)
    local parts_so_far = parts
    parts.inputs = find_inputs(S, ctx, data, B, parts)
    if not parts.inputs then return nil, unpowered end
    local pp = find_pump_pole(S, ctx, P, B, parts_so_far)
    if S.yield then return nil, unpowered end
    if not pp then return nil, true end
    parts.pump_pole, parts.pump_line = pp.pole, pp.line
    return parts, unpowered
  end
  if not parts then return nil, unpowered end
  parts.inputs = find_inputs(S, ctx, data, B, parts)
  if not parts.inputs then return nil, unpowered end
  return parts, unpowered
end

-- Tiles a pipe may not take besides the machine spot's own: the parts' tiles and, via `fluidy`, other systems.
-- Second result: the parts' tiles (a set).
local function route_ok(S, ctx, P, B, parts, gate)
  local o = S.o
  local R = memo(S)
  local block = parts.inserter and {[key(parts.inserter.x, parts.inserter.y)] = true, [key(parts.chest.x, parts.chest.y)] = true} or {}
  if parts.pole then block[key(parts.pole.x, parts.pole.y)] = true end
  for _, p in ipairs(parts.line or {}) do block[key(p.x, p.y)] = true end
  for _, inp in ipairs(parts.inputs or {}) do block[key(inp.inserter.x, inp.inserter.y)], block[key(inp.chest.x, inp.chest.y)] = true, true end
  if parts.pump_pole then
    block[key(parts.pump_pole.x, parts.pump_pole.y)] = true
    for _, p in ipairs(parts.pump_line or {}) do block[key(p.x, p.y)] = true end
  end
  -- (A graph machine's links leave by their exit tiles: this machine's own input route keeps off those and the tiles round them, or the line that
  -- comes to leave there would find itself beside it.)
  for _, l in pairs(parts.link_outs or {}) do
    if l.ex then
      block[key(l.ex, l.ey)] = true
      for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do block[key(l.ex + v[1], l.ey + v[2])] = true end
    end
  end
  if parts.outlet then
    for k in pairs(parts.outlet.tiles) do block[k] = true end
    for _, t in ipairs(parts.outlet.targets) do block[key(t.x, t.y)] = true end
  end
  local blocked = (o.branch and o.branch.blocked) or o.blocked
  return function(x, y)
    local k = x .. "," .. y
    -- (A branch starts on a tile of the line's own header: a pipe the layout already has.)
    if P.pseudo and k == P.sk then return true end
    if blocked and blocked[k] then return false end
    if B.reserved[k] or block[k] or B.others[k] or P.fluidy[k] then return false end
    if R.pipe[k] == nil then
      -- (A graph's search asks the map at most BFS_ENGINE questions a call: nil, later, with the quota spent and this answer missing.)
      if gate and o.graph and (S.eng or 0) >= BFS_ENGINE then return nil end
      local p = {x = x + 0.5, y = y + 0.5}
      local c = can_build(S, ctx, o.pipe, p, 0)
      if c and gate and o.graph and (S.eng or 0) >= BFS_ENGINE then return nil end
      R.pipe[k] = c and warm_at(S, ctx, o.pipe, p, 0)
    end
    return R.pipe[k]
  end, block
end

-- The compatible pipe-to-ground endpoints standing on a lane's line (a row for east-west lanes, a column for the
-- others), as their tile coordinate along it, over the pump's window and a reach beyond it each way (the lane's ends
-- are inside the window, but what could pair with them isn't): one area read per line a search looks at, kept in RT.
local function line_endpoints(S, ctx, P, horizontal, line)
  local R = memo(S)
  local k = (horizontal and "h" or "v") .. line .. ":" .. table.concat(P.window, ",")
  if R.lanes[k] then return R.lanes[k] end
  S.eng = (S.eng or 0) + 4 -- (an area read)
  local o = S.o
  local u = ug_proto(o.ground)
  local w = P.window
  local reach = u.reach
  local area = horizontal and {{w[1] - reach - 1, line}, {w[3] + reach + 2, line + 1}} or {{line, w[2] - reach - 1}, {line + 1, w[4] + reach + 2}}
  local out = {}
  for _, ent in ipairs(ctx.surface.find_entities_filtered{area = area, type = "pipe-to-ground"}) do
    local u2 = ug_proto(ent.name)
    -- (Its underground side looks along this line, and it pairs with ours: the same categories.)
    local dir = math.floor(ent.direction / 4) % 4
    local toward = u2 and (u2.base + 2 + dir) % 4
    if u2 and cats_share(u2.cats, u.cats) and toward % 2 == (horizontal and 1 or 0) then
      out[#out + 1] = math.floor(horizontal and ent.position.x or ent.position.y)
    end
  end
  R.lanes[k] = out
  return out
end

-- Whether a lane for an underground pair between tiles (ax, ay) and (bx, by) along direction v is clear: no compatible
-- endpoint of anything else (standing, or reserved by another goal) on that line within reach of either end
-- (one in the lane would steal a mate; one just beyond could re-pair with an end), and none of this line's own.
local function lane_ok(S, ctx, P, v, ax, ay, bx, by)
  local o = S.o
  local u = ug_proto(o.ground)
  local horizontal = v == 1 or v == 3
  local line = horizontal and ay or ax
  local lo, hi = math.min(horizontal and ax or ay, horizontal and bx or by), math.max(horizontal and ax or ay, horizontal and bx or by)
  for _, pos in ipairs(line_endpoints(S, ctx, P, horizontal, line)) do
    if pos >= lo - u.reach and pos <= hi + u.reach then S.lwhy = "standing" return false end
  end
  for _, lane in ipairs(S.lanes or {}) do
    -- (The layout's own pairs need only their spans apart: the ends of a pair face each other, so a pair wholly outside another's span has nothing to pair
    -- with; another goal's or a standing pair is kept a reach away.)
    local r = lane.own and 0 or u.reach
    if lane.axis == (horizontal and "x" or "y") and lane.line == line and cats_share(lane.cats, u.cats)
        and lane.hi + r >= lo and lane.lo - r <= hi then S.lwhy = lane.own and "own-lane" or "other-lane" return false end
  end
  return true
end

-- Whether an underground pair can stand with its entrance at (x, y) + v and its exit d further (tile coordinates, v
-- 0-3): both ends free of the layout's other tiles and placeable and warm, with the normal connection of the
-- entrance looking back at (x, y) and the exit's forward, and the lane clear (lane_ok).
local function route_jump(S, ctx, P, B, block)
  local o = S.o
  local u = ug_proto(o.ground)
  local R = memo(S)
  -- (A graph's probe asks the map at most BFS_ENGINE questions a call: with the call's quota spent, and an answer still missing, the probe says nil -- later, the
  -- answers it has are kept -- and the search goes on from this probe in the next call.)
  local function over() return o.graph and (S.eng or 0) >= BFS_ENGINE end
  return function(x, y, v, d)
    if S.banned and S.banned[x .. "," .. y .. "|" .. v .. "|" .. d] then return false end
    local ax, ay = x + VEC[v][1], y + VEC[v][2]
    local bx, by = ax + VEC[v][1] * d, ay + VEC[v][2] * d
    local function end_ok(tx, ty, toward)
      local k = tx .. "," .. ty
      -- (A graph's pair ends may stand in the rings round ports, which only keep pipes off: not on a port's tile or its stub, nor on a part.)
      local blocked_end
      if o.core then blocked_end = B.reserved[k] or o.core[k] or k == B.tk else blocked_end = not B.free(k) end
      if blocked_end or block[k] then if M.debug then S.jrej = S.jrej or {}; local w = (block[k] and "part" or "free") .. (B.keepset and "" or ""); S.jrej[w] = (S.jrej[w] or 0) + 1 end return false end
      local p = {x = tx + 0.5, y = ty + 0.5}
      local dir = ground_dir(u, toward)
      local mk = k .. "|" .. dir
      if R.jump[mk] == nil then
        if over() then return nil end
        local c = can_build(S, ctx, o.ground, p, dir)
        if c and over() then return nil end
        R.jump[mk] = c and warm_at(S, ctx, o.ground, p, dir)
      end
      if M.debug and not R.jump[mk] then S.jrej = S.jrej or {}; S.jrej.build = (S.jrej.build or 0) + 1 end
      return R.jump[mk]
    end
    local e1 = end_ok(ax, ay, (v + 2) % 4)
    if e1 == nil then return nil end
    local e2 = e1 and end_ok(bx, by, v)
    if e2 == nil then return nil end
    if e2 and over() then return nil end
    local lok = e2 and lane_ok(S, ctx, P, v, ax, ay, bx, by)
    if M.debug and e2 and not lok then S.jrej = S.jrej or {}; S.jrej[S.lwhy or "lane"] = (S.jrej[S.lwhy or "lane"] or 0) + 1 end
    return e1 and e2 and lok
  end
end

-- The pairs a route's jumps make, each {a, b (entrance, exit), dir_a, dir_b, axis, line, lo, hi, cat}, or nil when two of
-- the layout's own tiles would meet (an endpoint on a pipe of the path, on another endpoint, or two lanes overlapping
-- on a line).
local function ground_pairs(S, path, jumps)
  if not jumps or #jumps == 0 then return {} end
  local u = ug_proto(S.o.ground)
  local tiles = {}
  for _, p in ipairs(path) do tiles[key(p.x, p.y)] = true end
  local out = {}
  for _, g in ipairs(jumps or {}) do
    local ka, kb = key(g.a.x, g.a.y), key(g.b.x, g.b.y)
    if tiles[ka] or tiles[kb] then return nil, "an end on a tile of the route or of another pair (" .. (tiles[ka] and ka or kb) .. ")", g.jk end
    tiles[ka], tiles[kb] = true, true
    local horizontal = g.v == 1 or g.v == 3
    local lo, hi = math.min(horizontal and g.a.x or g.a.y, horizontal and g.b.x or g.b.y), math.max(horizontal and g.a.x or g.a.y, horizontal and g.b.x or g.b.y)
    local line = math.floor(horizontal and g.a.y or g.a.x)
    local axis = horizontal and "x" or "y"
    for _, other in ipairs(out) do
      if other.axis == axis and other.line == line and other.hi >= lo and other.lo <= hi then return nil, "two lanes overlapping on line " .. line, g.jk end
    end
    out[#out + 1] = {a = g.a, b = g.b, dir_a = ground_dir(u, (g.v + 2) % 4), dir_b = ground_dir(u, g.v), axis = axis, line = line,
      lo = math.floor(lo), hi = math.floor(hi), cat = u.cat, cats = u.cats}
  end
  return out
end

local entity_box
local function publish(S, ctx, P, data, att, path)
  local o = S.o
  local q = S.spots[S.pi].position
  local pseudo = S.spots[S.pi].pseudo
  local link = S.spots[S.pi].link
  local parts = att.parts
  -- (A branch's path starts on a header tile that is already a pipe: only the tiles after it are new.)
  if pseudo then table.remove(path, 1) end
  local grounds, gwhy, gjk = ground_pairs(S, path, att.R.grounds)
  if not grounds then S.gwhy, S.gjk = gwhy, gjk return nil end
  if parts.fixed then
    -- (A net of a placed machine: its pipes, the pairs and a pump; the machine, its port and box are the ones planned.)
    local all = {}
    if not link then all[1] = q end
    for _, p in ipairs(path) do all[#all + 1] = p end
    local pb = (not link) and entity_box(o.pump, q, S.spots[S.pi].direction) or nil
    local x0, y0, x1, y1 = math.huge, math.huge, -math.huge, -math.huge
    if pb then x0, y0, x1, y1 = pb.left_top.x, pb.left_top.y, pb.right_bottom.x, pb.right_bottom.y end
    for _, p in ipairs(all) do
      x0, y0 = math.min(x0, p.x - 0.5), math.min(y0, p.y - 0.5)
      x1, y1 = math.max(x1, p.x + 0.5), math.max(y1, p.y + 0.5)
    end
    for _, g in ipairs(grounds) do
      x0, y0 = math.min(x0, g.a.x - 0.5, g.b.x - 0.5), math.min(y0, g.a.y - 0.5, g.b.y - 0.5)
      x1, y1 = math.max(x1, g.a.x + 0.5, g.b.x + 0.5), math.max(y1, g.a.y + 0.5, g.b.y + 0.5)
    end
    return {net_only = true, pump = (not link) and {position = q, direction = S.spots[S.pi].direction} or nil, pipes = path, grounds = grounds,
      machine = {position = data.m, direction = data.dir}, box = S.box, live = S.live, port = (o.join and o.join.port) or att.T, area = box(x0, y0, x1, y1)}
  end
  local all = {(pseudo or link) and parts.inserter or q, parts.inserter, parts.chest}
  for _, p in ipairs(path) do all[#all + 1] = p end
  for _, p in ipairs(parts.line or {}) do all[#all + 1] = p end
  if parts.pole then all[#all + 1] = parts.pole end
  for _, inp in ipairs(parts.inputs or {}) do all[#all + 1] = inp.inserter; all[#all + 1] = inp.chest end
  if parts.pump_pole then
    all[#all + 1] = parts.pump_pole
    for _, p in ipairs(parts.pump_line or {}) do all[#all + 1] = p end
  end
  local foot = data.foot
  local x0, y0, x1, y1 = foot.left_top.x, foot.left_top.y, foot.right_bottom.x, foot.right_bottom.y
  local outlet = parts.outlet
  if outlet then
    local tb = entity_box(o.tank, outlet.position, outlet.direction)
    x0, y0, x1, y1 = math.min(x0, tb.left_top.x), math.min(y0, tb.left_top.y), math.max(x1, tb.right_bottom.x), math.max(y1, tb.right_bottom.y)
    for _, t in ipairs(outlet.targets) do all[#all + 1] = t end
  end
  for _, p in ipairs(all) do
    x0, y0 = math.min(x0, p.x - 0.5), math.min(y0, p.y - 0.5)
    x1, y1 = math.max(x1, p.x + 0.5), math.max(y1, p.y + 0.5)
  end
  return {pump = (not pseudo and not link) and {position = q, direction = S.spots[S.pi].direction} or nil, pipes = path, grounds = grounds, machine = {position = data.m, direction = data.dir},
    box = S.box, live = S.live, port = att.T, inserter = {position = parts.inserter, direction = parts.dir}, chest = parts.chest,
    pole = parts.pole, line = parts.line, inputs = parts.inputs, area = box(x0, y0, x1, y1), pump_pole = parts.pump_pole, pump_line = parts.pump_line,
    field = S.field, link_out = parts.link_out and {x = parts.link_out.x, y = parts.link_out.y, box = S.out_box, live = S.out_live} or nil,
    link_outs = parts.link_outs and (function()
      local m = {}
      for f, l in pairs(parts.link_outs) do m[f] = {x = l.x, y = l.y, ex = l.ex, ey = l.ey, box = S.link_boxes[f].box, live = S.link_boxes[f].live} end
      return m
    end)() or nil,
    link_in = link and {x = S.o.link_in.tile.x, y = S.o.link_in.tile.y, from = S.o.link_in.from} or nil,
    outlet = outlet and {position = outlet.position, direction = outlet.direction, targets = outlet.targets, box = S.out_box, live = S.out_live} or nil}
end

local function tile_box(p) return box(p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5) end
entity_box = function(name, p, dir)
  local _, w, h = footprint_tiles(name, p, dir or 0)
  return box(p.x - w / 2, p.y - h / 2, p.x + w / 2, p.y + h / 2)
end

-- The boxes a layout takes, one per part (the machine, the pump, the inserter, the chest, each pole), a box per
-- straight run of pipe: what other goals keep clear of (goals.areas_on), not one box round a long line.
-- `o` names the machine and pump entities.
function M.layout_boxes(L, o)
  -- (A net of a placed machine: only its pump, pipes and pairs are its own.)
  local out = L.net_only and {} or {entity_box(o.machine, L.machine.position, L.machine.direction), tile_box(L.inserter.position), tile_box(L.chest)}
  if L.pump then out[#out + 1] = entity_box(o.pump, L.pump.position, L.pump.direction) end
  if L.pump_pole then out[#out + 1] = tile_box(L.pump_pole) end
  for _, p in ipairs(L.pump_line or {}) do out[#out + 1] = tile_box(p) end
  if L.outlet then
    -- (The tank, and the tiles its other connections open onto: nobody's pipe joins an outlet.)
    out[#out + 1] = entity_box(o.tank, L.outlet.position, L.outlet.direction)
    for _, t in ipairs(L.outlet.targets or {}) do out[#out + 1] = tile_box(t) end
  end
  if L.pole then out[#out + 1] = tile_box(L.pole) end
  for _, p in ipairs(L.line or {}) do out[#out + 1] = tile_box(p) end
  for _, inp in ipairs(L.inputs or {}) do
    out[#out + 1] = tile_box(inp.inserter)
    out[#out + 1] = tile_box(inp.chest)
  end
  -- (An underground pair's two tiles; the lane between them is not claimed: the surface above it stays free.)
  for _, g in ipairs(L.grounds or {}) do
    out[#out + 1] = tile_box(g.a)
    out[#out + 1] = tile_box(g.b)
  end
  local run
  for _, p in ipairs(L.pipes) do
    local extend = false
    if run then
      local dx, dy = p.x - run.last.x, p.y - run.last.y
      if math.abs(dx) + math.abs(dy) < 1.01 then
        if not run.axis then run.axis, extend = (math.abs(dx) > 0.5) and "x" or "y", true
        elseif (run.axis == "x" and math.abs(dy) < 0.01) or (run.axis == "y" and math.abs(dx) < 0.01) then extend = true end
      end
    end
    if extend then
      local b = run.box
      b.left_top.x, b.left_top.y = math.min(b.left_top.x, p.x - 0.5), math.min(b.left_top.y, p.y - 0.5)
      b.right_bottom.x, b.right_bottom.y = math.max(b.right_bottom.x, p.x + 0.5), math.max(b.right_bottom.y, p.y + 0.5)
      run.last = p
    else
      run = {box = tile_box(p), last = p}
      out[#out + 1] = run.box
    end
  end
  return out
end

-- A compatible endpoint (it shares a category and looks along the line) standing on pair `g`'s line within reach of its
-- ends, other than those `own(ent)` says are the layout's own (it would steal a mate or re-pair with an end), or nil.
-- Looks as far as planning did, beyond the lane. Read live: this is the check made as a layout is published and again
-- before a missing end is put back.
local function foreign_endpoint(surface, own, u, g)
  local horizontal = g.axis == "x"
  local area = horizontal and {{g.lo - u.reach, g.line}, {g.hi + u.reach + 1, g.line + 1}} or {{g.line, g.lo - u.reach}, {g.line + 1, g.hi + u.reach + 1}}
  for _, ent in ipairs(surface.find_entities_filtered{area = area, type = "pipe-to-ground"}) do
    if not (own and own(ent)) then
      local u2 = ug_proto(ent.name)
      local toward = u2 and (u2.base + 2 + math.floor(ent.direction / 4)) % 4
      if u2 and cats_share(u2.cats, u.cats) and toward % 2 == (horizontal and 1 or 0) then return ent end
    end
  end
  return nil
end
local publish_clash
-- The tiles of a layout where a fluid entity of someone else would join it: each pipe, each end of a pair, and the tile
-- outside each of the machine's fluid connections (what other goals' fluid lines claim the same way: M.claims).
local function fluid_tiles(L, o)
  local out = {}
  for _, p in ipairs(L.pipes) do out[#out + 1] = key(p.x, p.y) end
  for _, g in ipairs(L.grounds or {}) do
    out[#out + 1] = key(g.a.x, g.a.y)
    out[#out + 1] = key(g.b.x, g.b.y)
  end
  local targets = {}
  for _, i in ipairs(box_ids(o.machine)) do
    for _, c in ipairs(connections(o.machine, i, L.machine.position, L.machine.direction)) do
      targets[#targets + 1] = key(c.target.x, c.target.y)
    end
  end
  -- (The tank's other connections open onto tiles that stay clear of fluid entities, like the machine's.)
  for _, t in ipairs(L.outlet and L.outlet.targets or {}) do targets[#targets + 1] = key(t.x, t.y) end
  return out, targets
end

-- Whether layout L can't be published now: it overlaps what others reserved (`fresh` boxes, built once for the layout), a
-- fluid tile of theirs is on or beside one of its own, a fluid entity stands on or beside them on the map now, or a
-- pair's lane has a compatible endpoint of someone else on its line (reserved by another goal, or standing).
publish_clash = function(S, ctx, L, fresh, part)
  -- (`part` 1, 2 or 3: a graph's layout is checked in three calls: the reservations, then the claims and tiles, then the map; nil: all at once.)
  local o = S.o
  if fresh and (not part or part == 1) then
    local mine = M.layout_boxes(L, o)
    local area = L.area
    for _, a in ipairs(fresh) do
      -- (Most reservations are far from the layout: one test against its area before the boxes of its parts.)
      if site.overlaps(a, area) then
        for _, b in ipairs(mine) do if site.overlaps(a, b) then return true end end
      end
    end
  end
  if part == 1 then return false end
  local pcl = M.debug and helpers.create_profiler()
  -- (A graph's layout: the claims near it are read in a call of their own, kept for the next, which checks them.)
  local cpart, mpart = 2, 2
  if o.graph then
    cpart, mpart = 3, 3
    if part == 2 then
      local at = L.area
      S.cl_list = ctx.claims and ctx.claims({x0 = math.floor(at.left_top.x) - 4, y0 = math.floor(at.left_top.y) - 4, x1 = math.floor(at.right_bottom.x) + 4, y1 = math.floor(at.right_bottom.y) + 4}) or {}
      if pcl then pcl.stop(); rcon.print({"", "  [claims read] ", pcl}) end
      return false
    end
  end
  local tiles, targets = fluid_tiles(L, o)
  if pcl then pcl.stop(); rcon.print({"", "  [fluid_tiles part " .. tostring(part) .. " pipes " .. #L.pipes .. "] ", pcl}); pcl.reset(); pcl.restart() end
  local function parse2(k)
    local x, y = k:match("^(-?%d+),(-?%d+)$")
    return tonumber(x), tonumber(y)
  end
  -- (Only what is near the layout: its area and a margin; the claims and lanes of every goal on the surface aren't read.)
  local at = L.area
  local near_claims = {x0 = math.floor(at.left_top.x) - 4, y0 = math.floor(at.left_top.y) - 4, x1 = math.floor(at.right_bottom.x) + 4, y1 = math.floor(at.right_bottom.y) + 4}
  if ctx.claims and (not part or part == cpart) then
    local list_of = o.graph and S.cl_list
    S.cl_list = nil
    if list_of and #list_of == 0 then
      -- (Nothing is claimed near: nothing to build or compare.)
    elseif list_of then
      -- (A graph's: the layout's few tiles and their neighbours as a set, the long list of claims walked once: no big set made, none for the collector.)
      local mine = {}
      for _, list in ipairs({tiles, targets}) do
        for _, k in ipairs(list) do
          local x, y = parse2(k)
          for _, v in ipairs({{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do mine[(x + v[1]) .. "," .. (y + v[2])] = true end
        end
      end
      for _, k in ipairs(list_of) do if mine[k] then return true end end
    else
      local claimed = {}
      for _, k in ipairs(ctx.claims(near_claims)) do claimed[k] = true end
      for _, list in ipairs({tiles, targets}) do
        for _, k in ipairs(list) do
          local x, y = parse2(k)
          for _, v in ipairs({{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do
            if claimed[(x + v[1]) .. "," .. (y + v[2])] then return true end
          end
        end
      end
    end
  end
  if pcl then pcl.stop(); rcon.print({"", "  [claims section " .. #tiles .. "/" .. #targets .. " pre " .. tostring(o.graph and "g") .. "] ", pcl}); pcl.reset(); pcl.restart() end
  if part == mpart then return false end
  local a = L.area
  local near, occupied = fluid_neighbourhood(ctx.surface, {{a.left_top.x - 2, a.left_top.y - 2}, {a.right_bottom.x + 2, a.right_bottom.y + 2}})
  if pcl then pcl.stop(); rcon.print({"", "  [neighbourhood " .. tostring(part) .. "] ", pcl}); pcl.reset(); pcl.restart() end
  for _, k in ipairs(tiles) do if near[k] then return true end end
  for _, k in ipairs(targets) do if occupied[k] then return true end end
  if #(L.grounds or {}) > 0 then
    local u = ug_proto(o.ground)
    local lanes = ctx.lanes and ctx.lanes({x0 = near_claims.x0 - 14, y0 = near_claims.y0 - 14, x1 = near_claims.x1 + 14, y1 = near_claims.y1 + 14}) or {}
    for _, g in ipairs(L.grounds) do
      for _, lane in ipairs(lanes) do
        if lane.axis == g.axis and lane.line == g.line and cats_share(lane.cats, g.cats) and lane.hi + u.reach >= g.lo and lane.lo - u.reach <= g.hi then return true end
      end
      if foreign_endpoint(ctx.surface, nil, u, g) then return true end
    end
  end
  return false
end

-- A box with a margin round `a`: what a check of a layout reads of what others reserve.
local function near_box(a)
  return {left_top = {x = a.left_top.x - 4, y = a.left_top.y - 4}, right_bottom = {x = a.right_bottom.x + 4, y = a.right_bottom.y + 4}}
end

-- A fluid resource's wells (docs/plans/fluids-complex.md commit 6). Stage "field": the wells of `o.field.resource` within each of FIELD_RADII
-- of home, one radius a call (the paged scan of outposts, a well being a one-tile patch); then each well in turn, nearest first: taken
-- (a drill of anyone's stands on it, or another goal reserved the ground), or what its yield gives against what the line needs. The first
-- free one that gives enough is the field; else the line fails with a distinct code before anything is built: NO_WELL (none within
-- reach), FOREIGN_WELL (all taken), LOW_YIELD (the best free one gives too little: what it gives, and what can be asked of it).
local FIELD_CELL = 32 -- side of a scan area (tiles)
local FIELD_BATCH = 200 -- wells put in order a call
local FIELD_RINGS = {1, 2, 3, 5, 8} -- rings of areas round the home's own, in areas: 32, 64, 96, 160 and 256 tiles
local FIELD_RADII = {}
for i, r in ipairs(FIELD_RINGS) do FIELD_RADII[i] = r * FIELD_CELL end
M.FIELD_RADII = FIELD_RADII

-- Units a second a drill `drill` (an entity name) takes from a fluid well `res` (an entity) now: the recipe's amount a cycle, the well's
-- yield (its amount against the resource's normal amount), the drill's speed over the mining time.
function M.well_rate(drill, res)
  local rp = res.prototype
  local props = rp.mineable_properties
  local product = props and props.products and props.products[1]
  local dp = prototypes.entity[drill]
  local normal = rp.normal_resource_amount or 300000
  local per_cycle = product and (product.amount or product.amount_max or 10) or 10
  return per_cycle * (res.amount / normal) * (dp.mining_speed or 1) / math.max(props and props.mining_time or 1, 0.01)
end

-- The areas of ring `i`, nearest the home's first (ties by x, y): the 32-tile areas whose own distance (in areas) from the home's is more
-- than the ring before's and at most this one's (the first ring's from 0).
local function field_cells(o, i)
  local hx, hy = math.floor(o.home.x / FIELD_CELL), math.floor(o.home.y / FIELD_CELL)
  local lo, hi = FIELD_RINGS[i - 1] or -1, FIELD_RINGS[i] -- (the first ring takes the home's own area too)
  local list = {}
  for gx = hx - hi, hx + hi do
    for gy = hy - hi, hy + hi do
      local d = math.max(math.abs(gx - hx), math.abs(gy - hy))
      if d > lo and d <= hi then
        local cx, cy = (gx + 0.5) * FIELD_CELL, (gy + 0.5) * FIELD_CELL
        list[#list + 1] = {gx, gy, (cx - o.home.x) ^ 2 + (cy - o.home.y) ^ 2}
      end
    end
  end
  table.sort(list, function(a, b)
    if a[3] ~= b[3] then return a[3] < b[3] end
    if a[1] ~= b[1] then return a[1] < b[1] end
    return a[2] < b[2]
  end)
  return list
end

-- Stage "field", a call a step of it, every well within reach looked at before the line fails: ring by ring (nearest first), a ring's areas
-- one after another (a budgeted area a call, so an empty map isn't asked all at once, and no result is cut by a limit), then the wells found
-- there, nearest first, one a call: taken (a drill of anyone's stands on it, or another goal reserved the ground), no room for the pumpjack,
-- or its yield against what the crafts take. The first free one that gives enough is the field. With no ring left: LOW_YIELD (some free well
-- was looked at: what the best gives), else NO_FLUID_SITE (free, no room), else FOREIGN_WELL (all taken), else NO_WELL.
local function field_step(S, ctx, W)
  local o = S.o
  local F = o.field
  local ring = FIELD_RINGS[S.fi]
  if not ring then
    local reach = FIELD_RADII[#FIELD_RADII]
    if (S.best or 0) > 0 then
      fail(S, "LOW_YIELD", "the best free " .. F.resource .. " well within " .. reach .. " tiles of home gives " .. math.floor(S.best * 100) / 100 .. " " .. o.fluid .. " a second with a " ..
        o.pump .. " and the line needs " .. math.floor(F.need * 100) / 100 .. "; ask for at most " .. math.floor(S.best / F.need * 1000) / 10 .. "% of that")
    elseif (S.nospot or 0) > 0 then
      fail(S, "NO_FLUID_SITE", "no room for a " .. o.pump .. " on any free " .. F.resource .. " well within " .. reach .. " tiles of home (" .. S.nospot .. " free)")
    elseif (S.taken or 0) > 0 then
      fail(S, "FOREIGN_WELL", "every " .. F.resource .. " well within " .. reach .. " tiles of home is taken: a drill or another goal's ground is on it (" .. S.taken .. " wells)")
    else
      fail(S, "NO_WELL", "no " .. F.resource .. " well within " .. reach .. " tiles of home for a " .. o.pump .. " to mine")
    end
    return W
  end
  if not S.fcells then
    S.fcells, S.fc, S.wells, S.wi, S.fphase = field_cells(o, S.fi), 1, {}, 1, "scan"
  end
  if S.fphase == "scan" then
    local c = S.fcells[S.fc]
    if not c then
      -- (The wells found are put in order below, in batches.)
      S.fphase, S.oi, S.bk, S.bsorted = "order", 1, {}, nil
      return W
    end
    W = W - COST.field
    S.fc = S.fc + 1
    local x0, y0 = c[1] * FIELD_CELL, c[2] * FIELD_CELL
    local reach2 = FIELD_RADII[#FIELD_RADII] ^ 2
    for _, w in ipairs(ctx.surface.find_entities_filtered{area = {{x0, y0}, {x0 + FIELD_CELL, y0 + FIELD_CELL}}, name = F.resource}) do
      -- (An area's corner may lie past the reach: only wells within it count.)
      if (w.position.x - o.home.x) ^ 2 + (w.position.y - o.home.y) ^ 2 <= reach2 then
        S.wells[#S.wells + 1] = {x = w.position.x, y = w.position.y, amount = w.amount}
      end
    end
    return W
  end
  if S.fphase == "order" then
    -- A batch of the wells into buckets by distance from home (4 tiles wide, so a bucket holds a few): no sort of the whole ring at once.
    local n = 0
    while S.oi <= #S.wells and n < FIELD_BATCH do
      local w = S.wells[S.oi]
      local b = math.floor(math.sqrt((w.x - o.home.x) ^ 2 + (w.y - o.home.y) ^ 2) / 4)
      S.bk[b] = S.bk[b] or {}
      table.insert(S.bk[b], w)
      S.oi, n = S.oi + 1, n + 1
    end
    W = W - COST.well * n / 8
    if S.oi > #S.wells then
      local keys = {}
      for b in pairs(S.bk) do keys[#keys + 1] = b end
      table.sort(keys)
      -- (Tried bucket by bucket, a bucket put in order (distance, x, y) when it is reached: a few wells.)
      S.bkeys, S.bi, S.bj, S.wells, S.oi, S.fphase = keys, 1, 1, nil, nil, "eval"
    end
    return W
  end
  local bucket = S.bkeys[S.bi] and S.bk[S.bkeys[S.bi]]
  if bucket and S.bj == 1 and not S.bsorted then
    table.sort(bucket, function(a, c)
      local da, dc = (a.x - o.home.x) ^ 2 + (a.y - o.home.y) ^ 2, (c.x - o.home.x) ^ 2 + (c.y - o.home.y) ^ 2
      if da ~= dc then return da < dc end
      if a.x ~= c.x then return a.x < c.x end
      return a.y < c.y
    end)
    S.bsorted = true
  end
  local w = bucket and bucket[S.bj]
  if bucket and not w then
    S.bi, S.bj, S.bsorted = S.bi + 1, 1, nil
    return W
  end
  if not w then
    S.fi, S.fcells, S.bk, S.bkeys, S.bi, S.bj = S.fi + 1, nil, nil, nil, nil, nil
    return W
  end
  W = W - COST.well
  S.bj = S.bj + 1
  local at = {x = w.x, y = w.y}
  if #ctx.surface.find_entities_filtered{position = at, radius = 1.6, type = "mining-drill"} > 0 or inside_any(at, o.avoid) then
    S.taken = (S.taken or 0) + 1
    return W
  end
  -- (A well's yield: its amount now; the drill's rate on the entity itself.)
  local res = ctx.surface.find_entities_filtered{name = F.resource, position = at, radius = 0.6, limit = 1}[1]
  if not res then S.taken = (S.taken or 0) + 1 return W end
  local rate = M.well_rate(o.pump, res)
  if rate < F.need * (F.margin or 1) then
    if rate > (S.best or 0) then S.best = rate end
    return W
  end
  -- (The pumpjack's spots on it: each direction it can stand in, warm, out of the reserved boxes.)
  local spots = {}
  for dir = 0, 3 do
    local conn = connections(o.pump, 1, at, dir)[1]
    if conn and ctx.surface.can_place_entity{name = o.pump, position = at, direction = util.direction_arg(dir), force = ctx.force,
        build_check_type = defines.build_check_type.manual} and warm(ctx.surface, o.pump, at, dir) then
      spots[#spots + 1] = {position = {x = at.x, y = at.y}, direction = dir, output = conn.target, d = util.distance(at, o.home)}
    end
  end
  if #spots == 0 then
    S.nospot = (S.nospot or 0) + 1
    return W
  end
  S.field, S.spots = {x = w.x, y = w.y, amount = w.amount, rate = rate}, spots
  S.stage, S.pi, S.ci, S.ai, S.tried = "sites", 1, 0, 1, 0
  return W
end

-- The box a search starts out of what others reserve: round `home`, where the pumps are tried first (what lies farther is read
-- when a layout is published: its check reads what is round it, and what clashes joins the avoided boxes).
local START_REACH = 96
local function grown_box(a, m)
  return {left_top = {x = a.left_top.x - m, y = a.left_top.y - m}, right_bottom = {x = a.right_bottom.x + m, y = a.right_bottom.y + m}}
end
local function start_avoid(avoid, home)
  if type(avoid) ~= "function" then return avoid end
  return avoid({left_top = {x = home.x - START_REACH, y = home.y - START_REACH}, right_bottom = {x = home.x + START_REACH, y = home.y + START_REACH}})
end

-- Why the tiles round a route's two ends can't be piped: each with the sets that hold it (N beside another net, p beside a port, R reserved, X a part's,
-- O another port's, F beside a fluid entity, Q one's, A reserved by someone, W not buildable), for the words of a failure.
local function route_why(S, ctx, P, B, block, sx, sy, tx, ty)
  local o = S.o
  local function why(x, y)
    local k = x .. "," .. y
    local f = ""
    if o.blocked and o.blocked[k] then
      f = f .. (o.near_pipes and o.near_pipes[k] and "N" or "p")
      -- (What puts a port-ring tile in the set: which slot's target or exit tile it is beside.)
      if not (o.near_pipes and o.near_pipes[k]) and S.row and S.row.block then
        for i, sb in ipairs(M.slot_blocks(S.row.block)) do
          local F = sb.fluid
          if not F.net_only then
            for _, bi in ipairs(box_ids(F.machine.entity)) do
              for _, c in ipairs(connections(F.machine.entity, bi, F.machine.position, F.machine.direction)) do
                if math.abs(math.floor(c.target.x) - x) + math.abs(math.floor(c.target.y) - y) <= 1 then f = f .. "<s" .. i .. "b" .. bi .. "@" .. math.floor(c.target.x) .. "," .. math.floor(c.target.y) end
              end
            end
            for fl, l in pairs(F.link_outs or {}) do
              if l.ex and math.abs(math.floor(l.ex) - x) + math.abs(math.floor(l.ey) - y) <= 1 then f = f .. "<s" .. i .. "exit-" .. fl end
            end
          end
        end
      end
    end
    if B.reserved[k] then f = f .. "R" end
    if block[k] then f = f .. "X" end
    if B.others[k] then f = f .. "O" end
    if P.fluidy[k] then f = f .. "F" end
    if P.occupied[k] then f = f .. "Q" end
    for i, a in ipairs(o.avoid) do
      local px, py = x + 0.5, y + 0.5
      if px > a.left_top.x and px < a.right_bottom.x and py > a.left_top.y and py < a.right_bottom.y then
        f = f .. "A#" .. i .. "[" .. a.left_top.x .. "," .. a.left_top.y .. "," .. a.right_bottom.x .. "," .. a.right_bottom.y .. "]"
        break
      end
    end
    -- (Test-only, M.debug, set by a test's script and by nothing in a real game: the map is asked directly, so the search's own counters and memo, which are
    -- saved, are untouched.)
    if M.debug and not util.can_build(ctx.surface, ctx.force, o.pipe, {x = x + 0.5, y = y + 0.5}, 0) then f = f .. "W" end
    return k .. ":" .. (f == "" and "free" or f)
  end
  local parts = {}
  for _, e in ipairs({{sx, sy, "start"}, {tx, ty, "end"}}) do
    local list = {e[3] .. " " .. why(e[1], e[2])}
    for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do list[#list + 1] = why(e[1] + v[1], e[2] + v[2]) end
    parts[#parts + 1] = table.concat(list, " ")
  end
  -- (Whose pipes are beside the start: slot and tile, for a start the sets turn down.)
  local owners = {}
  if M.debug and S.row and S.row.block then
    for i, sb in ipairs(M.slot_blocks(S.row.block)) do
      for _, p in ipairs(sb.fluid.pipes or {}) do
        if math.abs(math.floor(p.x) - sx) <= 1 and math.abs(math.floor(p.y) - sy) <= 1 then owners[#owners + 1] = i .. "@" .. math.floor(p.x) .. "," .. math.floor(p.y) .. (sb.fluid.net_only and "n" or "") end
      end
    end
  end
  return table.concat(parts, " | ") .. " window " .. table.concat(P.window, ",") .. " pipes-near-start " .. table.concat(owners, ";")
end

-- Whether the tiles straight out from a connection's target (its stub) are in the set a route may not take.
local function stub_blocked(o, act)
  local v = VEC[act.toward]
  if not v then return false end
  for n = 1, GRAPH_STUB do
    if o.blocked[key(act.target.x + v[1] * n, act.target.y + v[2] * n)] then return true end
  end
  return false
end

local function sites_step(S, ctx, W)
  local o = S.o
  local R = rt(S)
  while W > 0 and S.stage == "sites" do
    if not S.att and S.routes >= MAX_ROUTES then S.pi = #S.spots + 1 end
    local pump = S.spots[S.pi]
    if not pump and S.phase == 1 and S.machine_fits and o.ground and o.reach and ug_proto(o.ground) then
      -- Surface pipes found nothing anywhere: the same spots again with underground jumps (the other goals' lanes read now).
      S.phase, S.pi, S.ci, S.ai, S.tried, S.att = 2, 1, 0, 1, 0, nil
      S.surface_routes, S.routes = S.routes, 0
      S.lanes = ctx.lanes and ctx.lanes() or {}
      for _, lane in ipairs(o.branch and o.branch.lanes or o.lanes_own or {}) do S.lanes[#S.lanes + 1] = lane end
      S.pc, R.cur = nil, nil
      pump = S.spots[S.pi]
    end
    if not pump then
      if S.machine_fits then
        fail(S, "NO_PIPE_ROUTE", "no pipe route from " .. (o.branch and "the line's header" or o.pump and ("a " .. o.pump .. " on the " .. o.fluid .. " shore") or "the " .. o.fluid .. " output of the machine before it") .. " to " ..
          (o.join and ("the " .. o.fluid .. " net beside the " .. o.machine) or ("a " .. o.machine .. "'s input")) ..
          -- (A pumped net of a placed machine: how far its nearest shore was, so a reach that is too long says so.)
          ((o.fixed and o.pump and S.spots[1] and S.spots[1].d and S.spots[1].d > WINDOW) and (" (the nearest shore is " .. math.floor(S.spots[1].d + 0.5) .. " tiles away)") or " near it") .. " (" .. (S.surface_routes or 0) + S.routes .. " tried" .. (S.phase == 2 and (", surface pipes first, then " .. o.ground .. " jumps of up to " .. o.reach .. " tiles") or "") ..
          "; pipes keep clear of other fluid systems, the machine's other ports and reserved areas" ..
          cold_text(ctx.surface, ", and stay warm") .. ")")
      elseif S.unpowered then
        fail(S, "NO_POWER_LINE", "no power line from the electric network reaches a " .. o.machine .. " by a " .. o.fluid ..
          " shore near home without crossing its own parts" .. cold_text(ctx.surface, " (or staying warm)"))
      else
        fail(S, "NO_FLUID_SITE", "no room for a " .. o.machine .. " with its output inserter and chest within " .. MACHINE_REACH ..
          " tiles of " .. (o.branch and "the line's header" or o.link_in and "the machine before it" or ("a " .. o.fluid .. " shore near home")) .. (S.cold and " (the spots found would leave it frozen: it needs heat)" or ""))
      end
      break
    end
    -- (A graph machine's list of spots round a feeding machine is made once per machine type, sorted: a call of its own.)
    -- (How far the list is is kept in the saved state, `storage.offsets`, and the call's course follows that and the prototypes alone: a call a step, `offsets_total` of them.
    -- The runtime list, a peer's own, is only filled in meanwhile (a step of it a call; a peer that joined from a save has none, or part of one, and `offsets_for` makes the
    -- rest inside the call that needs it), so every peer takes the same calls whatever its runtime holds.)
    if o.graph and not o.fixed then
      local dirs = S.o.dirs or {0, 1, 2, 3}
      local name = o.machine .. "|" .. table.concat(dirs, "") .. "|" .. GRAPH_REACH
      storage.offsets = storage.offsets or {}
      local done = storage.offsets[name] or 0
      local total = offsets_total(o.machine, dirs, GRAPH_REACH)
      if done < total then
        offsets_step(o.machine, dirs, GRAPH_REACH)
        storage.offsets[name] = done + 1
        S.yielded = true
        return W
      end
      if not offsets_ready(o.machine, dirs, GRAPH_REACH) then offsets_for(o.machine, dirs, GRAPH_REACH) end
    end
    local P, built = pump_rt(S, ctx)
    -- (A spot's surroundings read is a call of its own: its candidates start in the next one.)
    if built then return W - COST.pump end
    -- The current machine spot (cursors S.ci, S.ai), prepared again when the derived tables are gone (after a load).
    local cur = R.cur
    if S.ci > 0 and (not cur or cur.ci ~= S.ci or cur.pi ~= S.pi) then
      local c = cand_at(S, P, S.ci)
      cur = {ci = S.ci, pi = S.pi, data = c and prep(S, ctx, P, c) or nil}
      R.cur = cur
    end
    if S.ci == 0 or not cur.data or cur.data.reject or S.ai > #cur.data.actives then
      -- The next spot (a spot with the pump or its output on it isn't a try).
      S.ci, S.ai, S.att = S.ci + 1, 1, nil
      local nc = cand_at(S, P, S.ci)
      if not nc or S.tried >= (o.graph and GRAPH_MACHINES or MAX_MACHINES) then
        S.pi, S.ci, S.tried = S.pi + 1, 0, 0
        R.cur = nil
      else
        local pp0 = M.debug and helpers.create_profiler()
        local eng0 = S.eng or 0
        local data = prep(S, ctx, P, nc)
        if pp0 then pp0.stop(); rcon.print({"", "  [prep avoid " .. #o.avoid .. " eng " .. ((S.eng or 0) - eng0) .. " " .. (data == nil and "nil" or data.reject and "rej" or "ok") .. (data and data.cheap and "c" or "") .. "] ", pp0}) end
        -- (A spot turned down by the sets of tiles alone asked the map nothing: it costs next to nothing.)
        W = W - ((o.graph and (data == nil or data.cheap)) and 0.2 or COST.cand * (1 + #o.avoid / 24))
        -- (A graph's call looks at a few spots only, however little each was charged.)
        -- (Measured: a spot turned down at once ~0.15 ms, one with a footprint no spot ~0.35, each question of the map ~0.5: the call's units, not a count of spots.)
        S.np = (S.np or 0) + (data == nil and 3 or 1) + 4 * ((S.eng or 0) - eng0)
        if o.graph and S.np >= GRAPH_PREPS then S.yielded = true; return W end
        R.cur = {ci = S.ci, pi = S.pi, data = data}
        if data then S.tried = S.tried + 1 end
      end
    else
      local data = cur.data
      local pa = M.debug and helpers.create_profiler()
      -- (Made once for a spot and connection, not each call: it is big for a graph's machine, and garbage for the collector.)
      local B
      local bc = R.Bc
      if bc and bc.data == data and bc.ai == S.ai and bc.ci == S.ci and bc.pi == S.pi then
        B = bc.B
      else
        B = base_ctx(P, data, data.actives[S.ai])
        R.Bc = {data = data, ai = S.ai, ci = S.ci, pi = S.pi, B = B}
      end
      if pa then pa.stop(); rcon.print({"", "  [base_ctx] ", pa}) end
      if not S.att then
        -- This connection of the input box: the parts, then the route.
        if B.reserved[B.tk] or B.tk == P.pk then
          S.ai = S.ai + 1
        elseif o.graph and o.blocked and not o.fixed and not o.join and stub_blocked(o, data.actives[S.ai]) then
          -- (A graph machine's port whose way in, the tiles straight out from it, is held by the rings round other nets and ports: no route could come to it.)
          rej(S, "spots whose port can't be reached")
          S.ai = S.ai + 1
        else
          -- (Each placeability test looks through the reserved boxes: the cost grows with how many there are.)
          W = W - COST.parts * (1 + #o.avoid / 12)
          local parts, unpowered = find_parts(S, ctx, data, B, P)
          W, S.extra = W - (S.extra or 0), nil
          if S.yield then
            -- (A power line wanted a second search in this call: the candidate is asked again in the next one.)
            S.yield, S.yielded = nil, true
            return W
          end
          if unpowered then S.unpowered = true end
          if not parts then rej(S, "spots without room for the parts and output tiles") end
          if parts then
            S.machine_fits = true
            -- (A route whose first or last tile is no pipe tile at all, beside another line's fluid tiles say, isn't a try.)
            local okf, okblock
            if pump.output then okf, okblock = route_ok(S, ctx, P, B, parts) end
            if okf and okf(math.floor(pump.output.x), math.floor(pump.output.y)) and okf(math.floor(B.T.x), math.floor(B.T.y)) then
              S.routes = S.routes + 1
              S.att = {parts = parts, T = B.T, R = bfs_new(pump.output, B.T, P.window, (o.fixed and S.phase ~= 2) and MAX_NODES * 3 or MAX_NODES, S.phase == 2 and o.reach or nil, o.graph)}
              -- (A probe asks every reservation: it weighs with how many there are.)
              S.att.R.jw = 1 + #o.avoid / 40
              if o.graph then S.yielded = true; return W end -- (the route itself is the next call's)
            else
              rej(S, "ends no pipe can use")
              if M.debug and not S.dbg and okf then S.dbg = route_why(S, ctx, P, B, okblock, math.floor(pump.output.x), math.floor(pump.output.y), math.floor(B.T.x), math.floor(B.T.y)) end
              S.ai = S.ai + 1
            end
          else
            S.ai = S.ai + 1
          end
        end
      else
        local att = S.att
        -- (Each tile's placeability test looks through the reserved boxes: a step costs more the more there are, as a spot's does.)
        -- (A graph's jump search runs over a crowded layout, every tile asked of many reservations: its calls take fewer tiles.)
        local per = (S.phase == 2 and COST.jump or COST.node) * (1 + #o.avoid / 48) * ((o.graph and S.phase == 2) and 3 or 1)
        local n = o.graph and (S.phase == 2 and 1 or 12) or math.min(300, math.max(1, math.floor(W / per)))
        local pb = M.debug and helpers.create_profiler()
        -- (The tile test and the jump test of a route are made once for it, not each call: the sets they hold are garbage for the collector otherwise.)
        local okc = R.okc
        if not (okc and okc.att == att and okc.phase == S.phase) then
          local ok1, block1 = route_ok(S, ctx, P, B, att.parts, true)
          okc = {att = att, phase = S.phase, ok = ok1, block = block1, jump = S.phase == 2 and route_jump(S, ctx, P, B, block1) or nil}
          R.okc = okc
        end
        local ok, block = okc.ok, okc.block
        if pb then pb.stop(); rcon.print({"", "  [route_ok] ", pb}); pb.reset(); pb.restart() end
        local path, used
        if att.found then path, used = att.found, 0 else path, used = bfs_step(att.R, ok, n, okc.jump,
          function() return (S.eng or 0) >= (o.graph and BFS_ENGINE or BFS_ENGINE_ALL) or (o.graph and (att.R.jcnt or 0) >= BFS_JUMPS) end) end
        if pb then pb.stop(); rcon.print({"", "  [bfs " .. tostring(used) .. " eng " .. tostring(S.eng) .. " jc " .. tostring(att.R.jcnt) .. " w " .. tostring(att.R.jw) .. " nj " .. tostring(att.R.nj) .. " av " .. #o.avoid .. " seen " .. tostring(att.R.seen) .. " cc " .. tostring(att.R.cc) .. "] ", pb}) end
        W = W - math.max(1, used) * per
        -- (A route found is published in the next call: the claims, the map and the reservations are read then.)
        if path and not att.found then
          att.found = path
          S.yielded = true
          return W
        end
        if path == false then
          rej(S, S.phase == 2 and "no path even under ground" or "no path on the surface")
          -- (The first failure, once: why the tiles round its two ends can't be piped, for the words of the failure.)
          if M.debug and not S.dbg then
            S.dbg = route_why(S, ctx, P, B, block, att.R.sx, att.R.sy, att.R.tx, att.R.ty) .. " seen " .. tostring(att.R.seen)
            -- (A search that got nowhere: the edge of what it reached, each tile it stopped at with what held the tiles beyond.)
            if (att.R.seen or 0) <= 12 then
              local reached = {}
              for k in pairs(att.R.prev or {}) do reached[#reached + 1] = k end
              table.sort(reached)
              local edge = {}
              for _, k in ipairs(reached) do
                local x, y = k:match("^(-?%d+),(-?%d+)$")
                x, y = tonumber(x), tonumber(y)
                for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do
                  if att.R.prev[(x + v[1]) .. "," .. (y + v[2])] == nil then edge[#edge + 1] = k .. "->" .. route_why(S, ctx, P, B, block, x + v[1], y + v[2], x + v[1], y + v[2]):match("^start ([^ ]+)") end
                end
              end
              S.dbg = S.dbg .. " reached " .. table.concat(reached, ";") .. " edge " .. table.concat(edge, ";")
            end
          end
        end
        if path ~= nil then
          local L = att.L
          if not L and path then
            local pp = M.debug and helpers.create_profiler()
            L = publish(S, ctx, P, data, att, path)
            if pp then pp.stop(); rcon.print({"", "  [publish] ", pp}) end
            -- (The layout is made now and checked against the map and the reservations in the next call: that read is the long part.)
            if L then
              att.L = L
              S.yielded = true
              return W
            end
          end
          local restart = false
          if path and not L then
            rej(S, "routes whose pairs meet their own tiles")
            -- (The jump that made them meet is struck out and the same ends are routed again, a few times: the search over tiles can't see its own pairs.)
            if o.graph and S.gjk and (S.nbans or 0) < MAX_BANS then
              S.banned = S.banned or {}
              S.banned[S.gjk] = true
              S.nbans = (S.nbans or 0) + 1
              restart = true
            end
          end
          if L then
            -- Claims read again as the layout is published: what other goals (any owner's) reserved while this one
            -- searched, parts, pipes and poles included, their fluid tiles, their pairs' lanes, and what stands on the
            -- map now.
            -- (The check of the layout found in calls of its own: what others reserve near it (not for a graph, whose whole layout is checked against the
            -- reservations at the end), then the claims and tiles, then the map.)
            local clash
            local pq = M.debug and helpers.create_profiler()
            att.cp = (att.cp or 0) + 1
            local last = 3
            local part = o.graph and att.cp + 1 or att.cp
            if part == 1 then
              clash = publish_clash(S, ctx, L, ctx.fresh and ctx.fresh(near_box(L.area)) or nil, 1)
            else
              clash = publish_clash(S, ctx, L, nil, part)
            end
            if pq then pq.stop(); rcon.print({"", "  [clash " .. att.cp .. "] ", pq}) end
            if not clash and att.cp < last then S.yielded = true return W end
            if not clash then
              S.result, S.stage = L, "done"
              break
            end
            rej(S, "routes that clash with what others hold at publishing")
            -- (Carried on with the claims as they are now.)
            if ctx.fresh then
              local list = {table.unpack(o.avoid or {})}
              for _, bx in ipairs(ctx.fresh(near_box(L.area))) do list[#list + 1] = bx end
              o.avoid = list
            end
            S.memo, S.pc, R.cur = nil, nil, nil
          end
          if restart then S.att = nil else S.att, S.ai = nil, S.ai + 1 end
          -- (A graph's call ends with a route: the next spot's parts, with a power line to find, are the next call's.)
          if o.graph then S.yielded = true; return W end
        end
      end
    end
  end
  return W
end

-- Spends up to `W` work units on the search state; returns the unspent rest.
function M.advance(S, ctx, W)
  local start = W
  S.steps = (S.steps or 0) + 1
  S.pw, S.eng, S.yielded, S.np = 0, 0, nil, 0
  while W > 0 and S.stage ~= "done" and S.stage ~= "fail" and not S.yielded do
    if S.stage == "shore" then W = shore_step(S, ctx, W)
    elseif S.stage == "pumps" then W = pumps_step(S, ctx, W)
    elseif S.stage == "sites" then W = sites_step(S, ctx, W)
    elseif S.stage == "field" then W = field_step(S, ctx, W)
    else break end
  end
  if start ~= math.huge then
    local spent = start - W
    S.work = (S.work or 0) + spent
    if spent > (S.max_work or 0) then S.max_work = spent end
  end
  return W
end

-- The whole search at once (tests, and anything that isn't a goal): `o.power` as the power line function.
function M.search(surface, force, o)
  local S = M.begin(o)
  local ctx = {surface = surface, force = force, power = o.power}
  while S.stage ~= "done" and S.stage ~= "fail" do M.advance(S, ctx, math.huge) end
  if S.stage == "done" then return S.result end
  return nil, S.code, S.why
end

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
local function power_from(rec, C, poles, S)
  local wire = C.wire_reach()
  return function(p)
    local best, bd
    for _, pole in ipairs(poles) do
      local d = util.distance(pole, p)
      if not bd or d < bd or (d == bd and (pole.x < best.x or (pole.x == best.x and pole.y < best.y))) then best, bd = pole, d end
    end
    return best and C.pole_line(rec.entity, best, p, wire, S.o.avoid) or nil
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

-- The tiles a later machine's route may not take (docs/plans/fluids-complex.md commit 6): the machines' connection targets so far (a pipe there would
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
    if goal.fluid.graph and (goal.fluid.units or 1) > 1 and goal.fluid.ask_rate then
      -- (A layout of fewer machines: about the rate with one machine less.)
      hint = "; ask for at most " .. util.rate_text_down(goal.fluid.ask_rate * (goal.fluid.units - 1) / goal.fluid.units) .. " (a layout of fewer machines)"
    end
    if variants and variants > 0 then hint = " (" .. (variants + 1) .. " layouts tried)" .. hint end
    return nil, S.code, (S.row and (S.row.net and ("net " .. S.row.ni .. " of " .. #goal.fluid.nets .. " (the " .. goal.fluid.nets[S.row.ni].fluid .. " of stage " .. goal.fluid.nets[S.row.ni].stage .. "): " .. S.why)
      or S.row.chain and ("stage " .. S.row.k .. " of " .. (1 + #(goal.fluid.stages or {})) .. " of the chain: " .. S.why)
      or ("machine " .. S.row.k .. " of " .. (goal.fluid.count or 1) .. " in the row: " .. S.why)) or S.why) .. hint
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
  if S.stage == "fail" then return nil, S.code, S.why end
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
    out[#out + 1] = {sb.kit.chest, spec(entity_of(sb.kit.chest), F.chest, "part")}
    out[#out + 1] = {F.inserter.item, spec(entity_of(F.inserter.item), F.inserter.position, "part", nil, {direction = F.inserter.direction})}
    -- (The input chests and their inserters, after the machine they feed.)
    for _, inp in ipairs(F.inputs or {}) do
      out[#out + 1] = {sb.kit.chest, spec(entity_of(sb.kit.chest), inp.chest, "part")}
      out[#out + 1] = {inp.inserter.item, spec(entity_of(inp.inserter.item), inp.inserter.position, "part", nil, {direction = inp.inserter.direction})}
    end
    for _, p in ipairs(F.pump_line or {}) do out[#out + 1] = {sb.kit.pole, spec(entity_of(sb.kit.pole), p, "part")} end
    if F.pump_pole then out[#out + 1] = {sb.kit.pole, spec(entity_of(sb.kit.pole), F.pump_pole, "part")} end
    for _, p in ipairs(F.line or {}) do out[#out + 1] = {sb.kit.pole, spec(entity_of(sb.kit.pole), p, "part")} end
    if F.pole then out[#out + 1] = {sb.kit.pole, spec(entity_of(sb.kit.pole), F.pole, "part")} end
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
  return nil, foreign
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
  if kit.pole and name == entity_of(kit.pole) then
    if same(F.pole) then return F.pole end
    if same(F.pump_pole) then return F.pump_pole end
    for _, q in ipairs(F.line or {}) do if same(q) then return q end end
    for _, q in ipairs(F.pump_line or {}) do if same(q) then return q end end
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
  if not q then return false end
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
end

-- Whether `entity` (just mined by a player or a robot) is a part of line `F` (the one built there, when parts are
-- bound); then it's recorded as the owner's removal (diagnose: OWNER_REMOVED, never put back while it's gone).
function M.part_removed(F, kit, entity)
  local q = part_spot(F, kit, entity)
  if not q then return false end
  local bound = F.units and F.units[M.part_key(entity.name, q)]
  if F.units and not (bound ~= nil and (bound == 0 or bound == entity.unit_number)) then return false end
  F.removed = F.removed or {}
  F.removed[M.part_key(entity.name, q)] = true
  if F.units then F.units[M.part_key(entity.name, q)] = nil end
  return true
end

M.LOW_SAMPLES = 3 -- verdicts in a row a well's yield is under the line's need before it is said

-- A fluid-starved machine is said so only after this long (a pump and pipes fill up after a rebuild).
M.STARVED_GRACE = 600

local STARVED = {}
for _, n in ipairs({"fluid_ingredient_shortage", "no_input_fluid", "low_input_fluid"}) do
  if defines.entity_status[n] then STARVED[defines.entity_status[n]] = true end
end
local ITEM_STARVED = {}
for _, n in ipairs({"item_ingredient_shortage", "no_ingredients"}) do
  if defines.entity_status[n] then ITEM_STARVED[defines.entity_status[n]] = true end
end

-- The fluid segment id of a pipe's fluid box (the game's own: get_fluid_segment_id), nil when it has none.
local function seg_of(ent, index)
  local ok, id = pcall(ent.get_fluid_segment_id, index or 1)
  return ok and id or nil
end

-- Whether `from` and `to` (a pump and a machine, say) are fed from one fluid network: the pipes each one's connections
-- touch (get_fluid_box_pipe_connections) are in a common fluid segment. Machines and pumps have no segment of their own,
-- so their pipes' are compared; nothing is walked by hand.
function M.reaches(from, to)
  local function segments(ent)
    local out = {}
    for i = 1, 16 do
      local ok, conns = pcall(ent.get_fluid_box_pipe_connections, i)
      if not ok then break end
      for _, c in ipairs(conns or {}) do
        if c.target and c.target.valid then
          local id = seg_of(c.target, c.target_fluidbox_index)
          if id then out[id] = true end
        end
      end
    end
    return out
  end
  local a, b = segments(from), segments(to)
  for id in pairs(a) do if b[id] then return true end end
  return false
end

-- How the machine's planned input stands (2.1: get_fluid_box_pipe_connections, then the pipes' get_fluid_segment_id),
-- whatever the boxes hold: "ok" (its box F.box has a connection at the planned port, a pipe stands there and is in the
-- same fluid segment as the pipe the pump feeds), "wrong" (the pump's segment reaches another box of the machine: the
-- pipe was run to the wrong port, and the box that takes the fluid is not fed), "open" (the box has the port, nothing
-- connects there), "split" (a pipe is there but isn't in the pump's segment), "port" (the box has no connection at that
-- tile: the machine isn't turned as planned), or nil when the API isn't there (the caller falls back to `reaches`).
-- (A fluid segment is the pipes' own: machines and pumps have none, so the pipes at both ends are compared; a segment
-- the game hasn't made yet, a tick after building, is walked through the pipes' neighbours instead, up to the pipe at
-- that connection: never to the machine by another box.)
function M.port_state(F, pump, m, pbox)
  local live = F.live or F.box
  local ok, conns = pcall(m.get_fluid_box_pipe_connections, live)
  if not (ok and conns) then return nil end
  local here
  for _, c in ipairs(conns) do
    local tp = c.target_position
    if tp and math.abs(tp.x - F.port.x) < 0.75 and math.abs(tp.y - F.port.y) < 0.75 then here = c end
  end
  if not here then return "port" end
  local okp, pconns = pcall(pump.get_fluid_box_pipe_connections, pbox or 1)
  local feed
  for _, c in ipairs(okp and pconns or {}) do
    if not feed and c.target and c.target.valid then feed = c end
  end
  local function fed(c)
    if not (c.target and c.target.valid) then return false end
    if not feed then return false end
    local a, b = seg_of(c.target, c.target_fluidbox_index), seg_of(feed.target, feed.target_fluidbox_index)
    return a ~= nil and a == b
  end
  if pbox then
    -- (A link: no other port of the machine this feeds is on the same pipes either.)
    for i = 1, 16 do
      local okd, mine = pcall(m.get_fluid_box_pipe_connections, i)
      if not okd then break end
      if i ~= live then
        for _, c in ipairs(mine or {}) do
          if fed(c) then return "shared" end
        end
      end
    end
    -- (And the upstream machine's other boxes must not be on the same pipes: the net is alone between the two ports.)
    for i = 1, 16 do
      local okc, others = pcall(pump.get_fluid_box_pipe_connections, i)
      if not okc then break end
      if i ~= pbox then
        for _, c in ipairs(others or {}) do
          if fed(c) then return "shared" end
        end
      end
    end
  end
  if fed(here) then return "ok" end
  -- (Another box of the machine fed from the pump: the pipe went to the wrong port.)
  for i = 1, 16 do
    local okc, others = pcall(m.get_fluid_box_pipe_connections, i)
    if not okc then break end
    if i ~= live then
      for _, c in ipairs(others or {}) do
        if fed(c) then return "wrong" end
      end
    end
  end
  if not (here.target and here.target.valid) then return "open" end
  return "split"
end

-- The fluid box 1 of a tank: what is in it of `fluid` and how much it holds (the prototype's volume; 2.1 has no LuaEntity.fluidbox).
local function tank_level(tank, fluid)
  local volume
  for _, read in ipairs({function() return tank.prototype.fluid_capacity end, function() return tank.prototype.fluidbox_prototypes[1].volume end,
      function() return tank.get_fluid_capacity and tank.get_fluid_capacity(1) end}) do
    local ok, v = pcall(read)
    if ok and type(v) == "number" and v > 0 then volume = v break end
  end
  return tank.get_fluid_count(fluid), volume
end
M.tank_level = tank_level

-- Whether the tank can't take another craft's worth (a tenth of its volume is left at most).
function M.tank_full(F, tank)
  local n, volume = tank_level(tank, F.outlet.fluid)
  return volume ~= nil and volume - n < math.max(1, volume * 0.001)
end

-- How the tank stands on the machine's port for the fluid it makes: "ok" (the machine's live output box connects to it, and its
-- other connections have nothing on them), "shared" (something besides the machine is connected to the tank), "open" (the box's
-- connection goes nowhere or to something else), "port" (the box has no connection at the planned tile) or nil (no API).
function M.outlet_state(F, m, tank)
  local ok, conns = pcall(m.get_fluid_box_pipe_connections, F.outlet.live)
  if not (ok and conns) then return nil end
  local linked
  for _, c in ipairs(conns) do
    if c.target and c.target.valid and c.target == tank then linked = true end
  end
  if not linked then
    local any = false
    for _, c in ipairs(conns) do if c.target_position then any = true end end
    return any and "open" or "port"
  end
  local okt, tconns = pcall(tank.get_fluid_box_pipe_connections, 1)
  for _, c in ipairs(okt and tconns or {}) do
    if c.target and c.target.valid and c.target ~= m then return "shared", c.target end
  end
  return "ok"
end

-- The parts in the order a sweep looks at them: {entity name, spot, is a pipe, "output " (the label's prefix)}.
local function parts_of(b, F)
  local pipe = prototypes.item[F.pipe].place_result.name
  -- (A graph net's parts: its own pump if it has one, its pipes and pairs; the machine it feeds is looked at in its own slot.)
  local parts = F.net_only and (F.own_pump and {{F.pump.entity, F.pump.position}} or {}) or {{F.pump.entity, F.pump.position}, {F.machine.entity, F.machine.position}}
  for _, p in ipairs(F.pipes) do parts[#parts + 1] = {pipe, p, true} end
  for _, g in ipairs(F.grounds or {}) do
    parts[#parts + 1] = {F.ground.entity, g.a, false, "underground ", g}
    parts[#parts + 1] = {F.ground.entity, g.b, false, "underground ", g}
  end
  if F.net_only then return parts end
  if F.outlet then parts[#parts + 1] = {F.outlet.entity, F.outlet.position, false, "outlet "} end
  parts[#parts + 1] = {entity_of(b.kit.chest), F.chest, false, "output "}
  parts[#parts + 1] = {entity_of(F.inserter.item), F.inserter.position, false, "output "}
  for _, inp in ipairs(F.inputs or {}) do
    parts[#parts + 1] = {entity_of(b.kit.chest), inp.chest, false, "input "}
    parts[#parts + 1] = {entity_of(inp.inserter.item), inp.inserter.position, false, "input "}
  end
  if F.pole then parts[#parts + 1] = {entity_of(b.kit.pole), F.pole} end
  if F.pump_pole then parts[#parts + 1] = {entity_of(b.kit.pole), F.pump_pole} end
  for _, p in ipairs(F.pump_line or {}) do parts[#parts + 1] = {entity_of(b.kit.pole), p} end
  for _, p in ipairs(F.line or {}) do parts[#parts + 1] = {entity_of(b.kit.pole), p} end
  return parts
end

-- Parts looked at per diagnose call (a sweep over a long line takes a few evaluations; the first, or one asked
-- for in full, is done at once).
M.PART_SLICE = 16

-- Whether `ent` is an endpoint of this line's own underground pairs.
local function own_ground(F, ent)
  local p = ent.position
  for _, g in ipairs(F.grounds or {}) do
    for _, spot in ipairs({g.a, g.b}) do
      if ent.name == F.ground.entity and math.floor(p.x) == math.floor(spot.x) and math.floor(p.y) == math.floor(spot.y) then
        -- (An end standing at a spot of the line is the line's only when it is the one bound there: another's at the same spot, a
        -- mate that was replaced, is foreign. A block with no bindings, an old one, trusts the spot.)
        if not F.units then return true end
        local bound = F.units[M.part_key(ent.name, spot)]
        return bound ~= nil and (bound == 0 or bound == ent.unit_number)
      end
    end
  end
  return false
end

-- `all`: the fluid records of every slot of the line (an end of another slot's pair is the line's own too).
local function lane_foreign(surface, F, g, all, except)
  return foreign_endpoint(surface, function(ent)
    if except and ent == except then return true end
    for _, f in ipairs(all or {F}) do if own_ground(f, ent) then return true end end
    return false
  end, ug_proto(F.ground.entity), g)
end

M.lane_foreign = lane_foreign

-- A fluid entity standing on a tile where `name` at `p` (direction `dir`, 0-3) would connect (any box) that isn't a part of the
-- line `root` (any slot's): the entity, or nil.
local function foreign_at_ports(surface, root, name, p, dir)
  for _, i in ipairs(box_ids(name)) do
    for _, c in ipairs(connections(name, i, p, dir)) do
      -- (The connection's tile as an area: an entity whose body covers it, a tank's, has its center elsewhere.)
      for _, ent in ipairs(surface.find_entities_filtered{area = {{c.target.x - 0.45, c.target.y - 0.45}, {c.target.x + 0.45, c.target.y + 0.45}}, type = FLUID_TYPES}) do
        local mine = false
        for _, sb in ipairs(M.slot_blocks(root)) do if is_ours(sb.fluid, sb.kit, ent) then mine = true end end
        if not mine then return ent end
      end
    end
  end
  return nil
end

-- Whether the part `name` at `p` (kind "pipe", "ground" (with `gi`, the pair's index) or any other) may be put there now:
-- nothing the owner removed (F.removed, either end of a pair), no other entity of its name standing there, an
-- underground end not while a compatible endpoint of someone else is on its line, a surface pipe not beside a fluid
-- entity that isn't the line's own bound part (it would join another network). Said again right before the engineer
-- creates the entity (jobs' place guard), as well as when the places are made. Second result: why not. The entities
-- beside a pipe are listed and each asked whether it is ours: another network's pipe has our pipe's name, so no name filter,
-- limit or invert can say "foreign" by itself.
function M.safe_part(surface, force, b, kind, name, p, gi, slot)
  -- (The slot's own block: its pipes, pairs and parts; what is the line's own is any slot's.)
  local root = b
  local all = M.fluids(root)
  if slot and slot > 1 and b.row and b.row[slot - 1] then b = b.row[slot - 1] end
  local F = b.fluid
  local k = M.part_key(name, p)
  local present, foreign = find(surface, name, p, force, F)
  if present then return true end
  if F.removed and F.removed[k] then return false, "the owner removed it" end
  if foreign then return false, "another " .. name .. " that isn't the line's stands there" end
  -- A pipe and a pipe-to-ground replace each other when one is put on the other (fast replace): whatever fluid entity stands at the
  -- spot, of another name, is never destroyed by putting this part there.
  if kind == "pipe" or kind == "ground" then
    -- (The part's own box, a little under a tile: an offshore pump beside the tile has a box wider than its tile that a half-tile area would touch.)
    for _, ent in ipairs(surface.find_entities_filtered{area = {{p.x - 0.3, p.y - 0.3}, {p.x + 0.3, p.y + 0.3}}, type = FLUID_TYPES}) do
      return false, "a " .. ent.name .. " that isn't this part stands at its spot at " .. serpent.line(util.pos(ent.position))
    end
  end
  if kind == "ground" then
    local g = F.grounds and F.grounds[gi]
    if not g then return false, "its pair is gone from the plan" end
    if F.removed and (F.removed[M.part_key(F.ground.entity, g.a)] or F.removed[M.part_key(F.ground.entity, g.b)]) then
      return false, "the owner removed its mate"
    end
    local other = lane_foreign(surface, F, g, all)
    if other then return false, "a " .. other.name .. " of someone else stands in its lane at " .. serpent.line(util.pos(other.position)) end
    -- (Its mate: the one standing there must be the line's own, bound by unit number: a pair put back never pairs with another.)
    local mate = (math.abs(p.x - g.a.x) < 0.6 and math.abs(p.y - g.a.y) < 0.6) and g.b or g.a
    local present_mate, foreign_mate = find(surface, F.ground.entity, mate, force, F)
    if foreign_mate and not present_mate then return false, "its mate's spot holds a " .. F.ground.entity .. " that isn't the line's" end
    -- (Its surface side: the normal connection opens onto a tile; a fluid entity of another network there joins the end at once.)
    local is_a = math.abs(p.x - g.a.x) < 0.6 and math.abs(p.y - g.a.y) < 0.6
    local bad = foreign_at_ports(surface, root, F.ground.entity, p, is_a and g.dir_a or g.dir_b)
    if bad then return false, "a " .. bad.name .. " of another network stands at its surface connection at " .. serpent.line(util.pos(bad.position)) end
  elseif kind == "pipe" then
    for _, ent in ipairs(surface.find_entities_filtered{area = {{p.x - 1.4, p.y - 1.4}, {p.x + 1.4, p.y + 1.4}}, type = FLUID_TYPES}) do
      local mine = false
      for _, sb in ipairs(M.slot_blocks(root)) do if is_ours(sb.fluid, sb.kit, ent) then mine = true end end
      if not mine then return false, "a " .. ent.name .. " of another network stands beside it at " .. serpent.line(util.pos(ent.position)) end
    end
  else
    -- A machine or the pump put back: the tiles its live connections open onto (every box) hold no fluid entity of another network
    -- (it would join it the moment the part stands).
    local function near(q) return q and math.abs(q.x - p.x) < 0.6 and math.abs(q.y - p.y) < 0.6 end
    local dir
    if name == F.machine.entity and near(F.machine.position) then dir = F.machine.direction
    elseif name == F.pump.entity and near(F.pump.position) then dir = F.pump.direction
    elseif F.outlet and name == F.outlet.entity and near(F.outlet.position) then dir = F.outlet.direction end
    if dir then
      local bad = foreign_at_ports(surface, root, name, p, dir)
      if bad then return false, "a " .. bad.name .. " of another network stands at its connection at " .. serpent.line(util.pos(bad.position)) end
    end
  end
  return true
end

-- A fluid entity that isn't the line's own and that `entity` is connected to (the game's own pipe connections, every box), or nil.
function M.foreign_connection(b, entity)
  for i = 1, 16 do
    local ok, conns = pcall(entity.get_fluid_box_pipe_connections, i)
    if not ok then break end
    for _, c in ipairs(conns or {}) do
      if c.target and c.target.valid then
        local mine = false
        for _, sb in ipairs(M.slot_blocks(b)) do if is_ours(sb.fluid, sb.kit, c.target) then mine = true end end
        if not mine then return c.target end
      end
    end
  end
  return nil
end

-- A part a player built by hand (on_built_entity) at a spot of this line: bound to it, and the owner's removal there cleared,
-- when it stands as planned (direction) and is safe as the engineer's own would be: a pipe with no other network's beside it,
-- a pair's end with no foreign endpoint on its line and no foreign entity in its mate's spot, a machine or pump with nothing
-- foreign on its connections. True when it was bound. The same item put back where a part was mined or lost is that part.
function M.restored(b, entity)
  if not (entity and entity.valid) then return false end
  local surface = entity.surface
  local all = M.fluids(b)
  for _, sb in ipairs(M.slot_blocks(b)) do
    local F, kit = sb.fluid, sb.kit
    local q = F.units and part_spot(F, kit, entity)
    if q then
      local k = M.part_key(entity.name, q)
      if F.units[k] == entity.unit_number then return false end
      local dir = math.floor(entity.direction / 4) % 4
      local planned
      if entity.name == F.machine.entity and math.abs(F.machine.position.x - q.x) < 0.6 and math.abs(F.machine.position.y - q.y) < 0.6 then planned = F.machine.direction end
      if entity.name == F.pump.entity and math.abs(F.pump.position.x - q.x) < 0.6 and math.abs(F.pump.position.y - q.y) < 0.6 then planned = F.pump.direction end
      if entity.name == entity_of(F.inserter.item) and math.abs(F.inserter.position.x - q.x) < 0.6 and math.abs(F.inserter.position.y - q.y) < 0.6 then planned = F.inserter.direction end
      if F.outlet and entity.name == F.outlet.entity and math.abs(F.outlet.position.x - q.x) < 0.6 and math.abs(F.outlet.position.y - q.y) < 0.6 then planned = F.outlet.direction end
      for _, g in ipairs(F.grounds or {}) do
        if entity.name == F.ground.entity then
          if math.abs(g.a.x - q.x) < 0.6 and math.abs(g.a.y - q.y) < 0.6 then planned = g.dir_a end
          if math.abs(g.b.x - q.x) < 0.6 and math.abs(g.b.y - q.y) < 0.6 then planned = g.dir_b end
        end
      end
      local safe = planned == nil or planned == dir
      if safe and entity.name == prototypes.item[F.pipe].place_result.name then
        for _, ent in ipairs(surface.find_entities_filtered{area = {{q.x - 1.4, q.y - 1.4}, {q.x + 1.4, q.y + 1.4}}, type = FLUID_TYPES}) do
          -- (A neighbour must be the line's own, bound by unit number, as the engineer's own repair asks: the owner builds outward
          -- from what is bound, one part at a time, and each is bound as it is built. Another's entity at a spot of the line isn't.)
          local mine = ent == entity
          for _, sb2 in ipairs(M.slot_blocks(b)) do if not mine and is_ours(sb2.fluid, sb2.kit, ent) then mine = true end end
          if not mine then safe = false end
        end
      elseif safe and F.ground and entity.name == F.ground.entity then
        for _, g in ipairs(F.grounds or {}) do
          if (math.abs(g.a.x - q.x) < 0.6 and math.abs(g.a.y - q.y) < 0.6) or (math.abs(g.b.x - q.x) < 0.6 and math.abs(g.b.y - q.y) < 0.6) then
            if lane_foreign(surface, F, g, all, entity) then safe = false end
          end
        end
        -- (And the tile its surface side opens onto.)
        if safe and foreign_at_ports(surface, b, entity.name, q, planned or dir) then safe = false end
      elseif safe and (entity.name == F.machine.entity or entity.name == F.pump.entity or (F.outlet and entity.name == F.outlet.entity)) then
        if foreign_at_ports(surface, b, entity.name, q, planned or dir) then safe = false end
      end
      -- (And what the entity is really connected to now, from the game's own connections: something of another network on any of them.)
      if safe and M.foreign_connection(b, entity) then safe = false end
      if safe then
        F.units[k] = entity.unit_number or 0
        if F.removed then F.removed[k] = nil end
        return true
      end
    end
  end
  return false
end

-- The entity at the far end of an endpoint's underground connection, or nil.
local function mate_of(ent, index)
  -- (The underground neighbour of a pipe-to-ground, from the entity's own neighbours API: our ends' surface side is
  -- always a pipe, so the neighbour that is itself a pipe-to-ground is what it is paired with.)
  local ok, list = pcall(ent.get_fluid_box_neighbours, index)
  for _, r in ipairs(ok and list or {}) do
    if r.entity.valid and r.entity.type == "pipe-to-ground" then return r.entity end
  end
  return nil
end

-- What the sweep of every part found, and the line's live state, as a verdict: nil when it runs (or just crafts),
-- else a code and words and whether it is structural.
local function verdict(rec, goal, F, b, D)
  local e = rec.entity
  local surface = e.surface
  local function at(p) return serpent.line(util.pos(p)) end
  if D.owners then
    return "OWNER_REMOVED", "the owner removed the " .. D.owners[1] .. " at " .. at(D.owners[2]) ..
      "; the line is down until it's back or the goal is cancelled", true
  end
  if D.foreign then
    return "FOREIGN_PART", "the " .. D.foreign[1] .. " at " .. at(D.foreign[2]) .. " isn't the one the engineer built there; " ..
      "the line is down until it's cleared or the goal is cancelled", true
  end
  if D.tap then
    return "EDGE_SHARED", "the pipe at " .. at(D.tap[1][2]) .. " of the " .. F.fluid .. " net is connected to a " .. D.tap[2].name .. " at " .. at(D.tap[2].position) ..
      " that isn't the line's: the net isn't alone", true
  end
  if D.first and D.first[5] then
    -- (An underground end destroyed: put back only where its lane is still safe.)
    local foreign = lane_foreign(surface, F, D.first[5], M.fluids((goal.slot_of or goal).block))
    if foreign then
      return "LANE_BLOCKED", "the " .. D.first[1] .. " at " .. at(D.first[2]) .. " is missing and a " .. foreign.name .. " of someone else stands at " ..
        at(foreign.position) .. " on its line: it would pair with the wrong end, so it isn't put back until that's gone", true
    end
  end
  if D.first then
    local first = D.first
    return "MISSING_PART", "the " .. (first[4] or "") .. first[1] .. " at " .. at(first[2]) .. " is missing" ..
      (first[3] and D.pipes_gone > 1 and (" (" .. D.pipes_gone .. " of the " .. #F.pipes .. " pipes)") or ""), true
  end
  if F.net_only then
    -- A graph's net (a second input, a merge): from its source (the pump it owns, or the machine whose output it takes) to the planned
    -- port of the machine it feeds, and alone between them. The machine itself and its parts are the verdict of its own slot.
    local upn = F.feed and M.fluids((goal.slot_of or goal).block)[F.feed.from]
    local src = upn and find(surface, upn.machine.entity, upn.machine.position, e.force, upn) or (F.own_pump and find(surface, F.pump.entity, F.pump.position, e.force, F)) or nil
    local cm = find(surface, F.machine.entity, F.machine.position, e.force, F)
    if not (src and cm) then return false end
    for _, g in ipairs(F.grounds or {}) do
      if not (find(surface, F.ground.entity, g.a, e.force, F) and find(surface, F.ground.entity, g.b, e.force, F)) then return false end
    end
    local what = upn and upn.machine.entity or F.pump.entity
    if F.own_pump and src.get_fluid_source_fluid() ~= F.fluid then
      return "WRONG_FLUID", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " pumps " .. tostring(src.get_fluid_source_fluid() or "nothing") .. ", not " .. F.fluid, true
    end
    for _, g in ipairs(F.grounds or {}) do
      local a = find(surface, F.ground.entity, g.a, e.force, F)
      local c = find(surface, F.ground.entity, g.b, e.force, F)
      local u = ug_proto(F.ground.entity)
      local ma, mc = mate_of(a, u.index), mate_of(c, u.index)
      if ma ~= c or mc ~= a then
        return "WRONG_MATE", "the " .. F.ground.entity .. " at " .. at(g.a) .. " and the one at " .. at(g.b) .. " aren't paired with each other", true
      end
    end
    local state = M.port_state(F, src, cm, F.feed and F.feed.live or (F.own_pump and 1) or nil)
    if state == "shared" then
      return "EDGE_SHARED", "the " .. F.fluid .. " pipes from the " .. what .. " to the " .. F.machine.entity .. " also reach another port: the net isn't alone", true
    elseif state == "wrong" then
      return "WRONG_PORT", "the " .. F.fluid .. " pipes from the " .. what .. " reach the " .. F.machine.entity .. " at a port that isn't its " .. F.fluid .. " input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
    elseif state and state ~= "ok" then
      return "DISCONNECTED", "the " .. F.fluid .. " pipes from the " .. what .. " don't reach the " .. F.machine.entity .. "'s input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
    elseif not state and not M.reaches(src, cm) then
      return "DISCONNECTED", "the " .. F.fluid .. " pipes from the " .. what .. " don't reach the " .. F.machine.entity .. "'s input at " .. at(F.port), true
    end
    return nil
  end
  -- (A chain's stage after the first is fed by the machine before it, its output port, not by the pump.)
  local up = F.feed and M.fluids((goal.slot_of or goal).block)[F.feed.from]
  local pump = up and find(surface, up.machine.entity, up.machine.position, e.force, up) or (not F.feed and find(surface, F.pump.entity, F.pump.position, e.force, F)) or nil
  local srcname = up and up.machine.entity or F.pump.entity
  local m = find(surface, F.machine.entity, F.machine.position, e.force, F)
  local ins = find(surface, entity_of(F.inserter.item), F.inserter.position, e.force, F)
  local chest = find(surface, entity_of(b.kit.chest), F.chest, e.force, F)
  local tank = F.outlet and find(surface, F.outlet.entity, F.outlet.position, e.force, F) or nil
  -- (A part the sweep saw is gone now, or changed hands since its slice: the sweep is no verdict: false.)
  if not (pump and m and ins and chest) or (F.outlet and not tank) then return false end
  for _, g in ipairs(F.grounds or {}) do
    if not (find(surface, F.ground.entity, g.a, e.force, F) and find(surface, F.ground.entity, g.b, e.force, F)) then return false end
  end
  -- A pumpjack: on its well (what it mines is the fluid), powered, and the well still giving what the line needs (a well declines as it is
  -- mined: said when its yield no longer covers the rate, the line going on at what it gives).
  local src = (F.field or F.feed) and F.fluid or pump.get_fluid_source_fluid()
  if F.field then
    local target = pump.mining_target
    if not (target and target.valid and target.name == F.field.resource) then
      return "NO_WELL", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " isn't on a " .. F.field.resource .. " well any more", true
    end
    if F.pump_pole and not pump.is_connected_to_electric_network() then
      return "NO_POWER", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " has no power", true
    end
    local rate = M.well_rate(F.pump.entity, target)
    F.field.rate = rate
    -- (Low for LOW_SAMPLES verdicts in a row: a well that declines is said so whether or not the machine has run dry yet.)
    if F.field.need and rate < F.field.need * 0.97 then F.field.low_n = (F.field.low_n or 0) + 1 else F.field.low_n = nil end
    F.field.low = (F.field.low_n or 0) >= M.LOW_SAMPLES or nil
  end
  if src ~= F.fluid then
    return "WRONG_FLUID", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " pumps " .. tostring(src or "nothing") .. ", not " .. F.fluid, true
  end
  local r = m.get_recipe()
  if not (r and r.name == F.recipe) then return "NO_RECIPE", "the " .. F.machine.entity .. " isn't set to " .. F.recipe, true end
  -- Each underground pair paired with its own mate (rechecked here, after the ends are placed: one standing in the lane
  -- that isn't ours, or the ends out of reach, pairs them wrong).
  for _, g in ipairs(F.grounds or {}) do
    local a = find(surface, F.ground.entity, g.a, e.force, F)
    local c = find(surface, F.ground.entity, g.b, e.force, F)
    local u = ug_proto(F.ground.entity)
    local ma, mc = mate_of(a, u.index), mate_of(c, u.index)
    if ma ~= c or mc ~= a then
      local who = (ma ~= c) and ma or mc
      return "WRONG_MATE", "the " .. F.ground.entity .. " at " .. at(g.a) .. " and the one at " .. at(g.b) .. " aren't paired with each other" ..
        (who and who.valid and (" (one pairs with the " .. who.name .. " at " .. at(who.position) .. ")") or " (out of reach, or out of line)"), true
    end
  end
  -- The port the pump must feed: the machine's box F.box at its planned connection, and the pump's fluid segment.
  local state = M.port_state(F, pump, m, F.feed and F.feed.live or nil)
  if state == "shared" then
    return "EDGE_SHARED", "the pipe from the " .. srcname .. "'s " .. F.fluid .. " output to the " .. F.machine.entity .. " also reaches another port of the " .. srcname ..
      ": the link isn't alone", true
  elseif state == "wrong" then
    return "WRONG_PORT", "the pipes from the " .. srcname .. " reach the " .. F.machine.entity .. " at a port that isn't its " ..
      F.fluid .. " input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
  elseif state and state ~= "ok" then
    return "DISCONNECTED", "the pipes from the " .. srcname .. " don't reach the " .. F.machine.entity .. "'s " .. F.fluid ..
      " input (box " .. F.box .. ", at " .. at(F.port) .. ")" .. (state == "port" and ": the machine has no connection there" or ""), true
  elseif not state and not M.reaches(pump, m) then
    return "DISCONNECTED", "the pipes from the " .. srcname .. " don't reach the " .. F.machine.entity .. "'s input at " .. at(F.port), true
  end
  -- The outlet: the tank on the machine's port for the fluid it makes, and alone there (what it gains is this machine's).
  if tank then
    local state, other = M.outlet_state(F, m, tank)
    if state == "open" or state == "port" then
      return "DISCONNECTED", "the " .. F.outlet.entity .. " at " .. at(F.outlet.position) .. " isn't connected to the " .. F.machine.entity .. "'s " ..
        F.outlet.fluid .. " output" .. (state == "port" and ": the machine has no connection there" or ""), true
    elseif state == "shared" then
      return "OUTLET_SHARED", "the " .. F.outlet.entity .. " at " .. at(F.outlet.position) .. " is connected to " .. (other and ("a " .. other.name .. " at " .. at(other.position) .. ", besides the ") or "something besides the ") ..
        F.machine.entity .. ": what it gains isn't only this machine's, so the output isn't counted there", false
    end
  end
  if F.pole and not m.is_connected_to_electric_network() then
    return "NO_POWER", "the " .. F.machine.entity .. " has no power", true
  end
  local ok, frozen = pcall(function() return m.frozen end)
  if ok and frozen then return "FROZEN", "the " .. F.machine.entity .. " is frozen: it needs heat" .. site.heat_help(surface, m.position) end
  local st = m.status
  if st == defines.entity_status.no_power or st == defines.entity_status.low_power then
    return "NO_POWER", "the " .. F.machine.entity .. " has " .. (st == defines.entity_status.low_power and "low" or "no") .. " power"
  end
  if st == defines.entity_status.no_fuel then return "NO_FUEL", "the " .. F.machine.entity .. " has no fuel" end
  local inv = chest.get_inventory(defines.inventory.chest)
  -- (A fluid goal's product isn't an item: the chest holds only byproducts, and the tank is the product's place.)
  local chest_full = prototypes.item[goal.item] and inv and not inv.can_insert({name = goal.item, count = 1})
  local tank_full = tank and M.tank_full(F, tank)
  if st == defines.entity_status.full_output or chest_full or tank_full then
    F.starved_since = nil
    local ifuel = ins.get_fuel_inventory()
    return "OUTPUT_FULL", "the " .. F.machine.entity .. "'s output is full" ..
      (tank_full and (": the " .. tank.name .. " at " .. at(F.outlet.position) .. " is full of " .. F.outlet.fluid .. "; nothing empties it (a tank is never flushed), so the line stops until the owner uses or removes some")
        or chest_full and (": the " .. chest.name .. " at " .. at(F.chest) .. " is full")
        or (ifuel and ifuel.is_empty() and ins.status == defines.entity_status.no_fuel) and (": the " .. ins.name .. " has no fuel") or "")
  end
  -- The input side: a chest that can't take its item (full of another: nothing is brought until it's cleared), a burner
  -- input inserter out of fuel.
  for _, inp in ipairs(F.inputs or {}) do
    local c = find(surface, entity_of(b.kit.chest), inp.chest, e.force, F)
    local inv = c and c.get_inventory(defines.inventory.chest)
    if inv and inp.item and not inv.can_insert({name = inp.item, count = 1}) then
      return "INPUT_BLOCKED", "the input chest for " .. inp.item .. " at " .. at(inp.chest) .. " can't take any: it is full of something else; the engineer brings nothing until it's cleared"
    end
    local iins = find(surface, entity_of(inp.inserter.item), inp.inserter.position, e.force, F)
    local fuel = iins and iins.prototype.burner_prototype and iins.get_fuel_inventory()
    if fuel and fuel.is_empty() and iins.status == defines.entity_status.no_fuel then
      return "NO_FUEL", "the input " .. iins.name .. " at " .. at(inp.inserter.position) .. " has no fuel"
    end
  end
  -- An item ingredient short: said (once for STARVED_GRACE ticks) with what each input chest holds, and where it is
  -- meant to come from, so what feeds it is named.
  if ITEM_STARVED[st] and F.inputs then
    F.item_starved_since = F.item_starved_since or game.tick
    if game.tick - F.item_starved_since >= M.STARVED_GRACE then
      local short = {}
      for _, inp in ipairs(F.inputs) do
        local c = find(surface, entity_of(b.kit.chest), inp.chest, e.force, F)
        local n = c and c.get_item_count(inp.item) or 0
        if n < (inp.amount or 1) then short[#short + 1] = inp.item .. " (" .. n .. " in the chest at " .. at(inp.chest) .. ")" end
      end
      if #short > 0 then
        return "ITEM_STARVED", "the " .. F.machine.entity .. " is short of " .. table.concat(short, ", ") .. " (for " ..
          math.floor((game.tick - F.item_starved_since) / 60) .. " s): the supplier's chest has none to carry, or the engineer hasn't brought it yet"
      end
    end
  else
    F.item_starved_since = nil
  end
  if STARVED[st] then
    F.starved_since = F.starved_since or game.tick
    if game.tick - F.starved_since >= M.STARVED_GRACE then
      if F.field and F.field.low then
        return "LOW_YIELD", "the " .. F.field.resource .. " well under the " .. F.pump.entity .. " now gives " .. math.floor((F.field.rate or 0) * 100) / 100 .. " " ..
          F.fluid .. " a second, and the line needs " .. math.floor(F.field.need * 100) / 100 .. ": the " .. F.machine.entity .. " runs at what the well gives"
      end
      return "FLUID_STARVED", "the " .. F.machine.entity .. " is short of " .. F.fluid .. " (for " ..
        math.floor((game.tick - F.starved_since) / 60) .. " s) though the pipes reach it"
    end
  else
    F.starved_since = nil
  end
  -- A well that no longer gives what the line needs, though nothing has run dry yet (the machines' buffers last a while): said, the
  -- line going on at what the well gives.
  if F.field and F.field.low then
    return "LOW_YIELD", "the " .. F.field.resource .. " well under the " .. F.pump.entity .. " now gives " .. math.floor((F.field.rate or 0) * 100) / 100 .. " " ..
      F.fluid .. " a second, and the line needs " .. math.floor(F.field.need * 100) / 100 .. ": the " .. F.machine.entity .. " runs at what the well gives"
  end
  return nil
end

-- What a placed line lacks, or what stops it: nil when it runs (or just crafts), else a code and words.
-- Structural first (the line isn't whole: BUILD isn't complete): OWNER_REMOVED (a part a player or robot mined, never
-- put back), FOREIGN_PART (another entity of a part's name stands at its spot: never taken for ours), MISSING_PART
-- (the pump, machine, a pipe, the chest, inserter or a pole, naming which and where), WRONG_FLUID (the pump's tile
-- gives another fluid), NO_RECIPE, WRONG_PORT / DISCONNECTED (the planned port isn't fed from the pump: M.port_state),
-- NO_POWER (an electric machine off the network). Then why a whole line doesn't make anything: FROZEN, NO_FUEL,
-- OUTPUT_FULL (the machine's output or the chest), FLUID_STARVED (its fluid input short for STARVED_GRACE ticks
-- running; `F.starved_since` remembers when).
-- Third result: true when the code is structural.
-- Stepped: every part is looked for at its saved spot, PART_SLICE a call (`F.sweep`, the cursor); the verdict of the
-- last full sweep (`F.verdict`) is what a call in between returns. `full` (or the first sweep) looks at them all.
-- Work units a call may spend of the tick's shared budget (util.take): a part looked at, the verdict's live checks.
M.PART_COST, M.VERDICT_COST = 0.5, 6

-- Every call draws on the tick's shared budget (util.take / afford): a slice of parts, then, once the sweep has looked at all
-- of them, the verdict. `mode` nil: the last verdict is returned while a sweep goes on (before the first one, pending); "fresh":
-- a sweep of its own, begun at the first call and carried on by the following ones (`F.fresh`), pending until it is done: what
-- build completion and a rebuild ask, so they wait instead of looking at everything at once; `true` (tests only): everything
-- at once, no budget. Pending is the fourth result (true, with no code). A part that is gone (or not ours) when the verdict
-- looks it up again changed since its slice was read: that sweep is dropped (the last verdict stands, or a fresh call stays
-- pending and starts over). The parts list is made only when the budget lets some work run.
local function diagnose_one(rec, goal, mode, depth)
  local b = goal.block
  local F = b and b.fluid
  if not F then return "NOT_PLACED", "not laid out yet", true end
  local e = rec.entity
  local surface = e.surface
  local unbudgeted = mode == true
  -- A fresh request (`F.fresh_at`, the tick it was made) throws away a sweep begun before it, and is answered by any verdict completed since,
  -- by this call or an ordinary one's: the two share one sweep, and neither may keep restarting the other's.
  if mode == "fresh" then
    local v = F.verdict
    if F.fresh_at and v and (v.tick or 0) >= F.fresh_at then
      F.fresh_at = nil
      return v.code, v.why, v.structural
    end
    if not F.fresh_at then F.sweep, F.fresh_at = nil, game.tick end
  end
  local function wait()
    local v = F.verdict
    -- (The stored verdict stands for an ordinary sweep whatever a fresh one is doing: only a fresh sweep must wait for its own answer.)
    if v and (mode ~= "fresh" or (F.fresh_at and (v.tick or 0) >= F.fresh_at) or not F.fresh_at) then return v.code, v.why, v.structural end
    return nil, nil, nil, true
  end
  local D = F.sweep
  local limit = math.huge
  if not unbudgeted then
    if D and D.i > D.n then
      if not util.afford(M.VERDICT_COST, M.clock) then return wait() end
      limit = 0
    else
      -- (An ordinary sweep leaves some of the tick's budget for the engineer's own work, a supplier search among it: a line of many
      -- machines sweeps a slice a slot a tick and would otherwise take it all.)
      local want = M.PART_COST * M.PART_SLICE
      if mode == nil then want = math.min(want, util.budget_left(M.clock) - 10) end
      if want < M.PART_COST then return wait() end
      limit = math.floor(util.take(want, M.clock) / M.PART_COST)
      if limit < 1 then return wait() end
    end
  end
  local parts = parts_of(b, F)
  if not D or D.n ~= #parts then D = {i = 1, n = #parts, pipes_gone = 0}; F.sweep = D end
  local did = 0
  while D.i <= #parts and did < limit do
    local part = parts[D.i]
    D.i, did = D.i + 1, did + 1
    local k = M.part_key(part[1], part[2])
    local ent, foreign = find(surface, part[1], part[2], e.force, F)
    if ent then
      if F.removed then F.removed[k] = nil end
      -- (A pipe of a chain's net: what it is really connected to, from the game's own connections, must be the line's: a pipe of anyone's
      -- joining the net midway isn't seen by comparing the ends' segments.)
      if part[3] and F.stage and not D.tap then
        -- (The line's whole block, not this slot's: its neighbours may be another slot's parts.)
        local other = M.foreign_connection((goal.slot_of or goal).block, ent)
        -- (Plain data: the entity may be mined before the verdict is made.)
        if other then D.tap = {{part[1], {x = part[2].x, y = part[2].y}}, {name = other.name, position = {x = other.position.x, y = other.position.y}}} end
      end
    else
      if part[3] then D.pipes_gone = D.pipes_gone + 1 end
      if foreign then D.foreign = D.foreign or part
      elseif F.removed and F.removed[k] then D.owners = D.owners or part
      else D.first = D.first or part end
    end
  end
  F.sweeps_checked = (F.sweeps_checked or 0) + did
  if D.i <= #parts then return wait() end
  if not unbudgeted and limit > 0 and not util.afford(M.VERDICT_COST, M.clock) then return wait() end
  F.sweep = nil
  local code, why, structural = verdict(rec, goal, F, b, D)
  if code == false then
    if unbudgeted and (depth or 0) < 2 then return diagnose_one(rec, goal, true, (depth or 0) + 1) end
    local v = F.verdict
    if v and (mode ~= "fresh" or (F.fresh_at and (v.tick or 0) >= F.fresh_at) or not F.fresh_at) then return v.code, v.why, v.structural end
    return nil, nil, nil, true
  end
  F.verdict = {code = code, why = why, structural = structural, tick = game.tick}
  if mode == "fresh" then F.fresh_at = nil end
  return code, why, structural
end

-- Every machine of the line looked at on its own (each slot keeps its own sweep and verdict): the first structural code of
-- any slot, else pending while some slot's sweep goes on, else the first other code; a row's words name the machine they are
-- about ("machine 2 of 3, the chemical-plant at {x = 1, y = 2}: ..."). A line of one machine is diagnose_one as it was.
function M.diagnose(rec, goal, mode, depth)
  local b = goal.block
  if not (b and b.fluid and b.row and #b.row > 0) then return diagnose_one(rec, goal, mode, depth) end
  local slots = M.slots(goal, true)
  local n = #slots
  -- A fresh sweep of the whole line: each slot's own, begun by the first call and carried on by the following ones; a slot
  -- that is done keeps its answer (`b.row_fresh`) so it isn't swept again while the others finish (they would starve).
  local kept
  if mode == "fresh" then
    -- (A round of answers is kept for a while only: a slot's answer from an earlier round, a part missing then and back since, must not be
    -- the one a later round starts with while another slot's sweep is still going on.)
    -- (Longer for a line of many machines and nets: a round of sixteen slots shares the tick's budget with the rest.)
    if b.row_fresh and game.tick - (b.row_fresh_at or 0) > math.max(300, 150 * n) then b.row_fresh = nil end
    if not b.row_fresh then b.row_fresh_at = game.tick end
    kept = b.row_fresh or {}
    b.row_fresh = kept
  end
  -- Whoever is asked first takes the tick's budget: the first slot is a different one each call (`b.diag_cursor`, kept with
  -- the block, for the ordinary sweeps as for the fresh ones), so none is left behind a slot that always has work.
  local start = b.diag_cursor or 1
  if start > n then start = 1 end
  b.diag_cursor = start % n + 1
  local results, pending = {}, false
  for i = 0, n - 1 do
    local k = (start - 1 + i) % n + 1
    local sg = slots[k]
    local r = kept and kept[k]
    if not r then
      local code, why, st, wait = diagnose_one(rec, sg, mode, depth)
      if wait then pending = true
      else
        local F = sg.block.fluid
        r = {code = code, why = code and ((F.net_only and ("net " .. k .. " of " .. n .. " (" .. F.fluid .. " into the ") or ("machine " .. k .. " of " .. n .. ", the ")) .. F.machine.entity .. " at " ..
          serpent.line(util.pos(F.machine.position)) .. (F.net_only and ")" or "") .. ": " .. tostring(why)) or nil, structural = st}
        if kept then kept[k] = r end
      end
    end
    results[k] = r
  end
  if kept and not pending then b.row_fresh = nil end
  local first_other, first_k
  for k = 1, n do
    local r = results[k]
    if r and r.code and r.structural then return r.code, r.why, true, nil, k end
    if r and r.code and not first_other then first_other, first_k = r, k end
  end
  if pending then return nil, nil, nil, true end
  if first_other then return first_other.code, first_other.why, false, nil, first_k end
  return nil
end

-- Whether the line is built and the pump feeds this machine's planned input (2.1: get_fluid_source_fluid, then
-- port_state), with its recipe set, its output inserter and chest there and power for an electric machine:
-- diagnose has no structural code. True, or false and why; nil while the sweep it asks for (a fresh one, budgeted) goes on.
function M.built(rec, goal)
  local code, why, structural, pending = M.diagnose(rec, goal, "fresh")
  if pending then return nil end
  if code and structural then return false, why, code end
  return true
end

-- Whether the goal's line ends in tanks (a fluid product).
function M.has_outlet(b)
  for _, F in ipairs(b and b.fluid and M.fluids(b) or {}) do
    if F.outlet then return true end
  end
  return false
end

-- Whether the goal's tanks hold `fluid` (the product asked for).
function M.outlet_for(b, fluid)
  for _, F in ipairs(b and b.fluid and M.fluids(b) or {}) do
    if F.outlet and F.outlet.fluid == fluid then return true end
  end
  return false
end

-- The boxes where something built, turned or removed changes a tank's connections: the tank's body and each tile its other connections open
-- onto (a pump or a pipe-to-ground turned toward the tank stands on one of them).
function M.outlet_boxes(F)
  local o = F.outlet
  local out = {entity_box(o.entity, o.position, o.direction)}
  for _, t in ipairs(o.targets or {}) do out[#out + 1] = tile_box(t) end
  return out
end

M.OUTLET_COST = 1.5 -- units of the tick's budget a tank's sample takes (two entity lookups and its connections)

-- One tank's gain since its baseline (units; 0 when a baseline is taken now), or nil when it can't be measured: the tank or its machine
-- is gone, or the tank isn't alone on the machine's port (its baseline is dropped). Baselines are per tank (unit number): another tank
-- put there starts again. Nothing here empties a tank.
local function outlet_slot(rec, F)
  local e = rec.entity
  local o = F.outlet
  local tank = find(e.surface, o.entity, o.position, e.force, F)
  local m = find(e.surface, F.machine.entity, F.machine.position, e.force, F)
  if not (tank and m) or M.outlet_state(F, m, tank) ~= "ok" then o.last = nil return nil end
  local n = tank_level(tank, o.fluid)
  -- (A baseline of the old shape, a number, is none; so is one taken before the surface's index of outlets was made again.)
  local last = type(o.last) == "table" and o.last or nil
  local epoch = (storage.outlet_epoch or {})[e.surface.name] or 0
  if (o.epoch or 0) ~= epoch then o.epoch, o.dirty = epoch, true end
  o.last = {unit = tank.unit_number, n = n}
  if o.dirty or not last or last.unit ~= tank.unit_number then o.dirty = nil return 0 end
  return n > last.n and n - last.n or 0
end

-- The fluid the goal's tanks gained since the last completed sample (units), a tank a slot of the budget (`util.afford`): a sample
-- that the tick's budget can't finish is kept (`goal.outlet_sample`, plain data: the slot it is at, what it summed) and goes on in a
-- later call, and only a finished one is published. Returns gain (nil when some tank couldn't be measured in it: nothing is credited, every
-- tank's baseline still updated) and whether it is still pending.
function M.outlet_gain(rec, goal)
  local st = goal.outlet_sample or {i = 1, total = 0, ok = true}
  local slots = M.slots(goal)
  while st.i <= #slots do
    local F = slots[st.i].block.fluid
    if F.outlet then
      if not util.afford(M.OUTLET_COST, M.clock) then goal.outlet_sample = st return nil, true end
      local g = outlet_slot(rec, F)
      if g == nil then st.ok = false else st.total = st.total + g end
    end
    st.i = st.i + 1
  end
  goal.outlet_sample = nil
  return st.ok and st.total or nil, false
end

return M
