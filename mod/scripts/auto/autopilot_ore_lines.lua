-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore field, belted to furnace rows (belt_world/belt_route, field_plan, smelter_layout, ore_lines).
--
-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore
-- fields, a gap between them for poles, putting ore on a belt out of the field (never two ores on one belt),
-- to a smelting area: a row of stone furnaces per ore, inserters putting that ore in from its belt and
-- coal from a coal belt between the two rows (fed by a coal drill of its own), long-handed inserters taking
-- the plates out across the ore belt onto a plate belt, which ends in a chest. Built while the burner pairs
-- keep making plates; they're picked up once the lines run. The smelting area goes on the side with the
-- fewest obstacles, away from nests. Four iron drills, two copper, one coal (the stone drill is upgrade's).

local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local bus = require("scripts.production.bus")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_coal = require("scripts.auto.autopilot_coal")
local ap_electric = require("scripts.auto.autopilot_electric")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local POLE = ap_core.POLE
local EAST = ap_core.EAST
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local WEST = ap_core.WEST
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local ore_under = ap_survey.ore_under
local survey = ap_survey.survey
local key_of = ap_survey.key_of
local xy = ap_actions.xy
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local get_items = ap_acquire.get_items
local unlocked = ap_place.unlocked
local present = ap_place.present
local place_all = ap_place.place_all
local overlaps = ap_claims.overlaps
local box_at = ap_claims.box_at
local rotate = ap_claims.rotate
local SIDES = ap_claims.SIDES
local grow = ap_claims.grow
local plan_changed = ap_claims.plan_changed
local planned_areas = ap_claims.planned_areas
local MAX_BELTS = ap_coal.MAX_BELTS
local MIN_COAL = ap_coal.MIN_COAL
local TURN = ap_coal.TURN
local power_load = ap_electric.power_load
local MAX_LOAD = ap_electric.MAX_LOAD
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local LONG = "long-handed-inserter"
local ORE_LINES = {{ore = "iron-ore", drills = 4, furnaces = 6}, {ore = "copper-ore", drills = 2, furnaces = 3}}
local LINE_COAL_DRILLS = 1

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
-- (those entries carry item and belt_type). `world` (belt_world) saves scanning the map again when it covers
-- the search area. The engineer's own buildings in `removable` (unit numbers as keys) don't block it: they
-- get picked up (CLEAR_COST more per tile), since a straight, short belt is worth more than where they stand.
local function belt_route(e, from, from_dir, to, to_dir, keep_out, reserved, ug, world, removable)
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
  if not (world and world.removable == removable and world.area[1][1] <= x0 and world.area[1][2] <= y0
      and world.area[2][1] >= x1 + 1 and world.area[2][2] >= y1 + 1) then
    world = M.belt_world(surface, area, removable)
  end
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
  local function relax(ps, nc, st)
    local ti = (ps - ps % 8) / 8
    if clear[ti] then nc = nc + CLEAR_COST end
    if reach[ti] and (not cost[ps] or nc < cost[ps]) then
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
  return belts
end
P.belt_route = belt_route -- (for test:route)

-- Whether an electric drill at p facing dir mines only `ore` (enough of it) and can go there (once what's
-- `removable` is picked up).
local function edrill_fits(e, ore, p, dir, removable)
  local counts = jobs.drill_resources(e.surface, prototypes.entity[EDRILL], p)
  return (counts[ore] or 0) >= MIN_COAL and table_size(counts) == 1 and can_place(e.surface, e.force, EDRILL, p, dir, removable)
    and owner_clear(e.surface, e.force, p)
end

-- An ore field near `anchor`: `n` electric drills either side of a straight belt, facing it, 4 tiles apart
-- (a tile's gap between drills, with a pole in it). The belt flows toward `toward`. Returns {drills, poles,
-- belts, out (the tile after the belt's end), out_dir} and its score (lower is better), or nil. With `part`
-- of `parts` (an even number) only that share of the lines is looked at: east-west lines first, then
-- north-south, each in bands west to east. The engineer's buildings in `removable` (its burner pairs on
-- the field, say) don't count as in the way: they're picked up first. Nothing goes in `keep` (areas kept
-- clear: goals' columns and farms, reserved before they're built).
local function field_plan(e, ore, n, anchor, toward, part, parts, removable, keep)
  local proto = prototypes.entity[EDRILL]
  local v = proto.vector_to_place_result or {0, -2.3}
  local best, best_score
  local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
  local function kept(p, half)
    local b = box_at(p, half)
    for _, k in ipairs(keep or {}) do if overlaps(b, k) then return true end end
    return false
  end
  -- (Many lines share drill spots: each is checked once.)
  local fit_cache = {}
  local function fits_here(c, dir)
    local k = c.x .. "," .. c.y .. "," .. dir
    if fit_cache[k] == nil then fit_cache[k] = not kept(c, 1.5) and edrill_fits(e, ore, c, dir, removable) end
    return fit_cache[k]
  end
  local function free(name, p, dir)
    local k = name .. p.x .. "," .. p.y .. "," .. dir
    if fit_cache[k] == nil then fit_cache[k] = not kept(p, 0.5) and can_place(e.surface, e.force, name, p, dir, removable) end
    return fit_cache[k]
  end
  -- (Only belt lines starting on the ore are tried.)
  local on_ore = {}
  for _, r in ipairs(e.surface.find_entities_filtered{area = {{ax - 16, ay - 16}, {ax + 17, ay + 17}}, type = "resource", name = ore}) do
    on_ore[math.floor(r.position.x) .. "," .. math.floor(r.position.y)] = true
  end
  local alongs, dx_lo, dx_hi = {{1, 0}, {0, 1}}, -16, 16
  if part then
    local bands = parts / 2
    local band = (part - 1) % bands
    alongs = {alongs[math.ceil(part / bands)]}
    dx_lo, dx_hi = -16 + math.floor(33 * band / bands), -16 + math.floor(33 * (band + 1) / bands) - 1
  end
  for _, along in ipairs(alongs) do
    local across = {along[2], along[1]}
    for dx = dx_lo, dx_hi do
      for dy = -16, 16 do
        local bx, by = ax + dx, ay + dy -- the belt tile in front of the first drill(s)
        local drills, k = {}, 0
        if not on_ore[bx .. "," .. by] then k = n + 1 end
        while #drills < n and k <= n do
          local placed = false
          for _, sgn in ipairs({-1, 1}) do
            if #drills < n then
              local c = {x = bx + 4 * k * along[1] + 2 * sgn * across[1] + 0.5, y = by + 4 * k * along[2] + 2 * sgn * across[2] + 0.5}
              local dir = dir_index({-sgn * across[1], -sgn * across[2]})
              local vx, vy = rotate(v, dir)
              if math.floor(c.x + vx) == bx + 4 * k * along[1] and math.floor(c.y + vy) == by + 4 * k * along[2] and fits_here(c, dir) then
                drills[#drills + 1] = {position = c, direction = dir, side = sgn, k = k}
                placed = true
              end
            end
          end
          if not placed then break end
          k = k + 1
        end
        if #drills >= n then
          local last = drills[#drills].k
          -- The belt runs past the drills' fronts, one tile either end, toward `toward`.
          local fwd = ((toward.x - bx) * along[1] + (toward.y - by) * along[2]) >= 0 and 1 or -1
          local first_t, last_t = -1, 4 * last + 1
          if fwd < 0 then first_t, last_t = last_t, first_t end
          local belts, ok = {}, true
          local dir = dir_index({fwd * along[1], fwd * along[2]})
          for t = first_t, last_t, fwd do
            local p = {x = bx + t * along[1] + 0.5, y = by + t * along[2] + 0.5}
            if not free(BELT, p, dir) then ok = false; break end
            belts[#belts + 1] = {position = p, direction = dir}
          end
          local poles = {}
          for _, d in ipairs(ok and drills or {}) do
            local p = {x = d.position.x + 2 * along[1], y = d.position.y + 2 * along[2]}
            if not free(POLE, p, NORTH) then ok = false end
            poles[#poles + 1] = p
          end
          -- The belt carries on from the tile past its end, so that has to be free too.
          local endp = ok and belts[#belts].position
          local out = endp and {x = math.floor(endp.x) + fwd * along[1], y = math.floor(endp.y) + fwd * along[2]}
          if out and not free(BELT, {x = out.x + 0.5, y = out.y + 0.5}, dir) then ok = false end
          if ok then
            local score = math.abs(dx) + math.abs(dy) + 2 * last
            if not best_score or score < best_score then
              -- (`line`: where it is, so it can grow longer upstream later, grow_smelting.)
              best, best_score = {drills = drills, poles = poles, belts = belts, out_dir = dir, out = out,
                line = {bx = bx, by = by, along = along, across = across, fwd = fwd, kmin = 0, kmax = last}}, score
            end
          end
        end
      end
    end
  end
  return best, best_score
end

-- Whether a box is clear to build on: no water, ore or buildings (trees and rocks can be cleared, and so
-- can what's `removable`). The second result is how many removable things are in it.
local function area_clear(surface, box, removable)
  local area = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}
  if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return false end
  if surface.count_entities_filtered{area = area, type = "resource"} > 0 then return false end
  -- (Boxes for production buildings and their room: none in an agricultural tower's planting area.)
  if #M.site.towers_over(surface, box) > 0 then return false end
  local n = 0
  for _, other in ipairs(surface.find_entities_filtered{area = area, type = PASSABLE, invert = true}) do
    if not (removable and other.unit_number and removable[other.unit_number]) then return false end
    n = n + 1
  end
  return true, n
end

-- The smelting area (the owner's design): a trunk of ore and coal belts, smelting columns hanging off it
-- across the main bus, and the bus starting beside the trunk. In the bus's frame (frame.lua's `m`, origin
-- (x0, y0); x along the bus, y toward the columns):
-- - The trunk: rows -5 (column A's ore), -2 (column B's ore) and 1 (coal), from column 0 east, two rows
--   apart so a branch's underground belts fit between them. Routes end at column -1, going on east.
-- - Each column takes three branches off the trunk (a splitter each, under the trunk rows below and the
--   bus by underground belt): its ore down the middle (both lanes) and a coal belt down each outer edge.
--   Furnaces on both sides of the middle, an inserter from it into each, one onto the plate belt beside
--   each coal belt, and a long-handed one over that plate belt for coal; a gap row with poles after every
--   two furnaces a side. The plate belts flow back up, merge at the head (one side per lane) and rise
--   onto the bus. It grows by getting longer (GROW rows kept past it).
-- - The bus: column A's plates (iron, or copper if `flip`) on row 5, coal on 6 (a U-turn up from under
--   the bus between the columns), column B's plates on 7, each row starting where its source joins so
--   nothing crosses; past X, bus.lua's slots. A tap (an inserter into a chest) on each plate row.
-- Returns the places, the entry tile of each trunk belt, its box (with the growth room), the plate
-- chests (the taps), the bus's frame, the box routes stay out of, the direction routes end going, and the
-- longer column's last row.
P.GROW_ROWS = 24 -- rows kept past the longer column, for more furnaces
local function smelter_layout(x0, y0, n_iron, n_copper, flip, m)
  local GROW = M.GROW_ROWS
  local UG, SPLIT = "underground-belt", "splitter"
  -- Trunk rows (column A's ore, column B's ore, coal), the columns' middles, the coal hook's column, X.
  local LA, LB, LC = -5, -2, 1
  local A, B, HOOK = 8, 25, 16
  local X = B + 8
  local g = {x0 = x0, y0 = y0, m = m}
  local places = {}
  local function put(item, tx, ty, d, belt_type)
    places[#places + 1] = {item, {position = bus.tile(g, tx, ty), direction = d and bus.dir(g, d), belt_type = belt_type}}
  end
  local function ins(item, tx, ty, vx) places[#places + 1] = {item, {position = bus.tile(g, tx, ty), direction = bus.toward(g, vx, 0)}} end
  local function belts(tx, ty0, ty1, d)
    for ty = ty0, ty1, ty1 >= ty0 and 1 or -1 do put(BELT, tx, ty, d) end
  end
  -- The trunk, its belts past every splitter (dead ends: a full one sends everything down its branches).
  local splits = {}
  local function branch(L, bx)
    splits[L .. ":" .. (bx - 1)] = true
    places[#places + 1] = {SPLIT, {position = bus.at(g, bx - 0.5, L + 1), direction = bus.dir(g, EAST)}}
    put(BELT, bx, L + 1, SOUTH)
    local y = L + 2
    for _, L2 in ipairs({LA, LB, LC}) do
      if L2 > L then
        put(UG, bx, L2 - 1, SOUTH, "input")
        put(UG, bx, L2 + 1, SOUTH, "output")
        y = L2 + 2
      end
    end
    belts(bx, y, 3, SOUTH)
    put(UG, bx, 4, SOUTH, "input")
    put(UG, bx, 9, SOUTH, "output")
  end
  -- A column: `n` furnaces a side around its middle ore belt, coal belts on the outer edges, plates back up
  -- between them, merged at the head (row 8) and up onto bus row `row`. Returns its last row.
  local function column(mx, n, L, row)
    branch(L, mx)
    branch(LC, mx - 6)
    branch(LC, mx + 6)
    belts(mx - 5, 8, 8, EAST)
    for tx = mx - 4, mx - 1 do put(BELT, tx, 8, EAST) end
    belts(mx + 5, 8, 8, WEST)
    for tx = mx + 1, mx + 4 do put(BELT, tx, 8, WEST) end
    belts(mx, 8, row + 1, NORTH)
    put(BELT, mx, row, EAST)
    local last = 10
    for k = 0, n - 1 do
      local r = 10 + 2 * k + math.floor((k + 1) / 2)
      for _, sd in ipairs({-1, 1}) do
        places[#places + 1] = {FURNACE, {position = bus.at(g, sd > 0 and mx + 3 or mx - 2, r + 1)}}
        ins(INSERTER, mx + sd, r, sd)
        ins(INSERTER, mx + 4 * sd, r, sd)
        ins(LONG, mx + 4 * sd, r + 1, -sd)
      end
      if k % 2 == 0 then
        local gap = 12 + 5 * (k / 2)
        put(POLE, mx - 3, gap)
        put(POLE, mx + 3, gap)
        last = math.max(last, gap)
      end
      last = math.max(last, r + 1)
    end
    belts(mx, 10, last, SOUTH)
    belts(mx - 5, last, 9, NORTH)
    belts(mx + 5, last, 9, NORTH)
    belts(mx - 6, 10, last, SOUTH)
    belts(mx + 6, 10, last, SOUTH)
    return last
  end
  local a_ore, b_ore, n_a, n_b = "iron-ore", "copper-ore", n_iron, n_copper
  if flip then a_ore, b_ore, n_a, n_b = b_ore, a_ore, n_b, n_a end
  local last = math.max(column(A, math.ceil(n_a / 2), LA, 5), column(B, math.ceil(n_b / 2), LB, 7))
  -- Coal onto the bus's middle row: under the bus, a U-turn, and up onto row 6 (rows 5 and 7 start
  -- elsewhere, so nothing crosses).
  branch(LC, HOOK)
  put(BELT, HOOK, 10, EAST)
  belts(HOOK + 1, 10, 7, NORTH)
  put(BELT, HOOK + 1, 6, EAST)
  for tx = 0, B + 6 do
    for _, L in ipairs({LA, LB, LC}) do
      if not splits[L .. ":" .. tx] then put(BELT, tx, L, EAST) end
    end
  end
  for tx = A + 1, X do put(BELT, tx, 5, EAST) end
  for tx = HOOK + 2, X do put(BELT, tx, 6, EAST) end
  for tx = B + 1, X do put(BELT, tx, 7, EAST) end
  -- A pole between the columns (their poles are 11 apart), and the taps: the top plates' above row 5,
  -- the bottom plates' below row 7, where the bus expects them.
  put(POLE, A + 10, 12)
  local chests = {bus.tile(g, X - 1, 3), bus.tile(g, X - 1, 9)}
  places[#places + 1] = {INSERTER, {position = bus.tile(g, X - 1, 4), direction = bus.toward(g, 0, -1)}}
  places[#places + 1] = {CHEST, {position = chests[1]}}
  places[#places + 1] = {INSERTER, {position = bus.tile(g, X - 1, 8), direction = bus.toward(g, 0, 1)}}
  places[#places + 1] = {CHEST, {position = chests[2]}}
  put(POLE, X + 1, 3)
  put(POLE, X + 1, 9)
  local function entry(L)
    local c = bus.tile(g, -1, L)
    return {x = math.floor(c.x), y = math.floor(c.y)}
  end
  -- (The bus's own area starts past X: its slots and labs.)
  local box = bus.box(g, -1, LA - 1, X, last + 1 + GROW)
  local inner = bus.box(g, 0, LA - 1, X, last + 1 + GROW)
  -- (`hook`: the column between the two smelting columns.)
  local frame = {x0 = x0, y0 = y0, X = X, width = X - 1, turned = true, columns = true, m = m, hook = HOOK}
  return places, {[a_ore] = entry(LA), [b_ore] = entry(LB), coal = entry(LC)}, box, chests, frame, inner, bus.dir(g, EAST), last
end

local function tile_box(p, half)
  return {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
end

-- Planning the ore lines takes the game too long for one tick (seconds on a big base), so it's done a step
-- at a time, one step per autopilot tick whatever the engineer is doing (M.lines_step), in a table kept in
-- storage (s.lines_work): the fields one ore at a time, the smelting area's site one column of places at a
-- time, the belts one site and order at a time, then pole lines from the network. lines_plan starts it;
-- it ends with work.done, and work.plan ({places, parts, ...}) or work.why. (In a block: this file is at
-- Lua's limit of local names.)
local lines_plan
do
  local SITES_TRIED = 8

  -- The fields, each belt flowing toward the middle of them all: a share of one ore's (work.part of
  -- FIELD_PARTS), the best kept.
  local FIELD_PARTS = 12
  local function field_step(e, work)
    local l = work.lines[work.i]
    work.part = (work.part or 0) + 1
    local field, score = field_plan(e, l.ore, l.drills, l.anchor, work.center, work.part, FIELD_PARTS, work.removable, work.keep)
    if field and (not l.score or score < l.score) then l.field, l.score = field, score end
    if work.part < FIELD_PARTS then return end
    work.part = nil
    if not l.field then
      work.done, work.why = true, "there's no room for " .. l.drills .. " electric drills in a row on the " .. l.ore .. " near " .. serpent.line(util.pos(l.anchor))
      return
    end
    local reserved, taken = work.reserved, work.taken
    for _, d in ipairs(l.field.drills) do
      taken[#taken + 1] = tile_box(d.position, 1.5)
      for x = -1, 1 do for y = -1, 1 do reserved[math.floor(d.position.x + x) .. "," .. math.floor(d.position.y + y)] = true end end
    end
    for _, p in ipairs(l.field.poles) do reserved[math.floor(p.x) .. "," .. math.floor(p.y)] = true; taken[#taken + 1] = tile_box(p, 0.5) end
    for _, b in ipairs(l.field.belts) do reserved[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
    work.i = work.i + 1
    if work.i > #work.lines then work.stage, work.i = "sites", -12 end
  end

  -- How bad the ground under the bus (its sub-factory slots and labs, bus.area) is for building on, in
  -- frame g: water, ore and buildings block it, cliffs block it until cliff explosives (much later), dense
  -- trees take time to chop, land not revealed yet is a risk, and an enemy nest near it the worst.
  -- (`charted`: whether this map charts at all; a headless server never does, so there only land not
  -- generated yet counts, as pollution.lua's revealer does.)
  local function bus_ground(surface, force, g, nest, removable, charted)
    local box = bus.area(g)
    local a = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}
    local score = 0.05 * (surface.count_tiles_filtered{area = a, collision_mask = "water_tile"}
      + surface.count_entities_filtered{area = a, type = "resource"})
      + 3 * surface.count_entities_filtered{area = a, type = "cliff"}
      + 0.02 * surface.count_entities_filtered{area = a, type = "tree"}
    for _, other in ipairs(surface.find_entities_filtered{area = a, type = PASSABLE, invert = true}) do
      if other.type ~= "cliff" and not (other.unit_number and removable and removable[other.unit_number]) then score = score + 1 end
    end
    for cx = math.floor(a[1][1] / 32), math.floor(a[2][1] / 32) do
      for cy = math.floor(a[1][2] / 32), math.floor(a[2][2] / 32) do
        local seen = charted and force.is_chunk_charted(surface, {cx, cy}) or (not charted and surface.is_chunk_generated({cx, cy}))
        if not seen then score = score + 8 end
      end
    end
    -- (Heavy, and the nearer the worse: within 300 tiles it outweighs crossing an ore field.)
    if nest then
      local mid = {x = (a[1][1] + a[2][1]) / 2, y = (a[1][2] + a[2][2]) / 2}
      score = score + 2 * math.max(0, 300 - util.distance(mid, nest))
    end
    return score
  end

  -- The smelting area: clear ground near the middle of the fields, away from nests, its trunk's start
  -- toward the fields, facing whichever way has the best ground for the bus (bus_ground): a frame of the
  -- eight (bus.FRAMES) for one column of places (gx = work.i, frame work.f) a step, the best SITES_TRIED
  -- kept.
  local function sites_step(e, work)
    local surface = e.surface
    local lines, center, keep, taken, nest = work.lines, work.center, work.keep, work.taken, work.nest
    local n_iron, n_copper = ORE_LINES[1].furnaces, ORE_LINES[2].furnaces
    local sites, gx = work.sites, work.i
    work.f = work.f or 1
    local m = bus.FRAMES[work.f]
    for gy = -12, 12 do
      local x0, y0 = math.floor(center.x) + 4 * gx, math.floor(center.y) + 4 * gy
      local _, _, box = smelter_layout(x0, y0, n_iron, n_copper, false, m)
      local margin = grow(box, 2)
      local ok = true
      for _, k in ipairs(keep) do if overlaps(margin, k) then ok = false; break end end
      for _, k in ipairs(ok and taken or {}) do if overlaps(margin, k) then ok = false; break end end
      local clear, moved = false, 0
      if ok then clear, moved = area_clear(surface, margin, work.removable) end
      if clear then
        local mid = {x = (box.left_top.x + box.right_bottom.x) / 2, y = (box.left_top.y + box.right_bottom.y) / 2}
        local base = util.distance(mid, center) - (nest and 0.5 * math.min(util.distance(mid, nest), 200) or 0)
          + 0.2 * surface.count_entities_filtered{area = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}, type = {"tree", "simple-entity"}}
          + 2 * moved
        -- (Fields past the trunk's start cost a longer way round to its entries.)
        local _, _, _, _, g = smelter_layout(x0, y0, n_iron, n_copper, false, m)
        for _, l in ipairs(lines) do
          if bus.where(g, l.field.out) > 0 then base = base + 20 end
        end
        local charted = e.force.is_chunk_charted(surface, {math.floor(center.x / 32), math.floor(center.y / 32)})
        base = base + bus_ground(surface, e.force, g, nest, work.removable, charted)
        -- The main bus continues past the trunk's end: better where its first sub-factories have room.
        if g then
          local first = bus.box(g, g.X + 1, 2, bus.feeder_x(g, 2) + 9, 21)
          local blocked = not area_clear(surface, first)
          for _, k in ipairs(blocked and {} or keep) do if overlaps(first, k) then blocked = true; break end end
          if blocked then base = base + 30 end
        end
        -- The trunk's belts all come in at its start, side by side; seen from there, the fields should lie
        -- in that order too, or one belt has to cross another. (In the frame's terms.)
        for _, flip in ipairs({false, true}) do
          local places, entries, _, chests, frame, inner, entry_dir, last = smelter_layout(x0, y0, n_iron, n_copper, flip, m)
          local order = {}
          for _, l in ipairs(lines) do
            local tx, ty = bus.where(frame, {x = entries[l.ore].x + 0.5, y = entries[l.ore].y + 0.5})
            local fx, fy = bus.where(frame, l.field.out)
            order[#order + 1] = {x = ty, angle = math.atan2(fy - ty, tx - fx)}
          end
          table.sort(order, function(a, b) return a.x < b.x end)
          local score = base
          for i = 1, #order do
            for j = i + 1, #order do
              if order[i].angle > order[j].angle then score = score + 40 end
            end
          end
          sites[#sites + 1] = {places = places, entries = entries, box = box, chests = chests, x0 = x0, y0 = y0, score = score,
            frame = frame, inner = inner, entry_dir = entry_dir,
            -- (How it was laid out, so it can be laid out again longer: its columns stay above `room`.)
            layout = {x0 = x0, y0 = y0, n_iron = n_iron, n_copper = n_copper, flip = flip, m = m, room = last + M.GROW_ROWS}}
          work.site_count = work.site_count + 1
        end
      end
    end
    -- The best, at most two (a site's two orders) facing each way: neighboring sites facing the same way
    -- tend to fail for the same reason.
    table.sort(sites, function(a, b) return a.score < b.score end)
    local kept, per = {}, {}
    for _, st in ipairs(sites) do
      local k = serpent.line(st.frame.m)
      if #kept < SITES_TRIED and (per[k] or 0) < 2 then
        kept[#kept + 1] = st
        per[k] = (per[k] or 0) + 1
      end
    end
    for i = 1, math.max(#sites, #kept) do sites[i] = kept[i] end
    work.f = work.f + 1
    if work.f > #bus.FRAMES then work.f, work.i = 1, gx + 1 end
    if work.i > 12 then
      if #sites == 0 then
        work.done, work.why = true, "there's no clear ground for a smelting area near the ore fields"
        return
      end
      work.stage, work.i = "routes", 1
    end
  end

  -- On to the next site and order after one didn't work out (work.why says why the first didn't).
  local function next_try(work, why)
    work.why = work.why or why
    work.try, work.stage, work.i = nil, "routes", work.i + 1
    if work.i > 2 * #work.sites then work.done = true end
  end

  -- Belts from each field to its row's start, the smelting area and other belts kept clear. The best few
  -- sites are tried, each routing the belts in two orders (one belt can wall off another's way in): work.i
  -- is the site ((i + 1) // 2) and order (odd in the fields' order, even the other way round), work.try
  -- the belts so far. One belt.
  local function routes_step(e, work)
    local site = work.sites[math.floor((work.i + 1) / 2)]
    local inner = site.inner
    local try = work.try
    if not try then
      local used = {}
      for k in pairs(work.reserved) do used[k] = true end
      for _, t in pairs(site.entries) do used[t.x .. "," .. t.y] = true end
      try = {k = 1, used = used, routes = {}}
      work.try = try
    end
    local n = #work.lines
    local l = work.lines[work.i % 2 == 1 and try.k or n + 1 - try.k]
    -- (Not across the bus this site leads to either: its slots' splitters go on its rows later.)
    local route_keep = {inner, bus.area(site.frame)}
    for _, k in ipairs(work.keep) do route_keep[#route_keep + 1] = k end
    local to = site.entries[l.ore]
    try.used[to.x .. "," .. to.y] = nil
    local route, why = belt_route(e, l.field.out, l.field.out_dir, to, site.entry_dir, route_keep, try.used, work.ug, nil, work.removable)
    if not route then
      next_try(work, "no belt from the " .. l.ore .. " field to the smelting area (" .. tostring(why) .. ")")
      return
    end
    for _, b in ipairs(route) do try.used[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
    try.routes[l.ore] = route
    try.k = try.k + 1
    if try.k > n then work.best, work.routes, work.inner, work.stage, work.try = site, try.routes, inner, "poles", nil end
  end

  -- Pole lines: to the smelting area and each field, from the nearest pole on the network or planned here
  -- (with no way, the next site or order is tried). Then the plan.
  local function poles_step(e, work)
    local lines, best, routes, keep = work.lines, work.best, work.routes, work.keep
    local wire = cells.wire_reach() - 0.5
    local network = cells.network_poles(e, work.center)
    if #network == 0 then work.done, work.why = true, "there's no power network to connect to"; return end
    local poles = {}
    for _, pole in ipairs(network) do poles[#poles + 1] = pole.position end
    local avoid = {work.inner}
    for _, k in ipairs(keep) do avoid[#avoid + 1] = k end
    for _, k in ipairs(work.taken) do avoid[#avoid + 1] = k end
    for _, k in ipairs(bus.corridor(best.frame)) do avoid[#avoid + 1] = k end
    for _, l in ipairs(lines) do
      for _, b in ipairs(l.field.belts) do avoid[#avoid + 1] = tile_box(b.position, 0.5) end
      for _, b in ipairs(routes[l.ore]) do avoid[#avoid + 1] = tile_box(b.position, 0.5) end
    end
    local places = {}
    local function connect(to)
      local from, d
      for _, p in ipairs(poles) do
        local pd = util.distance(p, to)
        if not d or pd < d then from, d = p, pd end
      end
      local line = cells.pole_line(e, from, to, wire, avoid)
      if not line then return false end
      for _, p in ipairs(line) do
        places[#places + 1] = {POLE, {position = p}}
        poles[#poles + 1] = p
        avoid[#avoid + 1] = tile_box(p, 0.5)
      end
      return true
    end
    -- (To whichever of the area's poles is nearest the network, tried nearest first: a line only runs
    -- straight or round one corner, so one to a pole on the far side of the area finds no way.)
    local targets = {}
    for _, pl in ipairs(best.places) do
      if pl[1] == POLE then
        local d
        for _, p in ipairs(poles) do d = math.min(d or math.huge, util.distance(p, pl[2].position)) end
        targets[#targets + 1] = {p = pl[2].position, d = d}
      end
    end
    table.sort(targets, function(a, b) return a.d < b.d end)
    local joined = false
    for i = 1, math.min(#targets, 6) do
      if connect(targets[i].p) then joined = true; break end
    end
    if not joined then next_try(work, "no pole line from the power network to the smelting area"); return end
    for _, pl in ipairs(best.places) do
      if pl[1] == POLE then poles[#poles + 1] = pl[2].position end
    end
    for _, l in ipairs(lines) do
      if not connect(l.field.poles[1]) then next_try(work, "no pole line from the power network to the " .. l.ore .. " field"); return end
      for _, p in ipairs(l.field.poles) do poles[#poles + 1] = p end
    end
    -- In order: poles to the smelting area, the area, then each field and its belt.
    local parts = {}
    for _, pl in ipairs(best.places) do
      places[#places + 1] = pl
      if pl[1] == FURNACE or pl[1] == CHEST then parts[key_of(pl[2].position)] = prototypes.item[pl[1]].place_result.name end
    end
    for _, l in ipairs(lines) do
      for _, p in ipairs(l.field.poles) do places[#places + 1] = {POLE, {position = p}} end
      for _, d in ipairs(l.field.drills) do
        places[#places + 1] = {EDRILL, {position = d.position, direction = d.direction}}
        parts[key_of(d.position)] = EDRILL
      end
      for _, b in ipairs(l.field.belts) do places[#places + 1] = {BELT, b} end
      for _, b in ipairs(routes[l.ore]) do places[#places + 1] = {b.item or BELT, b} end
    end
    -- What was built while it was planned (a step at a time) may be in the way now: then it's planned again
    -- (work.stale). The engineer's removable buildings don't count: they're moved when building (clear_way).
    for _, pl in ipairs(places) do
      if not can_place(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction, work.removable) then
        work.done, work.stale = true, true
        work.why = "something got built where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(pl[2].position)) .. ") while they were planned"
        return
      end
    end
    local fields = {}
    for _, l in ipairs(lines) do fields[l.ore] = l.field.line end
    work.done, work.plan = true, {places = places, parts = parts, chests = best.chests, site = {x = best.x0, y = best.y0}, box = best.box,
      frame = best.frame, layout = best.layout, fields = fields}
  end

  local STEPS = {fields = field_step, sites = sites_step, routes = routes_step, poles = poles_step}

  -- Starts planning the ore lines: where each field is and what to keep clear. Returns the work.
  lines_plan = function(rec, w)
    local s, e = state(rec), rec.entity
    local surface = e.surface
    local work = {stage = "fields", i = 1, steps = 0}
    local bases = util.enemy_bases(surface, s.home, 256 + util.NEST_CLEARANCE)
    local lines = {}
    for _, l in ipairs(ORE_LINES) do lines[#lines + 1] = {ore = l.ore, drills = l.drills} end
    lines[#lines + 1] = {ore = "coal", drills = LINE_COAL_DRILLS}
    local center = {x = 0, y = 0}
    for _, l in ipairs(lines) do
      local first = l.ore ~= "coal" and w.first["pair:" .. l.ore]
      local anchor = first and first.position
      if not anchor then
        local ore = jobs.nearest(surface, {l.ore}, s.home, nil, 256, bases)
        if not ore then
          work.done, work.why = true, "there's no " .. l.ore .. " within 256 tiles that's safe from enemy nests"
          return work
        end
        anchor = ore.position
      end
      l.anchor = {x = anchor.x, y = anchor.y}
      center.x, center.y = center.x + anchor.x / #lines, center.y + anchor.y / #lines
    end
    local keep = {}
    if s.plant and s.plant.room then keep[#keep + 1] = power.growth_area(s.plant) end
    -- (Goals' areas taken while this is planned are checked for when it's done, M.lines_clash.)
    for _, box in ipairs(goals.areas_on(rec.entity.surface.name)) do keep[#keep + 1] = box end
    -- (Other engineers' plans too: their plant room, science unit, ore plan and bus.)
    for _, box in ipairs(cells.sibling_areas(rec, false, planned_areas)) do keep[#keep + 1] = box end
    for _, pl in ipairs(s.science_spot and s.science_spot.places or {}) do keep[#keep + 1] = tile_box(pl[2].position, 2.5) end
    local nest = rec.pollution and rec.pollution.nearest
    work.lines, work.center, work.keep, work.nest = lines, center, keep, nest and {x = nest.x, y = nest.y}
    work.reserved, work.taken, work.sites, work.site_count = {}, {}, {}, 0
    work.ug = unlocked(e.force, {"underground-belt"})
    -- What can be moved out of their way: the iron and copper drill/furnace pairs (burner and electric; the
    -- ore lines replace them, and they aren't rebuilt once lines are planned), the coal loops once the coal
    -- belt runs, and the engineer's poles (a bypass pole goes in first, clear_way). Not the stone drill,
    -- belts or anything else the base runs on.
    local removable = {}
    for _, pole in ipairs(w.poles) do removable[pole.unit_number] = true end
    for _, list in ipairs({w.burner_pairs, w.electric_pairs}) do
      for _, pair in ipairs(list) do
        if pair.furnace and (pair.ore == "iron-ore" or pair.ore == "copper-ore") then
          removable[pair.drill.unit_number] = true
          if pair.furnace.valid and pair.furnace.unit_number then removable[pair.furnace.unit_number] = true end
        end
      end
    end
    for _, drill in ipairs(w.count.coal_belt and w.loop_drills or {}) do removable[drill.unit_number] = true end
    work.removable = removable
    return work
  end

  -- One step of the ore lines' planning (s.lines_work), if it's under way.
  function M.lines_step(rec)
    local work = state(rec).lines_work
    if not work or work.done then return end
    local stage = work.stage
    local prof = helpers.create_profiler()
    local ok, err = pcall(STEPS[stage], rec.entity, work)
    prof.stop()
    work.steps = work.steps + 1
    if not ok then work.done, work.why = true, "planning failed: " .. tostring(err) end
    log({"", "AI engineer: ore lines, ", stage, " step: ", prof})
  end

  -- Whether a finished plan still fits, right before it's published (s.ore_plan): until then nothing else
  -- keeps out of it (planned_areas), so a goal's column may have taken its place meanwhile, or something
  -- got built on it. (Every stage keeps out of the goals' areas known when it started, so any overlap is
  -- one taken since.) Why not, or nil.
  function M.lines_clash(rec, work)
    local e, plan = rec.entity, work.plan
    local prof = helpers.create_profiler()
    local why
    local areas = goals.areas_on(rec.entity.surface.name)
    -- (And what other engineers published meanwhile: a sibling's ore plan or science unit planned over the same ground.)
    for _, box in ipairs(cells.sibling_areas(rec, false, planned_areas)) do areas[#areas + 1] = box end
    for _, a in ipairs(plan.box and areas or {}) do
      if overlaps(a, plan.box) then why = "a goal's machines went where the smelting area goes while it was planned"; break end
    end
    -- (The whole published footprint: the plan's future main bus too, against every claim.)
    local g = not why and bus.geometry(plan, true)
    if g then
      local corridor = bus.area(g)
      for _, a in ipairs(areas) do
        if overlaps(a, corridor) then why = "a goal's or another engineer's claim went where the main bus goes while it was planned"; break end
      end
    end
    for _, pl in ipairs(why and {} or plan.places) do
      local name = prototypes.item[pl[1]].place_result.name
      local p = pl[2].position
      local box = M.place_box(pl)
      for _, a in ipairs(areas) do
        if overlaps(a, box) then why = "a goal's machines went where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(p)) .. ") while they were planned"; break end
      end
      if not why and not can_place(e.surface, e.force, name, p, pl[2].direction, work.removable) then
        why = "something got built where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(p)) .. ") while they were planned"
      end
      if why then break end
    end
    prof.stop()
    log({"", "AI engineer: ore lines, publication check (", #plan.places, " parts): ", prof})
    return why
  end
end
P.lines_plan = lines_plan -- (for planning on a saved game in tests)
P.smelter_layout = smelter_layout -- (for test:smelter)
P.survey = survey

-- Growing the smelting area with demand (the owner's stage 4: "expansion needs to be as easy as
-- possible"). Every EVERY ticks each column's furnaces are looked at (M.smelting_sample); over SAMPLES of
-- those, a column busy nearly all the time with nothing backing up (its plates taken as fast as they're
-- made) gets two more furnaces: the layout laid out again two longer, into its growth rows, and what's
-- new built. A column short of ore gets another drill. Each field keeps the drills its column needs (and
-- coal enough for every furnace), its line made longer upstream two drills at a time (a pole each and
-- four more belts); drills on ore that ran out come out. Plans from before don't grow (no `layout`).
-- (In a block: this file is at Lua's limit of local names.)
do
  local EVERY, SAMPLES = 600, 30 -- every 10 seconds, decided over 5 minutes
  local BUSY, STARVED, BACKED_UP = 0.85, 0.3, 0.1
  local FIELD_RETRY = 5 * 60 * 60
  local S = defines.entity_status
  local ORES = {"iron-ore", "copper-ore"}

  -- The column (by its ore) a smelting area furnace at p is in.
  local function column_of(plan, p)
    local a, b = "iron-ore", "copper-ore"
    if plan.layout.flip then a, b = b, a end
    return bus.where(plan.frame, p) < (plan.frame.hook or 16) and a or b
  end

  -- Per second: ore a drill mines, plates a furnace makes, coal a furnace burns.
  local function drill_rate(ore)
    return prototypes.entity[EDRILL].mining_speed / prototypes.entity[ore].mineable_properties.mining_time
  end
  local function plate_rate(ore)
    local plate = ore == "iron-ore" and "iron-plate" or "copper-plate"
    return prototypes.entity[FURNACE].get_crafting_speed() / prototypes.recipe[plate].energy
  end
  local function coal_rate()
    return prototypes.entity[FURNACE].get_max_energy_usage() * 60 / prototypes.item.coal.fuel_value
  end

  -- The drills a field needs for its column (coal: for every furnace, with half again to spare). (A
  -- column has its furnaces in pairs: 3 is 4.)
  local function needed(plan, ore)
    local L = plan.layout
    local function built(n) return 2 * math.ceil(n / 2) end
    if ore == "coal" then
      return math.max(LINE_COAL_DRILLS, math.ceil(1.5 * (built(L.n_iron) + built(L.n_copper)) * coal_rate() / drill_rate("coal")))
    end
    return math.ceil(built(ore == "iron-ore" and L.n_iron or L.n_copper) * plate_rate(ore) / drill_rate(ore))
  end

  -- The ore lines' drills still mining, by ore, and those whose ore ran out.
  local function line_drills(rec, plan)
    local have, dry = {}, {}
    for _, d in pairs(rec.built or {}) do
      if d.valid and d.name == EDRILL and plan.parts[key_of(d.position)] == EDRILL then
        if d.status == S.no_minable_resources then
          dry[#dry + 1] = d
        else
          local ore = ore_under(d)
          if ore then have[ore] = (have[ore] or 0) + 1 end
        end
      end
    end
    return have, dry
  end

  -- The belt a field's drills feed, followed downstream through underground belts to the first splitter
  -- (the trunk): each plain belt's {position, direction 0-3}, for drills beside it where it still runs over
  -- the ore (a field at the ore's edge, its route leaving across the rest of it).
  local function line_belts(rec, plan, ore)
    local b
    for _, d in pairs(rec.built or {}) do
      if d.valid and d.name == EDRILL and plan.parts[key_of(d.position)] == EDRILL and ore_under(d) == ore then
        b = d.surface.find_entities_filtered{position = d.drop_position, radius = 0.3, type = "transport-belt"}[1]
        if b then break end
      end
    end
    local out, seen = {}, {}
    while b and b.type ~= "splitter" and not seen[b.unit_number] and table_size(seen) < 200 do
      seen[b.unit_number] = true
      if b.type == "transport-belt" then out[#out + 1] = {position = b.position, direction = b.direction / 4} end
      if b.type == "underground-belt" and b.belt_to_ground_type == "input" then b = b.underground_belt_neighbour
      else b = b.belt_neighbours.outputs[1] end
    end
    return out
  end

  -- A field's line one step longer upstream (where its belt starts): a drill either side that fits, each
  -- with its pole, and the four belts past them. The places and the step, or nil.
  local function field_more(e, line, ore)
    local k = line.fwd > 0 and line.kmin - 1 or line.kmax + 1
    local al, ac = line.along, line.across
    local function at(t, side) return {x = line.bx + t * al[1] + side * ac[1] + 0.5, y = line.by + t * al[2] + side * ac[2] + 0.5} end
    local v = prototypes.entity[EDRILL].vector_to_place_result or {0, -2.3}
    local front = at(4 * k, 0)
    local places = {}
    for _, sgn in ipairs({-1, 1}) do
      local c = at(4 * k, 2 * sgn)
      local dir = dir_index({-sgn * ac[1], -sgn * ac[2]})
      local vx, vy = rotate(v, dir)
      local pole = {x = c.x + 2 * al[1], y = c.y + 2 * al[2]}
      if math.floor(c.x + vx) == math.floor(front.x) and math.floor(c.y + vy) == math.floor(front.y)
          and edrill_fits(e, ore, c, dir) and can_place(e.surface, e.force, POLE, pole, NORTH) then
        places[#places + 1] = {POLE, {position = pole}}
        places[#places + 1] = {EDRILL, {position = c, direction = dir}}
      end
    end
    if #places == 0 then return nil end
    local dir = dir_index({line.fwd * al[1], line.fwd * al[2]})
    local t0 = line.fwd > 0 and 4 * k - 1 or 4 * k + 1
    for i = 0, 3 do
      local p = at(t0 + line.fwd * i, 0)
      if not can_place(e.surface, e.force, BELT, p, dir) then return nil end
      places[#places + 1] = {BELT, {position = p, direction = dir}}
    end
    return places, k
  end

  -- The smelting area laid out again with `ore`'s column two furnaces longer: what's new (all of it
  -- placeable), the new furnace counts; nil if that won't fit in its growth rows or something's in the way.
  local function column_more(e, plan, ore)
    local L = plan.layout
    -- (Counted as built: in pairs.)
    local n_iron = 2 * math.ceil(L.n_iron / 2) + (ore == "iron-ore" and 2 or 0)
    local n_copper = 2 * math.ceil(L.n_copper / 2) + (ore == "copper-ore" and 2 or 0)
    local places, _, _, _, _, _, _, last = smelter_layout(L.x0, L.y0, n_iron, n_copper, L.flip, L.m)
    if last > L.room then return nil end
    local new = {}
    for _, pl in ipairs(places) do
      local name = prototypes.item[pl[1]].place_result.name
      if not present(e.surface, name, pl[2].position) then
        if not can_place(e.surface, e.force, name, pl[2].position, pl[2].direction or NORTH) then return nil end
        new[#new + 1] = pl
      end
    end
    return new, n_iron, n_copper
  end

  function M.smelting_sample(rec)
    local s = state(rec)
    local plan = s.ore_plan
    if not (plan and plan.done and plan.layout) or s.growing or game.tick < (s.grow_sample_at or 0) then return end
    s.grow_sample_at = game.tick + EVERY
    local g = s.grow_samples or {samples = 0}
    s.grow_samples = g
    for _, ore in ipairs(ORES) do g[ore] = g[ore] or {n = 0, working = 0, starved = 0, full = 0} end
    for _, f in pairs(rec.built or {}) do
      if f.valid and f.type == "furnace" and plan.parts[key_of(f.position)] == f.name then
        local c, st = g[column_of(plan, f.position)], f.status
        c.n = c.n + 1
        if st == S.working then c.working = c.working + 1
        elseif st == S.no_ingredients then c.starved = c.starved + 1
        elseif st == S.full_output then c.full = c.full + 1 end
      end
    end
    g.samples = g.samples + 1
  end

  -- What to grow next, or nil.
  local function next_growth(rec, s, plan, have)
    local e = rec.entity
    -- Ore first: each field the drills its column needs (more since the column grew, or one ran dry).
    -- (A field that can't get a drill is tried again every FIELD_RETRY: drills run dry, things move.)
    s.field_retry_at = s.field_retry_at or {}
    for _, ore in ipairs({"iron-ore", "copper-ore", "coal"}) do
      local line = plan.fields[ore]
      if line and game.tick >= (s.field_retry_at[ore] or 0) and (have[ore] or 0) < needed(plan, ore) + (s.want_drills[ore] or 0) then
        local places, k = field_more(e, line, ore)
        if places then
          return {kind = "field", ore = ore, k = k, places = places, describe = "making the " .. ore .. " line longer: more drills"}
        end
        -- Else beside its belt further down, where that still runs over the ore.
        local spot = M.belt_drill_spot(e, line_belts(rec, plan, ore), ore, s.plant and s.plant.room)
        if spot then
          places = {}
          for _, p in ipairs(spot.line) do places[#places + 1] = {POLE, {position = p}} end
          if spot.pole then places[#places + 1] = {POLE, {position = spot.pole}} end
          places[#places + 1] = {EDRILL, {position = spot.drill, direction = spot.dir}}
          return {kind = "beside", ore = ore, places = places, describe = "adding a drill beside the " .. ore .. " line's belt, where it crosses the " .. ore}
        end
        s.field_retry_at[ore] = game.tick + FIELD_RETRY
        if not s.grow_blocked[ore] then
          s.grow_blocked[ore] = true
          tell(rec, "The " .. ore .. " line to the smelting area has no room for more drills (its ore ends there, or something's in the way): more "
            .. ore .. " needs a new field. Trying again every few minutes.")
        end
      end
    end
    local g = s.grow_samples
    if not g or g.samples < SAMPLES then return nil end
    s.grow_samples = nil
    for _, ore in ipairs(ORES) do
      local c = g[ore]
      if c and c.n > 0 and c.full / c.n <= BACKED_UP then
        if c.working / c.n >= BUSY and not s.grow_blocked[ore] and not s.grow_blocked["column:" .. ore] then
          local places, n_iron, n_copper = column_more(e, plan, ore)
          if places then
            return {kind = "column", ore = ore, n_iron = n_iron, n_copper = n_copper, places = places,
              describe = "adding two furnaces to the " .. ore .. " column: its plates are used as fast as they're made"}
          end
          s.grow_blocked["column:" .. ore] = true
          tell(rec, "The " .. ore .. " smelting column is as long as its room allows: more plates need another column.")
        elseif c.starved / c.n >= STARVED then
          -- Short of ore with the drills it should need (thin ore, say): one more.
          s.want_drills[ore] = (s.want_drills[ore] or 0) + 1
        end
      end
    end
    return nil
  end

  -- The next job growing the smelting area, or nil (and why it waits).
  function M.grow_smelting(rec, w, limited)
    local s, e = state(rec), rec.entity
    local plan = s.ore_plan
    if not (plan and plan.done and plan.layout and plan.fields) then return nil end
    s.grow_blocked, s.want_drills = s.grow_blocked or {}, s.want_drills or {}
    local have, dry = line_drills(rec, plan)
    -- (Their poles stay: the other drills' power runs through them.)
    if #dry > 0 then
      local steps = {}
      for i = 1, math.min(#dry, 10) do
        local x, y = xy(dry[i])
        steps[#steps + 1] = {action = "pick_up", x = x, y = y}
      end
      return {kind = "steps", args = {steps = steps}, describe = "picking up ore line drills whose ore ran out", fix = "grow_dry"}
    end
    if limited then return nil end
    -- Something that can't be built is given up on (and that field or column isn't grown again).
    if s.growing and (s.fails.grow or 0) >= MAX_FAILS then
      if s.growing.kind == "column" then s.grow_blocked["column:" .. s.growing.ore] = true
      else s.field_retry_at[s.growing.ore] = game.tick + 3 * FIELD_RETRY end
      tell(rec, "Gave up " .. s.growing.describe .. ".")
      s.growing, s.fails.grow = nil, nil
    end
    s.growing = s.growing or next_growth(rec, s, plan, have)
    local job = s.growing
    if not job then return nil end
    local load = power_load(e, s.home or e.position)
    if not load or load > MAX_LOAD then return nil, "growing the smelting area: waiting for spare power" end
    local action, waiting, steps = place_all(rec, w, job.places, nil, "smelting area")
    if not steps then return action, waiting end
    if #steps > 0 then
      local partial = #steps > 20
      while #steps > 20 do table.remove(steps) end
      return {kind = "steps", args = {steps = steps}, describe = job.describe, fix = "grow", partial = partial}
    end
    -- Built: the plan knows its new parts (survey counts them as the ore lines').
    for _, pl in ipairs(job.places) do
      if pl[1] == FURNACE or pl[1] == CHEST or pl[1] == EDRILL then plan.parts[key_of(pl[2].position)] = prototypes.item[pl[1]].place_result.name end
    end
    if job.kind == "column" then
      plan.layout.n_iron, plan.layout.n_copper = job.n_iron, job.n_copper
      tell(rec, "Added two furnaces to the " .. job.ore .. " smelting column (" .. (job.ore == "iron-ore" and job.n_iron or job.n_copper)
        .. " now): its plates were used as fast as they were made.")
    else
      local line = plan.fields[job.ore]
      if job.k then
        if job.k < line.kmin then line.kmin = job.k else line.kmax = job.k end
      end
      local added = 0
      for _, pl in ipairs(job.places) do if pl[1] == EDRILL then added = added + 1 end end
      tell(rec, (job.k and "Made the " .. job.ore .. " line longer: " or "Added a drill beside the " .. job.ore .. " line's belt: ")
        .. ((have[job.ore] or 0) + added) .. " drills on it now.")
    end
    -- (A longer column is looked at afresh; more drills don't change what the furnaces were doing.)
    if job.kind == "column" then s.grow_samples = nil end
    s.growing = nil
    -- And on to what's next (a column grown wants more drills).
    return M.grow_smelting(rec, w, limited)
  end
end

-- Builds the ore lines (stockpiling everything they need first, while the burner pairs keep making plates),
-- then, once ore reaches their furnaces, picks up the drill/furnace pairs on iron and copper.
local function ore_lines(rec, w, limited)
  local s, e = state(rec), rec.entity
  if (s.fails.ore_lines or 0) >= MAX_FAILS then return nil end
  -- (The trunk's branches take splitters and underground belts.)
  if not unlocked(e.force, {EDRILL, BELT, INSERTER, LONG, POLE, FURNACE, CHEST, "splitter", "underground-belt"}) then return nil end
  local plan = s.ore_plan
  if not plan then
    -- A layout that didn't fit is tried again every few minutes (the base changes, underground belts get
    -- researched), sooner once they are.
    if s.skipped.ore_lines then
      local ug = unlocked(e.force, {"underground-belt"})
      if game.tick < (s.lines_retry_at or 0) and not (ug and not s.lines_tried_ug) then return nil end
    end
    if limited then return nil end
    local load = power_load(e, s.home or e.position)
    if not load or load > MAX_LOAD then return nil, "ore lines: waiting for spare power" end
    -- (Planned a step at a time meanwhile, M.lines_step.)
    if not s.lines_work then s.lines_work = lines_plan(rec, w) end
    local work = s.lines_work
    if not work.done then return nil, "ore lines: planning the layout" end
    s.lines_work = nil
    log("AI engineer: ore lines planned in " .. work.steps .. " steps")
    -- (Checked again now: the goals' columns kept out of it only from here on.)
    local clash = work.plan and M.lines_clash(rec, work)
    if clash then work.stale, work.why, work.plan = true, clash, nil end
    -- Out of date by the time it was done: planned again (a few times) right away.
    if work.stale and (s.lines_replans or 0) < 3 then
      s.lines_replans = (s.lines_replans or 0) + 1
      log("AI engineer: ore lines planned again: " .. tostring(work.why))
      return nil, "ore lines: planning the layout"
    end
    s.lines_replans = nil
    local why
    plan, why = work.plan, work.why
    if not plan then
      -- (Said the first time and when the reason changes.)
      if s.lines_why ~= tostring(why) then
        tell(rec, "Can't lay out ore lines yet (" .. tostring(why) .. "): keeping the drill and furnace pairs, trying again in a few minutes.")
      end
      s.skipped.ore_lines, s.lines_why = true, tostring(why)
      s.lines_retry_at = game.tick + 5 * 3600
      s.lines_tried_ug = unlocked(e.force, {"underground-belt"})
      s.lines_failures = (s.lines_failures or 0) + 1
      return nil
    end
    s.skipped.ore_lines, s.lines_why = nil, nil
    plan.surface = e.surface.name
    s.ore_plan = plan
    plan_changed(rec)
    tell(rec, "Setting up ore lines: electric drills putting iron, copper and coal on belts to a smelting area at "
      .. serpent.line(plan.site) .. ". Gathering what they need first.")
  end
  if not plan.done then
    if limited then return nil, "ore lines: holding back while pollution is near a nest" end
    local action, waiting, steps = place_all(rec, w, plan.places, nil, "ore lines")
    if not steps then return action, waiting end
    -- What of the engineer's is in a part's way is moved right before that part goes in (M.clear_way).
    steps = M.clear_way(rec, steps, plan.places)
    -- (Bypass poles and moved turrets are gathered too, or placing them would craft them on the spot.)
    local counts, order = {}, {}
    for _, step in ipairs(steps) do
      if step.action == "place" then
        if not counts[step.item] then counts[step.item] = 0; order[#order + 1] = step.item end
        counts[step.item] = counts[step.item] + 1
      end
    end
    local list = {}
    for _, item in ipairs(order) do list[#list + 1] = {item, counts[item]} end
    local got, got_why, busy = get_items(rec, w, list, "ore lines")
    if busy then return got, got_why end
    if #steps > 0 then
      local partial = #steps > 20
      while #steps > 20 do table.remove(steps) end
      return {kind = "steps", args = {steps = steps}, describe = "building the ore lines to the smelting area", fix = "ore_lines", partial = partial}
    end
    plan.done = true
    plan_changed(rec)
    tell(rec, "The ore lines are built: iron, copper and coal come by belt to the smelting area, plates go into its chests.")
  end
  -- Once ore reaches the furnaces, the drill/furnace pairs on iron and copper come out.
  local running = false
  for _, f in ipairs(w.line_furnaces) do
    local src = f.get_inventory(defines.inventory.crafter_input)
    local out = f.get_output_inventory()
    if (src and not src.is_empty()) or (out and not out.is_empty()) then running = true; break end
  end
  if not running then return nil, "ore lines: waiting for ore to reach the furnaces" end
  local steps = {}
  -- (Each ore's pairs only once the lines make its plates: iron reaching its column first left the base
  -- without copper.)
  local made = {["iron-ore"] = M.lines_make(w, "iron-plate"), ["copper-ore"] = M.lines_make(w, "copper-plate")}
  local function out(pair)
    if #steps > 18 or not made[pair.ore] then return end
    local x, y = xy(pair.drill)
    steps[#steps + 1] = {action = "pick_up", x = x, y = y}
    if pair.furnace and pair.furnace.valid then
      local fx, fy = xy(pair.furnace)
      steps[#steps + 1] = {action = "pick_up", x = fx, y = fy}
    end
  end
  for _, pair in ipairs(w.burner_pairs) do out(pair) end
  for _, pair in ipairs(w.electric_pairs) do out(pair) end
  if #steps == 0 then return nil end
  return {kind = "steps", args = {steps = steps}, describe = "picking up the drill/furnace pairs: the ore lines make the plates now", fix = "ore_lines_cleanup"}
end

function P.init(facade) M = facade end
P.ore_lines = ore_lines
return P
