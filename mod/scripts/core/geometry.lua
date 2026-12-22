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

-- Coordinates in the texts the model reads, three formats (each is what its readers already expected):
-- `{x = 1.5, y = 2}` (the form used across jobs and tools), `(1.5,2)` (memory and pings), `{x = 1, y = 2}` (tile numbers).
function M.text(p) return serpent.line(M.pos(p)) end
function M.short_text(p) return "(" .. string.format("%g", M.pos(p).x) .. "," .. string.format("%g", M.pos(p).y) .. ")" end
function M.tile_text(p) return string.format("{x = %d, y = %d}", math.floor(p.x + 0.5), math.floor(p.y + 0.5)) end

-- walking_state takes one of 8 directions; y grows southward.
local DIRECTIONS = {"east", "southeast", "south", "southwest", "west", "northwest", "north", "northeast"}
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
function M.footprint(proto, p, dir)
  local box = proto.collision_box
  local hx, hy = box.right_bottom.x - 0.05, box.right_bottom.y - 0.05
  if dir == 1 or dir == 3 then hx, hy = hy, hx end
  return M.box(p.x - hx, p.y - hy, p.x + hx, p.y + hy)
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
