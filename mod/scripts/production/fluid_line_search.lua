-- The stepped search's start (RT, the weak per-search cache, and M.begin), shore and pump steps, the machine-offset lists, and the first finds of a layout.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local plan = require("scripts.knowledge.plan")
local site = require("scripts.knowledge.site")
local poles = require("scripts.knowledge.poles")

local P = {}

function P.init(M, shared)
  local FIXED_MARGIN = shared.FIXED_MARGIN
  local GRAPH_REACH = shared.GRAPH_REACH
  local GRAPH_STUB = shared.GRAPH_STUB
  local GRAPH_WINDOW = shared.GRAPH_WINDOW
  local MACHINE_REACH = shared.MACHINE_REACH
  local MAX_NET_PUMPS = shared.MAX_NET_PUMPS
  local MAX_PUMPS = shared.MAX_PUMPS
  local SHORE_RADII = shared.SHORE_RADII
  local VEC = shared.VEC
  local WINDOW = shared.WINDOW
  local box = shared.box
  local box_ids = shared.box_ids
  local center = shared.center
  local connections = shared.connections
  local fluid_neighbourhood = shared.fluid_neighbourhood
  local footprint_tiles = shared.footprint_tiles
  local input_box = shared.input_box
  local inserter_toward = shared.inserter_toward
  local inside_any = shared.inside_any
  local key = shared.key
  local overlaps_any = shared.overlaps_any
  local rot = shared.rot
  local warm = shared.warm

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

  -- (No `fluid`: the tiles of every fluid.)
  local function tile_names(fluid)
    local at = fluid or "*"
    if not TILES[at] then
      local out = {}
      for name, t in pairs(prototypes.tile) do
        if t.fluid and (not fluid or t.fluid.name == fluid) then out[#out + 1] = name end
      end
      table.sort(out)
      TILES[at] = out
    end
    return TILES[at]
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
  -- (`S.no_shore`: fewer machines wouldn't help, so fluid_line_place offers none.)
  local function no_shore(S, o, surface)
    S.no_shore = true
    fail(S, "NO_FLUID_SITE", "no shore of " .. (o.fluid or "any fluid") .. " near home where a " .. o.pump .. " can be placed" .. cold_text(surface, " and stays warm"))
  end

  -- (The memoed checks; `can` and `warm` keys name the part, spot and direction.)
  local function can_build(S, ctx, name, p, dir)
    local R = memo(S)
    local k = name .. "|" .. p.x .. "," .. p.y .. "|" .. (dir or 0)
    if R.can[k] == nil then
      local G = S.o.gcache
      local e = G and G.can[k]
      if e == nil then
        S.eng = (S.eng or 0) + 1
        e = util.can_place_cold(ctx.surface, ctx.force, name, p, dir or 0) and true or false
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
      no_shore(S, o, surface)
      return W
    end
    local home = o.home
    local hx, hy = math.floor(home.x), math.floor(home.y)
    while W > 0 and S.stage == "shore" do
      local r = SHORE_RADII[S.ri]
      if not r or (o.shore_reach and r > o.shore_reach) then
        no_shore(S, o, surface)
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
    local o = S.o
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
      local d2s = sorted.keys(P.buckets)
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
  -- Side `v4` of a `w` by `h` machine: its direction, how far it lies from the centre, and the offsets of the tiles along
  -- it, the middle one first.
  local function side_of(v4, w, h)
    local v = VEC[v4]
    local ks = {0}
    for k = 1, math.floor((((v[1] ~= 0) and h or w) - 1) / 2) do ks[#ks + 1] = -k; ks[#ks + 1] = k end
    return v, ((v[1] ~= 0) and w or h) / 2, ks
  end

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
      local v, half, ks = side_of(v4, w, h)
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
        local v, half, ks = side_of(v4, w, h)
        for _, k in ipairs(ks) do
          if got then break end
          if (S.eng or 0) >= ENGINE_LIMIT then S.yield = true return nil end
          local ip = center(m.x + v[1] * (half + 0.5) + (-v[2]) * k, m.y + v[2] * (half + 0.5) + v[1] * k)
          local cp = {x = ip.x + v[1], y = ip.y + v[2]}
          local ik, ck = key(ip.x, ip.y), key(cp.x, cp.y)
          local powered = not o.pole or (parts.pole and poles.supplies(parts.pole, o.supply or 2.5, geometry.footprint(prototypes.entity[o.inserter], ip, 0, 0)))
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

  -- The pump spots alone, for what needs a pump and no line (steam power, a research trigger): the same shore search, a
  -- slice a call, its state plain data in `holder[field]`. o: {pump, fluid (nil: any), home, avoid = claimed boxes, shore_reach = the
  -- widest ring read}. Nil while it goes on; then the spots {position, direction 0-3, output, d}, nearest home first, empty when
  -- there is none (placeable, out of `avoid`, warm).
  function M.pump_step(holder, field, surface, force, o, work)
    o.avoid = o.avoid or {}
    local S = holder[field]
    if not S then
      S = {o = o, stage = "shore", ri = 1, bi = 1, cheap = {}, spots = {}, pi = 1}
      holder[field] = S
    end
    local ctx, W = {surface = surface, force = force}, work or WORK
    while W > 0 and (S.stage == "shore" or S.stage == "pumps") do
      if S.stage == "shore" then W = shore_step(S, ctx, W) else W = pumps_step(S, ctx, W) end
    end
    if S.stage == "shore" or S.stage == "pumps" then return nil end
    holder[field] = nil
    return S.stage == "sites" and S.spots or {}
  end

  shared.COST = COST
  shared.ENGINE_LIMIT = ENGINE_LIMIT
  shared.base_ctx = base_ctx
  shared.bound_box = bound_box
  shared.can_build = can_build
  shared.cand_at = cand_at
  shared.cold_text = cold_text
  shared.fail = fail
  shared.find_inputs = find_inputs
  shared.find_out_parts = find_out_parts
  shared.memo = memo
  shared.offsets_for = offsets_for
  shared.offsets_ready = offsets_ready
  shared.offsets_step = offsets_step
  shared.offsets_total = offsets_total
  shared.prep = prep
  shared.pump_rt = pump_rt
  shared.pumps_step = pumps_step
  shared.rej = rej
  shared.rt = rt
  shared.shore_step = shore_step
  shared.warm_at = warm_at
end

return P
