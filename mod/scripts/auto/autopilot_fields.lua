-- Ore line fields and the smelting area: where an electric drill fits, the drill field plan, area_clear and smelter_layout (the rotatable furnace rows and their belts).

local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local smelter = require("scripts.core.smelter")
local bus = require("scripts.production.bus")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_coal = require("scripts.auto.autopilot_coal")
local ap_belts = require("scripts.auto.autopilot_belts")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local POLE = ap_core.POLE
local EAST = ap_core.EAST
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local WEST = ap_core.WEST
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local overlaps = ap_claims.overlaps
local box_at = ap_claims.box_at
local rotate = ap_claims.rotate
local MIN_COAL = ap_coal.MIN_COAL
local LONG = "long-handed-inserter"
local dir_index = ap_belts.dir_index
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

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
    on_ore[geometry.tile_key(r.position)] = true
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
  if surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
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
  local function column(mx, n, L, row, ore)
    local recipe = smelter.placed_with(FURNACE, ore == "iron-ore" and "iron-plate" or "copper-plate")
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
        places[#places + 1] = {FURNACE, {position = bus.at(g, sd > 0 and mx + 3 or mx - 2, r + 1), recipe = recipe}}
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
  local last = math.max(column(A, math.ceil(n_a / 2), LA, 5, a_ore), column(B, math.ceil(n_b / 2), LB, 7, b_ore))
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

-- smelter_layout for many places of one facing, without the places (hundreds a layout): it's the same layout wherever it
-- stands, so it's worked out once a flip and moved. at(x0, y0, flip) gives entries, box, chests, frame, inner, entry_dir, last.
local function smelter_sites(n_iron, n_copper, m)
  local made = {}
  return function(x0, y0, flip)
    local r = made[flip]
    if not r then r = {smelter_layout(0, 0, n_iron, n_copper, flip, m)}; made[flip] = r end
    local function point(p) return {x = p.x + x0, y = p.y + y0} end
    local function area(b) return {left_top = point(b.left_top), right_bottom = point(b.right_bottom)} end
    local entries, frame = {}, {}
    for ore, p in pairs(r[2]) do entries[ore] = point(p) end
    for k, v in pairs(r[5]) do frame[k] = v end
    frame.x0, frame.y0 = x0, y0
    return entries, area(r[3]), {point(r[4][1]), point(r[4][2])}, frame, area(r[6]), r[7], r[8]
  end
end

function P.init(facade) M = facade end
P.edrill_fits = edrill_fits
P.field_plan = field_plan
P.area_clear = area_clear
P.smelter_layout = smelter_layout
P.smelter_sites = smelter_sites
return P
