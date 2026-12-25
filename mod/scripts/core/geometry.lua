-- Positions and directions (pure; split from util.lua).
local M = {}

function M.distance(a, b)
  local dx, dy = a.x - b.x, a.y - b.y
  return math.sqrt(dx * dx + dy * dy)
end

-- Positions sent to the app, rounded to 0.1 tiles.
function M.pos(p)
  return {x = math.floor(p.x * 10 + 0.5) / 10, y = math.floor(p.y * 10 + 0.5) / 10}
end

-- A position in words, the one form everywhere a player or the model reads it: the real position, `(1.5,-2)`.
-- (`text` and `tile_text` are older names for it.)
function M.short_text(p) return "(" .. string.format("%g", M.pos(p).x) .. "," .. string.format("%g", M.pos(p).y) .. ")" end
M.text, M.tile_text = M.short_text, M.short_text

-- walking_state takes one of 8 directions; y grows southward.
local DIRECTIONS = {"east", "southeast", "south", "southwest", "west", "northwest", "north", "northeast"}
M.DIRECTIONS = DIRECTIONS
function M.direction_to(from, to)
  local angle = math.atan2(to.y - from.y, to.x - from.x)
  local index = math.floor(angle / (2 * math.pi) * 8 + 0.5) % 8
  return defines.direction[DIRECTIONS[index + 1]]
end

-- Tool arguments use 0-3 for north/east/south/west; an internal caller may also pass a direction's own name ("northeast").
local FOUR = {[0] = "north", "east", "south", "west"}
function M.direction_arg(value)
  if type(value) == "string" and defines.direction[value] then return defines.direction[value] end
  return defines.direction[FOUR[value or 0] or "north"]
end

-- The name of a defines.direction value ("northeast"), which direction_arg reads back (a number there is the tool's 0-3).
function M.direction_name(value)
  for name, n in pairs(defines.direction) do if n == value then return name end end
end

-- How many directions a building of `proto` (a LuaEntityPrototype) can face: 16 or 8 when its flags say so (a mod's turrets whose arc turns
-- with them, `building-direction-16-way` / `-8-way`), else the 4 of an ordinary one.
function M.direction_count(proto)
  local ok, flags = pcall(function() return proto.flags end)
  if ok and flags then
    if flags["building-direction-16-way"] then return 16 end
    if flags["building-direction-8-way"] then return 8 end
  end
  return 4
end

-- The direction of `proto` that faces (dx, dy) best (y grows southward): the nearest of the 4, 8 or 16 it can face. Returns the
-- defines.direction value (0-15 in 2.x, north clockwise).
function M.facing(proto, dx, dy)
  local step = 16 / M.direction_count(proto)
  local sixteenths = math.atan2(dx, -dy) / (2 * math.pi) * 16
  return (math.floor(sixteenths / step + 0.5) * step) % 16
end
function M.direction_index(direction)
  for i = 0, 3 do if defines.direction[FOUR[i]] == direction then return i end end
end

-- Whatever else is on a tile, these don't stop building there (trees and rocks are chopped when placing).
M.PASSABLE = {"resource", "tree", "simple-entity", "character", "item-entity", "corpse", "fire", "projectile",
  "explosion", "sticker"}

-- The box from (l, t) to (r, b).
-- Whether the 7x7 chunks round `center` are generated.
function M.chunks_ready(surface, center)
  local cx, cy = math.floor(center.x / 32), math.floor(center.y / 32)
  for dx = -3, 3 do
    for dy = -3, 3 do
      if not surface.is_chunk_generated({cx + dx, cy + dy}) then return false end
    end
  end
  return true
end

function M.box(l, t, r, b)
  return {left_top = {x = l, y = t}, right_bottom = {x = r, y = b}}
end

-- The box `half` tiles each way around p.
function M.box_around(p, half)
  return {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
end

-- Whether two boxes overlap (touching edges do not: buildings may stand side by side). `margin` (default 0): they must
-- overlap by more than that on both axes, for boxes built from floats that should not clash on rounding (0.05).
function M.overlaps(a, b, margin)
  local m = margin or 0
  return a.left_top.x < b.right_bottom.x - m and b.left_top.x < a.right_bottom.x - m
    and a.left_top.y < b.right_bottom.y - m and b.left_top.y < a.right_bottom.y - m
end

-- Whether p is in a box, its edges included.
function M.inside(p, box)
  return p.x >= box.left_top.x and p.x <= box.right_bottom.x and p.y >= box.left_top.y and p.y <= box.right_bottom.y
end

-- The point `distance` tiles from `from` on the way to `toward` (west of it when they are the same spot).
function M.toward(from, toward, distance)
  local x, y = toward.x - from.x, toward.y - from.y
  local len = math.sqrt(x * x + y * y)
  if len < 0.1 then x, y, len = -1, 0, 1 end
  return {x = from.x + x / len * distance, y = from.y + y / len * distance}
end

-- What a building of `proto` takes at p facing dir (0-3, as util.can_build), shrunk 0.05 so neighbours that touch do not count.
function M.footprint(proto, p, dir, shrink)
  local box, s = proto.collision_box, shrink or 0.05
  local l, t, r, b = box.left_top.x + s, box.left_top.y + s, box.right_bottom.x - s, box.right_bottom.y - s
  -- (A box that isn't centred, the offshore pump's, turns with the building.)
  if dir == 1 then l, t, r, b = -b, l, -t, r
  elseif dir == 2 then l, t, r, b = -r, -b, -l, -t
  elseif dir == 3 then l, t, r, b = t, -r, b, -l
  end
  return M.box(p.x + l, p.y + t, p.x + r, p.y + b)
end

-- The tiles a box takes, from edge to edge: "x -41 to -38, y 27 to 30".
local function tiles(box)
  return {l = math.floor(box.left_top.x + 0.01), t = math.floor(box.left_top.y + 0.01),
    r = math.ceil(box.right_bottom.x - 0.01), b = math.ceil(box.right_bottom.y - 0.01)}
end
local function rect_text(a) return "x " .. a.l .. " to " .. a.r .. ", y " .. a.t .. " to " .. a.b end
function M.tiles_text(box) return rect_text(tiles(box)) end

-- Whether two of those make one rectangle: the same rows and touching or overlapping columns, or the other way round.
local function joins(a, b)
  return (a.t == b.t and a.b == b.b and a.l <= b.r and b.l <= a.r) or (a.l == b.l and a.r == b.r and a.t <= b.b and b.t <= a.b)
end

-- What is in the way, as areas: "5 transport-belt (x -42 to -37, y 28 to 29), stone-furnace (x 1 to 3, y 1 to 3)". `list`:
-- {{name, box}, ...}; same-named ones side by side are one area, the biggest groups first, five at most.
function M.areas(list)
  local groups = {}
  for _, x in ipairs(list) do
    local a = tiles(x.box)
    a.name, a.n = x.name, 1
    local again = true
    while again do
      again = false
      for i, g in ipairs(groups) do
        if g.name == a.name and joins(g, a) then
          a = {name = a.name, n = a.n + g.n, l = math.min(a.l, g.l), t = math.min(a.t, g.t), r = math.max(a.r, g.r), b = math.max(a.b, g.b)}
          table.remove(groups, i)
          again = true
          break
        end
      end
    end
    groups[#groups + 1] = a
  end
  table.sort(groups, function(a, b)
    if a.n ~= b.n then return a.n > b.n end
    if a.name ~= b.name then return a.name < b.name end
    if a.t ~= b.t then return a.t < b.t end
    return a.l < b.l
  end)
  local out = {}
  for i = 1, math.min(#groups, 5) do
    local g = groups[i]
    out[i] = (g.n > 1 and (g.n .. " ") or "") .. g.name .. " (" .. rect_text(g) .. ")"
  end
  return table.concat(out, ", ") .. (#groups > 5 and (" and " .. (#groups - 5) .. " more") or "")
end

-- What is in the way of a `proto` at p facing dir (0-3, as footprint; a defines.direction goes through direction_index):
-- the entities under its footprint it can collide with, and items lying there. Ghosts never are.
function M.in_the_way(surface, proto, p, dir)
  local foot = M.footprint(proto, p, dir)
  local layers, out = proto.collision_mask.layers, {}
  for _, other in ipairs(surface.find_entities_filtered{area = foot}) do
    if other.type ~= "entity-ghost" and other.type ~= "tile-ghost" and M.overlaps(other.bounding_box, foot) then
      local collides = other.type == "item-entity"
      for layer in pairs(other.prototype.collision_mask.layers) do collides = collides or layers[layer] end
      if collides then out[#out + 1] = other end
    end
  end
  return out
end

-- How far a prototype's body reaches from its center: half the larger side of its collision box (1 when unreadable).
function M.body_radius(proto)
  local ok, box = pcall(function() return proto.collision_box end)
  if not (ok and box) then return 1 end
  local lt, rb = box.left_top or box[1], box.right_bottom or box[2]
  if not (lt and rb) then return 1 end
  return math.max(math.abs(rb.x or rb[1]), math.abs(lt.x or lt[1]), math.abs(rb.y or rb[2]), math.abs(lt.y or lt[2]))
end

return M
