-- The search's later finds (pump pole, outlet, parts), route checks and publishing a layout with its clashes.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local geometry = require("scripts.core.geometry")
local site = require("scripts.knowledge.site")

local P = {}

function P.init(M, shared)
  local BFS_ENGINE = shared.BFS_ENGINE
  local COST = shared.COST
  local ENGINE_LIMIT = shared.ENGINE_LIMIT
  local VEC = shared.VEC
  local box = shared.box
  local box_ids = shared.box_ids
  local can_build = shared.can_build
  local cats_share = shared.cats_share
  local connections = shared.connections
  local find_inputs = shared.find_inputs
  local find_out_parts = shared.find_out_parts
  local fluid_neighbourhood = shared.fluid_neighbourhood
  local footprint_tiles = shared.footprint_tiles
  local ground_dir = shared.ground_dir
  local key = shared.key
  local memo = shared.memo
  local ug_proto = shared.ug_proto
  local warm_at = shared.warm_at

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
    local pump = prototypes.entity[o.pump]
    local first = math.max(2, math.floor(math.max(pump.tile_width, pump.tile_height) / 2) + 1) -- (2 for the pumpjack)
    for r = first, first + 1 do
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
      if tiles[ka] or tiles[kb] then return nil, {code = "pair_end_taken", tile = tiles[ka] and ka or kb}, g.jk end
      tiles[ka], tiles[kb] = true, true
      local horizontal = g.v == 1 or g.v == 3
      local lo, hi = math.min(horizontal and g.a.x or g.a.y, horizontal and g.b.x or g.b.y), math.max(horizontal and g.a.x or g.a.y, horizontal and g.b.x or g.b.y)
      local line = math.floor(horizontal and g.a.y or g.a.x)
      local axis = horizontal and "x" or "y"
      for _, other in ipairs(out) do
        if other.axis == axis and other.line == line and other.hi >= lo and other.lo <= hi then return nil, {code = "pair_lanes_overlap", line = line}, g.jk end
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
  -- (A line's pole may be bigger than a tile: M.widen.)
  local function pole_box(p)
    local h = p.half or 0.5
    return box(p.x - h, p.y - h, p.x + h, p.y + h)
  end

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
    for _, p in ipairs(L.pump_line or {}) do out[#out + 1] = pole_box(p) end
    if L.outlet then
      -- (The tank, and the tiles its other connections open onto: nobody's pipe joins an outlet.)
      out[#out + 1] = entity_box(o.tank, L.outlet.position, L.outlet.direction)
      for _, t in ipairs(L.outlet.targets or {}) do out[#out + 1] = tile_box(t) end
    end
    if L.pole then out[#out + 1] = tile_box(L.pole) end
    for _, p in ipairs(L.line or {}) do out[#out + 1] = pole_box(p) end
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
      local far = math.max(14, u.reach) -- (a mod's underground pipe may reach further than 14 past the claims read)
      local lanes = ctx.lanes and ctx.lanes({x0 = near_claims.x0 - far, y0 = near_claims.y0 - far, x1 = near_claims.x1 + far, y1 = near_claims.y1 + far}) or {}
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
    return geometry.grow(a, 4)
  end

  shared.entity_box = entity_box
  shared.find_parts = find_parts
  shared.foreign_endpoint = foreign_endpoint
  shared.near_box = near_box
  shared.publish = publish
  shared.publish_clash = publish_clash
  shared.route_jump = route_jump
  shared.route_ok = route_ok
  shared.tile_box = tile_box
end

return P
