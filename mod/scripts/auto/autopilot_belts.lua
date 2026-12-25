-- Belt routing for the ore lines: the belt world (what is in the way, what may be removed), a priority heap and belt_route (a belt between two points, undergrounds allowed).

local ap_layout = require("scripts.auto.autopilot_layout")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_coal = require("scripts.auto.autopilot_coal")
local PASSABLE = ap_layout.PASSABLE
local SIDES = ap_claims.SIDES
local MAX_BELTS = ap_coal.MAX_BELTS
local TURN = ap_coal.TURN
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- A min-heap of states by priority, each with its cost: push(priority, state, cost), pop() -> state, cost.
-- (Parallel arrays: a table per entry is much of a search's time.)
local function make_heap()
  local pr, sts, gs, n = {}, {}, {}, 0
  local function push(c, st, g)
    n = n + 1
    local i = n
    while i > 1 do
      local p = (i - i % 2) / 2
      if pr[p] <= c then break end
      pr[i], sts[i], gs[i] = pr[p], sts[p], gs[p]
      i = p
    end
    pr[i], sts[i], gs[i] = c, st, g
  end
  local function pop()
    local st, g = sts[1], gs[1]
    local c, tst, tg = pr[n], sts[n], gs[n]
    pr[n], sts[n], gs[n] = nil, nil, nil
    n = n - 1
    if n > 0 then
      local i = 1
      while true do
        local l = 2 * i
        if l > n then break end
        if l < n and pr[l + 1] < pr[l] then l = l + 1 end
        if pr[l] >= c then break end
        pr[i], sts[i], gs[i] = pr[l], sts[l], gs[l]
        i = l
      end
      pr[i], sts[i], gs[i] = c, tst, tg
    end
    return st, g
  end
  return push, pop, function() return n end
end

local function dir_index(v)
  for k = 0, 3 do
    if SIDES[k][1] == v[1] and SIDES[k][2] == v[2] then return k end
  end
end

-- What a belt can't go on or under in `area` ({{x0, y0}, {x1, y1}}, tiles): water and everything in the way
-- (`solid`) and the underground belts (`under`), as sets of tiles keyed x * 100000 + y, and the tiles only
-- `removable` things (unit numbers as keys: picked up first) are on (`clear`). Scanned once for many routes.
-- (On M: this file is at Lua's limit of local names.)
function P.belt_world(surface, area, removable)
  local solid, under, clear = {}, {}, {}
  for _, t in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "water_tile"}) do solid[t.position.x * 100000 + t.position.y] = true end
  for _, thing in ipairs(surface.find_entities_filtered{area = area, type = PASSABLE, invert = true}) do
    local set = removable and thing.unit_number and removable[thing.unit_number] and clear or solid
    local lt, rb = thing.bounding_box.left_top, thing.bounding_box.right_bottom
    for x = math.floor(lt.x + 0.01), math.ceil(rb.x - 0.01) - 1 do
      for y = math.floor(lt.y + 0.01), math.ceil(rb.y - 0.01) - 1 do set[x * 100000 + y] = true end
    end
  end
  for _, u in ipairs(surface.find_entities_filtered{area = area, type = "underground-belt"}) do
    under[math.floor(u.position.x) * 100000 + math.floor(u.position.y)] = true
  end
  for k in pairs(solid) do clear[k] = nil end
  return {area = area, solid = solid, under = under, clear = clear, removable = removable}
end

-- A belt over open ground from tile `from` (items coming in heading from_dir) to tile `to` (going on heading
-- to_dir), as straight as it goes (TURN belts per turn), staying out of the `keep_out` boxes and `reserved`
-- tiles ("x,y"): a list of {position, direction} from `from` to `to`, or nil and why. With `ug` (underground
-- belts are researched) it can also go under whatever is in its way, a pair of underground belts at a time
-- (those entries carry item and belt_type). The engineer's own buildings in `removable` (unit numbers as keys)
-- don't block it: they get picked up (CLEAR_COST more per tile), since a straight, short belt is worth more than
-- where they stand.
local function belt_route(e, from, from_dir, to, to_dir, keep_out, reserved, ug, removable)
  local surface = e.surface
  -- States are tile * 8 + heading, plus 4 for an underground entrance (fed straight from behind).
  local UG_GAP = ug and (prototypes.entity["underground-belt"].max_underground_distance - 1) or 0
  local UG_COST = 6
  local CLEAR_COST = 2
  local x0, y0 = math.min(from.x, to.x) - 30, math.min(from.y, to.y) - 30
  local x1, y1 = math.max(from.x, to.x) + 30, math.max(from.y, to.y) + 30
  local H = y1 - y0 + 1
  local function idx(x, y) return (x - x0) * H + (y - y0) end
  local function inside(x, y) return x >= x0 and x <= x1 and y >= y0 and y <= y1 end
  local area = {{x0, y0}, {x1 + 1, y1 + 1}}
  local world = M.belt_world(surface, area, removable)
  local blocked, under, clear = {}, {}, {}
  local solid = world.solid
  for x = x0, x1 do
    for y = y0, y1 do
      local k = x * 100000 + y
      if solid[k] then blocked[idx(x, y)] = true end
      if world.under[k] then under[idx(x, y)] = true end
      if world.clear[k] then clear[idx(x, y)] = true end
    end
  end
  local function block(lt, rb)
    for x = math.floor(lt.x + 0.01), math.ceil(rb.x - 0.01) - 1 do
      for y = math.floor(lt.y + 0.01), math.ceil(rb.y - 0.01) - 1 do
        if inside(x, y) then blocked[idx(x, y)] = true end
      end
    end
  end
  for _, box in ipairs(keep_out) do block(box.left_top, box.right_bottom) end
  -- (Reserved tiles go into the grid once: a string per tile looked at is most of the search's time.)
  for k in pairs(reserved) do
    local x, y = k:match("^(-?%d+),(-?%d+)$")
    x, y = tonumber(x), tonumber(y)
    if x and inside(x, y) then blocked[idx(x, y)] = true end
  end
  local function open(x, y)
    return inside(x, y) and not blocked[idx(x, y)]
  end
  if not open(to.x, to.y) then return nil, "the belt's end at " .. to.x .. "," .. to.y .. " is blocked" end
  if not open(from.x, from.y) then return nil, "the field's belt start at " .. from.x .. "," .. from.y .. " is blocked" end
  local no_route = "there's no belt route from " .. from.x .. "," .. from.y .. " to " .. to.x .. "," .. to.y
  local from_i = idx(from.x, from.y)
  -- First, cheaply, the tiles a belt from the start could get to at all, tile to tile any way round (under
  -- things too): without the end among them there's no route, and the search below doesn't look at every
  -- state in the area to find that out (or at any tile not among them). (Going under something only
  -- matters where the next tile is blocked: to the first open one past it.)
  local reach = {[from_i] = true}
  do
    local queue, head, tail = {from_i}, 1, 1
    while head <= tail do
      local ti = queue[head]
      head = head + 1
      local x, y = (ti - ti % H) / H + x0, ti % H + y0
      for h = 0, 3 do
        local dx, dy = SIDES[h][1], SIDES[h][2]
        for jump = 1, UG_GAP + 1 do
          local nx, ny = x + jump * dx, y + jump * dy
          if not inside(nx, ny) then break end
          local ni = idx(nx, ny)
          if not blocked[ni] then
            if not reach[ni] then
              reach[ni] = true
              tail = tail + 1
              queue[tail] = ni
            end
            break
          end
          if under[ni] then break end
        end
      end
    end
    if not reach[idx(to.x, to.y)] then return nil, no_route end
  end
  -- Searched back from the end (A*, toward the start): nxt[state] is the state the belt goes on to from
  -- there. The distance in tiles to the start, weighed over (EST_WEIGHT: twice, a fifth of the time for
  -- routes as good on a crowded base; more puts in underground belts all over), leads it straight there;
  -- ties go to the state furthest along, so a straight way runs straight on.
  local EST_WEIGHT = 2
  local cost, nxt = {}, {}
  local push, pop, size = make_heap()
  local fx, fy = from.x, from.y
  local function est(ti)
    local d = (ti - ti % H) / H + x0 - fx
    local d2 = ti % H + y0 - fy
    return EST_WEIGHT * ((d < 0 and -d or d) + (d2 < 0 and -d2 or d2))
  end
  local start = idx(to.x, to.y) * 8 + to_dir
  cost[start] = 0
  push(est(math.floor(start / 8)), start, 0)
  local MAX_COST = MAX_BELTS + 8 * TURN
  local reached = nil
  -- The states the belt can start in: not heading back into the field, and an underground entrance only
  -- straight on from it.
  local function starts(m)
    local d = m % 4
    return d ~= (from_dir + 2) % 4 and (m < 4 or d == from_dir)
  end
  -- The exit of the underground entrance in state `st`: the tile before the one the belt goes on to.
  local function exit_of(st, after)
    local side = SIDES[st % 4]
    return (after - after % 8) / 8 - (side[1] * H + side[2])
  end
  -- Whether state `ps`, going on to `st`, would put a second part on a tile the way from `st` uses: a belt that has to
  -- come at an entrance from behind would loop round over itself. (The last LOOK steps: a loop to turn round is short;
  -- a longer one is caught on the finished route.)
  local LOOK = 16
  local function crosses(ps, st)
    local a = (ps - ps % 8) / 8
    local b = ps % 8 >= 4 and exit_of(ps, st) or a
    local cur = st
    for _ = 1, LOOK do
      if not cur then return false end
      local t = (cur - cur % 8) / 8
      if t == a or t == b then return true end
      if cur % 8 >= 4 then
        local x = exit_of(cur, nxt[cur])
        if x == a or x == b then return true end
      end
      cur = nxt[cur]
    end
    return false
  end
  local function relax(ps, nc, st)
    local ti = (ps - ps % 8) / 8
    if clear[ti] then nc = nc + CLEAR_COST end
    if reach[ti] and (not cost[ps] or nc < cost[ps]) and not crosses(ps, st) then
      cost[ps], nxt[ps] = nc, st
      push(nc + est(ti) - nc / 4096, ps, nc)
    end
  end
  while size() > 0 do
    local st, c = pop()
    local i = (st - st % 8) / 8
    -- Past the first way to the start (plus a turn there), nothing cheaper is left. (Only a way it can start
    -- in counts: an underground entrance on the start tile, say, often comes first and can't be used.)
    if reached and c + est(i) > reached + TURN then break end
    if i == from_i and starts(st % 8) then reached = reached or c end
    if c == cost[st] and c < MAX_COST then
      local m = st % 8
      local h2, entrance = m % 4, m >= 4
      local x, y = math.floor(i / H) + x0, i % H + y0
      for h = 0, 3 do
        -- (An underground entrance takes its items straight from behind.)
        if h ~= (h2 + 2) % 4 and (not entrance or h == h2) then
          local px, py = x - SIDES[h][1], y - SIDES[h][2]
          if open(px, py) then relax(idx(px, py) * 8 + h, c + 1 + (h ~= h2 and TURN or 0), st) end
        end
      end
      -- Or this belt follows an underground exit right behind it, its entrance up to UG_GAP tiles further.
      if not entrance and UG_GAP > 0 then
        local dx, dy = SIDES[h2][1], SIDES[h2][2]
        local ex, ey = x - dx, y - dy
        if open(ex, ey) then
          local exit_cost = c + 2 + UG_COST + (clear[idx(ex, ey)] and CLEAR_COST or 0)
          for gap = 1, UG_GAP do
            local gx, gy = ex - gap * dx, ey - gap * dy
            if not inside(gx, gy) or under[idx(gx, gy)] then break end
            local ix, iy = gx - dx, gy - dy
            if open(ix, iy) and not under[idx(ix, iy)] then relax(idx(ix, iy) * 8 + 4 + h2, exit_cost + gap, st) end
          end
        end
      end
    end
  end
  if not inside(from.x, from.y) then return nil, "the field is too far from the smelting area" end
  local best, cur
  for m = 0, 7 do
    local d = m % 4
    local c = starts(m) and cost[from_i * 8 + m]
    if c then
      c = c + (d ~= from_dir and TURN or 0)
      if not best or c < best then best, cur = c, from_i * 8 + m end
    end
  end
  if not best then return nil, no_route end
  local belts = {}
  local function tile_of(st)
    local i = math.floor(st / 8)
    return math.floor(i / H) + x0, i % H + y0
  end
  while true do
    local x, y = tile_of(cur)
    local m = cur % 8
    local h = m % 4
    if m >= 4 then
      -- The exit is the tile before where the belt goes on.
      local nx, ny = tile_of(nxt[cur])
      belts[#belts + 1] = {position = {x = x + 0.5, y = y + 0.5}, direction = h, item = "underground-belt", belt_type = "input"}
      belts[#belts + 1] = {position = {x = nx - SIDES[h][1] + 0.5, y = ny - SIDES[h][2] + 0.5}, direction = h, item = "underground-belt", belt_type = "output"}
    else
      belts[#belts + 1] = {position = {x = x + 0.5, y = y + 0.5}, direction = h}
    end
    if cost[cur] == 0 then break end
    cur = nxt[cur]
    if not cur then return nil, "the belt route broke off" end
  end
  local used = {}
  for _, b in ipairs(belts) do
    local k = b.position.x .. "," .. b.position.y
    if used[k] then return nil, "the only belt route crosses itself at " .. k end
    used[k] = true
  end
  return belts
end
P.belt_route = belt_route -- (for test:route)

function P.init(facade) M = facade end
P.dir_index = dir_index
P.belt_route = belt_route
return P
