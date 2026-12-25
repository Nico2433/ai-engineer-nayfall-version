-- Coal by belt: the belt and pole route from electric drills on the coal to the boiler (coal_line_plan, coal_line_poles) and coal_belt, the step that builds it.
--
-- Coal by belt: two electric drills on the coal, a belt from them to the boiler and an inserter into it,
-- with poles along the belt. The belt ends beside the boiler on the side away from the engine, a tile out
-- (belt, inserter, boiler in a line), and in the fuel lane it runs straight along the line more boilers go
-- in, so each later boiler gets an inserter off it.

local pole_facts = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local ledger = require("scripts.production.parts")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local reach = require("scripts.knowledge.reach")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local pole_rules = require("scripts.knowledge.poles")
local claims = require("scripts.production.claims")
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local state = ap_core.state
local note = ap_core.note
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local COAL_BELT = ap_steps.COAL_BELT
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local unlocked = ap_place.unlocked
local place_all = ap_place.place_all
local cleared = require("scripts.auto.autopilot_footprint").cleared
local overlaps = ap_claims.overlaps
local box_at = ap_claims.box_at
local rotate = ap_claims.rotate
local wire_reach = ap_claims.wire_reach
local SIDES = ap_claims.SIDES
local plant_room = ap_claims.plant_room
local plan_changed = ap_claims.plan_changed
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local function axis(v)
  if math.abs(v.x) >= math.abs(v.y) then return {v.x > 0 and 1 or -1, 0} end
  return {0, v.y > 0 and 1 or -1}
end

-- Belts it may lay, and how many coal tiles a drill's mining area needs.
-- (Belts are cheap: coming in along the plant's growth strip can take a long way round.)
local MAX_BELTS, MIN_COAL = 300, 12
-- What a turn costs a belt route, in belts: worth a few more belts to run straight.
local TURN = 4

-- Whether tile (x, y) touches `box`.
local function within(box, x, y)
  return box and x + 1 > box.left_top.x and x < box.right_bottom.x and y + 1 > box.left_top.y and y < box.right_bottom.y
end

local function dir_of(v)
  for k = 0, 3 do
    if SIDES[k][1] == v[1] and SIDES[k][2] == v[2] then return k end
  end
end

local function push(heap, c, st)
  heap[#heap + 1] = {c, st}
  local i = #heap
  while i > 1 do
    local p = math.floor(i / 2)
    if heap[p][1] <= heap[i][1] then break end
    heap[p], heap[i] = heap[i], heap[p]
    i = p
  end
end

local function pop(heap)
  local top, n = heap[1], #heap
  local tail = heap[n]
  heap[n] = nil
  n = n - 1
  if n == 0 then return top end
  heap[1] = tail
  local i = 1
  while true do
    local l, r, m = 2 * i, 2 * i + 1, i
    if l <= n and heap[l][1] < heap[m][1] then m = l end
    if r <= n and heap[r][1] < heap[m][1] then m = r end
    if m == i then break end
    heap[m], heap[i] = heap[i], heap[m]
    i = m
  end
  return top
end

-- The search's grid, `S` (in storage) holding its bounds, what blocks it, the plant's room and fuel lane and the lane's straight run:
-- its tile numbers, what is inside, open to a belt and in the room.
local function grid_of(S)
  local x0, y0, x1, y1, room, lane, blocked = S.x0, S.y0, S.x1, S.y1, S.room, S.lane, S.blocked
  local H = y1 - y0 + 1
  local function idx(x, y) return (x - x0) * H + (y - y0) end
  local function inside(x, y) return x >= x0 and x <= x1 and y >= y0 and y <= y1 end
  local function in_room(x, y) return within(room, x, y) and not within(lane, x, y) end
  -- In the lane, the belt only runs straight along it (`S.straight`, coal_grid), never in the column
  -- next to the boilers, which is for their inserters.
  local function open(x, y)
    return inside(x, y) and not blocked[idx(x, y)] and not in_room(x, y) and not (#S.straight > 0 and within(lane, x, y))
  end
  return idx, inside, open, in_room, H
end

-- The first stage of the search: the grid around the boiler and the coal, the inserter, the lane's straight run and the belt's end
-- as the start of the costs. Nil, or why there's no belt.
local function coal_grid(e, w, S, room, lane, avoid)
  local surface = e.surface
  local engine = w.engine
  local boiler = power.boiler_by(engine)
  if not boiler then return nil, "there's no boiler by the steam engine" end
  local side = axis({x = engine.position.x - boiler.position.x, y = engine.position.y - boiler.position.y})
  local along = {side[2], -side[1]}
  local drop = prototypes.entity[INSERTER].inserter_drop_position
  local ins_dir
  for d = 0, 3 do
    local dx, dy = rotate(drop, d)
    if dx * side[1] + dy * side[2] > 0.5 then ins_dir = d end
  end
  local bases = util.enemy_bases(surface, boiler.position, 200 + util.NEST_CLEARANCE)
  local coal = jobs.nearest(surface, {"coal"}, boiler.position, nil, 200, bases)
  if not coal then return nil, "there's no coal within 200 tiles that's safe from enemy nests" end

  -- A grid of the tiles a belt can go on, around the boiler and the coal.
  local bp, cp = boiler.position, coal.position
  local x0, y0 = math.floor(math.min(bp.x, cp.x)) - 30, math.floor(math.min(bp.y, cp.y)) - 30
  local x1, y1 = math.floor(math.max(bp.x, cp.x)) + 30, math.floor(math.max(bp.y, cp.y)) + 30
  -- (With the whole room and its growth strip in it, and room to go round them.)
  if room then
    x0, y0 = math.min(x0, math.floor(room.left_top.x) - 8), math.min(y0, math.floor(room.left_top.y) - 8)
    x1, y1 = math.max(x1, math.ceil(room.right_bottom.x) + 8), math.max(y1, math.ceil(room.right_bottom.y) + 8)
  end
  S.x0, S.y0, S.x1, S.y1, S.room, S.lane, S.blocked, S.straight = x0, y0, x1, y1, room, lane, {}, {}
  local idx, inside, open, in_room = grid_of(S)
  local blocked = S.blocked
  local function block(box)
    for x = math.floor(box.left_top.x + 0.01), math.ceil(box.right_bottom.x - 0.01) - 1 do
      for y = math.floor(box.left_top.y + 0.01), math.ceil(box.right_bottom.y - 0.01) - 1 do
        if inside(x, y) then blocked[idx(x, y)] = true end
      end
    end
  end
  local area = {{x0, y0}, {x1 + 1, y1 + 1}}
  for _, t in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "water_tile"}) do
    blocked[idx(t.position.x, t.position.y)] = true
  end
  for _, thing in ipairs(surface.find_entities_filtered{area = area, type = PASSABLE, invert = true}) do block(thing.bounding_box) end
  for _, box in ipairs(avoid or {}) do block(box) end
  -- The inserter beside the boiler (any of the three tiles along it), and the belt's end beside that.
  if not ins_dir then return nil, "can't work out which way an inserter drops" end
  local ins, last
  local tried = {}
  for _, o in ipairs({0, 1, -1}) do
    local ix = math.floor(bp.x - 1.5 * side[1] + o * along[1]) + 0.5
    local iy = math.floor(bp.y - 1.5 * side[2] + o * along[2]) + 0.5
    local ex, ey = math.floor(ix - side[1]), math.floor(iy - side[2])
    local ins_box = box_at({x = ix, y = iy}, 0.5)
    if ins_dir and not overlaps(ins_box, boiler.bounding_box) and inside(math.floor(ix), math.floor(iy))
      and not blocked[idx(math.floor(ix), math.floor(iy))] and not in_room(math.floor(ix), math.floor(iy)) and open(ex, ey) then
      ins, last = {x = ix, y = iy}, {x = ex, y = ey}
      break
    end
    local here = {}
    for _, thing in ipairs(surface.find_entities_filtered{area = {{math.min(ix - 0.5, ex), math.min(iy - 0.5, ey)},
        {math.max(ix + 0.5, ex + 1), math.max(iy + 0.5, ey + 1)}}}) do
      here[#here + 1] = thing.name
    end
    tried[#tried + 1] = serpent.line({ix, iy}) .. (#here > 0 and (" has " .. table.concat(here, "/")) or "")
  end
  if not ins then
    return nil, "there's no room for an inserter beside the boiler at " .. serpent.line(util.pos(bp)) .. " (tried " ..
      table.concat(tried, ", ") .. ")"
  end
  blocked[idx(math.floor(ins.x), math.floor(ins.y))] = true
  -- The line's poles stay out of the plant's room but for its lane too: boilers and engines go there.
  if room then
    for x = math.floor(room.left_top.x), math.ceil(room.right_bottom.x) - 1 do
      for y = math.floor(room.left_top.y), math.ceil(room.right_bottom.y) - 1 do
        if inside(x, y) and in_room(x, y) then blocked[idx(x, y)] = true end
      end
    end
  end

  local straight, straight_way = S.straight, nil
  -- Power plants have to be right the first time (fixing one means shutting it down). In the fuel lane the
  -- belt's last stretch runs straight along the boilers to its end beside the inserter (belt, inserter,
  -- boiler in a line), coming in from the lane's far end, the way the plant grows: the boilers added later
  -- each get an inserter off the same belt, and the belt never crosses the next boiler's spot.
  if lane then
    local function reach(v) return math.max((lane.left_top.x - bp.x) * v[1] + (lane.left_top.y - bp.y) * v[2],
      (lane.right_bottom.x - bp.x) * v[1] + (lane.right_bottom.y - bp.y) * v[2]) end
    local back = {-along[1], -along[2]}
    local grow = reach(along) >= reach(back) and along or back
    local x, y = last.x, last.y
    local run = {}
    while within(lane, x, y) and inside(x, y) and not blocked[idx(x, y)] do
      run[#run + 1] = {x = x, y = y}
      x, y = x + grow[1], y + grow[2]
    end
    straight, straight_way, S.straight = run, grow, run
    -- The inserters' column beside it stays clear of the line's poles too.
    for _, t in ipairs(run) do
      local cx, cy = t.x + side[1], t.y + side[2]
      if inside(cx, cy) then blocked[idx(cx, cy)] = true end
    end
  end

  -- What a belt costs from each tile to its end, over open tiles, by the way the belt flows on that tile
  -- (state idx * 4 + direction): a tile each, plus TURN for each turn, so belts run straight, in an L
  -- rather than a staircase or a jog. From the lane's far end, along it, when there is a lane.
  local cost, heap = {}, {}
  if #straight > 0 then
    local flow = dir_of({-straight_way[1], -straight_way[2]})
    for k, t in ipairs(straight) do cost[idx(t.x, t.y) * 4 + flow] = k - 1 end
    local tail = straight[#straight]
    push(heap, #straight - 1, idx(tail.x, tail.y) * 4 + flow)
  else
    for h = 0, 3 do
      cost[idx(last.x, last.y) * 4 + h] = 0
      push(heap, 0, idx(last.x, last.y) * 4 + h)
    end
  end
  S.cost, S.heap, S.stage = cost, heap, "cost"
  S.boiler, S.ins, S.ins_dir, S.last, S.cp = boiler.unit_number, ins, ins_dir, last, util.pos(cp)
end

-- What one call of the search does: states priced, coal tiles looked at for drill spots, drill spots tried.
local COAL_POPS, COAL_SPOTS, COAL_FITS = 4000, 100, 10
-- A search nobody has asked for this long (the engineer died or was stopped, the plant went) is dropped by autopilot.tick: its
-- heap and cost table must not stay in the save.
P.COAL_STALE = 3600

-- The second stage: what a belt costs from each tile, COAL_POPS states a call; then the coal tiles to look at.
local function price(e, S)
  local idx, _, open, _, H = grid_of(S)
  local x0, y0, x1, y1, cost, heap = S.x0, S.y0, S.x1, S.y1, S.cost, S.heap
  local MAX_COST = MAX_BELTS + 8 * TURN
  local left = COAL_POPS
  while #heap > 0 and left > 0 do
    left = left - 1
    local top = pop(heap)
    local c, st = top[1], top[2]
    if c == cost[st] and c < MAX_COST then
      local i, h2 = math.floor(st / 4), st % 4
      local x, y = math.floor(i / H) + x0, i % H + y0
      for h = 0, 3 do
        if h ~= (h2 + 2) % 4 then
          local px, py = x - SIDES[h][1], y - SIDES[h][2]
          if open(px, py) then
            local nc = c + 1 + (h ~= h2 and TURN or 0)
            local ps = idx(px, py) * 4 + h
            if not cost[ps] or nc < cost[ps] then
              cost[ps] = nc
              push(heap, nc, ps)
            end
          end
        end
      end
    end
  end
  if #heap == 0 then
    S.stage, S.res, S.at, S.candidates = "spots", {}, 1, {}
    for _, r in ipairs(e.surface.find_entities_filtered{area = {{x0, y0}, {x1 + 1, y1 + 1}}, type = "resource", name = "coal"}) do
      S.res[#S.res + 1] = r.position
    end
  end
end

-- The cheapest way on from tile (x, y) for a belt coming in heading `heading`: cost and direction.
local function entry(S, idx, x, y, heading)
  local best, best_h
  local hd = dir_of(heading)
  for h = 0, 3 do
    local c = h ~= (hd + 2) % 4 and S.cost[idx(x, y) * 4 + h]
    if c then
      c = c + (h ~= hd and TURN or 0)
      if not best or c < best then best, best_h = c, h end
    end
  end
  return best, best_h
end

-- The third: two drills side by side on the coal, both facing the belt's start, COAL_SPOTS tiles a call; then the best first.
local function spots(S)
  local idx, inside, open = grid_of(S)
  local proto = prototypes.entity[EDRILL]
  local v = proto.vector_to_place_result or {0, -2.3}
  local candidates, stop = S.candidates, math.min(#S.res, S.at + COAL_SPOTS - 1)
  for i = S.at, stop do
    local c = S.res[i]
    for dir = 0, 3 do
      local vx, vy = rotate(v, dir)
      local ox, oy = math.floor(c.x + vx), math.floor(c.y + vy)
      for _, turn in ipairs({1, 3}) do
        local perp = SIDES[(dir + turn) % 4]
        local bx, by = ox + 3 * perp[1], oy + 3 * perp[2]
        local d = inside(bx, by) and entry(S, idx, bx, by, perp)
        if d then
          local ok = true
          for k = 0, 2 do
            if not open(ox + k * perp[1], oy + k * perp[2]) then ok = false end
          end
          if ok then candidates[#candidates + 1] = {d = d, a = c, dir = dir, perp = perp, out = {x = ox, y = oy}} end
        end
      end
    end
  end
  S.at = stop + 1
  if S.at > #S.res then
    table.sort(candidates, function(p, q) return p.d < q.d end)
    S.stage, S.res, S.at, S.fitting = "fit", nil, 1, 0
  end
end

-- The last: the drill spots tried in order, COAL_FITS a call, for room and a belt to the boiler: the plan, or nil, or nil and why
-- when none is left.
local function fit(e, S)
  local surface, force = e.surface, e.force
  local idx, inside, open = grid_of(S)
  local x0, y0, x1, y1, cost, candidates = S.x0, S.y0, S.x1, S.y1, S.cost, S.candidates
  local proto = prototypes.entity[EDRILL]
  local function coal_under(p)
    local counts = jobs.drill_resources(surface, proto, p)
    return (counts.coal or 0) >= MIN_COAL and table_size(counts) == 1
  end
  -- A drill's 3x3 on open tiles (trees and rocks there are chopped when placing).
  local function footprint_open(p)
    for x = math.floor(p.x) - 1, math.floor(p.x) + 1 do
      for y = math.floor(p.y) - 1, math.floor(p.y) + 1 do
        if not open(x, y) then return false end
      end
    end
    return true
  end
  local stop = math.min(#candidates, S.at + COAL_FITS - 1)
  for n = S.at, stop do
    local cand = candidates[n]
    local a = cand.a
    local b = {x = a.x + 3 * cand.perp[1], y = a.y + 3 * cand.perp[2]}
    local fits_here = footprint_open(a) and footprint_open(b) and coal_under(a) and coal_under(b)
      and owner_clear(surface, force, a) and owner_clear(surface, force, b)
    if fits_here then S.fitting = S.fitting + 1 end
    if fits_here then
      -- The belt: along the drills' fronts, then down the distances to the boiler, keeping straight where it can.
      local avoid = {}
      for _, box in ipairs({box_at(a, 1.5), box_at(b, 1.5)}) do
        for x = math.floor(box.left_top.x), math.ceil(box.right_bottom.x) - 1 do
          for y = math.floor(box.left_top.y), math.ceil(box.right_bottom.y) - 1 do avoid[x .. "," .. y] = true end
        end
      end
      local tiles = {}
      for k = 0, 3 do
        local t = {x = cand.out.x + k * cand.perp[1], y = cand.out.y + k * cand.perp[2]}
        tiles[#tiles + 1] = t
        avoid[t.x .. "," .. t.y] = true
      end
      -- Then the cheapest way on, tile by tile, to the end (cost 0).
      local x, y, ok = tiles[4].x, tiles[4].y, true
      local _, h = entry(S, idx, x, y, cand.perp)
      local heading = SIDES[h]
      while cost[idx(x, y) * 4 + h] > 0 do
        local c = cost[idx(x, y) * 4 + h]
        local nx, ny = x + SIDES[h][1], y + SIDES[h][2]
        local nh
        for h2 = 0, 3 do
          local want = c - 1 - (h2 ~= h and TURN or 0)
          if inside(nx, ny) and cost[idx(nx, ny) * 4 + h2] == want and (not nh or h2 == h) then nh = h2 end
        end
        if not nh or avoid[nx .. "," .. ny] then ok = false; break end
        x, y, h = nx, ny, nh
        heading = SIDES[h]
        tiles[#tiles + 1] = {x = x, y = y}
        avoid[x .. "," .. y] = true
      end
      if ok then
        local belts = {}
        for k, t in ipairs(tiles) do
          local nxt = tiles[k + 1]
          local step = nxt and {nxt.x - t.x, nxt.y - t.y} or heading
          local dir
          for s = 0, 3 do
            if SIDES[s][1] == step[1] and SIDES[s][2] == step[2] then dir = s end
          end
          belts[k] = {position = {x = t.x + 0.5, y = t.y + 0.5}, direction = dir}
        end
        return {boiler = S.boiler, inserter = S.ins, inserter_dir = S.ins_dir, belts = belts,
          drills = {{position = a, direction = cand.dir}, {position = b, direction = cand.dir}},
          taken = avoid, blocked = S.blocked, area = {x0 = x0, y0 = y0, x1 = x1, y1 = y1}}
      end
    end
  end
  S.at = stop + 1
  if S.at <= #candidates then return nil end
  return nil, "there's no belt route from the coal to the boiler (within " .. MAX_BELTS .. " belts; " .. #candidates ..
    " drill spots in reach, " .. S.fitting .. " with room, coal at " .. serpent.line(S.cp) .. ")"
end

-- One slice of the search for the coal belt (`S`: its state, in storage; {} to begin): the plan once found; nil, why when there is
-- none; nil, nil, true while it goes on.
local function coal_line_plan(e, w, S, room, lane, avoid)
  if not S.stage then
    local _, why = coal_grid(e, w, S, room, lane, avoid)
    if why then return nil, why end
  elseif S.stage == "cost" then
    price(e, S)
  elseif S.stage == "spots" then
    spots(S)
  else
    local plan, why = fit(e, S)
    if plan or why then return plan, why end
  end
  return nil, nil, true
end

-- Poles for the coal line: from the nearest pole on the network to the inserter, then along the belt to
-- the drills, at most a wire's length apart.
local function coal_line_poles(e, w, plan, claimed)
  local reach, wire = pole_facts.supply_of(POLE), wire_reach()
  local a = plan.area
  local H = a.y1 - a.y0 + 1
  local taken = plan.taken
  taken[math.floor(plan.inserter.x) .. "," .. math.floor(plan.inserter.y)] = true
  local function free(p)
    local x, y = math.floor(p.x), math.floor(p.y)
    if taken[x .. "," .. y] or not claims.free(claimed, box_at(p, 0.5)) then return false end
    if x < a.x0 or x > a.x1 or y < a.y0 or y > a.y1 then return can_place(e.surface, e.force, POLE, p, NORTH) end
    return not plan.blocked[(x - a.x0) * H + (y - a.y0)]
  end
  local function around(last, fn)
    local r = math.floor(wire)
    local lx, ly = math.floor(last.x), math.floor(last.y)
    for dx = -r, r do
      for dy = -r, r do
        local p = {x = lx + dx + 0.5, y = ly + dy + 0.5}
        if util.distance(p, last) <= wire and util.distance(p, last) >= 1 and free(p) then fn(p) end
      end
    end
  end
  local poles = {}
  local function add(p)
    poles[#poles + 1] = p
    taken[math.floor(p.x) .. "," .. math.floor(p.y)] = true
  end
  local function covers(p, box) return pole_rules.supplies(p, reach, box) end
  -- To the inserter.
  local ins_box = box_at(plan.inserter, 0.5)
  local last
  for _, pole in ipairs(w.poles) do
    if covers(pole.position, ins_box) then last = pole.position end
  end
  if not last then
    local start, start_d
    for _, pole in ipairs(w.poles) do
      local d = util.distance(pole.position, plan.inserter)
      if pole.valid and (not start_d or d < start_d) then start, start_d = pole.position, d end
    end
    if not start then return nil end
    last = start
    for _ = 1, 10 do
      local best, best_d, done
      around(last, function(p)
        if not done and covers(p, ins_box) then done = p end
        local d = util.distance(p, plan.inserter)
        if not best_d or d < best_d then best, best_d = p, d end
      end)
      if done then add(done); last = done; break end
      if not best or best_d >= util.distance(last, plan.inserter) - 0.5 then return nil end
      add(best)
      last = best
    end
    if not covers(last, ins_box) then return nil end
  end
  -- Along the belt, back to the drills.
  local order = {}
  local n = #plan.belts
  for k, b in ipairs(plan.belts) do order[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = n - k + 1 end
  local function progress(p)
    local best = 0
    for dx = -1, 1 do
      for dy = -1, 1 do
        local i = order[(math.floor(p.x) + dx) .. "," .. (math.floor(p.y) + dy)]
        if i and i > best then best = i end
      end
    end
    return best
  end
  local d1, d2 = box_at(plan.drills[1].position, 1.5), box_at(plan.drills[2].position, 1.5)
  local at = 0
  -- In line with the last pole where that costs little progress, so the poles run straight beside the belt.
  for _ = 1, 60 do
    local best, best_p, best_s, done
    around(last, function(p)
      if not done and covers(p, d1) and covers(p, d2) then done = p end
      local pr = progress(p)
      local inline = math.abs(p.x - last.x) < 0.1 or math.abs(p.y - last.y) < 0.1
      local score = pr - (inline and 0 or 2)
      if pr > at and (not best_s or score > best_s) then best, best_p, best_s = p, pr, score end
    end)
    if done then add(done); return poles end
    if not best then return nil end
    add(best)
    last, at = best, best_p
  end
end

-- What the coal belt planned as `plan` (s.coal_line) is made of, in building order; kept with it.
function P.coal_places(plan)
  if plan.places then return plan.places end
  local places = {}
  for _, p in ipairs(plan.poles) do places[#places + 1] = {POLE, {position = p}} end
  places[#places + 1] = {INSERTER, {position = plan.inserter, direction = plan.inserter_dir}}
  for k = #plan.belts, 1, -1 do places[#places + 1] = {BELT, plan.belts[k]} end
  for _, d in ipairs(plan.drills) do places[#places + 1] = {EDRILL, d} end
  plan.places = places
  return places
end

-- Whether `claimed` holds ground that the search begun with `seen` didn't have.
local function box_key(b) return b.left_top.x .. "," .. b.left_top.y .. "," .. b.right_bottom.x .. "," .. b.right_bottom.y end
local function taken_since(claimed, seen)
  for _, box in ipairs(claimed) do
    if not seen[box_key(box)] then return true end
  end
  return false
end

local function coal_belt(rec, w)
  local s, e = state(rec), rec.entity
  if not reach.burns(reach.burner(prototypes.entity["boiler"]), "coal") then return nil, "coal doesn't burn in a boiler", true end
  local ok, missing = unlocked(e.force, {EDRILL, BELT, INSERTER, POLE})
  if not ok then return M.unlock.waits(rec, w, "coal belt", missing, M.H) end
  if not w.engine then
    return nil, power.engines_standing(e.surface, e.force) and "the coal belt feeds a power plant of mine, and I have none: the engines standing aren't mine"
      or "there's no steam engine", true
  end
  local plan = s.coal_line
  local first = plan and plan.drills[1]
  if not (plan and (ledger.stands_at(e.surface, e.force, EDRILL, first.position) or can_place(e.surface, e.force, EDRILL, first.position, first.direction))) then
    local why, pending
    s.coal_line = nil -- (its ground is free for the new plan)
    -- Without a planned room (an older save, or the plant had to go at the shore) the belt goes wherever.
    -- The plant's room and the strip it grows into, with the fuel lane running on through that strip.
    -- (No planned room, no room at all: the stand-in round the engine covers the arm's spot beside the boiler.)
    local room = plant_room(s, w.engine)
    if not (s.plant and s.plant.room == room) then room = nil end
    local lane = s.plant and s.plant.room == room and s.plant.fuel_lane or nil
    -- The search goes on a slice a decision (s.coal_work), along the growth strip first, then in the room alone.
    local work = s.coal_work
    if not (work and work.surface == e.surface.name and game.tick - work.tick < M.COAL_STALE) then
      work = {surface = e.surface.name, along = lane ~= nil, S = {}}
      s.coal_work = work
    end
    work.tick = game.tick
    -- (Water or ore in that strip: just the room.)
    local avoid = not work.S.stage and claims.keep_out(rec, {without_plant = true}) or nil
    if avoid then
      work.seen = {}
      for _, box in ipairs(avoid) do work.seen[box_key(box)] = true end
    end
    plan, why, pending = coal_line_plan(e, w, work.S, work.along and power.grown(s.plant, room) or room,
      work.along and power.grown(s.plant, lane) or lane, avoid)
    if pending then return nil, "planning the coal belt" end
    if not plan and work.along then
      note(rec, "coal belt: no way in along the plant's growth strip (" .. tostring(why) .. "); planning it with just the room")
      work.along, work.S = false, {}
      return nil, "planning the coal belt"
    end
    s.coal_work = nil
    -- (The search read the claims when it began, decisions ago: the poles keep off what is claimed now, and the whole belt
    -- is looked at once more. Ground taken since means it is planned again, also where that leaves no way: it is given up
    -- only by a search that began with all of it. Every such round takes a claim the one before didn't have, so it ends
    -- with the first search no new ground is taken during.)
    local claimed = claims.keep_out(rec, {without_plant = true})
    local again = taken_since(claimed, work.seen or {})
    if not plan then
      if again then return nil, "planning the coal belt" end
      return nil, why, true
    end
    plan.poles = coal_line_poles(e, w, plan, claimed)
    if not plan.poles then
      if again then return nil, "planning the coal belt" end
      return nil, "there's no way to run poles along the coal belt", true
    end
    for _, pl in ipairs(P.coal_places(plan)) do
      if not claims.free(claimed, claims.place_box(pl)) then return nil, "planning the coal belt" end
    end
    plan.taken, plan.blocked = nil, nil
    plan.surface = e.surface.name
    s.coal_line = plan
    plan_changed(rec)
  end
  local places = P.coal_places(plan)
  local action, waiting, steps = place_all(rec, w, places, nil, COAL_BELT.label, s.works)
  if not steps then return action, waiting end
  if #steps == 0 then
    if steps.out then return nil, steps.out, true end
    s.coal_line = nil
    return nil, "the coal belt is built but no coal reaches the boiler", true
  end
  -- A steps job holds at most 20; the rest follow in the next one.
  local all, stuck
  steps, all, stuck = cleared(rec, steps, places, COAL_BELT.count)
  if not steps then
    s.coal_line = nil
    plan_changed(rec)
    return nil, "coal belt: planned again (" .. all .. ")", stuck
  end
  local got, got_why, busy = ap_place.gather(rec, w, steps, COAL_BELT.label)
  if busy then return got, got_why end
  return {kind = "steps", describe = "building a " .. COAL_BELT.label, goal = COAL_BELT, args = {steps = steps}, partial = not all}
end

function P.init(facade) M = facade end
P.MAX_BELTS = MAX_BELTS
P.MIN_COAL = MIN_COAL
P.TURN = TURN
P.coal_belt = coal_belt
return P
