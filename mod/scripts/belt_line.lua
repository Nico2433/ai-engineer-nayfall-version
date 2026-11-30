-- Belt lines (docs/plans/belt-lines.md, first slice): a smelting goal whose rate takes more than
-- lines.DIRECT_MAX burner pairs (sized in lines.lua). One compact row: burner drills on the resource facing one
-- belt, each dropping its ore on the belt's near lane; at the belt's head a chest the engineer keeps filled with
-- fuel and an inserter putting it on the far lane; across the belt an inserter per furnace taking both (ore into
-- the furnace, fuel into its fuel slot), and an inserter from each furnace into its own chest. The drills and the
-- output inserters are fuelled by the engineer's maintenance. Laid out in one of four orientations (frame.lua),
-- nearest home first, by a bounded search; kept in goal.block.belt. Requires nothing that requires it.
local util = require("scripts.util")
local frame = require("scripts.frame")
local fluid_line = require("scripts.fluid_line")
local M = {}

local SEARCH = 200 -- tiles from home searched for the resource
local CORNERS = 800 -- resource tiles tried as the row's corner, nearest home first
-- Layouts checked for room, at most, over the search's calls (M.step).
local TRIES = 50
M.TRIES = TRIES

local function entity_of(item)
  local p = prototypes.item[item]
  return p and p.place_result and p.place_result.name or item
end
local function item_for(entity)
  local proto = prototypes.entity[entity]
  local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
  return item and item.name or entity
end

-- The direction (0-3) an inserter `name` faces to drop toward (vx, vy) (east is (1, 0), south (0, 1)).
local function inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

local function key(x, y) return math.floor(x) .. "," .. math.floor(y) end
local function overlaps(a, b)
  return a.left_top.x < b.right_bottom.x and b.left_top.x < a.right_bottom.x and a.left_top.y < b.right_bottom.y
    and b.left_top.y < a.right_bottom.y
end

-- The row with its corner at map point o (a tile corner) in frame m, in the frame's terms (x along the belt,
-- which flows +x; y across, the drills at y 0-1, the belt on row 2, the furnaces' inserters on 3, the furnaces
-- on 4-5, their output inserters on 6 and chests on 7; the fuel chest and its inserter at x -1, rows 0 and 1).
-- The drills are on the belt's left, so their ore is on its left lane (transport line 1) and the fuel, put on
-- the far lane by an inserter from the drills' side, on its right (2).
local function layout(line, kit, o, m)
  local D, F = line.drills, line.furnaces
  local len = 2 * math.max(D, F)
  local ins = entity_of(kit.inserter)
  local L = {drills = {}, belts = {}, feeds = {}, furnaces = {}, outs = {}, chests = {}, m = m,
    drill_dir = frame.dir(m, 2), belt_dir = frame.dir(m, 1), down = inserter_toward(ins, frame.vec(m, 0, 1)),
    ore_lane = 1, fuel_lane = 2}
  for k = 0, D - 1 do L.drills[#L.drills + 1] = frame.at(m, o, 2 * k + 1, 1) end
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
-- (the worst case's timing): the first FEED_TRIES shapes checked in full whatever fails, none taken.
local FEED_TRIES = 30
local FEED_LAYOUTS = 5
local function in_avoid(avoid, l, t, r, b)
  for _, a in ipairs(avoid or {}) do
    if l < a.right_bottom.x and a.left_top.x < r and t < a.right_bottom.y and a.left_top.y < b then return true end
  end
  return false
end
local function feeder(surface, force, line, kit, L, fuel_ore, avoid, all)
  local m, o = L.m, L.o
  local taken = {}
  for _, pt in ipairs(parts(line, kit, L)) do tiles_of(pt[1], pt[2], pt[3], taken) end
  local drill = entity_of(line.fuel_drill)
  local vec = prototypes.entity[drill].vector_to_place_result or {0, -1.3}
  local vx, vy = vec.x or vec[1], vec.y or vec[2]
  local tries = 0
  for _, shape in ipairs(feeder_shapes(line.fuel_drills)) do
    local belts, at, ok = {}, {}, true
    for _, b in ipairs(shape.belts) do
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
      tries = tries + 1
      for _, d in ipairs(drills) do
        local area = {{d.position.x - 1, d.position.y - 1}, {d.position.x + 1, d.position.y + 1}}
        if surface.count_entities_filtered{area = area, type = "resource"} ~= surface.count_entities_filtered{area = area, name = line.fuel_resource}
            or not util.can_build(surface, force, drill, d.position, d.dir) or not fluid_line.warm(surface, drill, d.position, d.dir) then
          ok = false
          if not all then break end
        end
      end
      for _, b in ipairs((ok or all) and belts or {}) do
        if not util.can_build(surface, force, line.belt, b.position, b.dir) or not fluid_line.warm(surface, line.belt, b.position, b.dir) then
          ok = false
          if not all then break end
        end
      end
      if ok and not all then return {belts = belts, drills = drills} end
      if tries >= FEED_TRIES then return nil end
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
    if not util.can_build(surface, force, line.drill, d, L.drill_dir) then ok = false; if not all then return false end end
  end
  for _, p in ipairs(L.belts) do
    if not util.can_build(surface, force, line.belt, p, L.belt_dir) then ok = false; if not all then return false end end
  end
  local cold = false
  for _, pt in ipairs(parts(line, kit, L)) do
    if pt[1] ~= line.drill and pt[1] ~= line.belt and not util.can_build(surface, force, pt[1], pt[2], pt[3]) then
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
-- within reach, avoided areas) and STEP_FITS rows checked for room, or one feeder search. No call takes more than
-- about 15 ms (test:planet-goals times each call of the worst case).
local STEP_CHEAP, STEP_FITS = 150, 4

local frames
local function frame_list()
  if not frames then
    frames = {}
    for dir = 0, 3 do frames[#frames + 1] = frame.make(dir) end
  end
  return frames
end

-- Whether any fuel lies within the feeder's reach of a row's head, by 8-tile cells.
local function fuel_near(cells, L)
  local h = frame.at(L.m, L.o, -0.5, 3.5)
  local cx, cy, r = math.floor(h.x / 8), math.floor(h.y / 8), math.ceil((FEED_WINDOW + 3) / 8)
  for x = cx - r, cx + r do
    for y = cy - r, cy + r do if cells[x .. "," .. y] then return true end end
  end
  return false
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
        ore[k] = true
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
  local fl, cheap, fitted = frame_list(), 0, 0
  while S.i <= #S.list and S.tries < TRIES and S.feedless < FEED_LAYOUTS do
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
    local L = on and layout(line, kit, o, m)
    local clear = on and (not S.cells or all or fuel_near(S.cells, L))
    if on and not clear then S.far = S.far + 1 end
    for _, a in ipairs(clear and avoid or {}) do if overlaps(L.area, a) then clear = false; break end end
    if clear then
      S.tries, fitted = S.tries + 1, fitted + 1
      local ok, why = fits(surface, force, line, kit, L, all)
      if why == "cold" then S.cold = S.cold + 1 end
      if S.fuel_ore and (ok or (all and S.rows < FEED_LAYOUTS)) then
        -- (One feeder search is a call's share.)
        S.rows = S.rows + 1
        L.feeder = feeder(surface, force, line, kit, L, S.fuel_ore, avoid, all)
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
        ok = ok and L.feeder ~= nil
        if ok and not all then goal.belt_search = nil; return block_of(line, kit, L) end
        return nil
      end
      if ok and not all then goal.belt_search = nil; return block_of(line, kit, L) end
    end
    if cheap >= STEP_CHEAP or fitted >= STEP_FITS then return nil end
  end
  goal.belt_search = nil
  if all then return nil, "TRIED", S.tries end
  return verdict(line, S)
end

-- What the line's block is made of, as {item, {position, direction}} in the order it goes up.
function M.places(goal)
  local out = {}
  for _, pt in ipairs(parts(goal.line, goal.block.kit, goal.block.belt)) do
    out[#out + 1] = {item_for(pt[1]), {position = pt[2], direction = pt[3]}}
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
