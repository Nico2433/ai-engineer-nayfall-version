-- Belt lines: a smelting goal whose rate takes more than
-- lines.DIRECT_MAX burner pairs (sized in lines.lua). One compact row: burner drills on the resource facing one
-- belt, each dropping its ore on the belt's near lane; at the belt's head a chest the engineer keeps filled with
-- fuel and an inserter putting it on the far lane; across the belt an inserter per furnace taking both (ore into
-- the furnace, fuel into its fuel slot), and an inserter from each furnace into its own chest. The drills and the
-- output inserters are fuelled by the engineer's maintenance. Laid out in one of four orientations (frame.lua),
-- nearest home first, by a bounded search; kept in goal.block.belt. Requires nothing that requires it.
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local frame = require("scripts.core.frame")
local layout = require("scripts.core.layout")
local fluid_line = require("scripts.production.fluid_line")
local M = {}

local SEARCH = 200 -- tiles from home searched for the resource
local CORNERS = 800 -- resource tiles tried as the row's corner, nearest home first
-- Layouts checked for room, at most, over the search's calls (M.step).
local TRIES = 50
M.TRIES = TRIES

local entity_of = layout.entity_of
local item_for = layout.item_for

-- The direction (0-3) an inserter `name` faces to drop toward (vx, vy) (east is (1, 0), south (0, 1)).
local inserter_toward = layout.inserter_toward

local function key(x, y) return math.floor(x) .. "," .. math.floor(y) end
local overlaps = geometry.overlaps

-- The row with its corner at map point o (a tile corner) in frame m, in the frame's terms (x along the belt,
-- which flows +x; y across, the drills at y 0-1, the belt on row 2, the furnaces' inserters on 3, the furnaces
-- on 4-5, their output inserters on 6 and chests on 7; the fuel chest and its inserter at x -1, rows 0 and 1).
-- The drills are on the belt's left, so their ore is on its left lane (transport line 1) and the fuel, put on
-- the far lane by an inserter from the drills' side, on its right (2).
-- `slots` (a patch-fitted row): the drill slots k used, in order, some skipped;
-- nil is the compact row, slots 0 to D-1. The row's span is the last slot's.
local function belt_layout(line, kit, o, m, slots)
  local F = line.furnaces
  local D = slots and (slots[#slots] + 1) or line.drills
  local len = 2 * math.max(D, F)
  local ins = entity_of(kit.inserter)
  local L = {drills = {}, belts = {}, feeds = {}, furnaces = {}, outs = {}, chests = {}, m = m,
    drill_dir = frame.dir(m, 2), belt_dir = frame.dir(m, 1), down = inserter_toward(ins, frame.vec(m, 0, 1)),
    ore_lane = 1, fuel_lane = 2, fitted = slots and true or nil}
  if slots then
    for _, k in ipairs(slots) do L.drills[#L.drills + 1] = frame.at(m, o, 2 * k + 1, 1) end
  else
    for k = 0, D - 1 do L.drills[#L.drills + 1] = frame.at(m, o, 2 * k + 1, 1) end
  end
  -- (With fuel drills, a tile more at the head: the feeder sideloads into x -1 from below, which a belt behind
  -- keeps straight; the head tile alone would turn into a curve and mix the lanes.)
  for t = line.fuel_drills and -2 or -1, len - 1 do L.belts[#L.belts + 1] = frame.at(m, o, t + 0.5, 2.5) end
  -- (Drill k drops on the belt tile at x 2k+1, and furnace j's inserter takes from the tile at its own x+1: the
  -- furnaces end with the drills, so every drill's ore passes the last furnace's inserter. With fewer furnaces
  -- than drills, they start further down.)
  local shift = 2 * math.max(0, D - F)
  for j = 0, F - 1 do
    local x = shift + 2 * j
    L.feeds[j + 1] = frame.at(m, o, x + 1.5, 3.5)
    L.furnaces[j + 1] = frame.at(m, o, x + 1, 5)
    L.outs[j + 1] = frame.at(m, o, x + 0.5, 6.5)
    L.chests[j + 1] = frame.at(m, o, x + 0.5, 7.5)
  end
  if line.fuel and not line.fuel_drills then
    L.fuel_chest = frame.at(m, o, -0.5, 0.5)
    L.fuel_inserter = frame.at(m, o, -0.5, 1.5)
  end
  L.o = o
  L.area = frame.box(m, o, line.fuel_drills and -2.5 or -1.5, -0.5, len + 0.5, 8.5)
  return L
end

local parts -- (below)

-- The map tiles (keys) a building covers at p facing dir.
local function tiles_of(name, p, dir, into)
  local proto = prototypes.entity[name]
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  if dir == 1 or dir == 3 then w, h = h, w end
  local x0, y0 = math.floor(p.x - w / 2 + 0.01), math.floor(p.y - h / 2 + 0.01)
  for x = x0, x0 + w - 1 do
    for y = y0, y0 + h - 1 do into[key(x, y)] = true end
  end
  return into
end

-- Feeder candidates for a line's fuel drills, shortest first, in the row's frame (tiles by their top-left corner):
-- the feeder ends on tile (-1, 3), flowing toward the belt (frame north) into the side of the belt's tile x -1, so
-- what it carries goes onto the belt's right lane (the fuel lane). A straight leg of v tiles up from there, with
-- the drills beside its far end, or that leg with a second one of h tiles at its far end (one elbow, from either
-- side), the drills beside that one's far end. FEED_WINDOW tiles of feeder at most.
local FEED_WINDOW = 20
local function feeder_shapes(n)
  local out = {}
  local need = 2 * n
  for total = 1, FEED_WINDOW do
    for v = 1, total do
      local h = total - v
      local belts = {}
      for i = 0, v - 1 do belts[#belts + 1] = {-1, 3 + i, 0} end
      if h == 0 and v >= need then
        -- Straight: the drills beside the leg's far end, west or east of it.
        for _, side in ipairs({{-3, 1}, {0, 3}}) do
          local drills = {}
          for k = 0, n - 1 do drills[#drills + 1] = {side[1], 3 + v - need + 2 * k, side[2]} end
          out[#out + 1] = {belts = belts, drills = drills}
        end
      elseif h >= need then
        local r = 3 + v - 1
        -- From the west (flowing east) or the east (flowing west), the drills north or south of its far end.
        for _, from in ipairs({{-1, 1}, {1, 3}}) do
          local bs = {}
          for _, b in ipairs(belts) do bs[#bs + 1] = b end
          for j = 1, h do bs[#bs + 1] = {-1 + from[1] * j, r, from[2]} end
          for _, side in ipairs({{r - 2, 2}, {r + 1, 0}}) do
            local drills = {}
            for k = 0, n - 1 do
              local far = -1 + from[1] * (h - 2 * k)
              drills[#drills + 1] = {math.min(far, far - from[1]), side[1], side[2]}
            end
            out[#out + 1] = {belts = bs, drills = drills}
          end
        end
      end
    end
  end
  return out
end

-- A feeder for row L's fuel drills on the map, or nil: every drill on four tiles of the fuel resource (`fuel_ore`,
-- tile keys) and no other, dropping onto the feeder, nothing on the row's own tiles nor in an `avoid` area, all
-- buildable (at most FEED_TRIES checked in full). {belts = {{position, dir}}, drills = {{position, dir}}}. With `all`
-- (the worst case's timing): the first FEED_TRIES shapes checked in full whatever fails, none taken. A call does
-- FEED_WORK of it (a belt tile looked at 1, a check in full FEED_FULL): nil and true when more are left, to go on
-- from `cur` ({i = shape, tries}, updated). Most shapes fail on a drill off the fuel, told without looking further.
local FEED_TRIES, FEED_WORK, FEED_FULL = 30, 1500, 150
local shapes_by = {} -- fuel drills -> feeder_shapes (geometry only)
local FEED_LAYOUTS = 5
local function in_avoid(avoid, l, t, r, b)
  for _, a in ipairs(avoid or {}) do
    if l < a.right_bottom.x and a.left_top.x < r and t < a.right_bottom.y and a.left_top.y < b then return true end
  end
  return false
end
local function feeder(surface, force, line, kit, L, fuel_ore, avoid, all, cur)
  local m, o = L.m, L.o
  local taken = {}
  for _, pt in ipairs(parts(line, kit, L)) do tiles_of(pt[1], pt[2], pt[3], taken) end
  local drill = entity_of(line.fuel_drill)
  local vec = prototypes.entity[drill].vector_to_place_result or {0, -1.3}
  local vx, vy = vec.x or vec[1], vec.y or vec[2]
  local shapes = shapes_by[line.fuel_drills] or feeder_shapes(line.fuel_drills)
  shapes_by[line.fuel_drills] = shapes
  -- (Whether a drill at the shape's (x, y) stands wholly on free fuel tiles; shapes share their drills' places.)
  local stands = {}
  local function fueled(d)
    local k = d[1] * 1000 + d[2]
    local v = stands[k]
    if v == nil then
      local p = frame.at(m, o, d[1] + 1, d[2] + 1)
      v = true
      for _, c in ipairs({key(p.x - 1, p.y - 1), key(p.x, p.y - 1), key(p.x - 1, p.y), key(p.x, p.y)}) do
        if not fuel_ore[c] or taken[c] then v = false; break end
      end
      stands[k] = v
    end
    return v
  end
  local tries, work = cur.tries, 0
  for i = cur.i, #shapes do
    local shape = shapes[i]
    local belts, at, ok = {}, {}, true
    for _, d in ipairs(shape.drills) do
      if not fueled(d) then ok = false; break end
    end
    local look = (ok or all) and shape.belts or {}
    for _, b in ipairs(look) do
      local p = frame.at(m, o, b[1] + 0.5, b[2] + 0.5)
      local k = key(p.x, p.y)
      if taken[k] or in_avoid(avoid, p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5) then ok = false end
      if not ok and not all then break end
      at[k] = true
      belts[#belts + 1] = {position = p, dir = frame.dir(m, b[3])}
    end
    local drills = {}
    for _, d in ipairs((ok or all) and shape.drills or {}) do
      local p = frame.at(m, o, d[1] + 1, d[2] + 1)
      local dir = frame.dir(m, d[3])
      local cells = {key(p.x - 1, p.y - 1), key(p.x, p.y - 1), key(p.x - 1, p.y), key(p.x, p.y)}
      for _, c in ipairs(cells) do
        if not fuel_ore[c] or taken[c] or at[c] then ok = false end
      end
      if in_avoid(avoid, p.x - 1, p.y - 1, p.x + 1, p.y + 1) then ok = false end
      -- (Its drop point, the prototype's vector turned to its direction, on a feeder tile.)
      local x, y = vx, vy
      for _ = 1, dir do x, y = -y, x end
      if not at[key(p.x + x, p.y + y)] then ok = false end
      if not ok and not all then break end
      drills[#drills + 1] = {position = p, dir = dir}
    end
    if ok or all then
      tries, work = tries + 1, work + FEED_FULL
      for _, d in ipairs(drills) do
        local area = {{d.position.x - 1, d.position.y - 1}, {d.position.x + 1, d.position.y + 1}}
        if surface.count_entities_filtered{area = area, type = "resource"} ~= surface.count_entities_filtered{area = area, name = line.fuel_resource}
            or not util.can_place_cold(surface, force, drill, d.position, d.dir) or not fluid_line.warm(surface, drill, d.position, d.dir) then
          ok = false
          if not all then break end
        end
      end
      for _, b in ipairs((ok or all) and belts or {}) do
        if not util.can_place_cold(surface, force, line.belt, b.position, b.dir) or not fluid_line.warm(surface, line.belt, b.position, b.dir) then
          ok = false
          if not all then break end
        end
      end
      if ok and not all then return {belts = belts, drills = drills} end
      if tries >= FEED_TRIES then return nil end
    end
    work = work + #look
    if work >= FEED_WORK and i < #shapes then
      cur.i, cur.tries = i + 1, tries
      return nil, true
    end
  end
end

-- Every part of a layout as {entity, position, direction 0-3}, in the order they go up: the feeder and its fuel
-- drills (so they mine fuel while the rest goes up), drills, furnaces, belts, chests, then the inserters (one placed
-- before what it feeds would grab whatever passes).
function parts(line, kit, L)
  local out = {}
  local chest, ins = entity_of(kit.chest), entity_of(kit.inserter)
  for _, b in ipairs(L.feeder and L.feeder.belts or {}) do out[#out + 1] = {line.belt, b.position, b.dir} end
  for _, d in ipairs(L.feeder and L.feeder.drills or {}) do out[#out + 1] = {entity_of(line.fuel_drill), d.position, d.dir} end
  for _, p in ipairs(L.drills) do out[#out + 1] = {line.drill, p, L.drill_dir} end
  for _, p in ipairs(L.furnaces) do out[#out + 1] = {line.furnace, p, 0} end
  for _, p in ipairs(L.belts) do out[#out + 1] = {line.belt, p, L.belt_dir} end
  if L.fuel_chest then out[#out + 1] = {chest, L.fuel_chest, 0} end
  for _, p in ipairs(L.chests) do out[#out + 1] = {chest, p, 0} end
  for _, p in ipairs(L.outs) do out[#out + 1] = {ins, p, L.down} end
  for _, p in ipairs(L.feeds) do out[#out + 1] = {ins, p, L.down} end
  if L.fuel_inserter then out[#out + 1] = {ins, L.fuel_inserter, L.down} end
  return out
end

-- Whether the layout can go here: each drill on four tiles of the resource and no other, every part warm and
-- buildable. Nil and "cold" when only warmth stops it. The drills and the belt row are checked first (where most
-- layouts fail), the rest only then. `all` (worst_case): every check made, whatever fails.
local function fits(surface, force, line, kit, L, all)
  local ok = true
  for _, d in ipairs(L.drills) do
    local area = {{d.x - 1, d.y - 1}, {d.x + 1, d.y + 1}}
    if surface.count_entities_filtered{area = area, type = "resource"} ~= surface.count_entities_filtered{area = area, name = line.resource} then
      ok = false
      if not all then return false end
    end
  end
  for _, d in ipairs(L.drills) do
    if not util.can_place_cold(surface, force, line.drill, d, L.drill_dir) then ok = false; if not all then return false end end
  end
  for _, p in ipairs(L.belts) do
    if not util.can_place_cold(surface, force, line.belt, p, L.belt_dir) then ok = false; if not all then return false end end
  end
  local cold = false
  for _, pt in ipairs(parts(line, kit, L)) do
    if pt[1] ~= line.drill and pt[1] ~= line.belt and not util.can_place_cold(surface, force, pt[1], pt[2], pt[3]) then
      ok = false
      if not all then return false end
    end
    if not fluid_line.warm(surface, pt[1], pt[2], pt[3]) then cold = true end
  end
  if not ok then return false end
  if cold then return false, "cold" end
  return true
end

-- The search for a belt line's site runs over ticks (storage: goal.belt_search), a bounded share a call: the scan of
-- the resource, the fuel resource's scan, then STEP_CHEAP candidate rows checked cheaply (the drills on the ore, fuel
-- within reach, avoided areas) and STEP_FITS rows checked for room, or a share of one feeder search. No call takes more than
-- about 15 ms (test:planet-goals times each call of the worst case).
local STEP_CHEAP, STEP_FITS = 150, 4
-- Patch-fitted rows: drill slots skipped at most, and candidates kept for the full check.
local FIT_SKIP, FIT_KEEP, FIT_CHEAP = 4, 40, 100
-- Seconds the ore under each of a fitted row's drills lasts at least, at the drill's mining rate: 2 game hours.
local FIT_LIFE = 2 * 3600

local frames
local function frame_list()
  if not frames then
    frames = {}
    for dir = 0, 3 do frames[#frames + 1] = frame.make(dir) end
  end
  return frames
end

-- Whether any fuel lies within the feeder's reach of a row's head, by 8-tile cells. `memo`: answers by the head's cell
-- (neighboring rows share it).
local function fuel_near(cells, o, m, memo)
  local h = frame.at(m, o, -0.5, 3.5)
  local cx, cy, r = math.floor(h.x / 8), math.floor(h.y / 8), math.ceil((FEED_WINDOW + 3) / 8)
  local k = cx .. "," .. cy
  if memo[k] == nil then
    memo[k] = false
    for x = cx - r, cx + r do
      for y = cy - r, cy + r do if cells[x .. "," .. y] then memo[k] = true; return true end end
    end
  end
  return memo[k]
end

local function block_of(line, kit, L)
  local b = {cells = {}, machines = {}, recipes = {}, outputs = {}, area = L.area, kit = kit, belt = L}
  for j, p in ipairs(L.furnaces) do
    -- (goals.machine_pos puts a 2x2 machine half a tile from its cell, so the cell is the furnace minus that.)
    b.cells[j] = {x = p.x - 0.5, y = p.y - 0.5}
    b.machines[j], b.recipes[j] = line.furnace, line.recipe
    b.outputs[j] = {chest = L.chests[j], inserter = L.outs[j]}
  end
  return b
end

local function verdict(line, S)
  local row = line.drills .. " " .. line.drill .. "s in a row facing a belt"
  if S.feedless > 0 or (S.far > 0 and S.tries == 0) then
    -- (No fuel patch near a row's head, or none a feeder could be built to: the chest can't keep it in either.)
    local where = S.feedless > 0
      and (" a " .. line.fuel_resource .. " patch is within " .. FEED_WINDOW .. " tiles of the head of " .. S.feedless ..
        " rows with room, but no feeder for its " .. line.fuel_drills .. " fuel drills could be built there (room, other resources, or areas kept clear)")
      or (" there's no " .. line.fuel_resource .. " patch within " .. FEED_WINDOW .. " tiles of a belt line's head for its " ..
        line.fuel_drills .. " fuel drills (" .. S.far .. " rows too far from any)")
    return nil, "NO_FUEL_SITE", tostring(line.over_budget) .. ", and" .. where
  end
  if S.cold > 0 then
    return nil, "NO_WARM_SITE", "the only room for " .. row .. " on the " .. line.resource .. " near home freezes (no heat there)"
  end
  return nil, "NO_SITE", "there's no room for " .. row .. " with " .. line.furnaces .. " " .. line.furnace .. "s beside it on the " ..
    line.resource .. " near home (" .. S.tries .. " layouts tried)"
end

-- One share of the search for a goal with a belt line (goal.line.mode "belt"), nearest home on its resource: the
-- block once found, or nil, a code (NO_SITE, NO_WARM_SITE, NO_FUEL_SITE) and why once it's over, or nil while it
-- goes on. The block is shaped like a column's (cells, machines, recipes, outputs), so the goal's output measure and
-- refueling see its furnaces; the rest is in `belt`. With `all` (the test's worst case): every layout checked in
-- full, FEED_TRIES feeders in full for FEED_LAYOUTS rows, none taken; over, it returns nil, "TRIED" and the count.
function M.step(rec, goal, home, avoid, all)
  local e, line, kit = rec.entity, goal.line, goal.kit
  local surface, force = e.surface, e.force
  local S = goal.belt_search
  if not S then
    local found = surface.find_entities_filtered{name = line.resource, position = home, radius = SEARCH}
    if #found == 0 then return nil, "NO_SITE", "there's no " .. line.resource .. " within " .. SEARCH .. " tiles" end
    local ore, list = {}, {}
    for _, t in ipairs(found) do
      local x, y = math.floor(t.position.x), math.floor(t.position.y)
      local k = key(x, y)
      if not ore[k] then
        -- (What it holds: a fitted row's drills are ranked and kept by the ore under them.)
        ore[k] = t.amount
        list[#list + 1] = {x = x, y = y, d = (x + 0.5 - home.x) ^ 2 + (y + 0.5 - home.y) ^ 2}
      end
    end
    goal.belt_search = {list = list, ore = ore, i = 1, f = 1, tries = 0, cold = 0, feedless = 0, far = 0, rows = 0, home = {x = home.x, y = home.y}}
    return nil
  end
  if not S.sorted then
    -- (Sorted nearest home in a call of its own, then cut to CORNERS.)
    local list = S.list
    table.sort(list, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
    for i = CORNERS + 1, #list do list[i] = nil end
    for _, c in ipairs(list) do c.d = nil end
    S.sorted = true
    return nil
  end
  if line.fuel_drills and not S.fuel_ore then
    -- (Fuel drills: their resource's tiles near home, by tile and by 8-tile cell.)
    S.fuel_ore, S.cells = {}, {}
    for _, t in ipairs(surface.find_entities_filtered{name = line.fuel_resource, position = S.home, radius = SEARCH + FEED_WINDOW + 10}) do
      S.fuel_ore[key(t.position.x, t.position.y)] = true
      S.cells[key(t.position.x / 8, t.position.y / 8)] = true
    end
    return nil
  end
  -- The feeder of the row in S.feed ({L, ok = it has room, i, tries}), a share of its shapes: "found" and the block,
  -- else "spent".
  local function feed()
    local F = S.feed
    local L, ok = F.L, F.ok
    local found, more = feeder(surface, force, line, kit, L, S.fuel_ore, avoid, all, F)
    if more then return "spent" end
    S.feed, L.feeder = nil, found
    if L.feeder then
      -- (The block's area takes the feeder and its drills in.)
      local a = L.area
      for _, pt in ipairs(parts(line, kit, L)) do
        local p = pt[2]
        a.left_top.x, a.left_top.y = math.min(a.left_top.x, p.x - 1.5), math.min(a.left_top.y, p.y - 1.5)
        a.right_bottom.x, a.right_bottom.y = math.max(a.right_bottom.x, p.x + 1.5), math.max(a.right_bottom.y, p.y + 1.5)
      end
    elseif ok then
      S.feedless = S.feedless + 1
    end
    if ok and L.feeder and not all then return "found", block_of(line, kit, L) end
    return "spent"
  end
  -- A layout with room checked in full (and its feeder searched, which takes the call's share): "found" and the
  -- block, "spent" when the call's share is used up by a feeder search, else nil.
  local function check(L)
    local ok, why = fits(surface, force, line, kit, L, all)
    if why == "cold" then S.cold = S.cold + 1 end
    if S.fuel_ore and (ok or (all and S.rows < FEED_LAYOUTS)) then
      S.rows = S.rows + 1
      S.feed = {L = L, ok = ok, i = 1, tries = 0}
      return feed()
    end
    if ok and not all then return "found", block_of(line, kit, L) end
  end
  if S.feed then
    local r, b = feed()
    if r == "found" then goal.belt_search = nil; return b end
    return nil
  end
  -- (Fuel within reach of the row's head: asked before a layout is made, which costs far more than asking.)
  local heads = {}
  local function fueled(o, m)
    local near = not S.cells or all or fuel_near(S.cells, o, m, heads)
    if not near then S.far = S.far + 1 end
    return near
  end
  local function clear_of(L)
    for _, a in ipairs(avoid or {}) do if overlaps(L.area, a) then return false end end
    return true
  end
  local fl, cheap, fitted = frame_list(), 0, 0
  while not S.fit and S.i <= #S.list and S.tries < TRIES and S.feedless < FEED_LAYOUTS do
    local c = S.list[S.i]
    -- (A copy: the layout keeps it in storage.)
    local f = fl[S.f]
    local o, m = {x = c.x, y = c.y}, {f[1], f[2], f[3], f[4]}
    S.f = S.f + 1
    if S.f > #fl then S.f, S.i = 1, S.i + 1 end
    cheap = cheap + 1
    -- (The drills on the ore first, without the rest of the layout: most corners fail here.)
    local on = true
    for k = 0, line.drills - 1 do
      local d = frame.at(m, o, 2 * k + 1, 1)
      if not (S.ore[key(d.x - 1, d.y - 1)] and S.ore[key(d.x, d.y - 1)] and S.ore[key(d.x - 1, d.y)] and S.ore[key(d.x, d.y)]) then on = false; break end
    end
    local L = on and fueled(o, m) and belt_layout(line, kit, o, m)
    if L and clear_of(L) then
      S.tries, fitted = S.tries + 1, fitted + 1
      local r, b = check(L)
      if r == "found" then goal.belt_search = nil; return b end
      if r == "spent" then return nil end
    end
    if cheap >= STEP_CHEAP or fitted >= STEP_FITS then return nil end
  end
  -- No compact row: a row fitted to the patch. Every corner and frame again, its
  -- drill slots along the belt each usable: touching the ore (some of its four tiles; the full check makes sure no
  -- other resource), with ore enough under it to last FIT_LIFE at the drill's mining rate (a partly covered drill runs
  -- dry first), and nothing built on it (`S.blocked`, read once); the first D usable slots from slot 0 with at most
  -- FIT_SKIP skipped. Rows the compact phase already checked (every drill fully on the ore, none skipped) are left
  -- out unless it stopped early by its budget. The best FIT_KEEP kept, ranked by the ore under the drills, then the
  -- shorter belt, then the corner's distance from home and the frame; then those checked in full in that order.
  if S.feedless < FEED_LAYOUTS then
    if not S.fit then
      -- (A phase never starts in a call that already did another's share.)
      if cheap > 0 then return nil end
      -- (The phase starts in a call of its own: what's built over the corners' rows, by tile, and the least ore a
      -- drill may stand on.)
      local x0, y0, x1, y1
      for _, c in ipairs(S.list) do
        x0, y0 = math.min(x0 or c.x, c.x), math.min(y0 or c.y, c.y)
        x1, y1 = math.max(x1 or c.x, c.x), math.max(y1 or c.y, c.y)
      end
      local r = 2 * (line.drills + FIT_SKIP) + 2
      local blocked = {}
      for _, x in ipairs(x0 and surface.find_entities_filtered{area = {{x0 - r, y0 - r}, {x1 + r + 1, y1 + r + 1}}, type = util.PASSABLE, invert = true} or {}) do
        local bb = x.bounding_box
        for tx = math.floor(bb.left_top.x + 0.01), math.ceil(bb.right_bottom.x - 0.01) - 1 do
          for ty = math.floor(bb.left_top.y + 0.01), math.ceil(bb.right_bottom.y - 0.01) - 1 do blocked[key(tx, ty)] = true end
        end
      end
      local res = prototypes.entity[line.resource]
      local rate = (prototypes.entity[entity_of(line.drill)].mining_speed or 0.25) / (res and res.mineable_properties.mining_time or 1)
      S.fit = {i = 1, f = 1, cands = {}, j = 1, blocked = blocked, min = math.ceil(rate * FIT_LIFE),
        compact_all = S.i > #S.list}
      return nil
    end
    local T = S.fit
    local function amount(k)
      local v = S.ore[k]
      return v == true and math.huge or (v or 0)
    end
    while not T.ranked and T.i <= #S.list do
      local c = S.list[T.i]
      local fi, ci = T.f, T.i
      local f = fl[fi]
      local o, m = {x = c.x, y = c.y}, {f[1], f[2], f[3], f[4]}
      T.f = T.f + 1
      if T.f > #fl then T.f, T.i = 1, T.i + 1 end
      cheap = cheap + 1
      local slots, tiles, ore = {}, 0, 0
      for k = 0, line.drills + FIT_SKIP - 1 do
        -- (frame.at inlined: the drill's centre, no table made.)
        local dx, dy = o.x + m[1] * (2 * k + 1) + m[2], o.y + m[3] * (2 * k + 1) + m[4]
        local cells = {key(dx - 1, dy - 1), key(dx, dy - 1), key(dx - 1, dy), key(dx, dy)}
        local n, a, free = 0, 0, true
        for _, q in ipairs(cells) do
          if S.ore[q] then n, a = n + 1, a + amount(q) end
          if T.blocked[q] then free = false end
        end
        if n > 0 and free and a >= T.min then
          slots[#slots + 1], tiles, ore = k, tiles + n, ore + a
          if #slots == line.drills then break end
        elseif k == 0 or k + 1 - #slots > FIT_SKIP then break end
      end
      local compact = tiles == 4 * line.drills and #slots == line.drills and slots[#slots] + 1 == line.drills
      if #slots == line.drills and not (compact and T.compact_all) then
        local cand = {x = c.x, y = c.y, i = ci, f = fi, slots = slots, tiles = tiles, ore = ore, span = slots[#slots] + 1}
        local function better(a, b)
          if a.ore ~= b.ore then return a.ore > b.ore end
          if a.span ~= b.span then return a.span < b.span end
          if a.i ~= b.i then return a.i < b.i end
          return a.f < b.f
        end
        local list = T.cands
        local at = #list + 1
        while at > 1 and better(cand, list[at - 1]) do at = at - 1 end
        if at <= FIT_KEEP then
          table.insert(list, at, cand)
          list[FIT_KEEP + 1] = nil
        end
      end
      if cheap >= FIT_CHEAP then return nil end
    end
    T.ranked = true
    if cheap > 0 then return nil end
    while T.j <= #T.cands do
      local cand = T.cands[T.j]
      T.j = T.j + 1
      local f = fl[cand.f]
      local o, m = {x = cand.x, y = cand.y}, {f[1], f[2], f[3], f[4]}
      local L = fueled(o, m) and belt_layout(line, kit, o, m, cand.slots)
      if L and clear_of(L) then
        S.tries, fitted = S.tries + 1, fitted + 1
        local r, b = check(L)
        if r == "found" then goal.belt_search = nil; return b end
        if r == "spent" then return nil end
      end
      if fitted >= STEP_FITS then return nil end
    end
  end
  goal.belt_search = nil
  if all then return nil, "TRIED", S.tries end
  return verdict(line, S)
end

-- What the line's block is made of, as {item, {position, direction}} in the order it goes up.
function M.places(goal)
  local out = {}
  for _, pt in ipairs(parts(goal.line, goal.block.kit, goal.block.belt)) do
    out[#out + 1] = {item_for(pt[1]), {position = pt[2], direction = pt[3],
      recipe = pt[1] == goal.line.furnace and smelter.placed_with(pt[1], goal.line.recipe) or nil}}
  end
  return out
end

-- The fuel chest at the belt's head (the engineer's), or nil.
function M.fuel_chest(rec, goal)
  local L = goal.block and goal.block.belt
  if not (L and L.fuel_chest) then return nil end
  local e = rec.entity
  return e.surface.find_entities_filtered{name = entity_of(goal.block.kit.chest), position = L.fuel_chest, radius = 0.5, force = e.force}[1]
end

return M
