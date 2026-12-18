-- The wells field scan, the sites step, M.advance and M.search.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")

local P = {}

function P.init(M, shared)
  local BFS_ENGINE = shared.BFS_ENGINE
  local BFS_ENGINE_ALL = shared.BFS_ENGINE_ALL
  local BFS_JUMPS = shared.BFS_JUMPS
  local COST = shared.COST
  local GRAPH_MACHINES = shared.GRAPH_MACHINES
  local GRAPH_PREPS = shared.GRAPH_PREPS
  local GRAPH_REACH = shared.GRAPH_REACH
  local GRAPH_STUB = shared.GRAPH_STUB
  local MACHINE_REACH = shared.MACHINE_REACH
  local MAX_BANS = shared.MAX_BANS
  local MAX_MACHINES = shared.MAX_MACHINES
  local MAX_NODES = shared.MAX_NODES
  local MAX_ROUTES = shared.MAX_ROUTES
  local VEC = shared.VEC
  local WINDOW = shared.WINDOW
  local base_ctx = shared.base_ctx
  local bfs_new = shared.bfs_new
  local bfs_step = shared.bfs_step
  local box_ids = shared.box_ids
  local cand_at = shared.cand_at
  local cold_text = shared.cold_text
  local connections = shared.connections
  local fail = shared.fail
  local find_parts = shared.find_parts
  local inside_any = shared.inside_any
  local key = shared.key
  local near_box = shared.near_box
  local offsets_for = shared.offsets_for
  local offsets_ready = shared.offsets_ready
  local offsets_step = shared.offsets_step
  local offsets_total = shared.offsets_total
  local prep = shared.prep
  local publish = shared.publish
  local publish_clash = shared.publish_clash
  local pump_rt = shared.pump_rt
  local pumps_step = shared.pumps_step
  local rej = shared.rej
  local route_jump = shared.route_jump
  local route_ok = shared.route_ok
  local rt = shared.rt
  local shore_step = shared.shore_step
  local ug_proto = shared.ug_proto
  local warm = shared.warm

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
    if ctx.surface.count_entities_filtered{position = at, radius = 1.6, type = "mining-drill", limit = 1} > 0 or inside_any(at, o.avoid) then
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

  shared.grown_box = grown_box
  shared.start_avoid = start_avoid
end

return P
