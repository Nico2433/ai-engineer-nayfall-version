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
-- Layouts checked for room, at most, in the one tick `place` runs in: test:planet-goals prints the time of TRIES
-- layouts checked in full (`worst_case`), the bound on that tick.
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
  for t = -1, len - 1 do L.belts[#L.belts + 1] = frame.at(m, o, t + 0.5, 2.5) end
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
  if line.fuel then
    L.fuel_chest = frame.at(m, o, -0.5, 0.5)
    L.fuel_inserter = frame.at(m, o, -0.5, 1.5)
  end
  L.area = frame.box(m, o, -1.5, -0.5, len + 0.5, 8.5)
  return L
end

-- Every part of a layout as {entity, position, direction 0-3}, in the order they go up: drills, furnaces, belts,
-- chests, then the inserters (one placed before what it feeds would grab whatever passes).
local function parts(line, kit, L)
  local out = {}
  local chest, ins = entity_of(kit.chest), entity_of(kit.inserter)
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

-- The block for a goal with a belt line (goal.line.mode "belt"), nearest home on its resource, or nil, a code
-- (NO_SITE, NO_WARM_SITE) and why. Shaped like a column's (cells, machines, recipes, outputs), so the goal's output
-- measure and refueling see its furnaces; the rest is in `belt`. With `all` (the test's worst case): every
-- layout checked in full and none taken, up to TRIES; returns nil, "TRIED" and how many.
function M.place(rec, goal, home, avoid, all)
  local e, line, kit = rec.entity, goal.line, goal.kit
  local surface, force = e.surface, e.force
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
  table.sort(list, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  local frames = {}
  for dir = 0, 3 do frames[#frames + 1] = frame.make(dir) end
  local tries, cold = 0, 0
  for i = 1, math.min(#list, CORNERS) do
    local o = {x = list[i].x, y = list[i].y}
    for _, m in ipairs(frames) do
      -- (The drills on the ore first, without the rest of the layout: most corners fail here.)
      local on = true
      for k = 0, line.drills - 1 do
        local d = frame.at(m, o, 2 * k + 1, 1)
        if not (ore[key(d.x - 1, d.y - 1)] and ore[key(d.x, d.y - 1)] and ore[key(d.x - 1, d.y)] and ore[key(d.x, d.y)]) then on = false; break end
      end
      local L = on and layout(line, kit, o, m)
      local clear = on
      for _, a in ipairs(on and avoid or {}) do if overlaps(L.area, a) then clear = false; break end end
      if clear then
        tries = tries + 1
        local ok, why = fits(surface, force, line, kit, L, all)
        if ok and not all then
          local b = {cells = {}, machines = {}, recipes = {}, outputs = {}, area = L.area, kit = kit, belt = L}
          for j, p in ipairs(L.furnaces) do
            -- (goals.machine_pos puts a 2x2 machine half a tile from its cell, so the cell is the furnace minus that.)
            b.cells[j] = {x = p.x - 0.5, y = p.y - 0.5}
            b.machines[j], b.recipes[j] = line.furnace, line.recipe
            b.outputs[j] = {chest = L.chests[j], inserter = L.outs[j]}
          end
          return b
        end
        if why == "cold" then cold = cold + 1 end
      end
      if tries >= TRIES then break end
    end
    if tries >= TRIES then break end
  end
  if all then return nil, "TRIED", tries end
  local row = line.drills .. " " .. line.drill .. "s in a row facing a belt"
  if cold > 0 then
    return nil, "NO_WARM_SITE", "the only room for " .. row .. " on the " .. line.resource .. " near home freezes (no heat there)"
  end
  return nil, "NO_SITE", "there's no room for " .. row .. " with " .. line.furnaces .. " " .. line.furnace .. "s beside it on the " ..
    line.resource .. " near home (" .. tries .. " layouts tried)"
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
